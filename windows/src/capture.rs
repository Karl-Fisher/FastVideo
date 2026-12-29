use crate::{
    encoder::{self, Encoder},
    replay::{self, Action, Event, Process},
    system::Settings,
};
use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{
    collections::VecDeque,
    io::Write,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

pub fn devices(output: bool) -> Vec<cpal::Device> {
    let h = cpal::default_host();
    if output {
        h.output_devices().map(|x| x.collect()).unwrap_or_default()
    } else {
        h.input_devices().map(|x| x.collect()).unwrap_or_default()
    }
}
pub fn names(output: bool) -> Vec<String> {
    devices(output)
        .iter()
        .filter_map(|x| x.name().ok())
        .collect()
}
type Samples = Arc<Mutex<VecDeque<[f32; 2]>>>;
struct Input {
    _stream: cpal::Stream,
    samples: Samples,
}
fn input(name: &str, output: bool, errors: Sender<String>) -> Result<Input> {
    let dev = devices(output)
        .into_iter()
        .find(|x| x.name().is_ok_and(|v| v == name))
        .context("WASAPI device unavailable")?;
    let format = if output {
        dev.default_output_config()?
    } else {
        dev.default_input_config()?
    };
    let config = format.config();
    let rate = config.sample_rate.0;
    let channels = config.channels as usize;
    let samples = Samples::default();
    let sink = samples.clone();
    let mut phase = 0;
    // CPAL uses WASAPI loopback for render endpoints. Never block its callback on FFmpeg.
    let stream = dev.build_input_stream(
        &config,
        move |data: &[f32], _| {
            let mut q = sink.lock().unwrap();
            for f in data.chunks_exact(channels) {
                phase += 48000;
                while phase >= rate {
                    if q.len() >= 9600 {
                        q.pop_front();
                    }
                    q.push_back([f[0], f[1.min(channels - 1)]]);
                    phase -= rate;
                }
            }
        },
        move |err| {
            let _ = errors.send(err.to_string());
        },
        None,
    )?;
    stream.play()?;
    Ok(Input {
        _stream: stream,
        samples,
    })
}
pub fn best(s: &Settings, size: (u16, u16)) -> Encoder {
    if s.software {
        return Encoder::Cpu;
    }
    for enc in [Encoder::Nvidia, Encoder::Intel, Encoder::Amd] {
        if s.video_codec == 2 {
            break;
        }
        let mut cmd = encoder::ffmpeg();
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            &format!("color=s={}x{}", size.0, size.1),
        ]);
        enc.video(&mut cmd, 30, 8, s.video_codec);
        if cmd
            .args(["-frames:v", "1", "-f", "null", "-"])
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return enc;
        }
    }
    Encoder::Cpu
}
pub fn start(s: Settings, target: String, size: (u16, u16)) -> (Sender<Action>, Receiver<Event>) {
    let (a, rx) = mpsc::channel();
    let (tx, e) = mpsc::channel();
    thread::spawn(move || {
        let r = run(s, target, size, rx, tx.clone());
        let _ = tx.send(Event::Done(r));
    });
    (a, e)
}
fn run(
    s: Settings,
    target: String,
    size: (u16, u16),
    rx: Receiver<Action>,
    tx: Sender<Event>,
) -> Result<()> {
    let enc = best(&s, size);
    let mut cmd = encoder::ffmpeg();
    let fps = if s.smooth { 60 } else { 30 };
    cmd.args([
        "-f",
        "gdigrab",
        "-framerate",
        &fps.to_string(),
        "-draw_mouse",
        if s.hide_pointer { "0" } else { "1" },
        "-i",
        &target,
    ]);
    let (errors, err) = mpsc::channel();
    let mut inputs = vec![];
    if let Some(name) = &s.system {
        inputs.push(input(name, true, errors.clone())?)
    }
    if let Some(name) = &s.mic {
        inputs.push(input(name, false, errors)?)
    }
    let n = inputs.len();
    if n > 0 {
        cmd.args([
            "-nostdin",
            "-f",
            "f32le",
            "-ar",
            "48000",
            "-ac",
            &(2 * n).to_string(),
            "-i",
            "pipe:0",
            "-shortest",
        ]);
    }
    encoder::audio(&mut cmd, &s);
    enc.video(&mut cmd, fps, s.bitrate, s.video_codec);

    encoder::transport(&mut cmd);
    let mut process = Process::spawn(&mut cmd)?;
    let stdout = process.child.stdout.take().unwrap();
    let mut pipe = process.child.stdin.take().unwrap();
    let (events, send) = (tx.clone(), tx.clone());
    let (commands, requests) = mpsc::channel();
    let _ = send.send(Event::Ready(enc.name(s.video_codec)));
    let reader = thread::spawn(move || replay::stream(stdout, s, requests, events));
    let (stop, done) = mpsc::channel::<()>();
    let queues: Vec<_> = inputs.iter().map(|i| i.samples.clone()).collect();
    let writer = thread::spawn(move || {
        if n == 0 {
            let _ = done.recv();
            let _ = pipe.write_all(b"q\n");
            return;
        }
        let mut next = Instant::now();
        let mut bytes = vec![0; 480 * n * 8];
        while done.try_recv().is_err() {
            for (i, q) in queues.iter().enumerate() {
                let mut samples = q.lock().unwrap();
                for frame in bytes.chunks_exact_mut(8 * n) {
                    let [l, r] = samples.pop_front().unwrap_or_default();
                    frame[i * 8..i * 8 + 4].copy_from_slice(&l.to_le_bytes());
                    frame[i * 8 + 4..i * 8 + 8].copy_from_slice(&r.to_le_bytes());
                }
            }
            if pipe.write_all(&bytes).is_err() {
                break;
            }
            next += Duration::from_millis(10);
            thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    });
    let mut failed = None;
    while process.child.try_wait()?.is_none() {
        if let Ok(e) = err.try_recv() {
            failed = Some(e);
            break;
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Action::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(cmd) => {
                let _ = commands.send(cmd);
            }
            _ => {}
        }
    }
    let _ = stop.send(());
    let start = Instant::now();
    while process.child.try_wait()?.is_none() {
        if start.elapsed().as_secs() > 5 {
            let _ = process.child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    let result = process.finish();
    let _ = writer.join();
    reader.join().map_err(|_| anyhow::anyhow!("MP4"))??;
    result?;
    if let Some(e) = failed {
        bail!("{e}")
    }
    Ok(())
}

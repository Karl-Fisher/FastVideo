use crate::{
    encoder,
    replay::{self, Action, Event, Process},
    system::Settings,
};
use anyhow::{Result, bail};
use std::{
    io::Write,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub struct Session {
    pub actions: Sender<Action>,
    pub events: Receiver<Event>,
    worker: Option<JoinHandle<()>>,
}

impl Session {
    pub fn spawn(settings: Settings, window: Option<u32>, buffer: bool) -> Self {
        let (actions, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = run(settings, window, buffer, rx, tx.clone());
            let _ = tx.send(Event::Done(result));
        });
        Self {
            actions,
            events,
            worker: Some(worker),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.actions.send(Action::Quit);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run(
    settings: Settings,
    window: Option<u32>,
    buffer: bool,
    rx: Receiver<Action>,
    tx: Sender<Event>,
) -> Result<()> {
    let _backing = window.and_then(|id| crate::system::backing(id).ok());
    let mut taps = crate::apps::Taps::open(&settings.apps)?;
    let (mut cmd, encoder) = encoder::input(&settings, window, &taps.sources)?;
    let mut portal = if crate::system::wayland() {
        Some(crate::portal::Portal::start(
            &mut cmd,
            &settings,
            tx.clone(),
        )?)
    } else {
        None
    };
    let path = if buffer {
        encoder::transport(&mut cmd);
        None
    } else {
        let path = replay::filename(&settings.folder, "FastVideo")?;
        cmd.args(["-movflags", "+frag_keyframe+empty_moov+default_base_moof"])
            .arg(&path);
        Some(path)
    };
    let mut process = Process::spawn(&mut cmd)?;
    let (channel, requests) = mpsc::channel();
    let codec = settings.video_codec;
    let reader = process.child.stdout.take().map(|input| {
        let send = tx.clone();
        thread::spawn(move || replay::stream(input, settings, requests, send))
    });
    let _ = tx.send(Event::Ready(encoder.name(codec)));
    let mut stopping = None;
    while process.child.try_wait()?.is_none() {
        if !taps.alive() && stopping.is_none() {
            let _ = process.child.kill();
            let _ = process.finish();
            if let Some(h) = reader {
                let _ = h.join();
            }
            bail!("PipeWire · pw-loopback")
        }
        if let Some(start) = stopping {
            if Instant::now().duration_since(start) > Duration::from_secs(5) {
                let _ = process.child.kill();
                break;
            }
            thread::sleep(Duration::from_millis(40));
            continue;
        }
        let action = match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(msg) => msg,
            Err(RecvTimeoutError::Disconnected) => Action::Quit,
            Err(RecvTimeoutError::Timeout) => continue,
        };
        if matches!(action, Action::Quit) {
            stopping = Some(Instant::now());
            if portal.is_some() {
                portal.take();
            } else if let Some(mut pipe) = process.child.stdin.take() {
                let _ = pipe.write_all(b"q\n");
            }
        } else {
            let _ = channel.send(action);
        }
    }
    let result = process.finish();
    if let Some(handle) = reader {
        handle.join().map_err(|_| anyhow::anyhow!("MP4"))??;
    }
    if portal.is_some() && stopping.is_none() {
        bail!(
            "Wayland · ScreenCast / PipeWire · выбор отменён или поток завершён / cancelled or disconnected"
        )
    }
    result?;
    if let Some(p) = path {
        let _ = tx.send(Event::Recording(Ok(p)));
    }
    if stopping.is_none() {
        bail!("FFmpeg · EOF")
    }
    Ok(())
}

#[test]
#[ignore = "Requires a private headless Wayland test compositor and portal"]
fn portal_replay() -> Result<()> {
    anyhow::ensure!(
        crate::system::wayland() && std::env::var("FASTVIDEO_TEST_PORTAL").as_deref() == Ok("1")
    );
    let session = Session::spawn(
        Settings {
            software: true,
            bitrate: 3,
            replay_minutes: 1,
            system: Some("default".into()),
            folder: std::env::temp_dir(),
            ..Default::default()
        },
        None,
        true,
    );
    let mut frames = 0;
    let mut saved = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match session
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))?
        {
            Event::Preview(_) => frames += 1,
            Event::Seconds(3) => session.actions.send(Action::Save)?,
            Event::Clip(result) => {
                let path = result?;
                let output = std::process::Command::new("ffmpeg")
                    .args(["-v", "error", "-xerror", "-i"])
                    .arg(&path)
                    .args(["-map", "0:v", "-map", "0:a", "-f", "null", "-"])
                    .output()?;
                std::fs::remove_file(path)?;
                anyhow::ensure!(output.status.success());
                saved = true;
                session.actions.send(Action::Quit)?;
            }
            Event::Done(result) => {
                result?;
                break;
            }
            _ => {}
        }
    }
    anyhow::ensure!(saved && frames > 2);
    Ok(())
}

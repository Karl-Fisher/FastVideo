use crate::{encoder, system::Settings};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::VecDeque,
    fs,
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc,
        mpsc::{Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

const TICKS: u64 = 90_000;

struct Fragment {
    init: Arc<Vec<u8>>,
    data: Vec<u8>,
    #[cfg(unix)]
    stored: Option<DiskSlice>,
}
type Block = Arc<Fragment>;

impl Fragment {
    fn size(&self) -> usize {
        #[cfg(unix)]
        if let Some(part) = &self.stored {
            return part.len;
        }
        self.data.len()
    }
}

// Files have no directory entry. Exports keep their own references until
// the last read finishes, even when the ring rolls over in the meantime.
#[cfg(unix)]
struct DiskSlice {
    file: Arc<fs::File>,
    offset: u64,
    len: usize,
}
#[cfg(unix)]
impl DiskSlice {
    fn read(&self) -> Result<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        let mut bytes = vec![0; self.len];
        self.file.read_exact_at(&mut bytes, self.offset)?;
        Ok(bytes)
    }
}

#[cfg(unix)]
#[derive(Default)]
struct Cache {
    current: Option<Arc<fs::File>>,
    offset: u64,
}

#[cfg(unix)]
impl Cache {
    fn store(&mut self, folder: &Path, data: &[u8]) -> Result<DiskSlice> {
        use std::os::unix::fs::{FileExt, OpenOptionsExt};
        if self.current.is_none() || self.offset >= 16 * 1024 * 1024 {
            fs::create_dir_all(folder)?;
            let file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .mode(0o600)
                .custom_flags(libc::O_TMPFILE)
                .open(folder)
                .context(
                    "Replay cache: choose a local filesystem supporting O_TMPFILE or use RAM",
                )?;
            self.current = Some(Arc::new(file));
            self.offset = 0;
        }
        let file = self.current.as_ref().unwrap();
        file.write_all_at(data, self.offset)?;
        let part = DiskSlice {
            file: file.clone(),
            offset: self.offset,
            len: data.len(),
        };
        self.offset += data.len() as u64;
        Ok(part)
    }
}

#[derive(Default)]
struct Ring {
    entries: VecDeque<(u64, Block)>,
    bytes: usize,
    seconds: u64,
    budget: usize,
    #[cfg(unix)]
    cache: Cache,
}

impl Ring {
    fn new(settings: &Settings) -> Self {
        let seconds = u64::from(settings.minutes()) * 60;
        // Allow 25% VBV headroom, six AAC tracks and container overhead.
        let budget = seconds * (u64::from(settings.bitrate.clamp(2, 24)) * 160_000 + 275_000);
        Self {
            seconds,
            budget: budget as usize,
            ..Default::default()
        }
    }
    fn push(&mut self, start: u64, end: u64, block: Block) -> u64 {
        self.bytes += block.data.len();
        self.entries.push_back((start, block));
        while self.entries.len() > 1
            && (self.bytes > self.budget || self.entries[1].0 + self.seconds * TICKS <= end)
        {
            self.bytes -= self.entries.pop_front().unwrap().1.size();
        }
        (end - self.entries[0].0) / TICKS
    }
    #[cfg(unix)]
    fn spill(&mut self, folder: &Path, limit: usize) -> Result<()> {
        let mut retained = 0;
        for (_, block) in self.entries.iter_mut().rev() {
            if block.stored.is_some() {
                break;
            }
            retained += block.data.len();
            if retained > limit {
                let stored = self.cache.store(folder, &block.data)?;
                *block = Arc::new(Fragment {
                    init: block.init.clone(),
                    data: Vec::new(),
                    stored: Some(stored),
                });
            }
        }
        Ok(())
    }
    fn snapshot(&self) -> Vec<Block> {
        self.entries.iter().map(|(_, b)| b.clone()).collect()
    }
}

fn word(data: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(
        data.get(i..i + 4).context("MP4 field")?.try_into()?,
    ))
}

fn find_box<'a>(mut data: &'a [u8], kind: &[u8; 4]) -> Result<&'a [u8]> {
    while data.len() >= 8 {
        let size = word(data, 0)? as usize;
        ensure!((8..=data.len()).contains(&size), "MP4 box");
        if &data[4..8] == kind {
            return Ok(&data[8..size]);
        }
        data = &data[size..];
    }
    bail!("Missing MP4 box {kind:?}")
}

// FFmpeg maps video first. Read its decode time and duration in 90 kHz ticks,
// including a short final fragment and variable sample durations.
fn interval(moof: &[u8]) -> Result<(u64, u64)> {
    let video = find_box(moof, b"traf")?;
    let tfhd = find_box(video, b"tfhd")?;
    ensure!(word(tfhd, 4)? == 1, "MP4 video track");
    let tfdt = find_box(video, b"tfdt")?;
    let start = if word(tfdt, 0)? >> 24 == 1 {
        (u64::from(word(tfdt, 4)?) << 32) | u64::from(word(tfdt, 8)?)
    } else {
        u64::from(word(tfdt, 4)?)
    };
    let run = find_box(video, b"trun")?;
    let flags = word(run, 0)?;
    let count = word(run, 4)? as usize;
    ensure!(count <= 65536, "MP4 samples");
    let duration = if flags & 0x100 != 0 {
        let offset = 8 + 4 * (flags & 5).count_ones() as usize;
        let stride = 4 * (flags & 0xf00).count_ones() as usize;
        let mut total = 0u64;
        for i in 0..count {
            total += u64::from(word(run, offset + i * stride)?)
        }
        total
    } else {
        let flags = word(tfhd, 0)?;
        ensure!(flags & 8 != 0, "MP4 sample duration");
        let index = 8 + 8 * (flags & 1) as usize + 4 * ((flags >> 1) & 1) as usize;
        u64::from(word(tfhd, index)?) * count as u64
    };
    Ok((start, start.checked_add(duration).context("MP4 duration")?))
}

fn blocks(
    source: impl Read,
    mut on_block: impl FnMut(u64, u64, Block) -> Result<()>,
) -> Result<()> {
    let mut reader = BufReader::new(source);
    let mut init = Arc::new(Vec::new());
    let mut data = Vec::new();
    let mut timing = None;
    loop {
        let mut header = [0u8; 8];
        if let Err(e) = reader.read_exact(&mut header) {
            if e.kind() == io::ErrorKind::UnexpectedEof && timing.is_none() {
                break;
            }
            return Err(e.into());
        }
        let size = word(&header, 0)? as usize;
        ensure!((8..=64 * 1024 * 1024).contains(&size), "MP4 fragment size");
        let kind = &header[4..8];
        if kind == b"ftyp" || kind == b"moov" {
            let init = Arc::get_mut(&mut init).context("MP4 init")?;
            ensure!(init.len() + size <= 4 * 1024 * 1024, "MP4 header");
            init.extend_from_slice(&header);
            let start = init.len();
            init.resize(start + size - 8, 0);
            reader.read_exact(&mut init[start..])?;
            continue;
        }
        let start = data.len() + 8;
        ensure!(start + size <= 72 * 1024 * 1024, "MP4 fragment");
        data.reserve_exact(size);
        data.extend_from_slice(&header);
        data.resize(start + size - 8, 0);
        reader.read_exact(&mut data[start..])?;
        match kind {
            b"moof" => timing = Some(interval(&data[start..])?),
            b"mdat" => {
                let (from, to) = timing.take().context("MP4 moof")?;
                let block = Fragment {
                    #[cfg(unix)]
                    stored: None,
                    init: init.clone(),
                    data: std::mem::take(&mut data),
                };
                on_block(from, to, Arc::new(block))?;
            }
            _ => bail!("Unexpected MP4 box {kind:?}"),
        }
    }
    Ok(())
}

pub fn filename(folder: &Path, kind: &str) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let timestamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S-%3f");
    Ok(folder.join(format!("{kind}_{timestamp}.mp4")))
}

pub struct Process {
    child: Child,
    errors: JoinHandle<String>,
}

impl Process {
    pub fn spawn(cmd: &mut Command) -> Result<Self> {
        let mut child = cmd.spawn().context("ffmpeg")?;
        let mut stderr = child.stderr.take().unwrap();
        let errors = thread::spawn(move || {
            let mut out = Vec::new();
            let mut buf = [0; 4096];
            while let Ok(n) = stderr.read(&mut buf) {
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..n]);
                if out.len() > 8192 {
                    out.drain(..out.len() - 8192);
                }
            }
            String::from_utf8_lossy(&out).trim().to_owned()
        });
        Ok(Self { child, errors })
    }

    pub fn output(&mut self) -> Option<std::process::ChildStdout> {
        self.child.stdout.take()
    }
    pub fn input(&mut self) -> Option<std::process::ChildStdin> {
        self.child.stdin.take()
    }
    pub fn running(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_none())
    }
    pub fn terminate(&mut self) {
        let _ = self.child.kill();
    }
    fn write(&mut self, data: &[u8]) -> Result<()> {
        Ok(self
            .child
            .stdin
            .as_mut()
            .context("MP4 input closed")?
            .write_all(data)?)
    }
    pub fn finish(mut self) -> Result<()> {
        self.child.stdin.take();
        let status = self.child.wait()?;
        let errors = self.errors.join().unwrap_or_default();
        if !status.success() {
            bail!("FFmpeg {status} {errors}")
        }
        Ok(())
    }
}

struct Writer {
    started: bool,
    process: Process,
    path: PathBuf,
}

impl Writer {
    fn open(folder: &Path, kind: &str, names: &[String]) -> Result<Self> {
        let path = filename(folder, kind)?;
        let mut c = encoder::ffmpeg();
        c.args([
            "-f",
            "mp4",
            "-analyzeduration",
            "500000",
            "-i",
            "pipe:0",
            "-map",
            "0:v",
            "-map",
            "0:a?",
            "-c",
            "copy",
            "-movflags",
            "+faststart",
        ]);
        encoder::metadata(&mut c, names);
        c.args(["-f", "mp4"]).arg(path.with_extension("mp4.part"));
        Ok(Self {
            started: false,
            process: Process::spawn(&mut c)?,
            path,
        })
    }
    fn write(&mut self, b: &Block) -> Result<()> {
        if !self.started {
            self.process.write(&b.init)?;
            self.started = true;
        }
        #[cfg(unix)]
        if let Some(part) = &b.stored {
            return self.process.write(&part.read()?);
        }
        self.process.write(&b.data)
    }
    fn finish(self) -> Result<PathBuf> {
        self.process.finish()?;
        fs::rename(self.path.with_extension("mp4.part"), &self.path)?;
        Ok(self.path)
    }
}

fn export(folder: &Path, data: Vec<Block>, names: &[String]) -> Result<PathBuf> {
    let mut writer = Writer::open(folder, "Replay", names)?;
    for block in data {
        if let Err(e) = writer.write(&block) {
            writer.finish()?;
            return Err(e);
        }
    }
    writer.finish()
}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Start,
    End,
    Save,
    Quit,
}

#[derive(Debug)]
pub enum Event {
    #[cfg(unix)]
    Preview(Arc<std::sync::Mutex<Option<Vec<u8>>>>),
    Ready(&'static str),
    Seconds(u64),
    Recording(Result<PathBuf>),
    Clip(Result<PathBuf>),
    Done(Result<()>),
}

pub fn stream(
    input: impl Read,
    settings: Settings,
    requests: Receiver<Action>,
    tx: Sender<Event>,
) -> Result<()> {
    let names = encoder::names(&settings);
    let mut ring = Ring::new(&settings);
    let folder = settings.folder;
    let mut recording: Option<Writer> = None;
    let mut save: Option<JoinHandle<()>> = None;
    let result = blocks(input, |start, end, block| {
        #[cfg(windows)]
        let seconds = if settings.retain_replay {
            ring.push(start, end, block.clone())
        } else {
            end / TICKS
        };
        #[cfg(unix)]
        let seconds = ring.push(start, end, block.clone());
        #[cfg(unix)]
        match settings.replay_storage {
            1 => ring.spill(&folder, 64 * 1024 * 1024)?,
            2 => ring.spill(&folder, 0)?,
            _ => {}
        }
        let _ = tx.send(Event::Seconds(seconds.min(ring.seconds)));
        let mut end_recording = false;
        for action in requests.try_iter() {
            match action {
                Action::Start if recording.is_none() => {
                    match Writer::open(&folder, "FastVideo", &names) {
                        Ok(w) => recording = Some(w),
                        Err(e) => {
                            let _ = tx.send(Event::Recording(Err(e)));
                        }
                    }
                }
                Action::End => end_recording = true,
                Action::Save => {
                    if let Some(handle) = save.take() {
                        let _ = handle.join();
                    }
                    let data = ring.snapshot();
                    let dir = folder.clone();
                    let names = names.clone();
                    let send = tx.clone();
                    save = Some(thread::spawn(move || {
                        let _ = send.send(Event::Clip(export(&dir, data, &names)));
                    }));
                }
                _ => {}
            }
        }
        if let Some(w) = recording.as_mut() {
            let result = w.write(&block);
            if end_recording || result.is_err() {
                let path = recording.take().unwrap().finish();
                let _ = tx.send(Event::Recording(path.and_then(|p| result.map(|_| p))));
            }
        }
        Ok(())
    });
    if let Some(w) = recording {
        let _ = tx.send(Event::Recording(w.finish()));
    }
    if let Some(h) = save {
        let _ = h.join();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn spill_survives_eviction() -> Result<()> {
        let mut ring = Ring::new(&Settings {
            replay_minutes: 1,
            ..Default::default()
        });
        let dir = std::env::temp_dir();
        for n in 0..65 {
            ring.push(
                n * TICKS,
                (n + 1) * TICKS,
                Arc::new(Fragment {
                    init: Default::default(),
                    stored: None,
                    data: vec![n as u8; 32],
                }),
            );
            ring.spill(&dir, 64)?;
        }
        let snap = ring.snapshot();
        assert_eq!(ring.bytes, 60 * 32);
        assert_eq!(snap.iter().map(|b| b.data.len()).sum::<usize>(), 64);
        ring.spill(&dir, 0)?;
        assert!(ring.entries.iter().all(|(_, b)| b.stored.is_some()));
        drop(ring);
        for (i, b) in snap.iter().take(58).enumerate() {
            assert_eq!(b.stored.as_ref().unwrap().read()?, vec![(i + 5) as u8; 32]);
        }
        Ok(())
    }
    #[test]
    fn selectable_length() {
        for minutes in 1..=10 {
            let mut r = Ring::new(&Settings {
                replay_minutes: minutes,
                ..Default::default()
            });
            for n in 0..700 {
                r.push(
                    n * TICKS,
                    (n + 1) * TICKS,
                    Arc::new(Fragment {
                        #[cfg(unix)]
                        stored: None,
                        init: Default::default(),
                        data: vec![0],
                    }),
                );
            }
            assert_eq!(r.snapshot().len(), minutes as usize * 60);
        }
    }
    #[test]
    fn rolling_window() {
        let mut ring = Ring::new(&Settings::default());
        for n in 0..750u64 {
            let length = ring.push(
                n * TICKS,
                (n + 1) * TICKS,
                Arc::new(Fragment {
                    #[cfg(unix)]
                    stored: None,
                    init: Default::default(),
                    data: vec![n as u8; 12],
                }),
            );
            assert_eq!(length, (n + 1).min(300));
        }
        assert_eq!(ring.bytes, 3600);
        let snap = ring.snapshot();
        assert_eq!(snap.len(), 300);
        assert_eq!(snap[0].data[0], 450u16 as u8);
        ring.push(
            750 * TICKS,
            751 * TICKS,
            Arc::new(Fragment {
                #[cfg(unix)]
                stored: None,
                init: Default::default(),
                data: vec![1],
            }),
        );
        assert_eq!(snap[0].data[0], 450u16 as u8);
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn five_minutes_with_two_audio_tracks_mixed() -> Result<()> {
        let mut c = encoder::ffmpeg();
        c.args([
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=128x72:rate=5",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=340",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=780",
            "-t",
            "306",
        ]);
        let settings = Settings {
            system: Some("system".into()),
            mic: Some("mic".into()),
            ..Settings::default()
        };
        encoder::audio(&mut c, &settings);
        c.args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "5",
            "-sc_threshold",
            "0",
            "-bf",
            "0",
        ]);
        encoder::transport(&mut c);
        let mut child = Process::spawn(&mut c)?;
        let mut ring = Ring::new(&Settings::default());
        blocks(child.output().unwrap(), |start, end, block| {
            ring.push(start, end, block);
            #[cfg(unix)]
            ring.spill(&std::env::temp_dir(), 128 * 1024)?;
            Ok(())
        })?;
        child.finish()?;
        assert_eq!(ring.entries.len(), 300);
        let dir = std::env::temp_dir();
        let file = export(&dir, ring.snapshot(), &encoder::names(&settings))?;
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name,duration",
                "-of",
                "json",
            ])
            .arg(&file)
            .output()?;
        let json: serde_json::Value = serde_json::from_slice(&probe.stdout)?;
        eprintln!("{json}");
        let streams = json["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 2);
        assert_eq!(streams[0]["codec_name"], "h264");
        assert_eq!(streams[1]["codec_name"], "aac");
        for s in streams {
            assert!((s["duration"].as_str().unwrap().parse::<f64>()? - 300.).abs() < 0.1);
        }
        let status = Command::new("ffmpeg")
            .args(["-v", "error", "-xerror", "-i"])
            .arg(&file)
            .args(["-f", "null", "-"])
            .stdout(Stdio::null())
            .status()?;
        assert!(status.success());
        fs::remove_file(file)?;
        Ok(())
    }
}

#[cfg(test)]
mod track_tests {
    use super::*;
    #[test]
    fn named_tracks_survive_replay_remux() -> Result<()> {
        for tracks in [1, 2] {
            let settings = Settings {
                english: true,
                tracks,
                mic: Some("mic".into()),
                apps: vec!["Player".into(), "Chat".into()],
                ..Settings::default()
            };
            let mut c = encoder::ffmpeg();
            c.args(["-f", "lavfi", "-i", "testsrc2=size=128x72:rate=5"]);
            for tone in ["340", "780", "990"] {
                c.args(["-f", "lavfi", "-i", &format!("sine=frequency={tone}")]);
            }
            c.args([
                "-t",
                "2",
                "-c:v",
                "libx264",
                "-g",
                "5",
                "-bf",
                "0",
                "-preset",
                "ultrafast",
            ]);
            encoder::audio(&mut c, &settings);
            encoder::transport(&mut c);
            let mut process = Process::spawn(&mut c)?;
            let mut data = vec![];
            blocks(process.output().unwrap(), |_, _, chunk| {
                data.push(chunk);
                Ok(())
            })?;
            process.finish()?;
            let path = export(&std::env::temp_dir(), data, &encoder::names(&settings))?;
            let result = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "a",
                    "-show_entries",
                    "stream_tags=handler_name:stream_disposition=default",
                    "-of",
                    "json",
                ])
                .arg(&path)
                .output()?;
            fs::remove_file(path)?;
            let json: serde_json::Value = serde_json::from_slice(&result.stdout)?;
            let streams = json["streams"].as_array().unwrap();
            let mut labels = vec!["Player", "Chat", "Microphone"];
            if tracks == 2 {
                labels.insert(0, "Full mix");
            }
            assert_eq!(streams.len(), labels.len());
            for (i, (track, label)) in streams.iter().zip(labels).enumerate() {
                assert_eq!(track["tags"]["handler_name"], label);
                assert_eq!(track["disposition"]["default"], u32::from(i == 0));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod codecs {
    use super::*;
    use crate::audio::Mic;
    #[test]
    fn four_codecs_with_custom_tracks_and_mic_filters() -> Result<()> {
        for (i, codec) in ["h264", "hevc", "vp9", "av1"].iter().enumerate() {
            let mut s = Settings {
                tracks: 3,
                video_codec: i as u32,
                system: Some("system".into()),
                mic: Some("mic".into()),
                mic_fx: Mic {
                    gain: 3,
                    sync: if i % 2 == 0 { 35 } else { -30 },
                    mono: true,
                    rumble: true,
                    denoise: true,
                    gate: true,
                    threshold: -45,
                    compressor: true,
                    limiter: true,
                },
                ..Default::default()
            };
            s.mixer.labels[0] = "Mix".into();
            s.mixer.labels[1] = "Desktop".into();
            s.mixer.labels[5] = "Voice".into();
            s.mixer.rates = [192, 128, 160, 160, 160, 96];
            s.mixer.default = 5;
            for replay in [false, true] {
                let mut cmd = encoder::ffmpeg();
                cmd.args([
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x180:rate=10",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=340",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=750",
                    "-t",
                    "4",
                ]);
                encoder::audio(&mut cmd, &s);
                encoder::Encoder::Cpu.video(&mut cmd, 10, 2, s.video_codec);

                let file = if replay {
                    encoder::transport(&mut cmd);
                    let mut process = Process::spawn(&mut cmd)?;
                    let mut parts = vec![];
                    blocks(process.output().unwrap(), |_, _, chunk| {
                        parts.push(chunk);
                        Ok(())
                    })?;
                    process.finish()?;
                    ensure!(parts.len() >= 3, "{codec} fragments {}", parts.len());
                    parts.remove(0);
                    export(&std::env::temp_dir(), parts, &encoder::names(&s))?
                } else {
                    let path = filename(&std::env::temp_dir(), "FastVideo-codecs-test")?;
                    cmd.args(["-movflags", "+frag_keyframe+empty_moov+default_base_moof"])
                        .arg(&path);
                    Process::spawn(&mut cmd)?.finish()?;
                    path
                };
                let result = Command::new("ffprobe")
                    .args([
                        "-v",
                        "error",
                        "-show_entries",
                        "stream=codec_name,codec_tag_string,duration:stream_tags=handler_name",
                        "-of",
                        "json",
                    ])
                    .arg(&file)
                    .output()?;
                let json: serde_json::Value = serde_json::from_slice(&result.stdout)?;
                let streams = json["streams"].as_array().unwrap();
                eprintln!("{codec} replay={replay} {json}");
                assert_eq!(streams.len(), 4);
                assert_eq!(streams[0]["codec_name"], *codec);
                if i == 1 {
                    assert_eq!(streams[0]["codec_tag_string"], "hev1");
                }
                for (j, label) in ["Voice", "Mix", "Desktop"].iter().enumerate() {
                    assert_eq!(streams[j + 1]["tags"]["handler_name"], *label);
                }
                let duration = streams[0]["duration"].as_str().unwrap().parse::<f64>()?;
                ensure!(
                    (duration - if replay { 3. } else { 4. }).abs() < 0.15,
                    "{codec} duration {duration}"
                );
                let result = Command::new("ffmpeg")
                    .args(["-v", "error", "-xerror", "-i"])
                    .arg(&file)
                    .args(["-map", "0", "-f", "null", "-"])
                    .output()?;
                fs::remove_file(file)?;
                ensure!(
                    result.status.success(),
                    "{}",
                    String::from_utf8_lossy(&result.stderr)
                );
            }
        }
        Ok(())
    }
}

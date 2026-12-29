pub const CODECS: [&str; 4] = ["H.264 / AVC", "H.265 / HEVC", "VP9", "AV1"];
#[cfg(unix)]
pub const SHORT: [&str; 4] = ["H.264", "HEVC", "VP9", "AV1"];
#[cfg(unix)]
use crate::system;
use crate::system::Settings;
#[cfg(unix)]
use anyhow::{Context, Result};
use std::process::{Command, Stdio};
#[cfg(unix)]
use std::{env, fs};

#[derive(Debug, Clone)]
pub enum Encoder {
    #[cfg(unix)]
    Vaapi(String),
    Nvidia,
    #[cfg(windows)]
    Intel,
    #[cfg(windows)]
    Amd,
    Cpu,
}

impl Encoder {
    pub fn name(&self, codec: u32) -> &'static str {
        match self {
            #[cfg(unix)]
            Self::Vaapi(_) => "VA-API",
            Self::Nvidia => "NVENC",
            #[cfg(windows)]
            Self::Intel => "Quick Sync",
            #[cfg(windows)]
            Self::Amd => "AMF",
            Self::Cpu => ["x264", "x265", "libvpx", "SVT-AV1"][codec as usize],
        }
    }

    #[cfg(unix)]
    fn device(&self, c: &mut Command) {
        if let Self::Vaapi(path) = self {
            c.args(["-vaapi_device", path]);
        }
    }

    pub fn video(&self, c: &mut Command, fps: u32, bitrate: u32, codec: u32) {
        let rate = format!("{}M", bitrate.clamp(2, 24));
        let max = format!("{}k", bitrate.clamp(2, 24) * 1250);
        let pad = "pad=ceil(iw/2)*2:ceil(ih/2)*2";
        match self {
            Self::Cpu => {
                c.args(["-vf", &format!("{pad},format=yuv420p"), "-threads", "4"]);
                match codec {
                    1 => c.args([
                        "-c:v",
                        "libx265",
                        "-preset",
                        "ultrafast",
                        "-tune",
                        "zerolatency",
                        "-x265-params",
                        "pools=4:scenecut=0:open-gop=0:log-level=error",
                    ]),
                    2 => c.args([
                        "-c:v",
                        "libvpx-vp9",
                        "-deadline",
                        "realtime",
                        "-cpu-used",
                        "8",
                        "-row-mt",
                        "1",
                        "-lag-in-frames",
                        "0",
                    ]),
                    3 => c.args([
                        "-c:v",
                        "libsvtav1",
                        "-preset",
                        "11",
                        "-svtav1-params",
                        "lp=4:pred-struct=1:lookahead=0:rc=2",
                    ]),
                    _ => c.args([
                        "-c:v",
                        "libx264",
                        "-preset",
                        "ultrafast",
                        "-tune",
                        "zerolatency",
                        "-sc_threshold",
                        "0",
                    ]),
                };
            }
            #[cfg(unix)]
            Self::Vaapi(_) => {
                let encoder =
                    ["h264_vaapi", "hevc_vaapi", "vp9_vaapi", "av1_vaapi"][codec as usize];
                c.args([
                    "-vf",
                    &format!("{pad},format=nv12,hwupload"),
                    "-c:v",
                    encoder,
                ]);
            }
            #[cfg(windows)]
            Self::Intel | Self::Amd => {
                let suffix = if matches!(self, Self::Intel) {
                    "qsv"
                } else {
                    "amf"
                };
                let name = ["h264", "hevc", "vp9", "av1"][codec as usize];
                c.args([
                    "-vf",
                    &format!("{pad},format=nv12"),
                    "-c:v",
                    &format!("{name}_{suffix}"),
                ]);
            }
            Self::Nvidia => {
                let encoder = ["h264_nvenc", "hevc_nvenc", "", "av1_nvenc"][codec as usize];
                c.args([
                    "-vf",
                    &format!("{pad},format=nv12"),
                    "-c:v",
                    encoder,
                    "-preset",
                    "p3",
                    "-tune",
                    "ll",
                    "-forced-idr",
                    "1",
                    "-no-scenecut",
                    "1",
                ]);
            }
        }
        c.args([
            "-b:v",
            &rate,
            "-g",
            &fps.to_string(),
            "-bf",
            "0",
            "-fps_mode",
            "cfr",
        ]);
        // Preserve in-band VPS/SPS/PPS. VA-API can override FFmpeg's initial
        // headers at every IDR. hvc1 strips the overrides and breaks decoding.
        if codec == 1 {
            c.args(["-tag:v", "hev1"]);
        }
        if codec != 3 || !matches!(self, Self::Cpu) {
            c.args(["-maxrate", &max, "-bufsize", &max]);
        }
    }

    #[cfg(unix)]
    pub fn best(settings: &Settings, size: (u16, u16)) -> Self {
        if settings.software {
            return Self::Cpu;
        }
        let fps = if settings.smooth { 60 } else { 30 };
        let mut candidates = Vec::new();
        if settings.video_codec != 2 && std::path::Path::new("/dev/nvidia0").exists() {
            candidates.push(Self::Nvidia)
        }
        if let Ok(files) = fs::read_dir("/dev/dri") {
            for path in files.flatten().map(|f| f.path()) {
                if path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("renderD")
                {
                    candidates.push(Self::Vaapi(path.to_string_lossy().into_owned()));
                }
            }
        }
        for encoder in candidates {
            let mut probe = ffmpeg();
            encoder.device(&mut probe);
            probe.args([
                "-f",
                "lavfi",
                "-i",
                &format!("color=size={}x{}:r={fps}", size.0, size.1),
            ]);
            encoder.video(&mut probe, fps, settings.bitrate, settings.video_codec);
            if probe
                .args(["-frames:v", "1", "-f", "null", "-"])
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return encoder;
            }
        }
        Self::Cpu
    }
}

pub fn ffmpeg() -> Command {
    #[cfg(unix)]
    let mut c = Command::new("ffmpeg");
    #[cfg(windows)]
    let mut c = Command::new(
        std::env::current_exe()
            .ok()
            .map(|p| p.with_file_name("ffmpeg.exe"))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| "ffmpeg.exe".into()),
    );
    c.args(["-hide_banner", "-loglevel", "error", "-nostats", "-n"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped());
    stop_with_parent(&mut c);
    c
}

#[cfg(windows)]
pub fn stop_with_parent(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x08000000);
}
#[cfg(unix)]
pub fn stop_with_parent(c: &mut Command) {
    // Ensure an unexpected app exit cannot leave a recorder running.
    use std::os::unix::process::CommandExt;
    let parent = std::process::id();
    unsafe {
        c.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
}

#[cfg(unix)]
pub fn input(
    settings: &Settings,
    window: Option<u32>,
    sources: &[String],
) -> Result<(Command, Encoder)> {
    let size = system::size(window)?;
    let encoder = Encoder::best(settings, size);
    let fps = if settings.smooth { 60 } else { 30 };
    let mut c = ffmpeg();
    encoder.device(&mut c);
    if system::wayland() {
        c.args(["-nostdin", "-f", "yuv4mpegpipe", "-i", "pipe:0"]);
    } else {
        let display = env::var("DISPLAY").context("X11 / DISPLAY")?;
        c.args([
            "-draw_mouse",
            if settings.hide_pointer { "0" } else { "1" },
            "-probesize",
            "32",
            "-f",
            "x11grab",
            "-framerate",
            &fps.to_string(),
        ]);
        if let Some(id) = window {
            c.args(["-window_id", &id.to_string()]);
        } else {
            c.args(["-video_size", &format!("{}x{}", size.0, size.1)]);
        }
        c.args(["-i", &display]);
    }
    let mut devices = vec![];
    if let Some(device) = &settings.system {
        devices.push(system::resolve(device, true)?);
    }
    devices.extend_from_slice(sources);
    if let Some(device) = &settings.mic {
        devices.push(system::resolve(device, false)?);
    }
    for id in &devices {
        c.args([
            "-f",
            "pulse",
            "-name",
            "FastVideo",
            "-fragment_size",
            "3840",
        ]);
        if !system::wayland() {
            c.args(["-isync", "0"]);
        }
        c.args(["-i", id]);
    }
    if system::wayland() {
        c.arg("-shortest");
    }
    audio(&mut c, settings);
    encoder.video(&mut c, fps, settings.bitrate, settings.video_codec);
    Ok((c, encoder))
}

pub fn names(settings: &Settings) -> Vec<String> {
    crate::audio::plan(settings)
        .into_iter()
        .map(|t| t.label)
        .collect()
}

pub fn metadata(c: &mut Command, names: &[String]) {
    for (i, name) in names.iter().enumerate() {
        c.args([
            format!("-metadata:s:a:{i}").as_str(),
            &format!("handler_name={name}"),
            &format!("-disposition:a:{i}"),
            if i == 0 { "default" } else { "0" },
        ]);
    }
}

pub use crate::audio::apply as audio;

// Keep each keyframe fragment independently relocatable. The replay reader
// shares the sample descriptions across all fragments in the rolling buffer.
pub fn transport(c: &mut Command) {
    c.args([
        "-f",
        "mp4",
        "-video_track_timescale",
        "90000",
        "-movflags",
        "+empty_moov+default_base_moof+frag_keyframe+skip_trailer",
        "-flush_packets",
        "1",
        "pipe:1",
    ])
    .stdout(Stdio::piped());
}

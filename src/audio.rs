use crate::system::Settings;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[cfg(unix)]
pub const RATES: [u32; 6] = [96, 128, 160, 192, 256, 320];

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Mic {
    pub gain: i32,
    pub sync: i32,
    pub mono: bool,
    pub rumble: bool,
    pub denoise: bool,
    pub gate: bool,
    pub threshold: i32,
    pub compressor: bool,
    pub limiter: bool,
}

impl Mic {
    pub fn filters(&self) -> String {
        let mut f = vec![];
        if self.mono {
            f.push("pan=stereo|c0=0.5*c0+0.5*c1|c1=0.5*c0+0.5*c1".to_string());
        }
        if self.rumble {
            f.push("highpass=f=80".into())
        }
        if self.denoise {
            f.push("afftdn=nr=12:nf=-35:tn=1".into())
        }
        if self.gate {
            let threshold = 10f64.powf(f64::from(self.threshold.clamp(-70, -15)) / 20.);
            f.push(format!(
                "agate=threshold={threshold:.7}:ratio=6:attack=6:release=200"
            ));
        }
        if self.gain != 0 {
            f.push(format!("volume={}dB", self.gain.clamp(-30, 24)))
        }
        if self.compressor {
            f.push("acompressor=threshold=0.125:ratio=3:attack=15:release=180:makeup=1.5".into())
        }
        if self.limiter {
            f.push("alimiter=limit=0.95:level=0:latency=1".into())
        }
        let sync = self.sync.clamp(-500, 1000);
        if sync > 0 {
            f.push(format!("adelay={sync}:all=1"))
        }
        if sync < 0 {
            f.push(format!(
                "atrim=start_sample={},asetpts=PTS-STARTPTS",
                -sync * 48
            ))
        }
        f.join(",")
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Mixer {
    pub normalize_system: bool,
    pub masks: BTreeMap<String, u8>,
    pub levels: BTreeMap<String, i32>,
    pub labels: [String; 6],
    pub rates: [u32; 6],
    pub default: usize,
}
impl Default for Mixer {
    fn default() -> Self {
        Self {
            normalize_system: true,
            masks: BTreeMap::new(),
            levels: BTreeMap::new(),
            labels: Default::default(),
            rates: [160; 6],
            default: 0,
        }
    }
}
#[derive(Clone)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub route: u8,
}

pub fn sources(s: &Settings, include_inactive: bool) -> Vec<Source> {
    let mut list = vec![];
    if s.system.is_some() || include_inactive {
        list.push(Source {
            id: "system".into(),
            name: if s.english {
                "System audio"
            } else {
                "Звук системы"
            }
            .into(),
            route: 3,
        });
    }
    for (i, name) in s.apps.iter().enumerate() {
        list.push(Source {
            id: format!("app/{name}"),
            name: name.clone(),
            route: 1 | (4 << i.min(2)),
        });
    }
    if s.mic.is_some() || include_inactive {
        list.push(Source {
            id: "mic".into(),
            name: if s.english {
                "Microphone"
            } else {
                "Микрофон"
            }
            .into(),
            route: 33,
        });
    }
    for src in &mut list {
        if let Some(mask) = s.mixer.masks.get(&src.id) {
            src.route = *mask & 63;
        }
    }
    list
}

pub struct Track {
    pub label: String,
    inputs: Vec<usize>,
    rate: u32,
}

impl Track {
    #[cfg(unix)]
    pub fn includes_system(&self, s: &Settings) -> bool {
        // The system monitor is always the first input when enabled.
        s.system.is_some() && self.inputs.contains(&0)
    }
}

pub fn plan(s: &Settings) -> Vec<Track> {
    let sources = sources(s, false);
    let mut tracks = vec![];
    let n = sources.len();
    let rate = |i: usize| s.mixer.rates[i.min(5)].clamp(96, 320);
    if s.tracks == 3 {
        for i in 0..6 {
            let inputs: Vec<usize> = sources
                .iter()
                .enumerate()
                .filter(|(_, src)| src.route & (1 << i) != 0)
                .map(|(i, _)| i)
                .collect();
            if inputs.is_empty() {
                continue;
            }
            let label = s.mixer.labels[i].trim();
            let label = if !label.is_empty() {
                label.into()
            } else if inputs.len() == 1 {
                format!("{} · {}", i + 1, sources[inputs[0]].name)
            } else {
                format!("{} {}", if s.english { "Track" } else { "Дорожка" }, i + 1)
            };
            let track = Track {
                label,
                inputs,
                rate: rate(i),
            };
            if i == s.mixer.default {
                tracks.insert(0, track)
            } else {
                tracks.push(track)
            }
        }
        return tracks;
    }
    if n > 1 && s.tracks != 1 {
        tracks.push(Track {
            label: if s.english {
                "Full mix"
            } else {
                "Общий микс"
            }
            .into(),
            inputs: (0..n).collect(),
            rate: rate(0),
        });
    }
    if n == 1 || s.tracks != 0 {
        for (i, src) in sources.iter().enumerate() {
            tracks.push(Track {
                label: src.name.clone(),
                inputs: vec![i],
                rate: rate(tracks.len()),
            })
        }
    }
    tracks
}

pub fn apply(c: &mut std::process::Command, s: &Settings) {
    c.args(["-map", "0:v:0"]);
    let tracks = plan(s);
    if tracks.is_empty() {
        c.arg("-an");
        return;
    }
    let mut filters = Vec::new();
    #[cfg(windows)]
    let packed = s.system.is_some() && s.mic.is_some();
    #[cfg(not(windows))]
    let packed = false;
    if packed {
        filters.push("[1:a]asplit=2[sys][voice];[sys]pan=stereo|c0=c0|c1=c1[packed0];[voice]pan=stereo|c0=c2|c1=c3[packed1]".to_string());
    }
    for (i, src) in sources(s, false).iter().enumerate() {
        let tag = if packed {
            format!("[packed{i}]")
        } else {
            format!("[{}:a]", i + 1)
        };
        let mut chain = format!(
            "{tag}aresample=async=1000:first_pts=0,aformat=sample_rates=48000:channel_layouts=stereo"
        );
        let outputs: Vec<_> = tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.inputs.contains(&i))
            .map(|(t, _)| format!("[in{i}to{t}]"))
            .collect();
        if outputs.is_empty() {
            filters.push(format!("{tag}anullsink"));
            continue;
        }
        if src.id == "mic" {
            let fx = s.mic_fx.filters();
            if !fx.is_empty() {
                chain.push(',');
                chain.push_str(&fx)
            }
        } else {
            let normalize = src.id == "system" && s.mixer.normalize_system;
            if normalize {
                // Raise quiet monitor signals before manual gain and track splitting.
                chain.push_str(",dynaudnorm=f=100:g=5:p=0.82:m=40:r=0.09:t=0.0003:b=1");
            }
            if let Some(gain) = s.mixer.levels.get(&src.id) {
                chain.push_str(&format!(",volume={}dB", gain.clamp(&-30, &24)));
            }
            if normalize {
                chain.push_str(",alimiter=limit=0.9:level=0:latency=1");
            }
        }
        if outputs.len() > 1 {
            chain.push_str(&format!(",asplit={}", outputs.len()));
        }
        chain.push_str(&outputs.concat());
        filters.push(chain);
    }
    for (t, track) in tracks.iter().enumerate() {
        let from = track
            .inputs
            .iter()
            .map(|i| format!("[in{i}to{t}]"))
            .collect::<String>();
        let mix = if track.inputs.len() == 1 {
            "anull".into()
        } else {
            format!(
                "amix=inputs={}:duration=longest:normalize=0,alimiter=limit=0.95:level=0:latency=1",
                track.inputs.len()
            )
        };
        filters.push(format!("{from}{mix}[out{t}]"));
    }
    c.args([
        "-filter_complex",
        &filters.join(";"),
        "-c:a",
        "aac",
        "-ar",
        "48000",
        "-ac",
        "2",
    ]);
    for (t, track) in tracks.iter().enumerate() {
        c.args([
            "-map",
            &format!("[out{t}]"),
            &format!("-b:a:{t}"),
            &format!("{}k", track.rate),
        ]);
    }
    crate::encoder::metadata(c, &tracks.into_iter().map(|t| t.label).collect::<Vec<_>>());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_monitor_is_audible_in_mix_and_separate_track() {
        let mut settings = Settings {
            system: Some("default".into()),
            mic: Some("test".into()),
            tracks: 3,
            mixer: serde_json::from_str(r#"{"masks":{"system":3,"mic":33}}"#).unwrap(),
            ..Default::default()
        };
        assert!(settings.mixer.normalize_system);
        assert!(plan(&settings)[0].includes_system(&settings));
        settings.mixer.default = 5;
        assert!(!plan(&settings)[0].includes_system(&settings));
        settings.mixer.default = 0;
        for enabled in [true, false] {
            settings.mixer.normalize_system = enabled;
            let mut cmd = crate::encoder::ffmpeg();
            for signal in [
                "color=s=32x32:d=2",
                "sine=f=340:d=2,volume=0.03",
                "sine=f=780:d=2",
            ] {
                cmd.args(["-f", "lavfi", "-i", signal]);
            }
            apply(&mut cmd, &settings);
            let video = cmd
                .args(["-c:v", "libx264", "-f", "matroska", "pipe:1"])
                .output()
                .unwrap();
            assert!(
                video.status.success(),
                "{}",
                String::from_utf8_lossy(&video.stderr)
            );
            for i in 0..3 {
                use std::io::Write;
                let mut decoder = crate::encoder::ffmpeg();
                let mut child = decoder
                    .args([
                        "-i",
                        "pipe:0",
                        "-map",
                        &format!("0:a:{i}"),
                        "-ar",
                        "8000",
                        "-ac",
                        "1",
                        "-f",
                        "s16le",
                        "pipe:1",
                    ])
                    .stdout(std::process::Stdio::piped())
                    .spawn()
                    .unwrap();
                let mut input = child.stdin.take().unwrap();
                std::thread::scope(|scope| {
                    scope.spawn(|| {
                        input.write_all(&video.stdout).unwrap();
                        drop(input);
                    });
                    let pcm = child.wait_with_output().unwrap();
                    assert!(
                        pcm.status.success(),
                        "{}",
                        String::from_utf8_lossy(&pcm.stderr)
                    );
                    assert!(pcm.stdout.len().abs_diff(32000) < 1600);
                    let amplitude = |hz: f64| {
                        let (mut x, mut y) = (0., 0.);
                        for (n, bytes) in pcm.stdout.chunks_exact(2).enumerate() {
                            let a = i16::from_le_bytes([bytes[0], bytes[1]]) as f64;
                            let (sin, cos) =
                                (std::f64::consts::TAU * hz * n as f64 / 8000.).sin_cos();
                            x += a * cos;
                            y += a * sin;
                        }
                        x.hypot(y) * 4. / pcm.stdout.len() as f64
                    };
                    let system = amplitude(340.);
                    let mic = amplitude(780.);
                    assert_eq!(system > 1000., enabled && i != 2, "system {system} on {i}");
                    assert_eq!(mic > 1000., i != 1, "mic {mic} on {i}");
                    if !enabled && i != 2 {
                        assert!(system > 35.);
                    }
                });
            }
        }
    }
}

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
fn default_english() -> bool {
    true
}
fn minutes() -> u32 {
    5
}
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    #[serde(default = "minutes")]
    pub replay_minutes: u32,
    #[cfg(windows)]
    #[serde(skip)]
    pub retain_replay: bool,
    #[cfg(unix)]
    pub replay_storage: u32,
    pub hide_pointer: bool,
    pub low_preview: bool,
    #[serde(default = "default_english")]
    pub english: bool,
    pub dark: bool,
    pub tracks: u32,
    pub mixer: Mixer,
    pub mic_fx: Mic,
    pub video_codec: u32,
    #[serde(skip)]
    pub apps: Vec<String>,
    #[serde(default = "default_rate")]
    pub bitrate: u32,
    #[serde(default = "record_key")]
    pub record_key: String,
    #[serde(default = "save_key")]
    pub save_key: String,
    pub system: Option<String>,
    pub mic: Option<String>,
    pub smooth: bool,
    pub software: bool,
    pub folder: PathBuf,
}

pub fn default_rate() -> u32 {
    6
}
pub fn record_key() -> String {
    "Ctrl+Shift+F9".into()
}
pub fn save_key() -> String {
    "Ctrl+Shift+F10".into()
}

impl Settings {
    pub fn minutes(&self) -> u32 {
        match self.replay_minutes {
            0 => 5,
            n => n.min(10),
        }
    }
    pub fn optimize(&mut self, size: (u16, u16), hardware: bool) {
        self.video_codec = 0;
        self.software = false;
        let pixels = u64::from(size.0) * u64::from(size.1);
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        self.smooth = hardware && cores >= 4 && pixels <= 2560 * 1440;
        self.bitrate = (pixels * if self.smooth { 6 } else { 4 })
            .div_ceil(1_000_000)
            .clamp(4, 24) as u32;
        self.low_preview = !hardware || cores <= 8;
    }
}

use std::collections::BTreeMap;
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

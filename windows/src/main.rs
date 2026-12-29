#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
#[path = "../../src/audio.rs"]
mod audio;
mod capture;
#[path = "../../src/encoder.rs"]
mod encoder;
#[path = "../../src/help/hints.rs"]
mod hints;
#[path = "../../src/replay.rs"]
mod replay;
#[path = "../../src/settings.rs"]
mod system;
use cpal::traits::{DeviceTrait, HostTrait};
use replay::{Action, Event};
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
    sync::mpsc::{Receiver, Sender},
};
use system::Settings;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::*, SystemServices::SS_NOTIFY},
    UI::{
        Controls::{
            InitCommonControls, TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW,
            TTM_SETMAXTIPWIDTH, TTS_ALWAYSTIP, TTTOOLINFOW,
        },
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn title(h: HWND) -> String {
    let mut buf = [0; 512];
    let len = GetWindowTextW(h, buf.as_mut_ptr(), 512);
    String::from_utf16_lossy(&buf[..len as usize])
}
unsafe extern "system" fn collect(h: HWND, p: LPARAM) -> i32 {
    let list = &mut *(p as *mut Vec<(HWND, String)>);
    if IsWindowVisible(h) != 0 && h != list[0].0 && IsIconic(h) == 0 {
        let t = title(h);
        if !t.is_empty() {
            list.push((h, t))
        }
    }
    1
}
unsafe fn text(h: HWND, t: &str) {
    SetWindowTextW(h, wide(t).as_ptr());
}
unsafe fn child(h: HWND, id: i32) -> HWND {
    GetDlgItem(h, id)
}
unsafe fn make(
    h: HWND,
    id: i32,
    class: &str,
    t: &str,
    x: i32,
    y: i32,
    w: i32,
    b: i32,
    flags: u32,
) -> HWND {
    let c = CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(t).as_ptr(),
        WS_CHILD | WS_VISIBLE | flags,
        x,
        y,
        w,
        b,
        h,
        id as _,
        GetModuleHandleW(null()),
        null(),
    );
    SendMessageW(c, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 1);
    c
}
unsafe fn choice(h: HWND, i: i32) -> usize {
    SendMessageW(child(h, i), CB_GETCURSEL, 0, 0).max(0) as usize
}
unsafe fn select(h: HWND, i: i32, j: usize) {
    SendMessageW(child(h, i), CB_SETCURSEL, j, 0);
}
unsafe fn combo(h: HWND, id: i32, label: &str, y: i32, items: &[String], index: usize) {
    make(h, 100 + id, "STATIC", label, 18, y + 4, 142, 24, SS_NOTIFY);
    let c = make(
        h,
        id,
        "COMBOBOX",
        "",
        165,
        y,
        344,
        260,
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
    );
    for v in items {
        SendMessageW(c, CB_ADDSTRING, 0, wide(v).as_ptr() as isize);
    }
    select(h, id, index.min(items.len() - 1));
}
struct App {
    tooltip: HWND,
    tip_text: Vec<Vec<u16>>,
    cfg: Settings,
    path: PathBuf,
    targets: Vec<(HWND, String)>,
    outputs: Vec<String>,
    inputs: Vec<String>,
    live: Option<(Sender<Action>, Receiver<Event>)>,
    recording: bool,
    buffer: bool,
    closing: bool,
    seconds: u64,
    backend: String,
}
unsafe fn size() -> (u16, u16) {
    (
        GetSystemMetrics(SM_CXSCREEN) as u16,
        GetSystemMetrics(SM_CYSCREEN) as u16,
    )
}
impl App {
    fn tr<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.cfg.english { en } else { ru }
    }
    unsafe fn init(h: HWND) -> Self {
        let path = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
            .join("FastVideo/settings.json");
        let mut cfg: Settings = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| {
                let mut s = Settings {
                    english: true,
                    folder: PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
                        .join("Videos/FastVideo"),
                    system: cpal::default_host()
                        .default_output_device()
                        .and_then(|d| d.name().ok()),
                    ..Default::default()
                };
                s.optimize(
                    size(),
                    !matches!(capture::best(&s, size()), encoder::Encoder::Cpu),
                );
                s
            });
        cfg.video_codec = cfg.video_codec.min(3);
        let mut a = Self {
            tooltip: null_mut(),
            tip_text: Vec::new(),
            cfg,
            path,
            outputs: capture::names(true),
            inputs: capture::names(false),
            targets: vec![(h, String::new())],
            live: None,
            recording: false,
            buffer: false,
            closing: false,
            seconds: 0,
            backend: String::new(),
        };
        EnumWindows(Some(collect), &mut a.targets as *mut _ as _);
        a.outputs.insert(0, String::new());
        a.inputs.insert(0, String::new());
        a.build(h);
        a
    }
    unsafe fn add_hints(&mut self, h: HWND) {
        let tips = hints::Hints::new(self.cfg.english);
        self.tooltip = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_ALWAYSTIP,
            0,
            0,
            0,
            0,
            h,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if self.tooltip.is_null() {
            return;
        }
        SendMessageW(self.tooltip, TTM_SETMAXTIPWIDTH, 0, 330);
        for (id, description) in [
            (1, tips.source),
            (2, tips.system),
            (3, tips.mic),
            (4, tips.tracks),
            (5, tips.minutes),
            (6, tips.codec),
            (7, tips.fps),
            (8, tips.bitrate),
            (10, tips.record),
            (11, tips.replay),
            (12, tips.save),
            (13, tips.auto),
            (14, tips.language),
            (15, tips.folder),
        ] {
            // Keep each UTF-16 buffer alive until the tooltip window is destroyed.
            let mut value = wide(description);
            let mut tool = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                hwnd: h,
                lpszText: value.as_mut_ptr(),
                ..Default::default()
            };
            for control in [id, id + 100] {
                let target = child(h, control);
                if !target.is_null() {
                    tool.uId = target as usize;
                    SendMessageW(self.tooltip, TTM_ADDTOOLW, 0, &tool as *const _ as isize);
                }
            }
            self.tip_text.push(value);
        }
    }
    unsafe fn build(&mut self, h: HWND) {
        let t = |r, e| self.tr(r, e);
        let mut targets: Vec<_> = self.targets.iter().map(|x| x.1.clone()).collect();
        targets[0] = t("Весь экран", "Desktop").into();
        combo(h, 1, t("Источник", "Source"), 208, &targets, 0);
        for (i, items, label, saved) in [
            (
                2,
                &self.outputs,
                t("Звук системы", "System audio"),
                &self.cfg.system,
            ),
            (3, &self.inputs, t("Микрофон", "Microphone"), &self.cfg.mic),
        ] {
            let mut list = items.clone();
            list[0] = t("Выкл.", "Off").into();
            combo(
                h,
                i,
                label,
                180 + i * 28,
                &list,
                items
                    .iter()
                    .position(|v| Some(v) == saved.as_ref())
                    .unwrap_or(0),
            );
        }
        combo(
            h,
            4,
            t("Дорожки", "Tracks"),
            292,
            &[
                t("Микс", "Mix").into(),
                t("Раздельно", "Separate").into(),
                t("Микс и дорожки", "Mix and tracks").into(),
            ],
            self.cfg.tracks as usize,
        );
        combo(
            h,
            5,
            t("Повтор, мин", "Replay, min"),
            320,
            &(1..=10).map(|i| i.to_string()).collect::<Vec<_>>(),
            self.cfg.minutes() as usize - 1,
        );
        combo(
            h,
            6,
            t("Кодек", "Codec"),
            348,
            &encoder::CODECS.map(String::from),
            self.cfg.video_codec as usize,
        );
        combo(
            h,
            7,
            "FPS",
            376,
            &["30".into(), "60".into()],
            self.cfg.smooth as usize,
        );
        combo(
            h,
            8,
            t("Битрейт, Мбит/с", "Bitrate, Mbps"),
            404,
            &(2..=24).map(|i| i.to_string()).collect::<Vec<_>>(),
            self.cfg.bitrate.saturating_sub(2) as usize,
        );
        for (id, x, w, label) in [
            (10, 18, 162, t("Начать запись", "Start recording")),
            (11, 188, 153, t("Включить повтор", "Enable replay")),
            (12, 349, 160, t("Сохранить повтор", "Save replay")),
            (13, 18, 280, t("Автонастройка видео", "Optimize video")),
            (14, 305, 100, "RU / EN"),
            (15, 412, 97, t("Папка", "Folder")),
        ] {
            make(
                h,
                id,
                "BUTTON",
                label,
                x,
                if id >= 13 { 439 } else { 481 },
                w,
                34,
                WS_TABSTOP,
            );
        }
        make(
            h,
            16,
            "STATIC",
            &format!(
                "Ctrl+Shift+F9   /   Ctrl+Shift+F10\n{}",
                hints::Hints::new(self.cfg.english).hover
            ),
            18,
            527,
            490,
            40,
            0,
        );
        self.add_hints(h);
        self.update(h);
    }
    unsafe fn persist(&mut self, h: HWND) {
        let s = &mut self.cfg;
        s.system = self
            .outputs
            .get(choice(h, 2))
            .filter(|n| !n.is_empty())
            .cloned();
        s.mic = self
            .inputs
            .get(choice(h, 3))
            .filter(|n| !n.is_empty())
            .cloned();
        s.tracks = choice(h, 4) as u32;
        s.replay_minutes = choice(h, 5) as u32 + 1;
        s.video_codec = choice(h, 6) as u32;
        s.smooth = choice(h, 7) == 1;
        s.bitrate = choice(h, 8) as u32 + 2;
        let _ = std::fs::create_dir_all(self.path.parent().unwrap());
        if let Ok(b) = serde_json::to_vec(s) {
            let _ = std::fs::write(&self.path, b);
        }
    }
    unsafe fn update(&self, h: HWND) {
        let idle = self.live.is_none();
        for i in (1..=8).chain([13, 14]) {
            EnableWindow(child(h, i), idle as _);
        }
        EnableWindow(child(h, 11), (!self.recording) as _);
        EnableWindow(child(h, 12), (self.buffer && self.seconds > 0) as _);
        text(
            child(h, 10),
            if self.recording {
                self.tr("Остановить", "Stop")
            } else {
                self.tr("Начать запись", "Start recording")
            },
        );
        text(
            child(h, 11),
            if self.buffer {
                self.tr("Отключить повтор", "Disable replay")
            } else {
                self.tr("Включить повтор", "Enable replay")
            },
        );
    }
    unsafe fn action(&mut self, h: HWND, id: i32) {
        if !(10..=15).contains(&id) || IsWindowEnabled(child(h, id)) == 0 {
            return;
        }
        self.persist(h);
        match id {
            13 => {
                self.cfg.video_codec = 0;
                let hw = !matches!(capture::best(&self.cfg, size()), encoder::Encoder::Cpu);
                self.cfg.optimize(size(), hw);
                select(h, 6, 0);
                select(h, 7, self.cfg.smooth as usize);
                select(h, 8, self.cfg.bitrate as usize - 2);
                self.persist(h);
            }
            14 => {
                self.cfg.english = !self.cfg.english;
                let source = choice(h, 1);
                DestroyWindow(self.tooltip);
                self.tip_text.clear();
                for i in (1..=16).chain(101..=108) {
                    DestroyWindow(child(h, i));
                }
                self.build(h);
                select(h, 1, source);
                self.persist(h);
            }
            15 => {
                let _ = std::fs::create_dir_all(&self.cfg.folder);
                let _ = std::process::Command::new("explorer.exe")
                    .arg(&self.cfg.folder)
                    .spawn();
            }
            _ => {
                let starting = self.live.is_none();
                if starting {
                    if id == 12 {
                        return;
                    }
                    let i = choice(h, 1);
                    let target = if i == 0 {
                        "desktop".into()
                    } else {
                        format!("hwnd={}", self.targets[i].0 as usize)
                    };
                    self.buffer = id == 11;
                    self.cfg.retain_replay = self.buffer;
                    self.seconds = 0;
                    self.live = Some(capture::start(self.cfg.clone(), target, size()));
                    text(child(h, 16), "…");
                }
                let cmd = match id {
                    10 => {
                        self.recording = !self.recording;
                        if self.recording {
                            Some(Action::Start)
                        } else if self.buffer {
                            Some(Action::End)
                        } else {
                            Some(Action::Quit)
                        }
                    }
                    11 if !starting => Some(Action::Quit),
                    12 => Some(Action::Save),
                    _ => None,
                };
                if let Some(cmd) = cmd {
                    let _ = self.live.as_ref().unwrap().0.send(cmd);
                }
                self.update(h);
            }
        }
    }
    unsafe fn tick(&mut self, h: HWND) {
        if IsIconic(h) == 0 {
            let i = choice(h, 1);
            let src = if i == 0 {
                null_mut()
            } else {
                self.targets[i].0
            };
            if i == 0 || IsWindow(src) != 0 {
                let dc = GetDC(src);
                let out = GetDC(h);
                let mut r = RECT::default();
                if i == 0 {
                    r.right = size().0 as _;
                    r.bottom = size().1 as _;
                } else {
                    GetClientRect(src, &mut r);
                }
                if r.right > 0 && r.bottom > 0 {
                    let k = (488. / r.right as f64).min(180. / r.bottom as f64);
                    let (w, b) = ((k * r.right as f64) as i32, (k * r.bottom as f64) as i32);
                    StretchBlt(
                        out,
                        (528 - w) / 2,
                        10 + (180 - b) / 2,
                        w,
                        b,
                        dc,
                        0,
                        0,
                        r.right,
                        r.bottom,
                        SRCCOPY,
                    );
                }
                ReleaseDC(src, dc);
                ReleaseDC(h, out);
            }
        }
        let Some((_, rx)) = &self.live else { return };
        let events: Vec<_> = rx.try_iter().collect();
        for e in events {
            match e {
                Event::Ready(name) => self.backend = name.into(),
                Event::Seconds(s) => {
                    self.seconds = s;
                    text(
                        child(h, 16),
                        &format!(
                            "{}  {:02}:{:02}   ·   Ctrl+Shift+F9 / Ctrl+Shift+F10",
                            self.backend,
                            s / 60,
                            s % 60
                        ),
                    );
                }
                Event::Clip(r) | Event::Recording(r) => match r {
                    Ok(path) => text(child(h, 16), &path.display().to_string()),
                    Err(e) => text(child(h, 16), &e.to_string()),
                },
                Event::Done(result) => {
                    self.live = None;
                    self.recording = false;
                    self.buffer = false;
                    if let Err(e) = result {
                        text(child(h, 16), &format!("{e:#}"));
                    }
                    if self.closing {
                        DestroyWindow(h);
                        return;
                    }
                }
            }
        }
        self.update(h);
    }
}
unsafe extern "system" fn wnd(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut App;
    if m == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if !p.is_null() {
        match m {
            WM_TIMER => (*p).tick(h),
            WM_COMMAND if w >> 16 == 0 => (*p).action(h, w as i32),
            WM_HOTKEY => (*p).action(h, w as i32),
            WM_CLOSE => {
                (*p).persist(h);
                if let Some((tx, _)) = &(*p).live {
                    (*p).closing = true;
                    let _ = tx.send(Action::Quit);
                } else {
                    DestroyWindow(h);
                }
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
        return 0;
    }
    DefWindowProcW(h, m, w, l)
}
fn main() {
    unsafe {
        SetProcessDPIAware();
        InitCommonControls();
        let name = wide("FastVideo");
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd),
            hInstance: instance,
            hIcon: LoadIconW(instance, 1 as *const u16),
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE + 1) as _,
            ..Default::default()
        };
        RegisterClassW(&class);
        let h = CreateWindowExW(
            0,
            name.as_ptr(),
            name.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            544,
            610,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return;
        }
        let mut app = Box::new(App::init(h));
        SetWindowLongPtrW(h, GWLP_USERDATA, &mut *app as *mut App as isize);
        for (id, key) in [(10, VK_F9), (12, VK_F10)] {
            RegisterHotKey(h, id, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, key as u32);
        }
        SetTimer(h, 1, 200, None);
        ShowWindow(h, SW_SHOW);
        let mut m = MSG::default();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

mod apps;
mod audio;
mod encoder;
mod help;
mod layout;
mod mixer;
mod portal;
mod preview;
mod replay;
mod session;
mod settings;
mod system;
mod tray;
mod xpreview;

use gtk::{gio, glib, prelude::*};
use layout::Layout;
use replay::{Action, Event};
use session::Session;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use system::{Audio, Settings, Shortcut};

#[derive(Default)]
struct State {
    session: Option<Session>,
    key: Option<Shortcut>,
    buffer: bool,
    recording: Option<Instant>,
    encoder: Option<&'static str>,
    seconds: u64,
    saving: bool,
    stopping: bool,
    finishing: bool,
}

struct App {
    editing: Cell<bool>,
    revision: Cell<u32>,
    preview: preview::Preview,
    rec_hotkey: RefCell<Option<Shortcut>>,
    ui: Layout,
    settings: RefCell<Settings>,
    state: RefCell<State>,
    windows: RefCell<Vec<(u32, String)>>,
    devices: RefCell<Vec<Audio>>,
    updating: Cell<bool>,
    dimensions: Cell<(u16, u16)>,
}

fn replace(d: &gtk::DropDown, labels: Vec<&str>, index: usize) {
    d.set_model(Some(&gtk::StringList::new(&labels)));
    d.set_selected(index as u32);
}

impl App {
    fn tr<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.settings.borrow().english {
            en
        } else {
            ru
        }
    }

    fn notice(&self, text: &str, error: bool) {
        self.ui
            .notice
            .set_label(text.lines().next().unwrap_or_default());
        self.ui.notice.set_tooltip_text(Some(text));
        if error {
            self.ui.notice.add_css_class("error");
        } else {
            self.ui.notice.remove_css_class("error");
        }
    }

    fn fail(&self, msg: &str, detail: &dyn std::fmt::Display) {
        let text = format!("{msg} · {detail:#}");
        eprintln!("{text}");
        self.notice(&text, true);
    }

    fn saved(&self, result: anyhow::Result<PathBuf>) {
        match result {
            Ok(path) => {
                let title = self.tr("Сохранено", "Saved");
                let file = path.file_name().unwrap().to_string_lossy();
                self.notice(&format!("{title} · {file}"), false);
                if !self.ui.win.is_active() {
                    let notification = gio::Notification::new(title);
                    notification.set_body(Some(&file));
                    if let Some(app) = self.ui.win.application() {
                        app.send_notification(None, &notification)
                    }
                }
            }
            Err(e) => self.fail(self.tr("Не удалось сохранить", "Could not save"), &e),
        }
    }

    fn window(&self) -> Option<u32> {
        self.windows
            .borrow()
            .get(self.ui.screen.selected().wrapping_sub(1) as usize)
            .map(|p| p.0)
    }

    fn selected_device(&self, monitor: bool) -> Option<String> {
        let idx = if monitor {
            self.ui.system.selected()
        } else {
            self.ui.mic.selected()
        };
        match idx {
            0 => None,
            1 => Some("default".into()),
            n => self
                .devices
                .borrow()
                .iter()
                .filter(|d| d.monitor == monitor)
                .nth(n as usize - 2)
                .map(|d| d.id.clone()),
        }
    }

    fn persist(&self) {
        if self.updating.get() {
            return;
        }
        let mut s = self.settings.borrow_mut();
        s.system = self.selected_device(true);
        s.mic = self.selected_device(false);
        s.replay_storage = self.ui.storage.selected().min(2);
        s.replay_minutes = self.ui.minutes.value_as_int().clamp(1, 10) as u32;
        s.hide_pointer = self.ui.hide_pointer.is_active();
        s.low_preview = self.ui.low_preview.is_active();
        s.smooth = self.ui.fps.selected() == 1;
        s.software = self.ui.codec.selected() == 1;
        s.tracks = self.ui.tracks.selected().min(3);
        s.video_codec = self.ui.video_codec.selected().min(3);
        s.bitrate = self.ui.bitrate.value_as_int().clamp(2, 24) as u32;
        let result = s.save();
        drop(s);
        if let Err(e) = result {
            self.fail(self.tr("Настройки не сохранены", "Settings not saved"), &e)
        }
    }

    fn load_sources(&self, refresh: bool) {
        self.updating.set(true);
        let previous = self.window();
        let lost = self.ui.screen.selected() == gtk::INVALID_LIST_POSITION
            && self.ui.screen.model().is_some_and(|m| m.n_items() > 0);
        if refresh {
            self.notice("", false);
            match system::windows() {
                Ok(list) => *self.windows.borrow_mut() = list,
                Err(e) => self.fail(
                    self.tr("Нет списка окон X11", "Cannot list X11 windows"),
                    &e,
                ),
            }
            match system::devices() {
                Ok(list) => *self.devices.borrow_mut() = list,
                Err(e) => self.fail(self.tr("Нет звуковых устройств", "Audio unavailable"), &e),
            }
        }
        let windows = self.windows.borrow();
        let mut labels = vec![if system::wayland() {
            self.tr("Выбор через портал", "Choose via portal")
        } else {
            self.tr("Весь экран", "Entire screen")
        }];
        labels.extend(windows.iter().map(|(_, title)| title.as_str()));
        let index = windows
            .iter()
            .position(|(id, _)| Some(*id) == previous)
            .map_or(0, |i| i + 1);
        replace(&self.ui.screen, labels, index);
        if (previous.is_some() && index == 0) || lost {
            self.ui.screen.set_selected(gtk::INVALID_LIST_POSITION);
            self.notice(
                self.tr("Выберите окно заново", "Select a window again"),
                true,
            );
        }
        let s = self.settings.borrow();
        let devices = self.devices.borrow();
        for (picker, monitor, saved) in [
            (&self.ui.system, true, &s.system),
            (&self.ui.mic, false, &s.mic),
        ] {
            let mut labels = vec![self.tr("Выкл.", "Off")];
            let mut choice = 0;
            if devices.iter().any(|d| d.monitor == monitor) {
                labels.push(self.tr("По умолчанию", "Default device"));
                if saved.as_deref() == Some("default") {
                    choice = 1;
                }
                for device in devices.iter().filter(|d| d.monitor == monitor) {
                    if saved.as_ref() == Some(&device.id) {
                        choice = labels.len()
                    }
                    labels.push(device.label.as_str());
                }
            }
            replace(picker, labels, choice);
        }
        self.dimensions
            .set(system::size(self.window()).unwrap_or_default());
        self.updating.set(false);
    }

    fn translate(&self) {
        let ui = &self.ui;
        self.updating.set(true);
        ui.lang.set_label(self.tr("EN", "RU"));
        self.explain_settings();
        ui.options
            .set_tooltip_text(Some(self.tr("Настройки", "Settings")));
        ui.location
            .set_label(self.tr("Выбрать папку…", "Choose folder…"));
        ui.refresh.set_tooltip_text(Some(
            self.tr("Обновить окна и устройства", "Refresh windows and devices"),
        ));
        ui.replay_title
            .set_label(self.tr("Мгновенный повтор", "Instant replay"));
        ui.fields[0].set_label(self.tr("Источник", "Source"));
        ui.fields[1].set_label(self.tr("Звук системы", "System audio"));
        ui.fields[2].set_label(self.tr("Микрофон", "Microphone"));
        let s = self.settings.borrow();
        ui.fps.set_selected(s.smooth as u32);
        ui.fields[3].set_label(self.tr("Приложения", "App audio"));
        ui.fields[4].set_label(self.tr("Дорожки", "Tracks"));
        ui.video_codec.set_selected(s.video_codec);
        ui.hide
            .set_tooltip_text(Some(self.tr("Свернуть в трей", "Hide in tray")));
        ui.auto
            .set_label(self.tr("Подобрать настройки видео", "Optimize video settings"));
        ui.prefs[3].set_label(self.tr("Длина повтора, мин", "Replay length, min"));
        ui.prefs[4].set_label(self.tr("Язык и тема", "Language and theme"));
        replace(
            &ui.storage,
            vec![
                self.tr("Буфер · ОЗУ", "Buffer · RAM"),
                self.tr("Буфер · 64 МиБ + диск", "Buffer · 64 MiB + disk"),
                self.tr("Буфер · Диск", "Buffer · Disk"),
            ],
            s.replay_storage.min(2) as usize,
        );
        ui.minutes.set_value(s.minutes() as f64);
        ui.hide_pointer
            .set_label(Some(self.tr("Скрывать указатель", "Hide pointer")));
        ui.hide_pointer.set_active(s.hide_pointer);
        ui.low_preview
            .set_label(Some(self.tr("Экономный предпросмотр", "Low-power preview")));
        ui.low_preview.set_active(s.low_preview);
        ui.bitrate.set_value(s.bitrate as f64);
        ui.prefs[0].set_label(self.tr("Битрейт, Мбит/с", "Bitrate, Mbps"));
        ui.prefs[1].set_label(self.tr("Начать / остановить", "Start / stop recording"));
        ui.prefs[2].set_label(self.tr("Сохранить повтор", "Save replay"));
        let keys = system::key_choices();
        for (picker, key) in [(&ui.rec_key, &s.record_key), (&ui.save_key, &s.save_key)] {
            let mut labels = vec![self.tr("Выкл.", "Off")];
            labels.extend(keys.iter().map(String::as_str));
            replace(
                picker,
                labels,
                keys.iter().position(|k| k == key).map_or(0, |i| i + 1),
            );
        }
        replace(
            &ui.tracks,
            vec![
                self.tr("Общий микс", "Single mix"),
                self.tr("Раздельно", "Separate tracks"),
                self.tr("Микс + дорожки", "Mix + tracks"),
                self.tr("Свой микшер", "Custom mixer"),
            ],
            s.tracks as usize,
        );
        replace(
            &ui.codec,
            vec![
                self.tr("Кодировщик · Авто", "Encoder · Auto"),
                self.tr("Только процессор", "CPU only"),
            ],
            s.software as usize,
        );
        self.updating.set(false);
    }

    fn render(&self) {
        self.updating.set(true);
        let ui = &self.ui;
        let state = self.state.borrow();
        let active = state.session.is_some();
        let replay = state.buffer;
        let rec = state.recording.is_some();
        let s = self.settings.borrow();
        let dark = s.dark;
        if dark {
            ui.win.add_css_class("dark");
        } else {
            ui.win.remove_css_class("dark");
        }
        ui.theme.set_icon_name(if dark {
            "weather-clear-symbolic"
        } else {
            "weather-clear-night-symbolic"
        });
        ui.theme.set_tooltip_text(Some(if dark {
            self.tr(
                "Включить светлую тему FastVideo",
                "Switch FastVideo to the light theme",
            )
        } else {
            self.tr(
                "Включить тёмную тему FastVideo",
                "Switch FastVideo to the dark theme",
            )
        }));

        let app_text = if s.apps.is_empty() {
            self.tr("Выкл.", "Off").to_string()
        } else {
            s.apps.join(", ")
        };
        ui.app_label.set_label(&app_text);
        ui.app_label
            .set_tooltip_text((!s.apps.is_empty()).then_some(app_text.as_str()));
        ui.system
            .set_sensitive(s.apps.is_empty() || matches!(s.tracks, 1 | 3));
        ui.keys.set_label(&s.save_key.replace('+', " + "));
        ui.record_text
            .set_tooltip_text((!s.record_key.is_empty()).then_some(s.record_key.as_str()));
        let valid = ui.screen.selected() != gtk::INVALID_LIST_POSITION;
        let ready = state.encoder.is_some();
        ui.sources.set_sensitive(!active);
        ui.refresh.set_sensitive(!active);
        ui.options.set_sensitive(!active);
        ui.replay
            .set_sensitive(valid && !rec && !state.stopping && !state.saving && (!active || ready));
        ui.replay.set_active(replay && !state.stopping);
        ui.record
            .set_sensitive(valid && !state.stopping && !state.finishing && (!active || ready));
        ui.save.set_sensitive(
            replay && ready && state.seconds > 0 && !state.saving && !state.stopping,
        );
        ui.progress.set_visible(replay);
        ui.progress
            .set_fraction(state.seconds as f64 / (s.minutes() * 60) as f64);
        ui.save_label.set_label(if state.saving {
            self.tr("Сохранение…", "Saving…")
        } else {
            self.tr("Сохранить повтор", "Save replay")
        });
        ui.keys.set_visible(
            !s.save_key.is_empty() && (!replay || state.key.is_some() || system::wayland()),
        );
        if replay {
            ui.replay_details.set_label(&format!(
                "{:02}:{:02} / {:02}:00  ·  {}",
                state.seconds / 60,
                state.seconds % 60,
                s.minutes(),
                match s.replay_storage {
                    1 => self.tr("ОЗУ + диск", "RAM + disk"),
                    2 => self.tr("Диск", "Disk"),
                    _ => self.tr("В памяти", "In memory"),
                }
            ));
        } else {
            ui.replay_details.set_label(&format!(
                "{} {} {}",
                self.tr("Последние", "Last"),
                s.minutes(),
                self.tr("мин", "min")
            ));
        }
        let elapsed = state.recording.map_or(0, |t| t.elapsed().as_secs());
        ui.timer.set_label(&format!(
            "{:02}:{:02}:{:02}",
            elapsed / 3600,
            elapsed / 60 % 60,
            elapsed % 60
        ));
        let stopping = state.finishing || state.stopping;
        ui.record_text.set_label(if stopping && rec {
            self.tr("Сохранение…", "Saving…")
        } else if rec {
            self.tr("Остановить", "Stop recording")
        } else {
            self.tr("Начать запись", "Start recording")
        });
        if rec {
            ui.record.add_css_class("live");
        } else {
            ui.record.remove_css_class("live");
        }
        ui.record_icon.set_icon_name(Some(if rec {
            "media-playback-stop-symbolic"
        } else {
            "media-record-symbolic"
        }));
        let (w, h) = self.dimensions.get();
        let fps = if self.settings.borrow().smooth {
            60
        } else {
            30
        };
        let codec = encoder::SHORT[s.video_codec as usize];
        let info = if system::wayland() && !active {
            format!("Wayland · {fps} FPS · {codec}")
        } else if state.stopping {
            self.tr("Остановка…", "Stopping…").to_owned()
        } else if active && !ready {
            self.tr("Запуск…", "Starting…").to_owned()
        } else if let Some(encoder) = state.encoder {
            let mode = if rec {
                self.tr("Идёт запись", "Recording")
            } else {
                self.tr("Повтор включён", "Replay on")
            };
            format!("{mode} · {codec} · {encoder} · {fps} FPS")
        } else {
            format!(
                "{w}×{h} · {fps} FPS · {codec} · {} {}",
                s.bitrate,
                self.tr("Мбит/с", "Mbps")
            )
        };
        ui.status.set_label(&info);
        tray::changed(&self.ui, &self.revision);
        if ui.notice.text().is_empty() || ui.notice.text().starts_with("📁") {
            ui.notice
                .set_label(&format!("📁  {}", self.settings.borrow().folder.display()));
        }
        self.updating.set(false);
    }

    fn begin(self: &Rc<Self>, buffer: bool) {
        self.notice("", false);
        if self.ui.screen.selected() != 0 && self.window().is_none() {
            return;
        }
        let s = self.settings.borrow();
        let tracks = audio::plan(&s);
        let unrouted = !audio::sources(&s, false).is_empty() && tracks.is_empty();
        if s.system.is_some() && tracks.first().is_some_and(|t| !t.includes_system(&s)) {
            let warning = if tracks.iter().any(|t| t.includes_system(&s)) {
                self.tr(
                    "Звук системы записывается отдельно. Выберите его дорожку в плеере.",
                    "System audio is separate. Select its track in the player.",
                )
            } else {
                self.tr(
                    "Звук системы не записывается. Назначьте ему дорожку в микшере.",
                    "System audio is not being recorded. Assign it a track in the mixer.",
                )
            };
            self.notice(warning, true);
        }
        drop(s);
        if unrouted {
            self.notice(
                self.tr(
                    "Направьте звук хотя бы на одну дорожку в микшере",
                    "Route audio to at least one track in the mixer",
                ),
                true,
            );
            self.render();
            return;
        }
        let hotkey = self.settings.borrow().save_key.clone();
        let key = if buffer && !system::wayland() && !hotkey.is_empty() {
            match Shortcut::register(&hotkey) {
                Ok(key) => Some(key),
                Err(e) => {
                    self.fail(
                        self.tr(
                            "Сочетание для повтора занято",
                            "Replay shortcut unavailable",
                        ),
                        &e,
                    );
                    None
                }
            }
        } else {
            None
        };
        self.persist();
        let session = Session::spawn(self.settings.borrow().clone(), self.window(), buffer);
        *self.state.borrow_mut() = State {
            session: Some(session),
            buffer,
            key,
            recording: (!buffer).then(Instant::now),
            ..State::default()
        };
        self.render();
        let this = self.clone();
        glib::timeout_add_local(Duration::from_millis(125), move || this.tick());
    }

    fn tick(&self) -> glib::ControlFlow {
        let mut state = self.state.borrow_mut();
        let Some(session) = &state.session else {
            return glib::ControlFlow::Break;
        };
        let events: Vec<_> = session.pending();
        let mut changed = !events.is_empty();
        for event in events {
            match event {
                Event::Preview(latest) => {
                    if let Some(frame) = latest.lock().unwrap().take()
                        && self.ui.win.is_mapped()
                    {
                        self.preview.frame(frame);
                    }
                }
                Event::Ready(name) => state.encoder = Some(name),
                Event::Seconds(n) => state.seconds = n,
                Event::Recording(result) => {
                    state.recording = None;
                    state.finishing = false;
                    self.saved(result);
                }
                Event::Clip(result) => {
                    state.saving = false;
                    self.saved(result);
                }
                Event::Done(result) => {
                    *state = State::default();
                    if let Err(e) = result {
                        self.fail(self.tr("Ошибка записи", "Capture failed"), &e);
                    }
                    drop(state);
                    if system::wayland() {
                        self.show_preview()
                    }
                    self.render();
                    return glib::ControlFlow::Break;
                }
            }
        }
        if state.key.as_ref().is_some_and(Shortcut::pressed)
            && !state.saving
            && !state.stopping
            && state.seconds > 0
        {
            state.saving = true;
            let _ = state.session.as_ref().unwrap().send(Action::Save);
            changed = true;
        }
        if let Some(t) = state.recording {
            let n = t.elapsed().as_secs();
            let text = format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60);
            if self.ui.timer.text() != text {
                self.ui.timer.set_label(&text);
            }
        }
        drop(state);
        if changed {
            self.render()
        }
        glib::ControlFlow::Continue
    }

    fn send(&self, action: Action) {
        let mut state = self.state.borrow_mut();
        if let Some(session) = &state.session {
            let _ = session.send(action);
            match action {
                Action::Start => state.recording = Some(Instant::now()),
                Action::End => state.finishing = true,
                Action::Save => state.saving = true,
                Action::Quit => state.stopping = true,
            }
        }
        drop(state);
        self.render();
    }

    fn show_preview(&self) {
        if !self.ui.win.is_mapped() {
            return;
        }
        let window = self.window();
        self.preview.show(
            window,
            self.settings.borrow().english,
            window.is_some() || self.ui.screen.selected() == 0,
            self.settings.borrow().low_preview,
            self.settings.borrow().hide_pointer,
        );
    }

    fn applications(self: &Rc<Self>) {
        let list = &self.ui.app_list;
        while let Some(w) = list.first_child() {
            list.remove(&w);
        }
        let selected = self.settings.borrow().apps.clone();
        let mut apps = apps::available().unwrap_or_default();
        for app in &selected {
            if !apps.contains(app) {
                apps.push(app.clone());
            }
        }
        let tip = gtk::Label::builder()
            .wrap(true)
            .max_width_chars(29)
            .xalign(0.)
            .css_classes(["muted"])
            .label(if apps.is_empty() {
                self.tr(
                    "Включите звук в приложении и снова откройте этот список.",
                    "Start audio playback and reopen this list.",
                )
            } else {
                self.tr(
                    "Выберите приложения со звуком. Системный звук отключится.",
                    "Select playing apps. System audio will switch off.",
                )
            })
            .build();
        list.append(&tip);
        for app in apps {
            let check = gtk::CheckButton::new();
            let text = gtk::Label::builder()
                .label(&app)
                .max_width_chars(26)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .xalign(0.)
                .build();
            check.set_child(Some(&text));
            check.set_tooltip_text(Some(&format!(
                "{} · {app}",
                self.tr("Записывать звук приложения", "Record audio from")
            )));
            check.set_active(selected.contains(&app));
            let weak = Rc::downgrade(self);
            check.connect_toggled(move |check| {
                let Some(this) = weak.upgrade() else { return };
                let mut settings = this.settings.borrow_mut();
                settings.apps.retain(|n| n != &app);
                if check.is_active() {
                    settings.apps.push(app.clone());
                }
                drop(settings);
                if check.is_active() {
                    this.ui.system.set_selected(0);
                }
                this.persist();
                this.render();
            });
            list.append(&check);
        }
    }

    fn register_record(&self) {
        self.rec_hotkey.take();
        let key = self.settings.borrow().record_key.clone();
        if key.is_empty() || system::wayland() {
            return;
        }
        match Shortcut::register(&key) {
            Ok(shortcut) => {
                self.rec_hotkey.replace(Some(shortcut));
            }
            Err(e) => self.fail(
                self.tr("Сочетание для записи занято", "Record shortcut unavailable"),
                &e,
            ),
        }
    }

    fn edit_audio(self: &Rc<Self>, open: fn(mixer::Editor)) {
        let weak = Rc::downgrade(self);
        self.editing.set(true);
        let owner = Rc::downgrade(self);
        open(mixer::Editor::new(
            &self.ui.win,
            self.settings.borrow().clone(),
            move |settings, custom| {
                if let Some(app) = weak.upgrade() {
                    let mut current = app.settings.borrow_mut();
                    current.mic_fx = settings.mic_fx;
                    current.mixer = settings.mixer;
                    drop(current);
                    if custom {
                        app.ui.tracks.set_selected(3);
                    }
                    app.persist();
                    app.render();
                }
            },
            move || {
                if let Some(app) = owner.upgrade() {
                    app.editing.set(false)
                }
            },
        ));
    }

    fn connect(self: &Rc<Self>) {
        let ui = &self.ui;
        macro_rules! watch {
            ($widget:expr,$signal:ident,|$this:ident,$arg:ident|$body:block)=>{
                {
                    let weak=Rc::downgrade(self);
                    $widget.$signal(move|$arg|{
                        if let Some($this)=weak.upgrade() {
                            if !$this.updating.get() $body
                        }
                    });
                }
            }
        }
        if system::wayland() {
            let keys = gtk::EventControllerKey::new();
            let weak = Rc::downgrade(self);
            keys.connect_key_pressed(move |_, key, _, mods| {
                use gtk::gdk::ModifierType as M;
                let Some(this) = weak.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                let mut parts = Vec::new();
                for (mask, label) in [
                    (M::CONTROL_MASK, "Ctrl"),
                    (M::ALT_MASK, "Alt"),
                    (M::SUPER_MASK, "Super"),
                    (M::SHIFT_MASK, "Shift"),
                ] {
                    if mods.contains(mask) {
                        parts.push(label)
                    }
                }
                let combo = format!("{}+{}", parts.join("+"), key.name().unwrap_or_default());
                let target = if this.settings.borrow().record_key == combo {
                    &this.ui.record
                } else if this.settings.borrow().save_key == combo {
                    &this.ui.save
                } else {
                    return glib::Propagation::Proceed;
                };
                if target.is_sensitive() {
                    target.emit_clicked()
                }
                glib::Propagation::Stop
            });
            ui.win.add_controller(keys);
        }
        self.register_record();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(120), move || {
            let Some(this) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if this
                .rec_hotkey
                .borrow()
                .as_ref()
                .is_some_and(Shortcut::pressed)
                && this.ui.record.is_sensitive()
            {
                this.ui.record.emit_clicked();
            }
            glib::ControlFlow::Continue
        });
        watch!(ui.win, connect_map, |this, _win| { this.show_preview() });
        let weak = Rc::downgrade(self);
        ui.win.connect_unmap(move |_| {
            if let Some(this) = weak.upgrade() {
                this.preview.stop()
            }
        });
        watch!(ui.hide, connect_clicked, |this, _btn| {
            this.ui.win.set_visible(false)
        });
        watch!(ui.mic_settings, connect_clicked, |this, _btn| {
            this.edit_audio(mixer::microphone)
        });
        watch!(ui.track_settings, connect_clicked, |this, _btn| {
            this.edit_audio(mixer::tracks)
        });
        watch!(ui.theme, connect_clicked, |this, _btn| {
            let dark = this.settings.borrow().dark;
            this.settings.borrow_mut().dark = !dark;
            this.persist();
            this.render();
        });
        watch!(ui.apps.popover().unwrap(), connect_show, |this, _p| {
            this.applications()
        });
        watch!(ui.auto, connect_clicked, |this, _btn| {
            encoder::optimize(&mut this.settings.borrow_mut());
            this.translate();
            this.persist();
            this.show_preview();
            this.render();
        });
        watch!(ui.minutes, connect_value_changed, |this, _s| {
            this.persist();
            this.render();
        });
        for check in [&ui.hide_pointer, &ui.low_preview] {
            watch!(check, connect_toggled, |this, _s| {
                this.persist();
                this.show_preview();
                this.render();
            });
        }
        watch!(ui.bitrate, connect_value_changed, |this, _s| {
            this.persist();
            this.render()
        });
        for picker in [&ui.rec_key, &ui.save_key] {
            watch!(picker, connect_selected_notify, |this, _p| {
                let choices = system::key_choices();
                let pick = |d: &gtk::DropDown| {
                    choices
                        .get(d.selected().wrapping_sub(1) as usize)
                        .cloned()
                        .unwrap_or_default()
                };
                let (record, save) = (pick(&this.ui.rec_key), pick(&this.ui.save_key));
                if !record.is_empty() && record == save {
                    this.notice(
                        this.tr("Выберите разные сочетания", "Choose different shortcuts"),
                        true,
                    );
                    this.translate();
                } else {
                    this.notice("", false);
                    let mut s = this.settings.borrow_mut();
                    s.record_key = record;
                    s.save_key = save;
                    drop(s);
                    this.persist();
                    this.register_record();
                    this.render();
                }
            });
        }
        watch!(ui.refresh, connect_clicked, |this, _btn| {
            this.load_sources(true);
            if this.ui.win.is_mapped() {
                this.show_preview();
            }
            this.render();
        });
        watch!(ui.lang, connect_clicked, |this, _btn| {
            let en = this.settings.borrow().english;
            this.settings.borrow_mut().english = !en;
            this.persist();
            this.translate();
            this.load_sources(false);
            if this.ui.win.is_mapped() {
                this.show_preview();
            }
            this.notice("", false);
            this.render();
        });
        watch!(ui.folder, connect_clicked, |this, _btn| {
            let folder = this.settings.borrow().folder.clone();
            let result = std::fs::create_dir_all(&folder)
                .map_err(anyhow::Error::from)
                .and_then(|_| {
                    Ok(gio::AppInfo::launch_default_for_uri(
                        &gio::File::for_path(folder).uri(),
                        None::<&gio::AppLaunchContext>,
                    )?)
                });
            if let Err(e) = result {
                this.fail(
                    this.tr("Не удалось открыть папку", "Cannot open folder"),
                    &e,
                )
            }
        });
        watch!(ui.location, connect_clicked, |this, _btn| {
            this.ui.options.popdown();
            let dialog = gtk::FileDialog::builder()
                .title(this.tr("Папка записей", "Recordings folder"))
                .build();
            let folder = this.settings.borrow().folder.clone();
            if folder.exists() {
                dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
            }
            let parent = this.ui.win.clone();
            dialog.select_folder(Some(&parent), None::<&gio::Cancellable>, move |result| {
                if let Some(path) = result.ok().and_then(|file| file.path()) {
                    this.settings.borrow_mut().folder = path.clone();
                    this.persist();
                    this.folder_hint();
                    this.notice("", false);
                    this.render();
                }
            });
        });
        for d in [
            &ui.fps,
            &ui.storage,
            &ui.video_codec,
            &ui.codec,
            &ui.system,
            &ui.mic,
            &ui.screen,
            &ui.tracks,
        ] {
            watch!(d, connect_selected_notify, |this, widget| {
                if widget == &this.ui.tracks
                    && !matches!(widget.selected(), 1 | 3)
                    && !this.settings.borrow().apps.is_empty()
                {
                    this.ui.system.set_selected(0);
                }
                if widget == &this.ui.screen {
                    if this.ui.win.is_mapped() {
                        this.show_preview();
                    }
                    this.dimensions
                        .set(system::size(this.window()).unwrap_or_default());
                }
                this.persist();
                this.render();
            });
        }
        watch!(ui.replay, connect_active_notify, |this, switch| {
            if switch.is_active() {
                this.begin(true)
            } else {
                this.send(Action::Quit)
            }
        });
        watch!(ui.save, connect_clicked, |this, _btn| {
            this.send(Action::Save)
        });
        watch!(ui.record, connect_clicked, |this, _btn| {
            if this.editing.get() {
                return;
            }
            let state = this.state.borrow();
            let action = match (
                state.session.is_some(),
                state.buffer,
                state.recording.is_some(),
            ) {
                (false, _, _) => None,
                (_, true, false) => Some(Action::Start),
                (_, true, true) => Some(Action::End),
                _ => Some(Action::Quit),
            };
            drop(state);
            if let Some(action) = action {
                this.send(action)
            } else {
                this.begin(false)
            }
        });
        let owner = self.clone();
        ui.win.connect_close_request(move |win| {
            owner.persist();
            owner.preview.stop();
            owner.state.borrow_mut().session.take();
            win.destroy();
            glib::Propagation::Stop
        });
    }
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("io.github.fastvideo.FastVideo")
        .build();
    app.connect_activate(|application| {
        if let Some(win) = application
            .windows()
            .into_iter()
            .find(|w| w.is::<gtk::ApplicationWindow>())
        {
            win.present();
            return;
        }
        let ui = Layout::new(application);
        let controller = Rc::new(App {
            editing: Cell::new(false),
            revision: Cell::new(1),
            preview: preview::Preview::new(&ui.preview),
            rec_hotkey: RefCell::default(),
            ui,
            settings: RefCell::new(Settings::load(encoder::optimize)),
            state: RefCell::new(State::default()),
            windows: RefCell::default(),
            devices: RefCell::default(),
            updating: Cell::new(false),
            dimensions: Cell::new((0, 0)),
        });
        controller.translate();
        controller.load_sources(true);
        controller.render();
        controller.connect();
        if let Err(e) = tray::register(&controller) {
            eprintln!("Tray: {e}")
        }
        controller.ui.win.present();
    });
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{Result, ensure};
    use std::process::Command;

    fn painted(win: &gtk::ApplicationWindow) {
        let run = glib::MainLoop::new(None, false);
        let next = run.clone();
        win.add_tick_callback(move |_, _| {
            let done = next.clone();
            glib::idle_add_local_once(move || done.quit());
            glib::ControlFlow::Break
        });
        run.run();
    }

    fn snapshot(win: &gtk::ApplicationWindow, name: &str) {
        let Some(dir) = std::env::var_os("FASTVIDEO_SCREENSHOTS") else {
            return;
        };
        let paint = gtk::WidgetPaintable::new(Some(win));
        let snap = gtk::Snapshot::new();
        paint.snapshot(&snap, win.width() as f64, win.height() as f64);
        let node = snap.to_node().unwrap();
        let texture = win.renderer().unwrap().render_texture(&node, None);
        texture.save_to_png(PathBuf::from(dir).join(name)).unwrap();
    }

    #[test]
    #[ignore = "Requires an interactive X11 session, GTK, and xdotool"]
    fn own_x11_window() -> Result<()> {
        gtk::init()?;
        let application = gtk::Application::builder()
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        application.register(None::<&gio::Cancellable>)?;
        let out = std::env::temp_dir().join(format!("fastvideo-smoke-{}", std::process::id()));
        let mut settings = Settings::load(encoder::optimize);
        settings.english = false;
        let ui = Layout::new(&application);
        let controller = Rc::new(App {
            editing: Cell::new(false),
            revision: Cell::new(1),
            preview: preview::Preview::new(&ui.preview),
            rec_hotkey: RefCell::default(),
            ui,
            settings: RefCell::new(settings),
            state: RefCell::new(State::default()),
            windows: RefCell::default(),
            devices: RefCell::default(),
            updating: Cell::new(false),
            dimensions: Cell::new((0, 0)),
        });
        let name = format!("FastVideo test {}", std::process::id());
        controller.ui.win.set_title(Some(&name));
        controller.translate();
        controller.load_sources(true);
        controller.render();
        controller.ui.win.present();
        painted(&controller.ui.win);
        snapshot(&controller.ui.win, "ru.png");
        let ui = &controller.ui;
        let hints = || {
            let controls: [&gtk::Widget; 21] = [
                ui.screen.as_ref(),
                ui.system.as_ref(),
                ui.mic.as_ref(),
                ui.apps.as_ref(),
                ui.tracks.as_ref(),
                ui.replay.as_ref(),
                ui.fps.as_ref(),
                ui.codec.as_ref(),
                ui.video_codec.as_ref(),
                ui.bitrate.as_ref(),
                ui.minutes.as_ref(),
                ui.storage.as_ref(),
                ui.hide_pointer.as_ref(),
                ui.low_preview.as_ref(),
                ui.rec_key.as_ref(),
                ui.save_key.as_ref(),
                ui.auto.as_ref(),
                ui.lang.as_ref(),
                ui.theme.as_ref(),
                ui.location.as_ref(),
                ui.save.as_ref(),
            ];
            controls.map(|widget| widget.tooltip_text().unwrap_or_default())
        };
        let russian = hints();
        controller.settings.borrow_mut().english = true;
        controller.settings.borrow_mut().dark = false;
        controller.translate();
        controller.load_sources(false);
        controller.render();
        painted(&controller.ui.win);
        snapshot(&controller.ui.win, "en.png");
        for (ru, en) in russian.iter().zip(hints()) {
            ensure!(
                !ru.is_empty() && !en.is_empty() && ru != &en,
                "Missing translation for {ru}"
            );
        }
        let ids = Command::new("xdotool")
            .args(["search", "--onlyvisible", "--name", &format!("^{name}$")])
            .output()?;
        let id = String::from_utf8(ids.stdout)?.trim().parse::<u32>()?;
        let test_settings = Settings {
            folder: out.clone(),
            ..Settings::default()
        };
        let key = Shortcut::register(&system::save_key())?;
        let session = Session::spawn(test_settings.clone(), Some(id), true);
        let mut saved = 0;
        for _ in 0..24 {
            let event = session.wait()?;
            eprintln!("{event:?}");
            match event {
                Event::Ready(_) => session.send(Action::Start)?,
                Event::Seconds(2) => session.send(Action::Save)?,
                Event::Seconds(3) => session.send(Action::End)?,
                Event::Clip(result) | Event::Recording(result) => {
                    let path = result?;
                    let probe = Command::new("ffprobe")
                        .args([
                            "-v",
                            "error",
                            "-show_entries",
                            "stream=codec_name,width,height,duration",
                        ])
                        .arg(&path)
                        .output()?;
                    ensure!(probe.status.success());
                    eprintln!("{}", String::from_utf8_lossy(&probe.stdout));
                    std::fs::remove_file(path)?;
                    saved += 1;
                    if saved == 2 {
                        session.send(Action::Quit)?;
                    }
                }
                Event::Done(result) => {
                    result?;
                    break;
                }
                _ => {}
            }
        }
        ensure!(saved == 2);
        drop(key);
        let direct = Session::spawn(test_settings, Some(id), false);
        ensure!(matches!(direct.wait()?, Event::Ready(_)));
        let mut written = false;
        for _ in 0..120 {
            written = std::fs::read_dir(&out)?
                .flatten()
                .any(|e| e.metadata().is_ok_and(|m| m.len() > 1024));
            if written {
                break;
            }
            if let Ok(event) = direct.next_timeout(Duration::from_millis(100)) {
                anyhow::bail!("{event:?}")
            }
        }
        ensure!(written, "no MP4 fragment written");
        direct.send(Action::Quit)?;
        let mut recorded = false;
        while let Ok(event) = direct.wait() {
            eprintln!("{event:?}");
            match event {
                Event::Recording(result) => {
                    let file = result?;
                    ensure!(
                        Command::new("ffprobe")
                            .args(["-v", "error"])
                            .arg(&file)
                            .status()?
                            .success()
                    );
                    std::fs::remove_file(file)?;
                    recorded = true;
                }
                Event::Done(result) => {
                    result?;
                    break;
                }
                _ => {}
            }
        }
        ensure!(recorded);
        controller.ui.win.destroy();
        std::fs::remove_dir(out)?;
        Ok(())
    }
}

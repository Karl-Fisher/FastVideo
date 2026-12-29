use crate::{
    audio::{self, Mic, RATES},
    system::Settings,
};
use gtk::{
    Align, Box as Row, Button, CheckButton, Label,
    Orientation::{Horizontal, Vertical},
    SpinButton,
    prelude::*,
};

pub struct Editor {
    parent: gtk::ApplicationWindow,
    settings: Settings,
    apply: Box<dyn Fn(Settings, bool)>,
    closed: std::rc::Rc<dyn Fn()>,
}
impl Editor {
    pub fn new(
        parent: &gtk::ApplicationWindow,
        settings: Settings,
        apply: impl Fn(Settings, bool) + 'static,
        closed: impl Fn() + 'static,
    ) -> Self {
        Self {
            parent: parent.clone(),
            settings,
            apply: Box::new(apply),
            closed: std::rc::Rc::new(closed),
        }
    }
    fn tr<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.settings.english { en } else { ru }
    }
}

fn label(text: &str, class: &str) -> Label {
    Label::builder()
        .label(text)
        .xalign(0.)
        .css_classes([class])
        .build()
}

fn spin(min: i32, max: i32, value: i32) -> SpinButton {
    let b = SpinButton::with_range(min as f64, max as f64, 1.);
    b.set_value(value as f64);
    b.set_numeric(true);
    b.set_width_chars(4);
    b.set_valign(Align::Center);
    b
}

fn dialog(app: &Editor, name: &str, width: i32) -> (gtk::Window, Row, Button, Button) {
    let win = gtk::Window::builder()
        .title(name)
        .transient_for(&app.parent)
        .destroy_with_parent(true)
        .modal(true)
        .default_width(width)
        .resizable(false)
        .build();
    win.add_css_class("fastvideo");
    win.add_css_class("editor");
    if app.settings.dark {
        win.add_css_class("dark");
    }
    let header = gtk::HeaderBar::new();
    header.set_decoration_layout(Some(":close"));
    header.set_title_widget(Some(&label(name, "editor-title")));
    win.set_titlebar(Some(&header));
    let root = Row::new(Vertical, 14);
    root.add_css_class("editor-body");
    win.set_child(Some(&root));
    let body = Row::new(Vertical, 12);
    root.append(&body);
    let footer = Row::new(Horizontal, 8);
    let reset = Button::with_label(app.tr("Сбросить", "Reset"));
    reset.set_tooltip_text(Some(app.tr(
        "Вернуть исходные значения в этом окне. Чтобы сохранить их, нажмите «Применить».",
        "Restore defaults in this window. Click Apply to save them.",
    )));
    reset.add_css_class("flat");
    let empty = Row::new(Horizontal, 0);
    empty.set_hexpand(true);
    let cancel = Button::with_label(app.tr("Отмена", "Cancel"));
    let save = Button::with_label(app.tr("Применить", "Apply"));
    save.add_css_class("primary");
    footer.append(&reset);
    footer.append(&empty);
    footer.append(&cancel);
    footer.append(&save);
    root.append(&footer);
    let weak = win.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(win) = weak.upgrade() {
            win.close()
        }
    });
    let closed = app.closed.clone();
    win.connect_unmap(move |_| closed());
    (win, body, save, reset)
}

fn row(parent: &Row, title: &str, widget: &impl IsA<gtk::Widget>, tip: &str) {
    let r = Row::new(Horizontal, 12);
    r.add_css_class("setting");
    r.set_tooltip_text(Some(tip));
    widget.set_tooltip_text(Some(tip));
    let l = label(title, "field");
    l.set_hexpand(true);
    r.append(&l);
    r.append(widget);
    parent.append(&r);
}

fn panel(body: &Row) -> Row {
    let p = Row::new(Vertical, 0);
    p.add_css_class("panel");
    body.append(&p);
    p
}

pub fn microphone(app: Editor) {
    let (win, body, save, reset) = dialog(
        &app,
        app.tr("Настройки микрофона", "Microphone settings"),
        422,
    );
    let s = &app.settings;
    let mic = &s.mic_fx;
    let hint = if s.mic.is_none() {
        app.tr(
            "Микрофон выключен. Выберите вход в главном окне.",
            "Microphone off. Select an input in the main window.",
        )
    } else {
        app.tr(
            "Обработка применяется ко всем дорожкам с голосом.",
            "Processing applies to every track with this input.",
        )
    };
    let text = label(hint, "muted");
    text.set_wrap(true);
    text.set_max_width_chars(49);
    body.append(&text);
    let levels = panel(&body);
    let gain = spin(-30, 24, mic.gain);
    let delay = spin(-500, 1000, mic.sync);
    delay.set_increments(10., 50.);
    row(&levels, app.tr("Усиление, дБ", "Gain, dB"), &gain, app.tr(
        "Если голос тихий, увеличьте значение. Если слышны искажения, уменьшите. При 0 дБ громкость не меняется. Это тот же уровень, что и в микшере.",
        "Raise this if your voice is quiet, or lower it if it distorts. 0 dB leaves the level unchanged. This is the same control as the microphone level in the mixer."));
    row(
        &levels,
        app.tr("Смещение звука, мс", "Audio offset, ms"),
        &delay,
        app.tr("Если голос отстаёт от видео на 0,2 секунды, задайте −200 мс. Если слышен раньше, задайте +200 мс.",
            "If your voice is 0.2 seconds late, set −200 ms. If it is 0.2 seconds early, set +200 ms."),
    );
    let toggles = panel(&body);
    let mut switches = vec![];
    let threshold = spin(
        -70,
        -15,
        if mic.threshold == 0 {
            -45
        } else {
            mic.threshold
        },
    );
    for (name, on, tip) in [
        (app.tr("Моно", "Mono"), mic.mono, app.tr("Смешивает левый и правый каналы. Включите, если голос слышен только в одном наушнике.",
        "Combines left and right channels. Turn this on if your voice comes through only one ear.")),
        (
            app.tr("Срез низких частот · 80 Гц", "High-pass filter · 80 Hz"),
            mic.rumble, app.tr("Ослабляет низкий гул и вибрации стола. Если голос стал слишком тонким, отключите фильтр.", "Reduces low rumble and desk vibrations. Turn it off if your voice sounds too thin."),
        ),
        (app.tr("Подавление шума", "Noise suppression"), mic.denoise, app.tr("Уменьшает постоянный фон, например шум вентилятора. Если речь звучит неестественно, попробуйте отключить.",
        "Reduces steady background noise such as a fan. Try turning it off if speech sounds unnatural.")),
        (app.tr("Шумовой гейт", "Noise gate"), mic.gate, app.tr("Приглушает микрофон, когда звук тише заданного порога. Помогает убрать фон в паузах между словами.", "Turns down sounds below the threshold to quiet the gaps between words.")),
        (app.tr("Компрессор", "Compressor"), mic.compressor, app.tr("Сглаживает разницу между тихой и громкой речью. Полезно, если вы то приближаетесь к микрофону, то отдаляетесь.", "Evens out loud and quiet speech. Useful when you move closer to or farther from the microphone.")),
        (
            app.tr("Лимитер · −0,45 дБ", "Limiter · −0.45 dB"),
            mic.limiter, app.tr("Ограничивает резкие пики громкости, например при смехе. Уже искажённый на входе звук восстановить нельзя.", "Limits sudden peaks such as laughter. It cannot repair audio that was already distorted at the input."),
        ),
    ] {
        let switch = gtk::Switch::builder()
            .active(on)
            .valign(Align::Center)
            .build();
        row(&toggles, name, &switch, tip);
        if switches.len() == 3 {
            row(
                &toggles,
                app.tr("Порог гейта, дБ", "Gate threshold, dB"),
                &threshold,
                app.tr("Если пропадают тихие слова, снизьте порог, например с −45 до −55 дБ. Если в паузах слышен фон, поднимите его. Работает при включённом гейте.", "If quiet words get cut off, lower the threshold from −45 to −55 dB. Raise it if you hear noise in pauses. Requires the noise gate."),
            );
            threshold.set_sensitive(on);
            let level = threshold.clone();
            switch.connect_active_notify(move |s| level.set_sensitive(s.is_active()));
        }
        switches.push(switch);
    }

    let dialog = win.downgrade();
    let (g, d, t, sw) = (
        gain.clone(),
        delay.clone(),
        threshold.clone(),
        switches.clone(),
    );
    reset.connect_clicked(move |_| {
        g.set_value(0.);
        d.set_value(0.);
        t.set_value(-45.);
        for button in &sw {
            button.set_active(false)
        }
    });
    save.connect_clicked(move |_| {
        {
            let on = |i: usize| switches[i].is_active();
            let mut settings = app.settings.clone();
            settings.mic_fx = Mic {
                gain: gain.value_as_int(),
                sync: delay.value_as_int(),
                mono: on(0),
                rumble: on(1),
                denoise: on(2),
                gate: on(3),
                threshold: threshold.value_as_int(),
                compressor: on(4),
                limiter: on(5),
            };
            (app.apply)(settings, false);
        }
        if let Some(win) = dialog.upgrade() {
            win.close()
        }
    });
    win.present();
}

pub fn tracks(app: Editor) {
    let (win, body, save, reset) = dialog(&app, app.tr("Микшер дорожек", "Track mixer"), 650);
    let s = &app.settings;
    let matrix = gtk::Grid::builder()
        .column_spacing(14)
        .row_spacing(8)
        .hexpand(true)
        .build();
    let intro = label(
        app.tr(
            "Отметьте, на какие дорожки отправлять звук. Пустые дорожки не сохраняются.",
            "Choose the tracks for each source. Empty tracks are skipped.",
        ),
        "muted",
    );
    intro.set_wrap(true);
    intro.set_max_width_chars(70);
    body.append(&intro);
    let normalize = CheckButton::with_label(app.tr(
        "Выравнивать громкость звука системы",
        "Normalize system audio",
    ));
    normalize.set_active(s.mixer.normalize_system);
    normalize.set_tooltip_text(Some(app.tr(
        "Усиливает тихий звук и ограничивает пики на всех дорожках с системным звуком.",
        "Boost quiet system audio and limit peaks on all tracks containing it.",
    )));
    body.append(&normalize);
    let p = panel(&body);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .max_content_height(205)
        .propagate_natural_height(true)
        .child(&matrix)
        .build();
    p.append(&scroll);
    matrix.set_margin_top(9);
    matrix.set_margin_bottom(9);
    matrix.attach(&label(app.tr("Источник", "Source"), "muted"), 0, 0, 1, 1);
    let level_tip = app.tr("Громкость источника на всех его дорожках. 0 дБ сохраняет уровень, минус делает тише, плюс громче.", "Source volume on every track it feeds. 0 dB keeps the original level. Negative values lower it, positive values raise it.");
    let level_header = label(app.tr("Уровень, дБ", "Level, dB"), "muted");
    level_header.set_tooltip_text(Some(level_tip));
    matrix.attach(&level_header, 1, 0, 1, 1);
    for i in 0..6 {
        let l = label(&(i + 1).to_string(), "field");
        l.set_halign(Align::Center);
        l.set_width_chars(4);
        l.set_tooltip_text(Some(app.tr(
            "Все отмеченные в этом столбце источники смешиваются на одной дорожке.",
            "All sources checked in this column are mixed into a single track.",
        )));
        l.set_xalign(0.5);
        matrix.attach(&l, i + 2, 0, 1, 1);
    }
    let mut rows = vec![];
    for (n, source) in audio::sources(s, true).into_iter().enumerate() {
        let y = n as i32 + 1;
        let l = label(&source.name, "field");
        l.set_hexpand(true);
        l.set_max_width_chars(20);
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        l.set_tooltip_text(Some(&source.name));
        let active = match source.id.as_str() {
            "system" => s.system.is_some(),
            "mic" => s.mic.is_some(),
            _ => true,
        };
        if !active {
            l.add_css_class("muted");
            l.set_label(&format!("{} · {}", source.name, app.tr("выкл.", "off")));
        }
        let level = if source.id == "mic" {
            s.mic_fx.gain
        } else {
            *s.mixer.levels.get(&source.id).unwrap_or(&0)
        };
        let gain = spin(-30, 24, level);
        gain.set_tooltip_text(Some(level_tip));
        matrix.attach(&l, 0, y, 1, 1);
        matrix.attach(&gain, 1, y, 1, 1);
        let mut checks = vec![];
        for i in 0..6 {
            let check = CheckButton::builder()
                .active(source.route & (1 << i) != 0)
                .halign(Align::Center)
                .build();
            let route = if app.settings.english {
                format!("Send {} to track {}.", source.name, i + 1)
            } else {
                format!("Добавить звук «{}» на дорожку № {}.", source.name, i + 1)
            };
            let hint = if active {
                app.tr(
                    "Снимите все отметки в строке, чтобы исключить источник.",
                    "Clear the entire row to exclude this source.",
                )
            } else {
                app.tr(
                    "Чтобы записать этот источник, включите его в главном окне.",
                    "Enable this source in the main window to record it.",
                )
            };
            check.set_tooltip_text(Some(&format!("{route} {hint}")));
            matrix.attach(&check, i + 2, y, 1, 1);
            checks.push(check);
        }
        rows.push((source.id, gain, checks, active));
    }
    let panel = panel(&body);
    let grid = gtk::Grid::builder()
        .column_spacing(16)
        .row_spacing(6)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    panel.append(&grid);
    let columns = [
        app.tr("Номер столбца в таблице источников выше.", "Column number in the source grid above."),
        app.tr("Имя звуковой дорожки в плеере или редакторе. Оставьте поле пустым для автоматического названия.", "Track name shown in a player or editor. Leave blank for an automatic name."),
        app.tr("Битрейт звука на этой дорожке. Более высокое значение сохраняет больше деталей, но увеличивает размер файла.", "Audio bitrate for this track. A higher value can preserve more detail but makes the file larger."),
        app.tr("Эту дорожку плеер обычно воспроизводит первой. Если она пустая, будет выбрана первая непустая.", "Most players start with this track. If empty, the first nonempty track is used."),
    ];
    for (i, title) in [
        "№",
        app.tr("Название в MP4", "MP4 track name"),
        app.tr("AAC, кбит/с", "AAC, kbps"),
        app.tr("Основная", "Default"),
    ]
    .iter()
    .enumerate()
    {
        let heading = label(title, "muted");
        heading.set_tooltip_text(Some(columns[i]));
        grid.attach(&heading, i as i32, 0, 1, 1);
    }
    let rates = RATES.map(|n| n.to_string());
    let mut outputs: Vec<(gtk::Entry, gtk::DropDown, CheckButton)> = vec![];
    for i in 0..6 {
        let y = i as i32 + 1;
        grid.attach(&label(&y.to_string(), "field"), 0, y, 1, 1);
        let name = gtk::Entry::builder()
            .hexpand(true)
            .max_length(60)
            .text(&s.mixer.labels[i])
            .placeholder_text(app.tr("Автоматически", "Automatic"))
            .build();
        let rate =
            gtk::DropDown::from_strings(&rates.iter().map(String::as_str).collect::<Vec<_>>());
        rate.set_selected(
            RATES
                .iter()
                .position(|v| *v == s.mixer.rates[i])
                .unwrap_or(2) as u32,
        );
        let primary = CheckButton::builder().halign(Align::Center).build();
        if let Some(first) = outputs.first() {
            primary.set_group(Some(&first.2));
        }
        primary.set_active(s.mixer.default == i);
        name.set_tooltip_text(Some(columns[1]));
        rate.set_tooltip_text(Some(columns[2]));
        primary.set_tooltip_text(Some(columns[3]));
        grid.attach(&name, 1, y, 1, 1);
        grid.attach(&rate, 2, y, 1, 1);
        grid.attach(&primary, 3, y, 1, 1);
        outputs.push((name, rate, primary));
    }
    let help = label(
        app.tr(
            "При применении включится режим «Свой микшер».",
            "Applying these settings selects Custom mixer.",
        ),
        "muted",
    );
    body.append(&help);
    let defaults = audio::sources(
        &crate::system::Settings {
            apps: s.apps.clone(),
            ..Default::default()
        },
        true,
    );

    let (r, o) = (rows.clone(), outputs.clone());
    let reset_normalize = normalize.clone();
    reset.connect_clicked(move |_| {
        reset_normalize.set_active(true);
        for ((_, gain, checks, _), source) in r.iter().zip(&defaults) {
            gain.set_value(0.);
            for (i, c) in checks.iter().enumerate() {
                c.set_active(source.route & (1 << i) != 0);
            }
        }
        for (i, (name, rate, default)) in o.iter().enumerate() {
            name.set_text("");
            rate.set_selected(2);
            default.set_active(i == 0);
        }
    });

    let dialog = win.downgrade();
    save.connect_clicked(move |_| {
        let mut settings = app.settings.clone();
        settings.mixer.normalize_system = normalize.is_active();
        let mut used = 0u8;
        for (id, gain, checks, active) in &rows {
            let mut mask = 0u8;
            for (i, c) in checks.iter().enumerate() {
                if c.is_active() {
                    mask |= 1 << i;
                }
            }
            if *active {
                used |= mask;
            }
            settings.mixer.masks.insert(id.clone(), mask);
            if id == "mic" {
                settings.mic_fx.gain = gain.value_as_int();
            } else {
                settings
                    .mixer
                    .levels
                    .insert(id.clone(), gain.value_as_int());
            }
        }
        for (i, (name, rate, default)) in outputs.iter().enumerate() {
            settings.mixer.labels[i] = name.text().trim().to_owned();
            settings.mixer.rates[i] = RATES[rate.selected() as usize];
            if default.is_active() {
                settings.mixer.default = i;
            }
        }
        if used == 0 && rows.iter().any(|r| r.3) {
            help.add_css_class("error");
            help.set_label(app.tr(
                "Назначьте хотя бы одну дорожку активному источнику.",
                "Assign an active source to at least one track.",
            ));
            return;
        }
        if used != 0 && used & (1 << settings.mixer.default) == 0 {
            settings.mixer.default = used.trailing_zeros() as usize;
        }
        (app.apply)(settings, true);
        if let Some(win) = dialog.upgrade() {
            win.close()
        }
    });
    win.present();
}

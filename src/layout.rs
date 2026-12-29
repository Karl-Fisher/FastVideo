use gtk::{
    Align, Box as Row, Button, DropDown, Image, Label,
    Orientation::{Horizontal, Vertical},
    Switch,
    prelude::*,
};

fn label(text: &str, class: &str) -> Label {
    let l = Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.);
    l
}

fn icon(name: &str) -> Image {
    let i = Image::from_icon_name(name);
    i.set_pixel_size(18);
    i.add_css_class("glyph");
    i
}

fn toolbar_button(name: &str) -> Button {
    Button::builder()
        .icon_name(name)
        .css_classes(["flat"])
        .valign(Align::Center)
        .build()
}

fn mark() -> Image {
    let svg = gtk::glib::Bytes::from_static(include_bytes!("../assets/fastvideo.svg"));
    let icon = gtk::gio::BytesIcon::new(&svg);
    let mark = Image::from_gicon(&icon);
    mark.set_pixel_size(26);
    mark
}

fn dropdown() -> DropDown {
    let d = DropDown::from_strings(&[]);
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, obj| {
        let item = obj.downcast_ref::<gtk::ListItem>().unwrap();
        let l = Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(20)
            .xalign(0.)
            .hexpand(true)
            .build();
        // Preserve the full title of a truncated window or device alongside the hint.
        l.set_has_tooltip(true);
        l.connect_query_tooltip(|label, _, _, _, tip| {
            if !label.layout().is_ellipsized() {
                return false;
            }
            let mut text = label.text().to_string();
            if let Some(hint) = label
                .ancestor(DropDown::static_type())
                .and_then(|d| d.tooltip_text())
            {
                text.push('\n');
                text.push_str(&hint);
            }
            tip.set_text(Some(&text));
            true
        });
        item.set_child(Some(&l));
    });
    factory.connect_bind(|_, obj| {
        let item = obj.downcast_ref::<gtk::ListItem>().unwrap();
        let text = item
            .item()
            .and_downcast::<gtk::StringObject>()
            .unwrap()
            .string();
        let l = item.child().and_downcast::<Label>().unwrap();
        l.set_label(&text);
    });
    d.set_factory(Some(&factory));
    d.set_hexpand(true);
    d.set_valign(Align::Center);
    d
}

fn source(container: &Row, icon_name: &str) -> (Label, DropDown) {
    let row = Row::new(Horizontal, 10);
    row.add_css_class("source");
    row.set_vexpand(true);
    let l = label("", "field");
    l.set_width_chars(11);
    let picker = dropdown();
    row.append(&icon(icon_name));
    row.append(&l);
    row.append(&picker);
    container.append(&row);
    (l, picker)
}

pub struct Layout {
    pub win: gtk::ApplicationWindow,
    pub folder: Button,
    pub lang: Button,
    pub options: gtk::MenuButton,
    pub fps: DropDown,
    pub codec: DropDown,
    pub location: Button,
    pub refresh: Button,
    pub sources: Row,
    pub fields: [Label; 5],
    pub theme: Button,
    pub hide: Button,
    pub preview: gtk::Overlay,
    pub mic_settings: Button,
    pub track_settings: Button,
    pub video_codec: DropDown,
    pub tracks: DropDown,
    pub apps: gtk::MenuButton,
    pub app_list: Row,
    pub app_label: Label,
    pub bitrate: gtk::SpinButton,
    pub prefs: [Label; 5],
    pub hover: Label,
    pub storage: DropDown,
    pub minutes: gtk::SpinButton,
    pub auto: Button,
    pub hide_pointer: gtk::CheckButton,
    pub low_preview: gtk::CheckButton,
    pub rec_key: DropDown,
    pub save_key: DropDown,
    pub screen: DropDown,
    pub system: DropDown,
    pub mic: DropDown,
    pub status: Label,
    pub timer: Label,
    pub record: Button,
    pub record_text: Label,
    pub record_icon: Image,
    pub replay: Switch,
    pub replay_title: Label,
    pub replay_details: Label,
    pub progress: gtk::ProgressBar,
    pub save: Button,
    pub save_label: Label,
    pub keys: Label,
    pub notice: Label,
}

impl Layout {
    pub fn new(app: &gtk::Application) -> Self {
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("FastVideo")
            .icon_name("io.github.fastvideo.FastVideo")
            .default_width(992)
            .default_height(495)
            .resizable(true)
            .build();
        win.add_css_class("fastvideo");
        win.connect_realize(|window| {
            let _ = crate::system::utility_hint(window);
        });
        let style = gtk::CssProvider::new();
        style.load_from_string(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &gtk::prelude::WidgetExt::display(&win),
            &style,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let header = gtk::HeaderBar::new();
        header.set_decoration_layout(Some(":minimize,close"));
        header.set_title_widget(Some(&Row::new(Horizontal, 0)));
        header.pack_start(&mark());
        header.pack_start(&label("FastVideo", "title"));
        let lang = Button::with_label("EN");
        lang.add_css_class("flat");
        lang.add_css_class("lang");
        let options = gtk::MenuButton::builder()
            .icon_name("emblem-system-symbolic")
            .css_classes(["flat"])
            .build();
        let theme = toolbar_button("weather-clear-night-symbolic");
        let hide = toolbar_button("go-bottom-symbolic");
        hide.set_visible(false);
        header.pack_end(&hide);
        let folder = toolbar_button("folder-open-symbolic");
        header.pack_end(&options);
        header.pack_end(&folder);

        win.set_titlebar(Some(&header));

        let popover = gtk::Popover::new();
        let preferences = Row::new(Vertical, 8);
        preferences.set_width_request(310);
        preferences.add_css_class("prefs");
        let fps = DropDown::from_strings(&["30 FPS", "60 FPS"]);
        let codec = dropdown();
        let video_codec = DropDown::from_strings(&crate::encoder::CODECS);
        let location = Button::new();
        let auto = Button::new();
        auto.add_css_class("suggested-action");
        let hover = label("", "muted");
        hover.set_wrap(true);
        hover.set_max_width_chars(38);
        preferences.append(&hover);
        preferences.append(&auto);
        let video = Row::new(Horizontal, 8);
        video_codec.set_hexpand(true);
        video.append(&video_codec);
        video.append(&fps);
        preferences.append(&video);
        preferences.append(&codec);
        let bitrate = gtk::SpinButton::with_range(2., 24., 1.);
        let rec_key = dropdown();
        let save_key = dropdown();
        let prefs: [Label; 5] = std::array::from_fn(|_| label("", "field"));
        let rate = Row::new(Horizontal, 10);
        prefs[0].set_hexpand(true);
        rate.append(&prefs[0]);
        rate.append(&bitrate);
        preferences.append(&rate);
        let minutes = gtk::SpinButton::with_range(1., 10., 1.);
        let duration = Row::new(Horizontal, 8);
        prefs[3].set_hexpand(true);
        duration.append(&prefs[3]);
        duration.append(&minutes);
        preferences.append(&duration);
        let storage = dropdown();
        preferences.append(&storage);
        let hide_pointer = gtk::CheckButton::new();
        let low_preview = gtk::CheckButton::new();
        preferences.append(&hide_pointer);
        preferences.append(&low_preview);
        preferences.append(&gtk::Separator::new(Horizontal));
        preferences.append(&prefs[1]);
        preferences.append(&rec_key);
        preferences.append(&prefs[2]);
        preferences.append(&save_key);
        preferences.append(&location);
        let appearance = Row::new(Horizontal, 8);
        prefs[4].set_hexpand(true);
        appearance.append(&prefs[4]);
        appearance.append(&lang);
        appearance.append(&theme);
        preferences.append(&appearance);
        let view = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .max_content_height(470)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .child(&preferences)
            .build();
        popover.set_child(Some(&view));
        options.set_popover(Some(&popover));

        let root = Row::new(Vertical, 12);
        root.add_css_class("body");
        win.set_child(Some(&root));
        let columns = Row::new(Horizontal, 14);
        columns.set_vexpand(true);
        root.append(&columns);
        let left = Row::new(Vertical, 0);
        left.set_hexpand(true);
        left.set_width_request(425);
        left.set_overflow(gtk::Overflow::Hidden);
        left.add_css_class("deck");
        let preview = gtk::Overlay::new();
        preview.set_height_request(240);
        preview.set_vexpand(true);
        preview.add_css_class("preview");
        left.append(&preview);
        columns.append(&left);
        let right = Row::new(Vertical, 12);
        right.set_width_request(402);
        columns.append(&right);
        let deck = Row::new(Horizontal, 8);
        deck.add_css_class("controls");
        let status = label("", "status");
        let timer = label("00:00:00", "time");
        let record = Button::new();
        record.add_css_class("record");
        let content = Row::new(Horizontal, 9);
        content.set_halign(Align::Center);
        let record_text = label("", "cta");
        let record_icon = Image::from_icon_name("media-record-symbolic");
        content.append(&record_icon);
        content.append(&record_text);
        record.set_child(Some(&content));
        let clock = Row::new(Vertical, 1);
        clock.set_hexpand(true);
        clock.append(&timer);
        clock.append(&status);
        deck.append(&clock);
        record.set_valign(Align::Center);
        deck.append(&record);
        left.append(&deck);
        let sources = Row::new(Vertical, 0);
        sources.set_vexpand(true);
        sources.add_css_class("panel");
        let (a, screen) = source(&sources, "video-display-symbolic");
        let (b, system) = source(&sources, "audio-volume-high-symbolic");
        let (c, mic) = source(&sources, "audio-input-microphone-symbolic");
        let row = Row::new(Horizontal, 10);
        row.add_css_class("source");
        row.set_vexpand(true);
        row.append(&icon("applications-multimedia-symbolic"));
        let d = label("", "field");
        d.set_width_chars(11);
        row.append(&d);
        let apps = gtk::MenuButton::builder()
            .hexpand(true)
            .valign(Align::Center)
            .build();
        let content = Row::new(Horizontal, 5);
        let app_label = label("", "app_label");
        app_label.set_hexpand(true);
        app_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        app_label.set_max_width_chars(20);
        content.append(&app_label);
        content.append(&Image::from_icon_name("pan-down-symbolic"));
        apps.set_child(Some(&content));
        let app_list = Row::new(Vertical, 8);
        app_list.set_width_request(238);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .max_content_height(260)
            .propagate_natural_height(true)
            .child(&app_list)
            .build();
        let app_pop = gtk::Popover::new();
        app_pop.set_child(Some(&scroll));
        apps.set_popover(Some(&app_pop));
        row.append(&apps);
        sources.append(&row);
        let (e, tracks) = source(&sources, "multimedia-volume-control-symbolic");
        let mic_settings = toolbar_button("emblem-system-symbolic");
        let track_settings = toolbar_button("emblem-system-symbolic");
        for (picker, btn) in [(&mic, &mic_settings), (&tracks, &track_settings)] {
            picker.parent().and_downcast::<Row>().unwrap().append(btn);
        }
        right.append(&sources);
        let replay_box = Row::new(Vertical, 10);
        replay_box.add_css_class("panel");
        replay_box.add_css_class("replay");
        let top = Row::new(Horizontal, 11);
        let info = Row::new(Vertical, 2);
        let replay_title = label("", "field");
        let replay_details = label("", "muted");
        info.append(&replay_title);
        info.append(&replay_details);
        info.set_hexpand(true);
        let replay = Switch::new();
        replay.set_valign(Align::Center);
        top.append(&icon("document-open-recent-symbolic"));
        top.append(&info);
        top.append(&replay);
        replay_box.append(&top);
        let progress = gtk::ProgressBar::new();
        progress.set_visible(false);
        replay_box.append(&progress);
        let save = Button::new();
        save.add_css_class("save");
        let line = Row::new(Horizontal, 8);
        let save_label = label("", "field");
        save_label.set_hexpand(true);
        let keys = label("Ctrl + Shift + F10", "key");
        line.append(&Image::from_icon_name("document-save-symbolic"));
        line.append(&save_label);
        line.append(&keys);
        save.set_child(Some(&line));
        replay_box.append(&save);
        right.append(&replay_box);
        let bottom = Row::new(Horizontal, 4);
        bottom.add_css_class("footer");
        let notice = label("", "muted");
        notice.set_hexpand(true);
        notice.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        notice.set_max_width_chars(92);
        let refresh = toolbar_button("view-refresh-symbolic");
        bottom.append(&notice);
        bottom.append(&refresh);
        root.append(&bottom);
        Self {
            win,
            folder,
            lang,
            options,
            fps,
            codec,
            location,
            refresh,
            sources,
            fields: [a, b, c, d, e],
            theme,
            hide,
            preview,
            mic_settings,
            track_settings,
            video_codec,
            tracks,
            apps,
            app_list,
            app_label,
            bitrate,
            prefs,
            hover,
            storage,
            minutes,
            auto,
            hide_pointer,
            low_preview,
            rec_key,
            save_key,
            screen,
            system,
            mic,
            status,
            timer,
            record,
            record_text,
            record_icon,
            replay,
            replay_title,
            replay_details,
            progress,
            save,
            save_label,
            keys,
            notice,
        }
    }
}

// Expose a StatusNotifierItem and its DBusMenu on the existing GApplication bus.
use crate::App;
use anyhow::{Context, Result};
use gtk::{gio, glib, prelude::*};
use std::{collections::HashMap, rc::Rc};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/Menu";
const XML: &str = r#"<node>
<interface name="org.kde.StatusNotifierItem">
<property name="Category" type="s" access="read"/>
<property name="Id" type="s" access="read"/>
<property name="Title" type="s" access="read"/>
<property name="Status" type="s" access="read"/>
<property name="WindowId" type="u" access="read"/>
<property name="IconName" type="s" access="read"/>
<property name="ItemIsMenu" type="b" access="read"/>
<property name="Menu" type="o" access="read"/>
<method name="Activate"><arg type="i"/><arg type="i"/></method>
<method name="SecondaryActivate"><arg type="i"/><arg type="i"/></method>
<method name="ContextMenu"><arg type="i"/><arg type="i"/></method>
<method name="Scroll"><arg type="i"/><arg type="s"/></method>
<signal name="NewTitle"/>
</interface>
<interface name="com.canonical.dbusmenu">
<property name="Version" type="u" access="read"/>
<property name="TextDirection" type="s" access="read"/>
<property name="Status" type="s" access="read"/>
<property name="IconThemePath" type="as" access="read"/>
<method name="GetLayout"><arg type="i"/><arg type="i"/><arg type="as"/><arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method>
<method name="Event"><arg type="i"/><arg type="s"/><arg type="v"/><arg type="u"/></method>
<method name="AboutToShow"><arg type="i"/><arg type="b" direction="out"/></method>
<signal name="LayoutUpdated"><arg type="u"/><arg type="i"/></signal>
</interface></node>"#;

fn toggle(app: &App) {
    if app.ui.win.is_visible() && app.ui.hide.is_visible() {
        app.ui.hide.emit_clicked()
    } else {
        app.ui.win.present()
    }
}

fn menu(app: &App) -> glib::Variant {
    let ui = &app.ui;
    let show = if ui.win.is_visible() {
        app.tr("Свернуть", "Hide")
    } else {
        app.tr("Открыть", "Show")
    };
    let entries = [
        (1, show.to_owned(), true),
        (
            2,
            ui.record_text.text().to_string(),
            ui.record.is_sensitive(),
        ),
        (3, ui.save_label.text().to_string(), ui.save.is_sensitive()),
        (
            4,
            app.tr("Папка записей", "Recordings folder").to_owned(),
            true,
        ),
        (5, app.tr("Выйти", "Quit").to_owned(), true),
    ];
    let items = entries
        .into_iter()
        .map(|(id, text, enabled)| {
            let props = HashMap::from([
                ("label", text.to_variant()),
                ("enabled", enabled.to_variant()),
            ]);
            (id, props, Vec::<glib::Variant>::new()).to_variant()
        })
        .collect::<Vec<_>>();
    let root = HashMap::from([("children-display", "submenu".to_variant())]);
    (app.revision.get(), (0i32, root, items)).to_variant()
}

pub fn changed(ui: &crate::layout::Layout, revision: &std::cell::Cell<u32>) {
    if !ui.hide.is_visible() {
        return;
    }
    let Some(c) = ui.win.application().and_then(|a| a.dbus_connection()) else {
        return;
    };
    let n = revision.get().wrapping_add(1);
    revision.set(n);
    let _ = c.emit_signal(
        None,
        MENU,
        "com.canonical.dbusmenu",
        "LayoutUpdated",
        Some(&(n, 0i32).to_variant()),
    );
    let _ = c.emit_signal(None, ITEM, "org.kde.StatusNotifierItem", "NewTitle", None);
}

pub fn register(app: &Rc<App>) -> Result<()> {
    let c = app
        .ui
        .win
        .application()
        .and_then(|a| a.dbus_connection())
        .context("D-Bus")?;
    let xml = gio::DBusNodeInfo::for_xml(XML)?;
    let item = xml.lookup_interface("org.kde.StatusNotifierItem").unwrap();
    let properties = Rc::downgrade(app);
    let events = Rc::downgrade(app);
    c.register_object(ITEM, &item)
        .property(move |_, _, _, _, key| match key {
            "Category" => "ApplicationStatus".to_variant(),
            "Id" => "FastVideo".to_variant(),
            "Title" => properties
                .upgrade()
                .map(|a| format!("FastVideo · {}", a.ui.status.text()))
                .unwrap_or_default()
                .to_variant(),
            "Status" => "Active".to_variant(),
            "WindowId" => 0u32.to_variant(),
            "ItemIsMenu" => false.to_variant(),
            "Menu" => glib::variant::ObjectPath::try_from(MENU)
                .unwrap()
                .to_variant(),
            _ => "io.github.fastvideo.FastVideo".to_variant(),
        })
        .method_call(move |_, _, _, _, name, _, reply| {
            reply.return_value(None);
            if let Some(app) = events.upgrade() {
                match name {
                    "Activate" => toggle(&app),
                    "SecondaryActivate" if app.ui.save.is_sensitive() => app.ui.save.emit_clicked(),
                    "ContextMenu" => app.ui.win.present(),
                    _ => {}
                }
            }
        })
        .build()?;
    let events = Rc::downgrade(app);
    c.register_object(
        MENU,
        &xml.lookup_interface("com.canonical.dbusmenu").unwrap(),
    )
    .property(|_, _, _, _, key| match key {
        "Version" => 3u32.to_variant(),
        "Status" => "normal".to_variant(),
        "IconThemePath" => Vec::<String>::new().to_variant(),
        _ => "ltr".to_variant(),
    })
    .method_call(move |_, _, _, _, method, data, reply| {
        let Some(app) = events.upgrade() else {
            reply.return_value(None);
            return;
        };
        match method {
            "GetLayout" => reply.return_value(Some(&menu(&app))),
            "AboutToShow" => reply.return_value(Some(&(true,).to_variant())),
            _ => {
                reply.return_value(None);
                if method == "Event" && data.child_get::<String>(1) == "clicked" {
                    match data.child_get::<i32>(0) {
                        1 => toggle(&app),
                        2 if app.ui.record.is_sensitive() => app.ui.record.emit_clicked(),
                        3 if app.ui.save.is_sensitive() => app.ui.save.emit_clicked(),
                        4 => app.ui.folder.emit_clicked(),
                        5 => app.ui.win.close(),
                        _ => {}
                    }
                }
            }
        }
    })
    .build()?;
    let on = Rc::downgrade(app);
    let off = on.clone();
    gio::bus_watch_name_on_connection(
        &c,
        WATCHER,
        gio::BusNameWatcherFlags::NONE,
        move |c, _, _| {
            let weak = on.clone();
            c.call(
                Some(WATCHER),
                "/StatusNotifierWatcher",
                WATCHER,
                "RegisterStatusNotifierItem",
                Some(&(ITEM,).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                3000,
                None::<&gio::Cancellable>,
                move |result| {
                    if result.is_ok()
                        && let Some(a) = weak.upgrade()
                    {
                        a.ui.hide.set_visible(true);
                    }
                },
            );
        },
        move |_, _| {
            if let Some(a) = off.upgrade() {
                if a.ui.hide.is_visible() && !a.ui.win.is_visible() {
                    a.ui.win.present()
                }
                a.ui.hide.set_visible(false);
            }
        },
    );
    let weak = Rc::downgrade(app);
    app.ui.win.connect_visible_notify(move |_| {
        if let Some(a) = weak.upgrade() {
            changed(&a.ui, &a.revision)
        }
    });
    Ok(())
}

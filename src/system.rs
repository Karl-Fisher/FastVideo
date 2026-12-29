use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf, process::Command};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
};

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub english: bool,
    pub dark: bool,
    pub tracks: u32,
    pub mixer: crate::audio::Mixer,
    pub mic_fx: crate::audio::Mic,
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

fn home() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| ".".into())
}

impl Settings {
    fn path() -> PathBuf {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"))
            .join("fastvideo/settings.json")
    }

    pub fn load() -> Self {
        let mut settings: Self = fs::read(Self::path())
            .or_else(|_| {
                fs::read(
                    Self::path()
                        .ancestors()
                        .nth(2)
                        .unwrap()
                        .join("framelet/settings.json"),
                )
            })
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| Self {
                dark: true,
                system: Some("default".into()),
                bitrate: default_rate(),
                record_key: record_key(),
                save_key: save_key(),
                ..Self::default()
            });
        settings.bitrate = settings.bitrate.clamp(2, 24);
        settings.tracks = settings.tracks.min(3);
        settings.video_codec = settings.video_codec.min(3);
        if settings.folder.as_os_str().is_empty() {
            settings.folder = output("xdg-user-dir", &["VIDEOS"])
                .ok()
                .filter(|s| s.starts_with('/'))
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join("Videos"))
                .join("FastVideo");
        }
        settings
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path();
        fs::create_dir_all(path.parent().unwrap())?;
        let temp = path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        Ok(fs::rename(temp, path)?)
    }
}

fn output(cmd: &str, args: &[&str]) -> Result<String> {
    let result = Command::new(cmd)
        .args(args)
        .output()
        .with_context(|| cmd.to_owned())?;
    if !result.status.success() {
        bail!("{cmd} {}", String::from_utf8_lossy(&result.stderr).trim());
    }
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

#[derive(Clone, Debug)]
pub struct Audio {
    pub id: String,
    pub label: String,
    pub monitor: bool,
}

pub fn devices() -> Result<Vec<Audio>> {
    let list: Vec<serde_json::Value> =
        serde_json::from_str(&output("pactl", &["-f", "json", "list", "sources"])?)?;
    Ok(list
        .into_iter()
        .filter_map(|s| {
            let id = s["name"].as_str()?;
            if id.starts_with("fastvideo_") {
                return None;
            }
            let label = s["description"].as_str().unwrap_or(id);
            Some(Audio {
                id: id.into(),
                label: label.strip_prefix("Monitor of ").unwrap_or(label).into(),
                monitor: id.ends_with(".monitor"),
            })
        })
        .collect())
}

pub fn resolve(device: &str, monitor: bool) -> Result<String> {
    match (device, monitor) {
        ("default", true) => Ok(format!(
            "{}.monitor",
            output("pactl", &["get-default-sink"])?
        )),
        ("default", false) => output("pactl", &["get-default-source"]),
        _ => Ok(device.to_string()),
    }
}

fn atom(conn: &RustConnection, name: &str) -> Result<Atom> {
    Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

pub fn windows() -> Result<Vec<(u32, String)>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let title = atom(&conn, "_NET_WM_NAME")?;
    let pid = atom(&conn, "_NET_WM_PID")?;
    let mut list = Vec::new();
    for prop in ["_NET_CLIENT_LIST_STACKING", "_NET_CLIENT_LIST"] {
        let clients = conn
            .get_property(false, root, atom(&conn, prop)?, AtomEnum::WINDOW, 0, 4096)?
            .reply()?;
        if let Some(ids) = clients.value32() {
            for id in ids {
                if conn
                    .get_property(false, id, pid, AtomEnum::CARDINAL, 0, 1)?
                    .reply()
                    .ok()
                    .and_then(|p| p.value32()?.next())
                    == Some(std::process::id())
                {
                    continue;
                }
                if !conn
                    .get_window_attributes(id)?
                    .reply()
                    .is_ok_and(|a| a.map_state == MapState::VIEWABLE)
                {
                    continue;
                }
                for key in [title, AtomEnum::WM_NAME.into()] {
                    if let Ok(p) = conn
                        .get_property(false, id, key, AtomEnum::ANY, 0, 1024)?
                        .reply()
                    {
                        let name = String::from_utf8_lossy(&p.value)
                            .trim_matches(['\0', ' '])
                            .replace(['\n', '\r'], " ");
                        if !name.is_empty() {
                            list.push((id, name));
                            break;
                        }
                    }
                }
            }
            break;
        }
    }
    list.reverse();
    Ok(list)
}

pub fn size(id: Option<u32>) -> Result<(u16, u16)> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let g = conn.get_geometry(id.unwrap_or(root))?.reply()?;
    Ok((g.width, g.height))
}

pub fn key_choices() -> Vec<String> {
    ["Ctrl+Shift", "Alt+Shift", "Super+Shift", "Ctrl+Super"]
        .into_iter()
        .flat_map(|mods| (1..=12).map(move |i| format!("{mods}+F{i}")))
        .collect()
}

pub struct Shortcut {
    last: std::cell::Cell<u32>,
    conn: RustConnection,
    key: u8,
}

impl Shortcut {
    pub fn register(combo: &str) -> Result<Self> {
        let (prefix, n) = combo.split_once("+F").context("F1–F12")?;
        let keynum = n.parse::<u32>()?;
        anyhow::ensure!((1..=12).contains(&keynum), "F1–F12");
        let mask = match prefix {
            "Ctrl+Shift" => ModMask::CONTROL | ModMask::SHIFT,
            "Super+Shift" => ModMask::M4 | ModMask::SHIFT,
            "Alt+Shift" => ModMask::M1 | ModMask::SHIFT,
            "Ctrl+Super" => ModMask::CONTROL | ModMask::M4,
            _ => bail!("Hotkey"),
        };
        let (conn, screen) = x11rb::connect(None)?;
        let setup = conn.setup();
        let root = setup.roots[screen].root;
        let first = setup.min_keycode;
        let map = conn
            .get_keyboard_mapping(first, setup.max_keycode - first + 1)?
            .reply()?;
        let key = map
            .keysyms
            .chunks(map.keysyms_per_keycode as usize)
            .position(|keys| keys.contains(&(0xffbd + keynum)))
            .context("F1–F12")? as u8
            + first;

        for extra in [
            ModMask::default(),
            ModMask::LOCK,
            ModMask::M2,
            ModMask::LOCK | ModMask::M2,
        ] {
            conn.grab_key(
                false,
                root,
                mask | extra,
                key,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )?
            .check()?;
        }
        conn.flush()?;
        Ok(Self {
            conn,
            key,
            last: Default::default(),
        })
    }

    pub fn pressed(&self) -> bool {
        let mut pressed = false;
        while let Ok(Some(event)) = self.conn.poll_for_event() {
            if let Event::KeyPress(e) = event
                && e.detail == self.key
            {
                let prev = self.last.replace(e.time);
                pressed |= prev == 0 || e.time.wrapping_sub(prev) > 700;
            }
        }
        pressed
    }
}

// Tell tiling X11 window managers that this is a small floating tool.
pub fn utility_hint(window: &gtk::ApplicationWindow) -> Result<()> {
    use gtk::{glib::translate::ToGlibPtr, prelude::*};
    use x11rb::wrapper::ConnectionExt as _;
    unsafe extern "C" {
        fn gdk_x11_surface_get_xid(surface: *mut gtk::gdk::ffi::GdkSurface) -> libc::c_ulong;
    }
    let surface = window.surface().context("GDK surface")?;
    if !surface.type_().name().contains("X11") {
        return Ok(());
    }
    surface.display().sync();
    // SAFETY: this is a live X11 GdkSurface, borrowed on the GTK thread.
    let id = unsafe { gdk_x11_surface_get_xid(surface.to_glib_none().0) } as u32;
    let (conn, _) = x11rb::connect(None)?;
    conn.change_property32(
        PropMode::REPLACE,
        id,
        atom(&conn, "_NET_WM_WINDOW_TYPE")?,
        AtomEnum::ATOM,
        &[atom(&conn, "_NET_WM_WINDOW_TYPE_UTILITY")?],
    )?
    .check()?;
    Ok(())
}

// Keep an X11 backing pixmap while another window covers the source. Closing
// this connection releases only our own automatic redirection request.
pub fn backing(id: u32) -> Result<RustConnection> {
    use x11rb::protocol::composite::{ConnectionExt, Redirect};
    let (conn, _) = x11rb::connect(None)?;
    conn.composite_query_version(0, 4)?.reply()?;
    conn.composite_redirect_window(id, Redirect::AUTOMATIC)?
        .check()?;
    Ok(conn)
}

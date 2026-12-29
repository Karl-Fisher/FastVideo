use crate::{encoder, system};
use anyhow::{Result, ensure};
use gtk::{gdk, glib, prelude::*};
use std::{
    io::Read,
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::Duration,
};

struct Feed {
    child: Option<Child>,
    _backing: Option<x11rb::rust_connection::RustConnection>,
    frames: Receiver<Vec<u8>>,
    w: i32,
    h: i32,
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Feed {
    fn next(&self) -> Result<gdk::MemoryTexture, TryRecvError> {
        let frame = self.frames.try_recv()?;
        Ok(gdk::MemoryTexture::new(
            self.w,
            self.h,
            gdk::MemoryFormat::R8g8b8a8,
            &glib::Bytes::from_owned(frame),
            self.w as usize * 4,
        ))
    }
    fn new(id: Option<u32>, low: bool, hide: bool) -> Result<Self> {
        let (w, h) = system::size(id)?;
        ensure!(w > 0 && h > 0 && id != Some(0), "X11");
        let original = (w, h);
        let scale = ((if low { 480. } else { 800. }) / f64::from(w))
            .min(500. / f64::from(h))
            .min(1.);
        let w = (f64::from(w) * scale).round().max(1.) as i32;
        let h = (f64::from(h) * scale).round().max(1.) as i32;
        let backing = id.and_then(|id| system::backing(id).ok());
        let (tx, frames) = mpsc::sync_channel(0);
        if let Ok(capture) = crate::xpreview::Capture::open(id, original, w as u16, h as u16, hide)
        {
            thread::spawn(move || {
                while let Ok(frame) = capture.frame() {
                    if tx.send(frame).is_err() {
                        break;
                    }
                }
            });
            return Ok(Self {
                child: None,
                _backing: backing,
                frames,
                w,
                h,
            });
        }
        let mut cmd = encoder::ffmpeg();
        cmd.args([
            "-nostdin",
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-f",
            "x11grab",
            "-framerate",
            if low { "4" } else { "12" },
            "-draw_mouse",
            if hide { "0" } else { "1" },
        ]);
        if let Some(id) = id {
            cmd.args(["-window_id", &id.to_string()]);
        }
        let mut child = cmd
            .args([
                "-i",
                &std::env::var("DISPLAY")?,
                "-an",
                "-filter_threads",
                "1",
                "-vf",
                &format!("scale={w}:{h}:flags=fast_bilinear"),
                "-threads",
                "1",
                "-pix_fmt",
                "rgba",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut pipe = child.stdout.take().unwrap();

        thread::spawn(move || {
            loop {
                let mut frame = vec![0; (w * h * 4) as usize];
                if pipe.read_exact(&mut frame).is_err() || tx.send(frame).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child: Some(child),
            frames,
            w,
            h,
            _backing: backing,
        })
    }
}

pub struct Preview {
    picture: gtk::Picture,
    message: gtk::Label,
    timer: std::rc::Rc<std::cell::RefCell<Option<glib::SourceId>>>,
}

impl Preview {
    pub fn new(area: &gtk::Overlay) -> Self {
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_can_shrink(true);
        picture.set_halign(gtk::Align::Fill);
        picture.set_valign(gtk::Align::Fill);
        area.add_overlay(&picture);
        let message = gtk::Label::new(None);
        message.set_wrap(true);
        message.set_max_width_chars(38);
        area.add_overlay(&message);
        Self {
            picture,
            message,
            timer: Default::default(),
        }
    }

    pub fn frame(&self, frame: Vec<u8>) {
        let texture = gdk::MemoryTexture::new(
            480,
            270,
            gdk::MemoryFormat::R8g8b8a8,
            &glib::Bytes::from_owned(frame),
            480 * 4,
        );
        self.picture.set_paintable(Some(&texture));
        self.message.set_visible(false);
    }
    pub fn stop(&self) {
        if let Some(id) = self.timer.take() {
            id.remove();
        }
        self.picture.set_paintable(None::<&gdk::Paintable>);
    }

    pub fn show(&self, id: Option<u32>, en: bool, valid: bool, low: bool, hide: bool) {
        self.stop();
        let failure = if en {
            "Window unavailable. Refresh the source list."
        } else {
            "Окно недоступно. Обновите список источников."
        };
        self.message.set_label(if en {
            "Loading preview…"
        } else {
            "Загрузка предпросмотра…"
        });
        self.message.set_visible(true);
        if system::wayland() {
            self.message.set_label(if en {
                "Choose a screen or window in the system dialog when starting capture."
            } else {
                "При запуске записи выберите экран или окно в системном диалоге."
            });
            return;
        }
        if !valid {
            self.message.set_label(failure);
            return;
        }
        let Ok(feed) = Feed::new(id, low, hide) else {
            self.message.set_label(failure);
            return;
        };
        let pic = self.picture.clone();
        let msg = self.message.clone();
        let timer_handle = self.timer.clone();
        let timer = glib::timeout_add_local(
            Duration::from_millis(if low { 250 } else { 83 }),
            move || {
                match feed.next() {
                    Ok(texture) => {
                        pic.set_paintable(Some(&texture));
                        msg.set_visible(false);
                    }
                    Err(TryRecvError::Disconnected) => {
                        msg.set_label(failure);
                        msg.set_visible(true);
                        pic.set_paintable(None::<&gdk::Paintable>);
                        timer_handle.take();
                        return glib::ControlFlow::Break;
                    }
                    Err(TryRecvError::Empty) => {}
                }
                glib::ControlFlow::Continue
            },
        );
        self.timer.replace(Some(timer));
    }
}

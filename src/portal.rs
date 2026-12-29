use crate::{encoder, replay::Event, system::Settings};
use anyhow::Result;
use std::{
    io::Read,
    os::unix::{io::AsRawFd, net::UnixStream, process::CommandExt},
    process::{Child, Command, Stdio},
    sync::mpsc::Sender,
};

pub struct Portal(pub Child);
impl Drop for Portal {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Portal {
    pub fn start(cmd: &mut Command, s: &Settings, tx: Sender<Event>) -> Result<Self> {
        let (mut preview, output) = UnixStream::pair()?;
        let fd = output.as_raw_fd();
        let mut py = Command::new("python3");
        py.args([
            "-u",
            "-c",
            include_str!("portal.py"),
            if s.smooth { "60" } else { "30" },
            if s.hide_pointer { "hide" } else { "show" },
            if s.low_preview { "3" } else { "6" },
            &fd.to_string(),
        ])
        .stdout(Stdio::piped())
        .stdin(Stdio::null());
        encoder::stop_with_parent(&mut py);
        // Only the child inherits the dedicated, anonymous preview socket.
        unsafe {
            py.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = py.spawn()?;
        cmd.stdin(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            let latest = std::sync::Arc::new(std::sync::Mutex::new(None));
            loop {
                let mut frame = vec![0; 480 * 270 * 4];
                if preview.read_exact(&mut frame).is_err() {
                    break;
                }
                // One pending notification, however long GTK is busy.
                let pending = latest.lock().unwrap().replace(frame).is_some();
                if !pending && tx.send(Event::Preview(latest.clone())).is_err() {
                    break;
                }
            }
        });
        Ok(Self(child))
    }
}

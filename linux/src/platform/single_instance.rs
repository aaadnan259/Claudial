//! Single-instance lock and IPC via a local Unix domain socket.
//! A second launch sends `"show"` to the running instance and exits cleanly.
//! Test runs with `CUW_DATA_DIR` put their socket inside that folder so they never
//! collide with the user's installed Claudial instance.

use crate::config::data_dir;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

pub fn socket_path() -> PathBuf {
    if std::env::var_os("CUW_DATA_DIR").is_some_and(|v| !v.is_empty()) {
        return data_dir().join("claudial.sock");
    }
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(rt).join("claudial.sock");
    }
    let uid = unsafe { libc::geteuid() };
    PathBuf::from(format!("/tmp/claudial-{uid}.sock"))
}

/// Sends a one-line command (`"show"`, `"toggle"`, `"refresh"`, `"quit"`) to a running
/// instance. Returns `true` if a running instance received it.
pub fn send_command(cmd: &str) -> bool {
    let path = socket_path();
    let Ok(mut stream) = UnixStream::connect(&path) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let ok = stream.write_all(format!("{cmd}\n").as_bytes()).is_ok();
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Write);
    let mut ack = [0u8; 8];
    let _ = stream.read(&mut ack);
    ok
}

pub struct InstanceGuard {
    path: PathBuf,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Acquires the single-instance socket and spawns a listener thread calling `on_cmd`.
/// Returns `None` if another instance is already running (having sent it `"show"`).
pub fn acquire<F>(on_cmd: F) -> Option<InstanceGuard>
where
    F: Fn(String) + Send + 'static,
{
    let path = socket_path();
    if send_command("show") {
        return None;
    }
    // Remove stale socket left behind by an unclean exit.
    let _ = std::fs::remove_file(&path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(_) => {
            if send_command("show") {
                return None;
            }
            let _ = std::fs::remove_file(&path);
            UnixListener::bind(&path).ok()?
        }
    };
    std::thread::Builder::new()
        .name("ipc".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                let _ = conn.set_read_timeout(Some(Duration::from_secs(1)));
                let mut reader = BufReader::new(&conn);
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let cmd = line.trim().to_string();
                let mut w = &conn;
                let _ = w.write_all(b"ok\n");
                let _ = w.flush();
                if !cmd.is_empty() {
                    on_cmd(cmd);
                }
            }
        })
        .ok();
    Some(InstanceGuard { path })
}

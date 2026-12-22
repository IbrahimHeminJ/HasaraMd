//! Single-instance support: when HasaraMd is already running, a second
//! launch (e.g. "Open with" on another file) forwards its files to the running
//! window over a loopback socket and exits.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize)]
struct Lock {
    port: u16,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct Message {
    token: String,
    paths: Vec<String>,
}

fn lock_file() -> PathBuf {
    crate::settings::app_dir().join("instance.json")
}

/// Try to hand `paths` to a running instance. Returns true if it accepted them.
pub fn forward(paths: &[PathBuf]) -> bool {
    let Ok(text) = std::fs::read_to_string(lock_file()) else { return false };
    let Ok(lock) = serde_json::from_str::<Lock>(&text) else { return false };
    let addr = SocketAddr::from(([127, 0, 0, 1], lock.port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else { return false };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let msg = Message {
        token: lock.token,
        paths: paths.iter().map(|p| p.display().to_string()).collect(),
    };
    let Ok(mut line) = serde_json::to_string(&msg) else { return false };
    line.push('\n');
    if stream.write_all(line.as_bytes()).is_err() {
        return false;
    }
    let mut ack = String::new();
    let _ = BufReader::new(stream).read_line(&mut ack);
    ack.trim() == "ok"
}

/// Start listening for forwarded launches; `on_open` runs on a background thread.
pub fn listen(on_open: impl Fn(Vec<PathBuf>) + Send + 'static) -> Option<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let addr = listener.local_addr().ok()?;
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let token = format!("{:x}{:x}", nanos, std::process::id() as u128 * 2654435761);
    let lock = Lock { port: addr.port(), token: token.clone() };
    let _ = std::fs::create_dir_all(crate::settings::app_dir());
    if let Ok(s) = serde_json::to_string(&lock) {
        let _ = std::fs::write(lock_file(), s);
    }
    let ours = token.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let Ok(read_half) = stream.try_clone() else { continue };
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();
            if (&mut reader).take(256 * 1024).read_line(&mut line).is_err() {
                continue;
            }
            let Ok(msg) = serde_json::from_str::<Message>(&line) else { continue };
            if msg.token != token {
                continue;
            }
            let mut s = stream;
            let _ = s.write_all(b"ok\n");
            on_open(msg.paths.into_iter().map(PathBuf::from).collect());
        }
    });
    Some(ours)
}

/// Remove the lock file if it still points at us.
pub fn release(token: &str) {
    let mine = std::fs::read_to_string(lock_file())
        .ok()
        .and_then(|t| serde_json::from_str::<Lock>(&t).ok())
        .map(|l| l.token == token)
        .unwrap_or(false);
    if mine {
        let _ = std::fs::remove_file(lock_file());
    }
}

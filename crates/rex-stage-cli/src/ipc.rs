use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    Ping,
    LoadStage { path: String },
    Drill { path: String },
    Ascend { scope: Option<String> },
    FlowPlay,
    FlowPause,
    FlowNext,
    FlowPrev,
    FlowStep { index: usize },
    FlowSwitch { flow_id: String },
    Focus { targets: Vec<String> },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryManifest {
    pub entries: Vec<String>,
    pub current_index: usize,
}

impl HistoryManifest {
    pub fn load() -> Self {
        let path = history_file_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<Self>(&raw) {
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<()> {
        let dir = state_dir();
        fs::create_dir_all(&dir)?;
        let path = history_file_path();
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn record_latest(&mut self, stage_path: &Path) -> Result<()> {
        let abs = fs::canonicalize(stage_path).unwrap_or_else(|_| stage_path.to_path_buf());
        let abs_str = abs.display().to_string();
        self.entries.retain(|e| e != &abs_str);
        self.entries.push(abs_str);
        if self.entries.len() > 50 {
            let excess = self.entries.len() - 50;
            self.entries.drain(0..excess);
        }
        self.current_index = self.entries.len().saturating_sub(1);
        self.save()?;

        let latest_ptr = latest_pointer_path();
        let _ = fs::write(&latest_ptr, format!("{}\n", abs.display()));
        Ok(())
    }

    pub fn latest(&self) -> Option<PathBuf> {
        self.entries.last().map(PathBuf::from)
    }

    pub fn step_prev(&mut self) -> Option<PathBuf> {
        if self.entries.is_empty() {
            return None;
        }
        if self.current_index > 0 {
            self.current_index -= 1;
        }
        let _ = self.save();
        self.entries.get(self.current_index).map(PathBuf::from)
    }

    pub fn step_next(&mut self) -> Option<PathBuf> {
        if self.entries.is_empty() {
            return None;
        }
        if self.current_index + 1 < self.entries.len() {
            self.current_index += 1;
        }
        let _ = self.save();
        self.entries.get(self.current_index).map(PathBuf::from)
    }
}

pub fn state_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("rex-stage");
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("rex-stage")
}

pub fn socket_path() -> PathBuf {
    state_dir().join("daemon.sock")
}

pub fn history_file_path() -> PathBuf {
    state_dir().join("history.json")
}

pub fn latest_pointer_path() -> PathBuf {
    state_dir().join("latest.path")
}

#[cfg(unix)]
pub fn send_ipc_command(cmd: &IpcCommand) -> bool {
    use std::os::unix::net::UnixStream;
    let sock = socket_path();
    let Ok(mut stream) = UnixStream::connect(&sock) else {
        return false;
    };
    let Ok(line) = serde_json::to_string(cmd) else {
        return false;
    };
    let _ = stream.write_all(line.as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.flush();
    true
}

#[cfg(not(unix))]
pub fn send_ipc_command(cmd: &IpcCommand) -> bool {
    use std::net::TcpStream;
    let Ok(mut stream) = TcpStream::connect("127.0.0.1:47621") else {
        return false;
    };
    let Ok(line) = serde_json::to_string(cmd) else {
        return false;
    };
    let _ = stream.write_all(line.as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.flush();
    true
}

#[cfg(unix)]
pub fn start_ipc_listener() -> Result<Receiver<IpcCommand>> {
    use std::os::unix::net::UnixListener;
    let dir = state_dir();
    fs::create_dir_all(&dir)?;
    let sock = socket_path();
    if sock.exists() {
        let _ = fs::remove_file(&sock);
    }
    let listener = UnixListener::bind(&sock)?;
    let (tx, rx): (Sender<IpcCommand>, Receiver<IpcCommand>) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let reader = BufReader::new(stream);
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(cmd) = serde_json::from_str::<IpcCommand>(&line) {
                    if tx.send(cmd).is_err() {
                        return;
                    }
                }
            }
        }
    });
    Ok(rx)
}

#[cfg(not(unix))]
pub fn start_ipc_listener() -> Result<Receiver<IpcCommand>> {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:47621")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let reader = BufReader::new(stream);
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(cmd) = serde_json::from_str::<IpcCommand>(&line) {
                    if tx.send(cmd).is_err() {
                        return;
                    }
                }
            }
        }
    });
    Ok(rx)
}

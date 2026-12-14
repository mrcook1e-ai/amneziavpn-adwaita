use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const APP_DIR_NAME: &str = "amneziavpn-adwaita";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogRecord {
    pub ts: String,
    pub level: String,
    pub msg: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn xdg_cache_base() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    dirs::home_dir().map(|h| h.join(".cache"))
}

pub fn log_path() -> Option<PathBuf> {
    let dir = xdg_cache_base()?.join(APP_DIR_NAME);
    fs::create_dir_all(&dir).ok()?;
    Some(dir.join("log.jsonl"))
}

pub fn write(level: &str, msg: &str, extra: &[(&str, Value)]) {
    if let Some(path) = log_path() {
        write_to(&path, level, msg, extra);
    }
}

pub fn info(msg: &str, extra: &[(&str, Value)]) {
    write("info", msg, extra);
}

pub fn warn(msg: &str, extra: &[(&str, Value)]) {
    write("warn", msg, extra);
}

pub fn error(msg: &str, extra: &[(&str, Value)]) {
    write("error", msg, extra);
}

pub fn tail(limit: usize) -> Vec<LogRecord> {
    match log_path() {
        Some(path) => tail_from(&path, limit),
        None => Vec::new(),
    }
}

pub fn clear() {
    if let Some(path) = log_path() {
        clear_at(&path);
    }
}

/// Append a structured JSONL record to an explicit log file path.
pub fn write_to(path: &Path, level: &str, msg: &str, extra: &[(&str, Value)]) {
    let mut extra_map = Map::new();
    for (k, v) in extra {
        extra_map.insert((*k).to_string(), v.clone());
    }
    let rec = LogRecord {
        ts: Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        level: level.to_string(),
        msg: msg.to_string(),
        extra: extra_map,
    };
    let Ok(line) = serde_json::to_string(&rec) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

/// Read up to the last `limit` valid JSONL records from `path`, oldest-first.
///
/// Reads backwards from EOF in 16 KiB chunks so tailing large log files stays
/// O(limit) in memory and I/O instead of loading the entire file.
pub fn tail_from(path: &Path, limit: usize) -> Vec<LogRecord> {
    if limit == 0 || !path.exists() {
        return Vec::new();
    }
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(file_len) = file.metadata().map(|m| m.len()) else {
        return Vec::new();
    };
    if file_len == 0 {
        return Vec::new();
    }

    const CHUNK_SIZE: u64 = 16 * 1024;
    let mut pos = file_len;
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut newline_count: usize = 0;
    // Need limit + 1 newlines (accounting for trailing newline) to capture `limit` full lines.
    let target_newlines = limit.saturating_add(1);

    while pos > 0 && newline_count < target_newlines {
        let read_len = pos.min(CHUNK_SIZE);
        pos -= read_len;
        if file.seek(SeekFrom::Start(pos)).is_err() {
            return Vec::new();
        }
        let mut buf = vec![0u8; read_len as usize];
        if file.read_exact(&mut buf).is_err() {
            return Vec::new();
        }
        newline_count += buf.iter().filter(|&&b| b == b'\n').count();
        chunks.push(buf);
    }

    let total_bytes: usize = chunks.iter().map(Vec::len).sum();
    let mut tail_bytes = Vec::with_capacity(total_bytes);
    for chunk in chunks.into_iter().rev() {
        tail_bytes.extend_from_slice(&chunk);
    }

    let text = String::from_utf8_lossy(&tail_bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(limit);
    lines[start..]
        .iter()
        .filter_map(|line| serde_json::from_str::<LogRecord>(line).ok())
        .collect()
}

/// Remove the log file at `path` if it exists.
pub fn clear_at(path: &Path) {
    let _ = fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn write_tail_and_clear_roundtrip() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("amneziavpn-adwaita").join("log.jsonl");

        assert!(tail_from(&path, 10).is_empty());

        write_to(&path, "info", "first", &[("iface", json!("awg0"))]);
        write_to(&path, "warn", "second", &[]);
        write_to(&path, "error", "third", &[("code", json!(42))]);

        let last_two = tail_from(&path, 2);
        assert_eq!(last_two.len(), 2);
        assert_eq!(last_two[0].level, "warn");
        assert_eq!(last_two[0].msg, "second");
        assert_eq!(last_two[1].level, "error");
        assert_eq!(last_two[1].msg, "third");
        assert_eq!(last_two[1].extra.get("code"), Some(&json!(42)));
        assert!(!last_two[0].ts.is_empty());

        assert!(tail_from(&path, 0).is_empty());

        clear_at(&path);
        assert!(!path.exists());
        assert!(tail_from(&path, 10).is_empty());
    }

    #[test]
    fn tail_skips_malformed_lines() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("log.jsonl");
        fs::write(
            &path,
            concat!(
                "{\"ts\":\"2026-12-14T10:00:00\",\"level\":\"info\",\"msg\":\"ok1\"}\n",
                "not-valid-json\n",
                "{\"ts\":\"2026-12-14T10:00:02\",\"level\":\"warn\",\"msg\":\"ok2\"}\n"
            ),
        )
        .expect("write log");

        let records = tail_from(&path, 10);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].msg, "ok1");
        assert_eq!(records[1].msg, "ok2");
    }
}

//! Structured in-app log buffer with error codes, timestamps, and file export.

use std::fmt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn label(self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: LogLevel,
    pub code: String,
    pub message: String,
}

impl fmt::Display for LogEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] [{}] [{}] {}",
            self.timestamp,
            self.level.label(),
            self.code,
            self.message
        )
    }
}

#[derive(Default)]
pub struct ErrorLogger {
    entries: Vec<LogEntry>,
    max_entries: usize,
}

impl ErrorLogger {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_entries: max_entries.max(50),
        }
    }

    pub fn push(&mut self, level: LogLevel, code: impl Into<String>, message: impl Into<String>) {
        if self.entries.len() >= self.max_entries {
            self.entries.remove(0);
        }
        self.entries.push(LogEntry {
            timestamp: current_hms_utc_plus_7(),
            level,
            code: code.into(),
            message: message.into(),
        });
    }

    pub fn info(&mut self, code: impl Into<String>, message: impl Into<String>) {
        self.push(LogLevel::Info, code, message);
    }

    pub fn warn(&mut self, code: impl Into<String>, message: impl Into<String>) {
        self.push(LogLevel::Warn, code, message);
    }

    pub fn error(&mut self, code: impl Into<String>, message: impl Into<String>) {
        self.push(LogLevel::Error, code, message);
    }

    pub fn entries(&self) -> &[LogEntry] {
        &self.entries
    }

    pub fn error_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.level == LogLevel::Error)
            .count()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn format_all(&self) -> String {
        let mut out = format!(
            "=== Diablo 4 Loot Filter Builder v{} — Log ===\n",
            env!("CARGO_PKG_VERSION")
        );
        for entry in &self.entries {
            out.push_str(&entry.to_string());
            out.push('\n');
        }
        out
    }

    /// Save the current log buffer to `d4-loot-filter-errors.log` next to the executable.
    pub fn save_to_file(&self) -> Result<PathBuf, String> {
        let dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let path = dir.join("d4-loot-filter-errors.log");
        std::fs::write(&path, self.format_all())
            .map_err(|e| format!("Không ghi được file log ({}): {e}", path.display()))?;
        Ok(path)
    }
}

/// Format current time as `HH:MM:SS` (UTC+7 for Vietnam local time, zero external crate needed).
fn current_hms_utc_plus_7() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let local_secs = secs + 7 * 3600;
    let h = (local_secs / 3600) % 24;
    let m = (local_secs / 60) % 60;
    let s = local_secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

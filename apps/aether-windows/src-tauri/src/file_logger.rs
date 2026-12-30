use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 1_048_576; // 1 MiB per file
const MAX_BACKUPS: usize = 2; // aether.log + .1 + .2 => max ~3 MiB total

static LOGGER: OnceLock<Mutex<FileLogger>> = OnceLock::new();

struct FileLogger {
    path: PathBuf,
}

impl FileLogger {
    fn new(path: PathBuf) -> Self {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        Self { path }
    }

    fn rotate_if_needed(&self) {
        let len = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        if len < MAX_LOG_BYTES {
            return;
        }
        for i in (1..=MAX_BACKUPS).rev() {
            let dst = backup_path(&self.path, i);
            if i == 1 {
                if self.path.exists() {
                    let _ = fs::rename(&self.path, &dst);
                }
            } else {
                let src = backup_path(&self.path, i - 1);
                if src.exists() {
                    let _ = fs::rename(&src, &dst);
                }
            }
        }
    }

    fn append(&self, line: &str) {
        self.rotate_if_needed();
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = writeln!(file, "{line}");
        }
    }

    fn clear(&self) {
        let _ = fs::remove_file(&self.path);
        for i in 1..=MAX_BACKUPS {
            let _ = fs::remove_file(backup_path(&self.path, i));
        }
    }

    fn read_tail(&self, max_lines: usize) -> Vec<String> {
        let Ok(mut file) = fs::File::open(&self.path) else {
            return Vec::new();
        };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let read_start = len.saturating_sub(64 * 1024);
        let _ = file.seek(SeekFrom::Start(read_start));
        let mut buf = String::new();
        if file.read_to_string(&mut buf).is_err() {
            return Vec::new();
        }
        let mut lines: Vec<String> = buf.lines().map(ToOwned::to_owned).collect();
        if read_start > 0 && !lines.is_empty() {
            lines.remove(0);
        }
        if lines.len() > max_lines {
            lines.drain(..lines.len() - max_lines);
        }
        lines
    }
}

fn backup_path(base: &Path, idx: usize) -> PathBuf {
    PathBuf::from(format!("{}.{}", base.display(), idx))
}

pub fn default_log_path(app_data_dir: Option<PathBuf>) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Logs")
                .join("Aether")
                .join("aether.log");
        }
    }
    app_data_dir
        .unwrap_or_else(|| PathBuf::from("."))
        .join("logs")
        .join("aether.log")
}

pub fn init(path: PathBuf) {
    let _ = LOGGER.get_or_init(|| Mutex::new(FileLogger::new(path)));
}

pub fn current_log_path() -> Option<PathBuf> {
    LOGGER.get().and_then(|m| m.lock().ok().map(|l| l.path.clone()))
}

pub fn append_line(line: &str) {
    if let Some(m) = LOGGER.get() {
        if let Ok(logger) = m.lock() {
            logger.append(line);
        }
    }
}

pub fn clear_files() {
    if let Some(m) = LOGGER.get() {
        if let Ok(logger) = m.lock() {
            logger.clear();
        }
    }
}

pub fn load_recent_lines(max_lines: usize) -> Vec<String> {
    LOGGER
        .get()
        .and_then(|m| m.lock().ok().map(|l| l.read_tail(max_lines)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logger_appends_tails_and_clears() {
        let dir = std::env::temp_dir().join(format!("aether-log-test-{}", std::process::id()));
        let path = dir.join("aether.log");
        let logger = FileLogger::new(path.clone());
        logger.clear();
        for i in 0..5 {
            logger.append(&format!("line-{i}"));
        }
        let tail = logger.read_tail(3);
        assert_eq!(tail, vec!["line-2", "line-3", "line-4"]);
        logger.clear();
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

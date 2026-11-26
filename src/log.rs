use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static LOG: OnceLock<Mutex<File>> = OnceLock::new();

pub fn init() -> PathBuf {
    let local_base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local"))
        })
        .unwrap_or_else(std::env::temp_dir);
    let local = local_base.join("CrosshairLite").join("crosshair-lite.log");
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("crosshair-lite.log")))
        .unwrap_or_else(|| PathBuf::from("crosshair-lite.log"));
    let temp = std::env::temp_dir().join("crosshair-lite.log");

    let mut chosen = temp.clone();
    for path in [local, exe_dir, temp] {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
            chosen = path;
            let _ = LOG.set(Mutex::new(file));
            break;
        }
    }
    chosen
}

pub fn line(message: &str) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| format!("{}.{:03}", d.as_secs(), d.subsec_millis()))
        .unwrap_or_else(|_| "0.000".into());
    if let Some(lock) = LOG.get() {
        if let Ok(mut file) = lock.lock() {
            let _ = writeln!(file, "[{stamp}] {message}");
            let _ = file.flush();
        }
    }
}

#[macro_export]
macro_rules! logf {
    ($($arg:tt)*) => {
        $crate::log::line(&format!($($arg)*))
    };
}

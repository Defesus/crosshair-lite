#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod log;
mod overlay;
mod render;
mod shared;
mod ui;

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

use crate::config::Config;
use crate::overlay::OverlayReady;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn message_box(title: &str, text: &str) {
    let title_w = wide(title);
    let text_w = wide(text);
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(text_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn parse_args() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut image = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--image" | "-i" => {
                if i + 1 < args.len() {
                    image = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
            }
            other => {
                if let Some(value) = other.strip_prefix("--image=") {
                    image = Some(PathBuf::from(value));
                }
            }
        }
        i += 1;
    }
    image
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let log_path = log::init();
    log::line("Crosshair Lite 1.0.0 starting");
    log::line(&format!("log file: {}", log_path.display()));
    log::line(&format!(
        "exe: {}",
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    ));

    let mut config = Config::default();
    let mut initial_error = None;
    if let Some(path) = parse_args() {
        match config::load_png(&path) {
            Ok(image) => {
                logf!(
                    "loaded startup image {} ({}x{})",
                    path.display(),
                    image.width,
                    image.height
                );
                config.set_image(&path, image);
            }
            Err(error) => {
                logf!("startup image failed: {error}");
                initial_error = Some(error.replace('\n', " "));
            }
        }
    }
    config.normalize();

    let shared = shared::Shared::new(config.clone());
    let (tx, rx) = mpsc::channel::<OverlayReady>();
    let overlay_shared = shared.clone();
    let _overlay_thread = std::thread::Builder::new()
        .name("crosshair-overlay".into())
        .spawn(move || overlay::run(overlay_shared, tx))
        .expect("could not spawn overlay thread");

    let ready = match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(ready) => ready,
        Err(_) => {
            log::line("timed out waiting for the overlay thread");
            OverlayReady {
                hwnd: 0,
                hotkey: "Unavailable".into(),
                hotkey_ok: false,
                error: Some("The overlay did not start in time.".into()),
            }
        }
    };
    logf!(
        "overlay handshake: hwnd=0x{:X} hotkey={} ok={} error={:?}",
        ready.hwnd,
        ready.hotkey,
        ready.hotkey_ok,
        ready.error
    );

    if let Err(error) = ui::run(shared, config, &ready, initial_error) {
        logf!("settings failed: {error}");
        message_box("Crosshair Lite", &error);
    }
    log::line("Crosshair Lite exiting");
}

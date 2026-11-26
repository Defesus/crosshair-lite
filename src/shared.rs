use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::config::Config;

pub const WM_APP_CONFIG: u32 = 0x8001;
pub const WM_APP_STATE: u32 = 0x8002;
pub const WM_APP_SET_VISIBLE: u32 = 0x8003;

pub struct Shared {
    pub cfg: Mutex<Config>,
    pub visible: AtomicBool,
    pub overlay_hwnd: AtomicIsize,
    pub settings_hwnd: AtomicIsize,
    pub screen_w: AtomicI32,
    pub screen_h: AtomicI32,
    pub hotkey: Mutex<String>,
    pub hotkey_ok: AtomicBool,
}

impl Shared {
    pub fn new(cfg: Config) -> Arc<Self> {
        Arc::new(Self {
            cfg: Mutex::new(cfg),
            visible: AtomicBool::new(true),
            overlay_hwnd: AtomicIsize::new(0),
            settings_hwnd: AtomicIsize::new(0),
            screen_w: AtomicI32::new(0),
            screen_h: AtomicI32::new(0),
            hotkey: Mutex::new("Ctrl + Alt + X".to_string()),
            hotkey_ok: AtomicBool::new(false),
        })
    }

    pub fn config(&self) -> Config {
        self.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_config(&self, cfg: Config) {
        *self.cfg.lock().unwrap_or_else(|e| e.into_inner()) = cfg;
    }

    pub fn hotkey(&self) -> String {
        self.hotkey
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_hotkey(&self, hotkey: String) {
        *self.hotkey.lock().unwrap_or_else(|e| e.into_inner()) = hotkey;
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Relaxed)
    }

    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::Relaxed);
    }
}

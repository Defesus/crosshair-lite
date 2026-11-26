use std::ffi::c_void;
use std::mem::size_of;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint, GetDC,
    ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::Config;
use crate::logf;
use crate::render::{self, Backdrop};
use crate::shared::{Shared, WM_APP_CONFIG, WM_APP_SET_VISIBLE, WM_APP_STATE};

const HOTKEY_ID: i32 = 0x4348;
const WM_APP_CONFIG_MSG: u32 = WM_APP_CONFIG;
const WM_APP_SET_VISIBLE_MSG: u32 = WM_APP_SET_VISIBLE;
const WM_APP_STATE_MSG: u32 = WM_APP_STATE;
const WM_APP_REBUILD: u32 = 0x8004;

pub struct OverlayReady {
    pub hwnd: isize,
    pub hotkey: String,
    pub hotkey_ok: bool,
    pub error: Option<String>,
}

struct OverlayState {
    shared: Arc<Shared>,
    hwnd: HWND,
    width: i32,
    height: i32,
    mem_dc: HDC,
    dib: HBITMAP,
    old_dib: HGDIOBJ,
    bits: *mut c_void,
    hotkey_ok: bool,
}

impl OverlayState {
    fn rebuild_surface(&mut self, width: i32, height: i32) -> bool {
        if width <= 0 || height <= 0 {
            return false;
        }
        if !self.mem_dc.0.is_null() {
            unsafe {
                if !self.old_dib.0.is_null() {
                    SelectObject(self.mem_dc, self.old_dib);
                }
                if !self.dib.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.dib.0));
                }
                let _ = DeleteDC(self.mem_dc);
            }
        }
        self.mem_dc = HDC::default();
        self.dib = HBITMAP::default();
        self.old_dib = HGDIOBJ::default();
        self.bits = std::ptr::null_mut();

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let screen = unsafe { GetDC(None) };
        let dib = unsafe { CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) };
        unsafe {
            let _ = ReleaseDC(None, screen);
        }
        let dib = match dib {
            Ok(dib) if !dib.0.is_null() => dib,
            Ok(_) => return false,
            Err(err) => {
                logf!("CreateDIBSection failed: {err}");
                return false;
            }
        };
        let mem_dc = unsafe { CreateCompatibleDC(None) };
        if mem_dc.0.is_null() || bits.is_null() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(dib.0));
                let _ = DeleteDC(mem_dc);
            }
            return false;
        }
        let old = unsafe { SelectObject(mem_dc, HGDIOBJ(dib.0)) };
        self.mem_dc = mem_dc;
        self.dib = dib;
        self.old_dib = old;
        self.bits = bits;
        self.width = width;
        self.height = height;
        self.shared
            .screen_w
            .store(width, std::sync::atomic::Ordering::Relaxed);
        self.shared
            .screen_h
            .store(height, std::sync::atomic::Ordering::Relaxed);
        true
    }

    fn paint(&mut self) {
        if self.bits.is_null() || self.width <= 0 || self.height <= 0 {
            return;
        }
        let cfg = self.shared.config();
        let pixels = render::render(
            &cfg,
            self.width as usize,
            self.height as usize,
            Backdrop::Transparent,
        );
        if pixels.is_empty() {
            return;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr(),
                self.bits as *mut u8,
                pixels.len().min((self.width * self.height * 4) as usize),
            );
        }
        let screen = unsafe { GetDC(None) };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let dst = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let src = POINT { x: 0, y: 0 };
        let result = unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                screen,
                Some(&dst),
                Some(&size),
                self.mem_dc,
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        };
        unsafe {
            let _ = ReleaseDC(None, screen);
        }
        if let Err(err) = result {
            logf!("UpdateLayeredWindow failed: {err}");
        }
    }

    fn notify_settings(&self) {
        let hwnd = self
            .shared
            .settings_hwnd
            .load(std::sync::atomic::Ordering::Relaxed);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as _), WM_APP_STATE_MSG, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn set_visible(&mut self, show: bool) {
        if show {
            self.paint();
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    self.width,
                    self.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.shared.set_visible(true);
            logf!("overlay shown via hotkey/button");
        } else {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.shared.set_visible(false);
            logf!("overlay hidden via hotkey/button");
        }
        self.notify_settings();
    }

    fn toggle(&mut self) {
        let visible = self.shared.is_visible();
        self.set_visible(!visible);
    }

    fn on_display_change(&mut self) {
        let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        if width <= 0 || height <= 0 {
            return;
        }
        if width != self.width || height != self.height {
            unsafe {
                let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, width, height, SWP_NOACTIVATE);
            }
            self.rebuild_surface(width, height);
        }
        if self.shared.is_visible() {
            self.paint();
        }
        logf!("display change: {}x{}", self.width, self.height);
    }
}

pub fn run(shared: Arc<Shared>, ready: Sender<OverlayReady>) {
    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_name = w!("CrosshairLiteOverlayClass");

    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(overlay_wndproc),
        hInstance: hinstance.into(),
        hCursor: cursor,
        lpszClassName: class_name,
        ..Default::default()
    };
    let atom = unsafe { RegisterClassW(&wc) };
    if atom == 0 {
        let err = format!(
            "RegisterClassW failed: {}",
            windows::core::Error::from_win32()
        );
        logf!("{err}");
        let _ = ready.send(OverlayReady {
            hwnd: 0,
            hotkey: "Unavailable".into(),
            hotkey_ok: false,
            error: Some(err),
        });
        return;
    }

    let width = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1);
    let height = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1);
    let ex_style =
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class_name,
            w!("Crosshair Lite Overlay"),
            WS_POPUP,
            0,
            0,
            width,
            height,
            None,
            None,
            hinstance,
            None,
        )
    };
    let hwnd = match hwnd {
        Ok(hwnd) => hwnd,
        Err(err) => {
            let text = format!("CreateWindowExW failed: {err}");
            logf!("{text}");
            let _ = ready.send(OverlayReady {
                hwnd: 0,
                hotkey: "Unavailable".into(),
                hotkey_ok: false,
                error: Some(text),
            });
            return;
        }
    };

    let state = Box::new(OverlayState {
        shared: shared.clone(),
        hwnd,
        width: 0,
        height: 0,
        mem_dc: HDC::default(),
        dib: HBITMAP::default(),
        old_dib: HGDIOBJ::default(),
        bits: std::ptr::null_mut(),
        hotkey_ok: false,
    });
    let state_ptr = Box::into_raw(state);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
    }
    {
        let state = unsafe { &mut *state_ptr };
        if !state.rebuild_surface(width, height) {
            logf!("could not allocate the overlay surface");
        } else {
            state.paint();
        }
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }

    let mut hotkey = "Unavailable".to_string();
    let mut hotkey_ok = false;
    let mut last_error = None;
    let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
    match unsafe { RegisterHotKey(hwnd, HOTKEY_ID, mods, 0x58) } {
        Ok(()) => {
            hotkey = "Ctrl + Alt + X".into();
            hotkey_ok = true;
        }
        Err(err) => {
            logf!("Ctrl+Alt+X hotkey registration failed: {err}");
            let mods2 = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
            match unsafe { RegisterHotKey(hwnd, HOTKEY_ID, mods2, 0x58) } {
                Ok(()) => {
                    hotkey = "Ctrl + Shift + X".into();
                    hotkey_ok = true;
                }
                Err(err2) => {
                    last_error = Some(format!(
                        "Could not register a global hotkey: {err2}. Use the overlay button instead."
                    ));
                    logf!("Ctrl+Shift+X hotkey registration failed: {err2}");
                }
            }
        }
    }
    shared.set_hotkey(hotkey.clone());
    shared
        .hotkey_ok
        .store(hotkey_ok, std::sync::atomic::Ordering::Relaxed);
    shared
        .overlay_hwnd
        .store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
    shared.set_visible(true);

    let ex_style_now = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    logf!(
        "overlay ready hwnd=0x{:X} {}x{} exstyle=0x{:X} click_through={} hotkey={} ok={}",
        hwnd.0 as isize,
        width,
        height,
        ex_style_now,
        (ex_style_now & (WS_EX_TRANSPARENT.0 as isize)) != 0,
        hotkey,
        hotkey_ok
    );
    logf!(
        "overlay styles: layered={} transparent={} topmost={} noactivate={} toolwindow={}",
        (ex_style_now & (WS_EX_LAYERED.0 as isize)) != 0,
        (ex_style_now & (WS_EX_TRANSPARENT.0 as isize)) != 0,
        (ex_style_now & (WS_EX_TOPMOST.0 as isize)) != 0,
        (ex_style_now & (WS_EX_NOACTIVATE.0 as isize)) != 0,
        (ex_style_now & (WS_EX_TOOLWINDOW.0 as isize)) != 0
    );

    let _ = ready.send(OverlayReady {
        hwnd: hwnd.0 as isize,
        hotkey,
        hotkey_ok,
        error: last_error,
    });

    let mut msg = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if result.0 == 0 || result.0 == -1 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    logf!("overlay message loop ended");
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_HOTKEY => {
            if wparam.0 == HOTKEY_ID as usize {
                if let Some(state) = overlay_state(hwnd) {
                    (*state).toggle();
                }
            }
            LRESULT(0)
        }
        WM_APP_CONFIG_MSG => {
            if let Some(state) = overlay_state(hwnd) {
                if (*state).shared.is_visible() {
                    (*state).paint();
                }
            }
            LRESULT(0)
        }
        WM_APP_SET_VISIBLE_MSG => {
            if let Some(state) = overlay_state(hwnd) {
                (*state).set_visible(wparam.0 != 0);
            }
            LRESULT(0)
        }
        WM_APP_REBUILD => {
            if let Some(state) = overlay_state(hwnd) {
                let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1);
                let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1);
                (*state).rebuild_surface(w, h);
                if (*state).shared.is_visible() {
                    (*state).paint();
                }
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            if let Some(state) = overlay_state(hwnd) {
                (*state).on_display_change();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(state) = overlay_state(hwnd) {
                if (*state).hotkey_ok {
                    unsafe {
                        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
                    }
                }
            }
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        WM_NCDESTROY => {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut OverlayState;
            if !ptr.is_null() {
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let state = Box::from_raw(ptr);
                    if !state.old_dib.0.is_null() {
                        SelectObject(state.mem_dc, state.old_dib);
                    }
                    if !state.dib.0.is_null() {
                        let _ = DeleteObject(HGDIOBJ(state.dib.0));
                    }
                    if !state.mem_dc.0.is_null() {
                        let _ = DeleteDC(state.mem_dc);
                    }
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn overlay_state(hwnd: HWND) -> Option<&'static mut OverlayState> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut OverlayState;
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { &mut *ptr })
    }
}

#[allow(dead_code)]
fn _keep_imports(_: PCWSTR, _: Config, _: HINSTANCE) {}

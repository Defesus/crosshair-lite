use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    EndPaint, GetDC, InvalidateRect, ReleaseDC, ScreenToClient, SelectObject, SetBkMode,
    SetTextColor, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DRAW_TEXT_FORMAT,
    FF_DONTCARE, HDC, HFONT, HGDIOBJ, OUT_TT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    ChooseColorW, GetOpenFileNameW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, OFN_EXPLORER,
    OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IsWindowVisible, LoadCursorW,
    LoadImageW, PostMessageW, PostQuitMessage, RegisterClassW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HICON, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    IDC_SIZEWE, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE, MINMAXINFO, MSG, SM_CXSCREEN,
    SM_CYSCREEN, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_DROPFILES, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_SETCURSOR, WM_SIZE, WNDCLASSW, WS_CAPTION,
    WS_EX_APPWINDOW, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};

use crate::config::{load_png, Config, PRESET_COLORS};
use crate::logf;
use crate::overlay::OverlayReady;
use crate::render::{self, Backdrop};
use crate::shared::{Shared, WM_APP_CONFIG, WM_APP_SET_VISIBLE, WM_APP_STATE};

const CLIENT_W: i32 = 920;
const CLIENT_H: i32 = 740;
const WM_APP_STATE_MSG: u32 = WM_APP_STATE;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

const BG_TOP: [u8; 3] = [11, 15, 21];
const BG_BOTTOM: [u8; 3] = [7, 10, 14];
const CARD: [u8; 3] = [16, 22, 30];
const BORDER: [u8; 3] = [34, 46, 59];
const BORDER_SOFT: [u8; 3] = [26, 36, 46];
const TEXT: [u8; 3] = [232, 239, 246];
const MUTED: [u8; 3] = [143, 157, 171];
const DIM: [u8; 3] = [94, 108, 122];
const ACCENT: [u8; 3] = [61, 255, 154];
const ACCENT_DARK: [u8; 3] = [6, 17, 11];
const TRACK: [u8; 3] = [39, 51, 63];
const WARN: [u8; 3] = [255, 190, 92];
const DANGER: [u8; 3] = [255, 102, 115];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SliderId {
    Size,
    Thickness,
    Gap,
    Opacity,
    DotSize,
    OutlineWidth,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ToggleId {
    Dot,
    Outline,
    UseImage,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ButtonId {
    Load,
    Remove,
    Reset,
    Overlay,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ColorId {
    Main,
    Outline,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Slider(SliderId),
    Toggle(ToggleId),
    Button(ButtonId),
    Color(ColorId),
    Preset(usize),
}

#[derive(Clone, Copy, Debug, Default)]
struct IRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl IRect {
    const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    fn right(&self) -> i32 {
        self.x + self.w
    }
    fn bottom(&self) -> i32 {
        self.y + self.h
    }
    fn center(&self) -> (f32, f32) {
        (
            self.x as f32 + self.w as f32 * 0.5,
            self.y as f32 + self.h as f32 * 0.5,
        )
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    fn inset(&self, d: i32) -> Self {
        Self::new(self.x + d, self.y + d, self.w - d * 2, self.h - d * 2)
    }
    fn to_win(&self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.right(),
            bottom: self.bottom(),
        }
    }
}

struct SliderCtrl {
    id: SliderId,
    row: IRect,
    min: f32,
    max: f32,
    label: &'static str,
    suffix: &'static str,
    enabled: bool,
}

struct ToggleCtrl {
    id: ToggleId,
    switch: IRect,
    enabled: bool,
}

struct ButtonCtrl {
    id: ButtonId,
    rect: IRect,
    enabled: bool,
}

struct ColorCtrl {
    id: ColorId,
    rect: IRect,
}

struct PresetCtrl {
    index: usize,
    rect: IRect,
}

struct UiLayout {
    preview: IRect,
    preview_card: IRect,
    overlay_card: IRect,
    shape_card: IRect,
    color_card: IRect,
    image_card: IRect,
    sliders: Vec<SliderCtrl>,
    toggles: Vec<ToggleCtrl>,
    buttons: Vec<ButtonCtrl>,
    colors: Vec<ColorCtrl>,
    presets: Vec<PresetCtrl>,
    thumb: IRect,
}

impl UiLayout {
    fn new(cfg: &Config) -> Self {
        let preview_card = IRect::new(24, 96, 300, 356);
        let overlay_card = IRect::new(24, 468, 300, 248);
        let shape_card = IRect::new(340, 96, 556, 246);
        let color_card = IRect::new(340, 358, 556, 190);
        let image_card = IRect::new(340, 564, 556, 152);

        let mut sliders = Vec::new();
        let label_x = 358;
        let label_w = 520;
        for (idx, (id, min, max, label, suffix)) in [
            (SliderId::Size, 24.0, 240.0, "Size", " px"),
            (SliderId::Thickness, 1.0, 16.0, "Thickness", " px"),
            (SliderId::Gap, 0.0, 60.0, "Gap", " px"),
            (SliderId::Opacity, 10.0, 100.0, "Opacity", "%"),
        ]
        .into_iter()
        .enumerate()
        {
            sliders.push(SliderCtrl {
                id,
                row: IRect::new(label_x, 132 + idx as i32 * 46, label_w, 44),
                min,
                max,
                label,
                suffix,
                enabled: true,
            });
        }
        sliders.push(SliderCtrl {
            id: SliderId::OutlineWidth,
            row: IRect::new(598, 438, 280, 42),
            min: 0.0,
            max: 8.0,
            label: "Width",
            suffix: " px",
            enabled: cfg.outline,
        });
        sliders.push(SliderCtrl {
            id: SliderId::DotSize,
            row: IRect::new(520, 486, 358, 42),
            min: 2.0,
            max: 16.0,
            label: "Dot size",
            suffix: " px",
            enabled: cfg.dot,
        });

        let toggles = vec![
            ToggleCtrl {
                id: ToggleId::Outline,
                switch: IRect::new(358, 454, 40, 22),
                enabled: true,
            },
            ToggleCtrl {
                id: ToggleId::Dot,
                switch: IRect::new(358, 500, 40, 22),
                enabled: true,
            },
            ToggleCtrl {
                id: ToggleId::UseImage,
                switch: IRect::new(838, 578, 40, 22),
                enabled: cfg.image.is_some(),
            },
        ];

        let buttons = vec![
            ButtonCtrl {
                id: ButtonId::Load,
                rect: IRect::new(358, 622, 132, 34),
                enabled: true,
            },
            ButtonCtrl {
                id: ButtonId::Remove,
                rect: IRect::new(498, 622, 92, 34),
                enabled: cfg.image.is_some(),
            },
            ButtonCtrl {
                id: ButtonId::Reset,
                rect: IRect::new(598, 622, 96, 34),
                enabled: true,
            },
            ButtonCtrl {
                id: ButtonId::Overlay,
                rect: IRect::new(42, 606, 264, 42),
                enabled: true,
            },
        ];

        let colors = vec![
            ColorCtrl {
                id: ColorId::Main,
                rect: IRect::new(358, 414, 48, 30),
            },
            ColorCtrl {
                id: ColorId::Outline,
                rect: IRect::new(480, 452, 34, 26),
            },
        ];

        let mut presets = Vec::new();
        for i in 0..PRESET_COLORS.len() {
            presets.push(PresetCtrl {
                index: i,
                rect: IRect::new(516 + i as i32 * 26, 420, 18, 18),
            });
        }

        Self {
            preview: IRect::new(40, 140, 268, 268),
            preview_card,
            overlay_card,
            shape_card,
            color_card,
            image_card,
            sliders,
            toggles,
            buttons,
            colors,
            presets,
            thumb: IRect::new(812, 614, 66, 66),
        }
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<Hit> {
        for p in &self.presets {
            if p.rect.contains(x, y) {
                return Some(Hit::Preset(p.index));
            }
        }
        for c in &self.colors {
            if c.rect.contains(x, y) {
                return Some(Hit::Color(c.id));
            }
        }
        for b in &self.buttons {
            if b.enabled && b.rect.contains(x, y) {
                return Some(Hit::Button(b.id));
            }
        }
        for t in &self.toggles {
            if t.enabled && t.switch.contains(x, y) {
                return Some(Hit::Toggle(t.id));
            }
        }
        for s in &self.sliders {
            if s.enabled && s.row.contains(x, y) {
                return Some(Hit::Slider(s.id));
            }
        }
        None
    }

    fn slider(&self, id: SliderId) -> Option<&SliderCtrl> {
        self.sliders.iter().find(|s| s.id == id)
    }
}

struct TextFonts {
    title: HFONT,
    subtitle: HFONT,
    section: HFONT,
    label: HFONT,
    value: HFONT,
    button: HFONT,
    mono: HFONT,
    badge: HFONT,
}

impl TextFonts {
    fn new(dc: HDC) -> Self {
        let _ = dc;
        let fonts = Self {
            title: make_font(27, 600, "Segoe UI"),
            subtitle: make_font(13, 400, "Segoe UI"),
            section: make_font(11, 600, "Segoe UI"),
            label: make_font(12, 400, "Segoe UI"),
            value: make_font(12, 600, "Segoe UI"),
            button: make_font(13, 600, "Segoe UI"),
            mono: make_font(12, 400, "Consolas"),
            badge: make_font(10, 600, "Segoe UI"),
        };
        fonts
    }

    fn get(&self, kind: FontKind) -> HFONT {
        match kind {
            FontKind::Title => self.title,
            FontKind::Subtitle => self.subtitle,
            FontKind::Section => self.section,
            FontKind::Label => self.label,
            FontKind::Value => self.value,
            FontKind::Button => self.button,
            FontKind::Mono => self.mono,
            FontKind::Badge => self.badge,
        }
    }
}

impl Drop for TextFonts {
    fn drop(&mut self) {
        unsafe {
            for font in [
                self.title,
                self.subtitle,
                self.section,
                self.label,
                self.value,
                self.button,
                self.mono,
                self.badge,
            ] {
                if !font.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(font.0));
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum FontKind {
    Title,
    Subtitle,
    Section,
    Label,
    Value,
    Button,
    Mono,
    Badge,
}

fn make_font(size: i32, weight: i32, face: &str) -> HFONT {
    let mut name: Vec<u16> = face.encode_utf16().collect();
    name.push(0);
    unsafe {
        CreateFontW(
            -size,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_TT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
            PCWSTR(name.as_ptr()),
        )
    }
}

struct Canvas {
    dc: HDC,
    bmp: windows::Win32::Graphics::Gdi::HBITMAP,
    old: HGDIOBJ,
    bits: *mut c_void,
    w: i32,
    h: i32,
}

impl Canvas {
    fn empty() -> Self {
        Self {
            dc: HDC::default(),
            bmp: windows::Win32::Graphics::Gdi::HBITMAP::default(),
            old: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
            w: 0,
            h: 0,
        }
    }

    fn ensure(&mut self, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        if self.dc.0.is_null() || self.w != w || self.h != h {
            self.release();
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen = unsafe { GetDC(None) };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = unsafe { CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) };
            unsafe {
                let _ = ReleaseDC(None, screen);
            }
            let bmp = match bmp {
                Ok(bmp) if !bmp.0.is_null() => bmp,
                _ => return false,
            };
            let dc = unsafe { CreateCompatibleDC(None) };
            if dc.0.is_null() || bits.is_null() {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(bmp.0));
                    let _ = DeleteDC(dc);
                }
                return false;
            }
            let old = unsafe { SelectObject(dc, HGDIOBJ(bmp.0)) };
            self.dc = dc;
            self.bmp = bmp;
            self.old = old;
            self.bits = bits;
            self.w = w;
            self.h = h;
        }
        true
    }

    fn release(&mut self) {
        unsafe {
            if !self.dc.0.is_null() {
                if !self.old.0.is_null() {
                    SelectObject(self.dc, self.old);
                }
                if !self.bmp.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.bmp.0));
                }
                let _ = DeleteDC(self.dc);
            }
        }
        self.dc = HDC::default();
        self.bmp = windows::Win32::Graphics::Gdi::HBITMAP::default();
        self.old = HGDIOBJ::default();
        self.bits = std::ptr::null_mut();
        self.w = 0;
        self.h = 0;
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u32, (self.w * self.h) as usize) }
    }

    fn clear(&mut self, color: [u8; 3]) {
        let value = rgb_value(color);
        self.pixels().fill(value);
    }

    fn fill_gradient(&mut self, top: [u8; 3], bottom: [u8; 3], height: i32) {
        let w = self.w.max(0) as usize;
        let h = self.h.max(0) as usize;
        let height = height.max(0) as usize;
        let pixels = self.pixels();
        for y in 0..h.min(height) {
            let t = if height <= 1 {
                0.0
            } else {
                y as f32 / (height - 1) as f32
            };
            let color = rgb_value([
                lerp_u8(top[0], bottom[0], t),
                lerp_u8(top[1], bottom[1], t),
                lerp_u8(top[2], bottom[2], t),
            ]);
            for x in 0..w {
                pixels[y * w + x] = color;
            }
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: [u8; 3], alpha: f32) {
        if alpha <= 0.0 || x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let idx = (y as usize * self.w as usize) + x as usize;
        let pixels = self.pixels();
        let dst = pixels[idx];
        let dr = ((dst >> 16) & 0xff) as f32;
        let dg = ((dst >> 8) & 0xff) as f32;
        let db = (dst & 0xff) as f32;
        let r = color[0] as f32 * a + dr * (1.0 - a);
        let g = color[1] as f32 * a + dg * (1.0 - a);
        let b = color[2] as f32 * a + db * (1.0 - a);
        pixels[idx] = ((r.round() as u32) << 16) | ((g.round() as u32) << 8) | (b.round() as u32);
    }

    fn fill_round_rect(&mut self, rect: IRect, radius: i32, color: [u8; 3], alpha: f32) {
        let min_x = rect.x.max(0);
        let min_y = rect.y.max(0);
        let max_x = rect.right().min(self.w);
        let max_y = rect.bottom().min(self.h);
        if min_x >= max_x || min_y >= max_y {
            return;
        }
        for y in min_y..max_y {
            for x in min_x..max_x {
                let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, color, cov * alpha);
                }
            }
        }
    }

    fn stroke_round_rect(
        &mut self,
        rect: IRect,
        radius: i32,
        color: [u8; 3],
        alpha: f32,
        width: f32,
    ) {
        let min_x = (rect.x - 2).max(0);
        let min_y = (rect.y - 2).max(0);
        let max_x = (rect.right() + 2).min(self.w);
        let max_y = (rect.bottom() + 2).min(self.h);
        for y in min_y..max_y {
            for x in min_x..max_x {
                let d = sd_round_rect(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
                let cov = (0.5 - (d.abs() - width * 0.5)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, color, cov * alpha);
                }
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: [u8; 3], alpha: f32) {
        let min_x = (cx - radius - 2.0).floor() as i32;
        let max_x = (cx + radius + 2.0).ceil() as i32;
        let min_y = (cy - radius - 2.0).floor() as i32;
        let max_y = (cy + radius + 2.0).ceil() as i32;
        for y in min_y.max(0)..max_y.min(self.h) {
            for x in min_x.max(0)..max_x.min(self.w) {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt() - radius;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, color, cov * alpha);
                }
            }
        }
    }

    fn stroke_circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: [u8; 3],
        alpha: f32,
        width: f32,
    ) {
        let min_x = (cx - radius - 2.0).floor() as i32;
        let max_x = (cx + radius + 2.0).ceil() as i32;
        let min_y = (cy - radius - 2.0).floor() as i32;
        let max_y = (cy + radius + 2.0).ceil() as i32;
        for y in min_y.max(0)..max_y.min(self.h) {
            for x in min_x.max(0)..max_x.min(self.w) {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt() - radius;
                let cov = (0.5 - (d.abs() - width * 0.5)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, color, cov * alpha);
                }
            }
        }
    }

    fn blit_preview(&mut self, rect: IRect, pixels: &[u8]) {
        if rect.w <= 0 || rect.h <= 0 {
            return;
        }
        for y in 0..rect.h {
            for x in 0..rect.w {
                let d = sd_round_rect(
                    rect.x as f32 + x as f32 + 0.5,
                    rect.y as f32 + y as f32 + 0.5,
                    rect,
                    10,
                );
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let i = (y as usize * rect.w as usize + x as usize) * 4;
                if i + 3 >= pixels.len() {
                    break;
                }
                let b = pixels[i] as f32 / 255.0;
                let g = pixels[i + 1] as f32 / 255.0;
                let r = pixels[i + 2] as f32 / 255.0;
                let dx = rect.x + x;
                let dy = rect.y + y;
                if dx < 0 || dy < 0 || dx >= self.w || dy >= self.h {
                    continue;
                }
                let idx = dy as usize * self.w as usize + dx as usize;
                let dst = self.pixels()[idx];
                let dr = ((dst >> 16) & 0xff) as f32 / 255.0;
                let dg = ((dst >> 8) & 0xff) as f32 / 255.0;
                let db = (dst & 0xff) as f32 / 255.0;
                let out_r = r * cov + dr * (1.0 - cov);
                let out_g = g * cov + dg * (1.0 - cov);
                let out_b = b * cov + db * (1.0 - cov);
                self.pixels()[idx] = ((out_r * 255.0).round() as u32) << 16
                    | ((out_g * 255.0).round() as u32) << 8
                    | (out_b * 255.0).round() as u32;
            }
        }
    }

    fn blit_thumbnail(&mut self, rect: IRect, image: Option<&crate::config::ImageData>) {
        if let Some(image) = image {
            let scale = (rect.w as f32 / image.width as f32)
                .min(rect.h as f32 / image.height as f32)
                .min(1.0);
            let dw = (image.width as f32 * scale).max(1.0);
            let dh = (image.height as f32 * scale).max(1.0);
            let ox = rect.x as f32 + (rect.w as f32 - dw) * 0.5;
            let oy = rect.y as f32 + (rect.h as f32 - dh) * 0.5;
            for y in 0..dh as i32 {
                for x in 0..dw as i32 {
                    let sx = (x as f32 + 0.5) / dw * image.width as f32 - 0.5;
                    let sy = (y as f32 + 0.5) / dh * image.height as f32 - 0.5;
                    let [r, g, b, a] = sample_rgba(image, sx, sy);
                    let d = sd_round_rect(
                        ox + x as f32 + 0.5,
                        oy + y as f32 + 0.5,
                        IRect::new(
                            ox.round() as i32,
                            oy.round() as i32,
                            dw.round() as i32,
                            dh.round() as i32,
                        ),
                        6,
                    );
                    let clip = (0.5 - d).clamp(0.0, 1.0);
                    if clip > 0.0 && a > 0.0 {
                        self.blend(
                            ox as i32 + x,
                            oy as i32 + y,
                            [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8],
                            a * clip,
                        );
                    }
                }
            }
        }
    }

    fn present(&self, hdc: HDC) {
        if !self.dc.0.is_null() && !hdc.0.is_null() {
            unsafe {
                let _ = BitBlt(hdc, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY);
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.release();
    }
}

fn sd_round_rect(px: f32, py: f32, rect: IRect, radius: i32) -> f32 {
    let hw = rect.w as f32 * 0.5;
    let hh = rect.h as f32 * 0.5;
    let cx = rect.x as f32 + hw;
    let cy = rect.y as f32 + hh;
    let r = radius.max(0) as f32;
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    let outside = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

fn sample_rgba(image: &crate::config::ImageData, x: f32, y: f32) -> [f32; 4] {
    let iw = image.width as i32;
    let ih = image.height as i32;
    let x = x.clamp(0.0, (iw - 1) as f32);
    let y = y.clamp(0.0, (ih - 1) as f32);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let x1 = (x0 + 1).min(iw - 1);
    let y1 = (y0 + 1).min(ih - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let p00 = image_pixel(image, x0, y0);
    let p10 = image_pixel(image, x1, y0);
    let p01 = image_pixel(image, x0, y1);
    let p11 = image_pixel(image, x1, y1);
    let mut out = [0.0f32; 4];
    for c in 0..4 {
        let top = p00[c] * (1.0 - fx) + p10[c] * fx;
        let bottom = p01[c] * (1.0 - fx) + p11[c] * fx;
        out[c] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

fn image_pixel(image: &crate::config::ImageData, x: i32, y: i32) -> [f32; 4] {
    let i = ((y as u32 * image.width + x as u32) * 4) as usize;
    [
        image.pixels[i] as f32 / 255.0,
        image.pixels[i + 1] as f32 / 255.0,
        image.pixels[i + 2] as f32 / 255.0,
        image.pixels[i + 3] as f32 / 255.0,
    ]
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 * (1.0 - t) + b as f32 * t).round() as u8
}

fn rgb_value(color: [u8; 3]) -> u32 {
    ((color[0] as u32) << 16) | ((color[1] as u32) << 8) | color[2] as u32
}

fn color_ref(color: [u8; 3]) -> COLORREF {
    COLORREF(color[0] as u32 | ((color[1] as u32) << 8) | ((color[2] as u32) << 16))
}

fn load_app_icon() -> HICON {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("crosshair.ico"));
            candidates.push(dir.join("assets").join("crosshair.ico"));
        }
    }
    candidates.push(PathBuf::from("assets").join("crosshair.ico"));
    for path in candidates {
        if !path.is_file() {
            continue;
        }
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        if let Ok(handle) = unsafe {
            LoadImageW(
                None,
                PCWSTR(wide.as_ptr()),
                IMAGE_ICON,
                0,
                0,
                LR_LOADFROMFILE | LR_DEFAULTSIZE,
            )
        } {
            return HICON(handle.0);
        }
    }
    HICON::default()
}

fn draw_text(
    dc: HDC,
    fonts: &TextFonts,
    font: FontKind,
    text: &str,
    rect: IRect,
    color: [u8; 3],
    flags: DRAW_TEXT_FORMAT,
) {
    if text.is_empty() || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return;
    }
    let rc = rect.to_win();
    unsafe {
        SelectObject(dc, fonts.get(font));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, color_ref(color));
        draw_text_raw(dc, &mut wide, rc, flags);
    }
}

fn draw_text_raw(dc: HDC, wide: &mut [u16], mut rect: RECT, flags: DRAW_TEXT_FORMAT) -> i32 {
    unsafe {
        windows::Win32::Graphics::Gdi::DrawTextW(
            dc,
            wide,
            &mut rect,
            flags | windows::Win32::Graphics::Gdi::DT_NOPREFIX,
        )
    }
}

fn text_left(
    dc: HDC,
    fonts: &TextFonts,
    font: FontKind,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: [u8; 3],
) {
    draw_text(
        dc,
        fonts,
        font,
        text,
        IRect::new(x, y, w, h),
        color,
        windows::Win32::Graphics::Gdi::DT_LEFT
            | windows::Win32::Graphics::Gdi::DT_VCENTER
            | windows::Win32::Graphics::Gdi::DT_SINGLELINE,
    );
}

fn text_right(
    dc: HDC,
    fonts: &TextFonts,
    font: FontKind,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: [u8; 3],
) {
    draw_text(
        dc,
        fonts,
        font,
        text,
        IRect::new(x, y, w, h),
        color,
        windows::Win32::Graphics::Gdi::DT_RIGHT
            | windows::Win32::Graphics::Gdi::DT_VCENTER
            | windows::Win32::Graphics::Gdi::DT_SINGLELINE,
    );
}

fn text_center(
    dc: HDC,
    fonts: &TextFonts,
    font: FontKind,
    text: &str,
    rect: IRect,
    color: [u8; 3],
) {
    draw_text(
        dc,
        fonts,
        font,
        text,
        rect,
        color,
        windows::Win32::Graphics::Gdi::DT_CENTER
            | windows::Win32::Graphics::Gdi::DT_VCENTER
            | windows::Win32::Graphics::Gdi::DT_SINGLELINE,
    );
}

fn card(canvas: &mut Canvas, rect: IRect) {
    canvas.fill_round_rect(
        IRect::new(rect.x + 1, rect.y + 4, rect.w, rect.h),
        14,
        [0, 0, 0],
        0.30,
    );
    canvas.fill_round_rect(rect, 12, CARD, 1.0);
    canvas.stroke_round_rect(rect, 12, BORDER, 0.85, 1.0);
    canvas.fill_round_rect(
        IRect::new(rect.x + 14, rect.y + 1, rect.w - 28, 1),
        0,
        [45, 59, 73],
        0.35,
    );
}

fn draw_toggle(canvas: &mut Canvas, rect: IRect, on: bool, enabled: bool, hovered: bool) {
    let bg = if !enabled {
        [31, 40, 49]
    } else if on {
        ACCENT
    } else {
        [39, 51, 63]
    };
    canvas.fill_round_rect(rect, rect.h / 2, bg, 1.0);
    if hovered && enabled {
        canvas.stroke_round_rect(rect, rect.h / 2, [255, 255, 255], 0.25, 1.0);
    }
    let knob = (rect.h - 6) as f32;
    let kx = if on {
        rect.right() as f32 - 3.0 - knob * 0.5
    } else {
        rect.x as f32 + 3.0 + knob * 0.5
    };
    let ky = rect.y as f32 + rect.h as f32 * 0.5;
    canvas.fill_circle(kx, ky, knob * 0.5 + 1.0, [0, 0, 0], 0.25);
    canvas.fill_circle(
        kx,
        ky,
        knob * 0.5,
        if on { [250, 255, 252] } else { [176, 188, 199] },
        1.0,
    );
}

fn draw_button(
    canvas: &mut Canvas,
    rect: IRect,
    label: &str,
    style: ButtonStyle,
    enabled: bool,
    hovered: bool,
    dc: HDC,
    fonts: &TextFonts,
) {
    let (fill, border, text_color) = match (style, enabled) {
        (ButtonStyle::Primary, true) => (
            if hovered { [84, 255, 176] } else { ACCENT },
            ACCENT,
            ACCENT_DARK,
        ),
        (ButtonStyle::Secondary, true) => (
            if hovered { [34, 45, 57] } else { [24, 33, 43] },
            if hovered { [58, 76, 92] } else { BORDER },
            TEXT,
        ),
        (ButtonStyle::Ghost, true) => (
            if hovered { [26, 35, 44] } else { [20, 27, 35] },
            if hovered { [48, 64, 79] } else { BORDER_SOFT },
            MUTED,
        ),
        (_, false) => ([25, 32, 40], [39, 49, 60], [83, 94, 106]),
    };
    canvas.fill_round_rect(rect, 8, fill, 1.0);
    canvas.stroke_round_rect(rect, 8, border, if enabled { 0.9 } else { 0.5 }, 1.0);
    if enabled && hovered {
        canvas.fill_round_rect(
            IRect::new(rect.x + 10, rect.y + 1, rect.w - 20, 1),
            0,
            [255, 255, 255],
            0.18,
        );
    }
    text_center(dc, fonts, FontKind::Button, label, rect, text_color);
}

#[derive(Clone, Copy)]
enum ButtonStyle {
    Primary,
    Secondary,
    Ghost,
}

fn draw_slider(
    canvas: &mut Canvas,
    dc: HDC,
    fonts: &TextFonts,
    ctrl: &SliderCtrl,
    value: f32,
    hovered: bool,
) {
    let enabled = ctrl.enabled;
    let x = ctrl.row.x;
    let y = ctrl.row.y;
    let w = ctrl.row.w;
    let track_y = y + 29;
    let label_color = if enabled { MUTED } else { [80, 92, 104] };
    let value_color = if enabled { TEXT } else { [83, 95, 107] };
    text_left(
        dc,
        fonts,
        FontKind::Label,
        ctrl.label,
        x,
        y + 2,
        w - 100,
        18,
        label_color,
    );
    let value_text = if ctrl.id == SliderId::OutlineWidth && !enabled {
        "Off".to_string()
    } else {
        format!("{}{}", value.round() as i32, ctrl.suffix)
    };
    text_right(
        dc,
        fonts,
        FontKind::Value,
        &value_text,
        x + w - 100,
        y + 2,
        100,
        18,
        value_color,
    );

    let bg = if enabled { TRACK } else { [31, 40, 49] };
    canvas.fill_round_rect(IRect::new(x, track_y - 2, w, 4), 2, bg, 1.0);
    let t = ((value - ctrl.min) / (ctrl.max - ctrl.min)).clamp(0.0, 1.0);
    let kx = x as f32 + w as f32 * t;
    if enabled {
        canvas.fill_round_rect(
            IRect::new(x, track_y - 2, (kx - x as f32).max(0.0) as i32, 4),
            2,
            ACCENT,
            0.9,
        );
        if hovered {
            canvas.fill_circle(kx, track_y as f32, 11.0, ACCENT, 0.12);
        }
        canvas.fill_circle(kx, track_y as f32 + 1.0, 8.0, [0, 0, 0], 0.35);
        canvas.fill_circle(kx, track_y as f32, 7.0, ACCENT, 1.0);
        canvas.fill_circle(kx, track_y as f32, 3.0, [7, 24, 16], 1.0);
    } else {
        canvas.fill_circle(kx, track_y as f32, 6.0, [54, 65, 76], 1.0);
        canvas.fill_circle(kx, track_y as f32, 3.0, [30, 39, 48], 1.0);
    }
}

fn draw_color_swatch(canvas: &mut Canvas, rect: IRect, color: [u8; 3], hovered: bool) {
    canvas.fill_round_rect(rect, 7, color, 1.0);
    let border = if hovered {
        [220, 235, 225]
    } else {
        [52, 67, 82]
    };
    canvas.stroke_round_rect(rect, 7, border, if hovered { 0.95 } else { 0.8 }, 1.0);
    let luma = 0.299 * color[0] as f32 + 0.587 * color[1] as f32 + 0.114 * color[2] as f32;
    if luma < 38.0 {
        canvas.stroke_round_rect(rect.inset(1), 6, [80, 96, 110], 0.7, 1.0);
    }
}

fn draw_preset(canvas: &mut Canvas, rect: IRect, color: [u8; 3], selected: bool, hovered: bool) {
    let (cx, cy) = rect.center();
    if selected || hovered {
        canvas.fill_circle(
            cx,
            cy,
            10.0,
            if selected { ACCENT } else { [210, 222, 233] },
            0.9,
        );
        canvas.fill_circle(cx, cy, 8.0, CARD, 1.0);
    }
    canvas.fill_circle(cx, cy, 7.0, color, 1.0);
    canvas.stroke_circle(cx, cy, 7.5, [0, 0, 0], 0.25, 1.0);
}

fn draw_logo(canvas: &mut Canvas) {
    let rect = IRect::new(24, 20, 44, 44);
    canvas.fill_round_rect(rect, 12, [17, 38, 28], 1.0);
    canvas.stroke_round_rect(rect, 12, [44, 104, 73], 0.9, 1.0);
    canvas.stroke_circle(46.0, 42.0, 12.0, ACCENT, 0.28, 1.0);
    canvas.fill_round_rect(IRect::new(34, 41, 9, 2), 1, ACCENT, 1.0);
    canvas.fill_round_rect(IRect::new(49, 41, 9, 2), 1, ACCENT, 1.0);
    canvas.fill_round_rect(IRect::new(45, 30, 2, 9), 1, ACCENT, 1.0);
    canvas.fill_round_rect(IRect::new(45, 45, 2, 9), 1, ACCENT, 1.0);
    canvas.fill_circle(46.0, 42.0, 2.4, ACCENT, 1.0);
}

fn draw_hotkey_caps(
    canvas: &mut Canvas,
    dc: HDC,
    fonts: &TextFonts,
    hotkey: &str,
    x: i32,
    y: i32,
) -> i32 {
    let mut cx = x;
    let parts: Vec<&str> = hotkey
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return cx;
    }
    for (i, part) in parts.iter().enumerate() {
        let w = if part.len() <= 1 {
            28
        } else if part.len() <= 4 {
            46
        } else {
            56
        };
        let rect = IRect::new(cx, y, w, 26);
        canvas.fill_round_rect(rect, 6, [25, 34, 43], 1.0);
        canvas.stroke_round_rect(rect, 6, [54, 70, 85], 0.95, 1.0);
        canvas.fill_round_rect(
            IRect::new(rect.x + 5, rect.bottom() - 2, rect.w - 10, 1),
            0,
            [0, 0, 0],
            0.35,
        );
        text_center(dc, fonts, FontKind::Badge, part, rect, [216, 226, 235]);
        cx += w;
        if i + 1 < parts.len() {
            text_center(
                dc,
                fonts,
                FontKind::Badge,
                "+",
                IRect::new(cx, y, 14, 26),
                DIM,
            );
            cx += 14;
        }
    }
    cx
}

struct SettingsApp {
    hwnd: HWND,
    shared: Arc<Shared>,
    config: Config,
    overlay_hwnd: isize,
    hotkey: String,
    hotkey_ok: bool,
    visible: bool,
    canvas: Canvas,
    fonts: TextFonts,
    cust_colors: [COLORREF; 16],
    hover: Option<Hit>,
    drag: Option<SliderId>,
    tracking_leave: bool,
    outer_w: i32,
    outer_h: i32,
    status_error: Option<String>,
    shutting_down: bool,
}

impl SettingsApp {
    fn new(
        shared: Arc<Shared>,
        config: Config,
        ready: &OverlayReady,
        initial_error: Option<String>,
    ) -> Self {
        let screen = unsafe { GetDC(None) };
        let fonts = TextFonts::new(screen);
        unsafe {
            let _ = ReleaseDC(None, screen);
        }
        let mut cust_colors = [COLORREF(0); 16];
        for (i, color) in PRESET_COLORS.iter().enumerate() {
            cust_colors[i] = color_ref(*color);
        }
        let mut status_error = ready.error.clone().or(initial_error);
        if ready.hwnd == 0 && status_error.is_none() {
            status_error = Some("Overlay window could not be created.".into());
        }
        Self {
            hwnd: HWND::default(),
            shared,
            config,
            overlay_hwnd: ready.hwnd,
            hotkey: ready.hotkey.clone(),
            hotkey_ok: ready.hotkey_ok,
            visible: true,
            canvas: Canvas::empty(),
            fonts,
            cust_colors,
            hover: None,
            drag: None,
            tracking_leave: false,
            outer_w: CLIENT_W,
            outer_h: CLIENT_H,
            status_error,
            shutting_down: false,
        }
    }

    fn commit(&mut self) {
        self.config.normalize();
        self.shared.set_config(self.config.clone());
        let overlay = self
            .shared
            .overlay_hwnd
            .load(std::sync::atomic::Ordering::Relaxed);
        if overlay != 0 {
            unsafe {
                let _ = PostMessageW(HWND(overlay as _), WM_APP_CONFIG, WPARAM(0), LPARAM(0));
            }
        }
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn paint(&mut self, hdc: HDC) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if !self.canvas.ensure(w, h) {
            return;
        }
        let draw_dc = self.canvas.dc;
        let cfg = self.config.clone();
        let layout = UiLayout::new(&cfg);
        let hover = self.hover;
        self.visible = self.shared.is_visible();
        self.hotkey = self.shared.hotkey();
        self.hotkey_ok = self
            .shared
            .hotkey_ok
            .load(std::sync::atomic::Ordering::Relaxed);

        self.canvas.clear(BG_BOTTOM);
        self.canvas.fill_gradient(BG_TOP, BG_BOTTOM, 190);
        self.canvas
            .fill_round_rect(IRect::new(0, 0, w, 3), 0, ACCENT, 0.32);
        draw_logo(&mut self.canvas);
        let pill = IRect::new(644, 24, 252, 40);
        self.canvas.fill_round_rect(pill, 10, [16, 23, 31], 1.0);
        self.canvas
            .stroke_round_rect(pill, 10, [37, 50, 63], 0.9, 1.0);
        self.canvas.fill_circle(660.0, 44.0, 4.0, ACCENT, 1.0);
        self.canvas.fill_circle(660.0, 44.0, 7.0, ACCENT, 0.14);
        card(&mut self.canvas, layout.preview_card);
        card(&mut self.canvas, layout.overlay_card);
        card(&mut self.canvas, layout.shape_card);
        card(&mut self.canvas, layout.color_card);
        card(&mut self.canvas, layout.image_card);

        // Preview.
        let preview_pixels = render::render(
            &cfg,
            layout.preview.w.max(1) as usize,
            layout.preview.h.max(1) as usize,
            Backdrop::PreviewChecker,
        );
        self.canvas.blit_preview(layout.preview, &preview_pixels);
        self.canvas
            .stroke_round_rect(layout.preview, 10, [43, 58, 72], 0.95, 1.0);
        self.canvas.fill_round_rect(
            IRect::new(layout.preview.x + 12, layout.preview.y + 12, 6, 6),
            3,
            ACCENT,
            0.5,
        );
        self.canvas
            .fill_round_rect(IRect::new(288, 108, 30, 20), 6, [25, 35, 44], 1.0);
        self.canvas
            .stroke_round_rect(IRect::new(288, 108, 30, 20), 6, [49, 65, 79], 0.9, 1.0);
        let status_color = if self.visible { ACCENT } else { WARN };
        self.canvas
            .fill_circle(224.0, 492.0, 4.0, status_color, 1.0);
        self.canvas
            .fill_circle(224.0, 492.0, 7.0, status_color, 0.13);

        // Sliders.
        for s in &layout.sliders {
            let value = slider_value(&cfg, s.id);
            draw_slider(
                &mut self.canvas,
                draw_dc,
                &self.fonts,
                s,
                value,
                matches!(hover, Some(Hit::Slider(id)) if id == s.id),
            );
        }

        // Toggles.
        for t in &layout.toggles {
            let on = match t.id {
                ToggleId::Dot => cfg.dot,
                ToggleId::Outline => cfg.outline,
                ToggleId::UseImage => cfg.use_image,
            };
            draw_toggle(
                &mut self.canvas,
                t.switch,
                on,
                t.enabled,
                matches!(hover, Some(Hit::Toggle(id)) if id == t.id),
            );
        }

        // Colors.
        for c in &layout.colors {
            let color = match c.id {
                ColorId::Main => cfg.color,
                ColorId::Outline => cfg.outline_color,
            };
            draw_color_swatch(
                &mut self.canvas,
                c.rect,
                color,
                matches!(hover, Some(Hit::Color(id)) if id == c.id),
            );
        }
        for p in &layout.presets {
            let color = PRESET_COLORS[p.index];
            draw_preset(
                &mut self.canvas,
                p.rect,
                color,
                color == cfg.color,
                matches!(hover, Some(Hit::Preset(i)) if i == p.index),
            );
        }

        // Buttons.
        for b in &layout.buttons {
            let hovered = matches!(hover, Some(Hit::Button(id)) if id == b.id);
            match b.id {
                ButtonId::Load => draw_button(
                    &mut self.canvas,
                    b.rect,
                    "Load PNG...",
                    ButtonStyle::Primary,
                    b.enabled,
                    hovered,
                    draw_dc,
                    &self.fonts,
                ),
                ButtonId::Remove => draw_button(
                    &mut self.canvas,
                    b.rect,
                    "Remove",
                    ButtonStyle::Secondary,
                    b.enabled,
                    hovered,
                    draw_dc,
                    &self.fonts,
                ),
                ButtonId::Reset => draw_button(
                    &mut self.canvas,
                    b.rect,
                    "Reset",
                    ButtonStyle::Ghost,
                    b.enabled,
                    hovered,
                    draw_dc,
                    &self.fonts,
                ),
                ButtonId::Overlay => {
                    let label = if self.visible {
                        "Hide overlay"
                    } else {
                        "Show overlay"
                    };
                    let style = if self.visible {
                        ButtonStyle::Secondary
                    } else {
                        ButtonStyle::Primary
                    };
                    draw_button(
                        &mut self.canvas,
                        b.rect,
                        label,
                        style,
                        b.enabled,
                        hovered,
                        draw_dc,
                        &self.fonts,
                    );
                }
            }
        }

        // Hotkey key caps.
        if self.hotkey_ok {
            draw_hotkey_caps(
                &mut self.canvas,
                draw_dc,
                &self.fonts,
                &self.hotkey,
                42,
                560,
            );
        }

        // Thumbnail.
        self.canvas
            .fill_round_rect(layout.thumb, 8, [10, 15, 20], 1.0);
        if let Some(image) = cfg.image.as_deref() {
            self.canvas.blit_thumbnail(layout.thumb, Some(image));
        }
        self.canvas
            .stroke_round_rect(layout.thumb, 8, [44, 59, 73], 0.9, 1.0);

        self.draw_texts(draw_dc, &layout, &cfg);
        self.canvas.present(hdc);
        // Keep the settings window above the always-on-top overlay while it is open.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn draw_texts(&self, dc: HDC, layout: &UiLayout, cfg: &Config) {
        // Header.
        text_left(
            dc,
            &self.fonts,
            FontKind::Title,
            "Crosshair Lite",
            82,
            14,
            430,
            38,
            TEXT,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Subtitle,
            "A free, lightweight custom crosshair overlay",
            83,
            50,
            480,
            20,
            MUTED,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Badge,
            "GLOBAL HOTKEY",
            668,
            29,
            170,
            14,
            MUTED,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Value,
            if self.hotkey_ok {
                self.hotkey.as_str()
            } else {
                "Unavailable"
            },
            668,
            43,
            190,
            18,
            if self.hotkey_ok { TEXT } else { DANGER },
        );
        if self.hotkey_ok {
            text_right(
                dc,
                &self.fonts,
                FontKind::Badge,
                "hide / show",
                800,
                33,
                84,
                16,
                DIM,
            );
        }

        // Preview card.
        text_left(
            dc,
            &self.fonts,
            FontKind::Section,
            "LIVE PREVIEW",
            layout.preview_card.x + 18,
            layout.preview_card.y + 14,
            160,
            18,
            MUTED,
        );
        self.badge(dc, "1:1", IRect::new(288, 108, 30, 20));
        text_left(
            dc,
            &self.fonts,
            FontKind::Label,
            &format!(
                "Centered on {} x {} display",
                self.shared
                    .screen_w
                    .load(std::sync::atomic::Ordering::Relaxed),
                self.shared
                    .screen_h
                    .load(std::sync::atomic::Ordering::Relaxed)
            ),
            layout.preview_card.x + 18,
            418,
            268,
            20,
            DIM,
        );

        // Shape card.
        text_left(
            dc,
            &self.fonts,
            FontKind::Section,
            "CROSSHAIR",
            layout.shape_card.x + 18,
            layout.shape_card.y + 14,
            180,
            18,
            MUTED,
        );
        text_right(
            dc,
            &self.fonts,
            FontKind::Badge,
            if cfg.use_image { "PNG" } else { "VECTOR" },
            720,
            layout.shape_card.y + 15,
            156,
            16,
            if cfg.use_image {
                [90, 128, 112]
            } else {
                [90, 112, 100]
            },
        );

        // Color card.
        text_left(
            dc,
            &self.fonts,
            FontKind::Section,
            "COLOR & OUTLINE",
            layout.color_card.x + 18,
            layout.color_card.y + 14,
            220,
            18,
            MUTED,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Badge,
            "CROSSHAIR COLOR",
            358,
            394,
            160,
            14,
            DIM,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Mono,
            &cfg.color_hex(),
            414,
            417,
            84,
            24,
            TEXT,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Label,
            "Outline",
            406,
            452,
            74,
            24,
            TEXT,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Mono,
            &cfg.outline_hex(),
            518,
            453,
            76,
            22,
            MUTED,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Label,
            "Center dot",
            406,
            498,
            100,
            24,
            TEXT,
        );

        // Image card.
        text_left(
            dc,
            &self.fonts,
            FontKind::Section,
            "CUSTOM PNG",
            layout.image_card.x + 18,
            layout.image_card.y + 14,
            160,
            18,
            MUTED,
        );
        text_right(
            dc,
            &self.fonts,
            FontKind::Label,
            "Use PNG",
            740,
            580,
            92,
            20,
            if cfg.image.is_some() { TEXT } else { DIM },
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Label,
            "Drop a PNG here or browse. Transparency is supported.",
            layout.image_card.x + 18,
            layout.image_card.y + 36,
            430,
            18,
            DIM,
        );
        let info_rect = IRect::new(358, 668, 438, 20);
        if let Some(error) = &self.status_error {
            draw_text(
                dc,
                &self.fonts,
                FontKind::Label,
                error,
                info_rect,
                DANGER,
                windows::Win32::Graphics::Gdi::DT_LEFT
                    | windows::Win32::Graphics::Gdi::DT_VCENTER
                    | windows::Win32::Graphics::Gdi::DT_SINGLELINE
                    | windows::Win32::Graphics::Gdi::DT_END_ELLIPSIS,
            );
        } else if let Some((w, h)) = cfg.image_dimensions() {
            let text = format!(
                "{}  |  {} x {}  |  {}",
                cfg.image_file_name(),
                w,
                h,
                if cfg.use_image { "active" } else { "loaded" }
            );
            draw_text(
                dc,
                &self.fonts,
                FontKind::Label,
                &text,
                info_rect,
                MUTED,
                windows::Win32::Graphics::Gdi::DT_LEFT
                    | windows::Win32::Graphics::Gdi::DT_VCENTER
                    | windows::Win32::Graphics::Gdi::DT_SINGLELINE
                    | windows::Win32::Graphics::Gdi::DT_END_ELLIPSIS,
            );
        } else {
            text_left(
                dc,
                &self.fonts,
                FontKind::Label,
                "No custom image loaded.",
                358,
                668,
                438,
                20,
                DIM,
            );
        }

        // Overlay card.
        text_left(
            dc,
            &self.fonts,
            FontKind::Section,
            "OVERLAY",
            layout.overlay_card.x + 18,
            layout.overlay_card.y + 14,
            120,
            18,
            MUTED,
        );
        let status = if self.visible { "VISIBLE" } else { "HIDDEN" };
        let status_color = if self.visible { ACCENT } else { WARN };
        text_right(
            dc,
            &self.fonts,
            FontKind::Badge,
            status,
            232,
            484,
            66,
            16,
            status_color,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Label,
            "Transparent, borderless and always on top.",
            42,
            514,
            264,
            20,
            MUTED,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Badge,
            "GLOBAL HOTKEY",
            42,
            540,
            180,
            14,
            DIM,
        );
        if self.hotkey_ok {
            text_left(
                dc,
                &self.fonts,
                FontKind::Badge,
                "hide / show",
                208,
                560,
                96,
                26,
                DIM,
            );
        } else {
            text_left(
                dc,
                &self.fonts,
                FontKind::Label,
                "Hotkey unavailable",
                42,
                562,
                220,
                24,
                DANGER,
            );
        }
        text_left(
            dc,
            &self.fonts,
            FontKind::Label,
            "Clicks pass through to apps underneath.",
            42,
            660,
            264,
            18,
            DIM,
        );
        text_left(
            dc,
            &self.fonts,
            FontKind::Label,
            "This window can stay open while you play.",
            42,
            680,
            264,
            18,
            DIM,
        );

        // Footer version.
        text_right(
            dc,
            &self.fonts,
            FontKind::Badge,
            "v1.0  |  RUST + WIN32",
            644,
            698,
            252,
            14,
            [69, 83, 97],
        );
    }

    fn badge(&self, dc: HDC, text: &str, rect: IRect) {
        // Badge background is drawn with shapes; only text here.
        text_center(dc, &self.fonts, FontKind::Badge, text, rect, MUTED);
    }

    fn on_mouse_move(&mut self, x: i32, y: i32) {
        if let Some(id) = self.drag {
            self.set_slider_from_x(id, x);
        } else {
            let layout = UiLayout::new(&self.config);
            let hit = layout.hit_test(x, y);
            if hit != self.hover {
                self.hover = hit;
                self.invalidate();
            }
        }
    }

    fn on_mouse_down(&mut self, x: i32, y: i32) {
        let layout = UiLayout::new(&self.config);
        if let Some(hit) = layout.hit_test(x, y) {
            match hit {
                Hit::Slider(id) => {
                    self.drag = Some(id);
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                    self.set_slider_from_x(id, x);
                }
                Hit::Toggle(id) => {
                    match id {
                        ToggleId::Dot => self.config.dot = !self.config.dot,
                        ToggleId::Outline => self.config.outline = !self.config.outline,
                        ToggleId::UseImage => {
                            if self.config.image.is_some() {
                                self.config.use_image = !self.config.use_image;
                            }
                        }
                    }
                    self.commit();
                }
                Hit::Button(id) => self.on_button(id),
                Hit::Color(id) => self.choose_color(id),
                Hit::Preset(index) => {
                    self.config.color = PRESET_COLORS[index];
                    self.commit();
                }
            }
        }
    }

    fn on_mouse_up(&mut self) {
        if self.drag.is_some() {
            self.drag = None;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    fn set_slider_from_x(&mut self, id: SliderId, x: i32) {
        let layout = UiLayout::new(&self.config);
        let Some(ctrl) = layout.slider(id) else {
            return;
        };
        let t = ((x - ctrl.row.x) as f32 / ctrl.row.w.max(1) as f32).clamp(0.0, 1.0);
        let value = (ctrl.min + (ctrl.max - ctrl.min) * t).round();
        match id {
            SliderId::Size => self.config.size = value,
            SliderId::Thickness => self.config.thickness = value,
            SliderId::Gap => self.config.gap = value,
            SliderId::Opacity => self.config.opacity = (value / 100.0).clamp(0.1, 1.0),
            SliderId::DotSize => self.config.dot_size = value,
            SliderId::OutlineWidth => self.config.outline_width = value,
        }
        self.commit();
    }

    fn on_button(&mut self, id: ButtonId) {
        match id {
            ButtonId::Load => self.open_file_dialog(),
            ButtonId::Remove => {
                self.config.clear_image();
                self.status_error = None;
                self.commit();
            }
            ButtonId::Reset => {
                self.config = Config::default();
                self.status_error = None;
                self.commit();
            }
            ButtonId::Overlay => {
                if self.overlay_hwnd != 0 {
                    let target = !self.visible;
                    unsafe {
                        let _ = PostMessageW(
                            HWND(self.overlay_hwnd as _),
                            WM_APP_SET_VISIBLE,
                            WPARAM(target as usize),
                            LPARAM(0),
                        );
                    }
                }
            }
        }
    }

    fn open_file_dialog(&mut self) {
        let filter: Vec<u16> = "PNG images (*.png)\0*.png\0All files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let mut file_buf = [0u16; 1024];
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: w!("Load a custom crosshair PNG"),
            lpstrDefExt: w!("png"),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        let opened = unsafe { GetOpenFileNameW(&mut ofn) };
        if !opened.as_bool() {
            return;
        }
        let len = file_buf
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(file_buf.len());
        let path = PathBuf::from(std::ffi::OsString::from_wide(&file_buf[..len]));
        self.load_image_path(&path);
    }

    fn load_image_path(&mut self, path: &Path) {
        match load_png(path) {
            Ok(image) => {
                logf!(
                    "loaded custom PNG: {} ({}x{})",
                    path.display(),
                    image.width,
                    image.height
                );
                self.config.set_image(path, image);
                self.status_error = None;
                self.commit();
            }
            Err(error) => {
                logf!("failed to load PNG {}: {error}", path.display());
                self.status_error = Some(error.replace('\n', " "));
                self.invalidate();
            }
        }
    }

    fn choose_color(&mut self, id: ColorId) {
        let current = match id {
            ColorId::Main => self.config.color,
            ColorId::Outline => self.config.outline_color,
        };
        let mut cc = CHOOSECOLORW {
            lStructSize: size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: self.hwnd,
            rgbResult: color_ref(current),
            lpCustColors: self.cust_colors.as_mut_ptr(),
            Flags: CC_RGBINIT | CC_FULLOPEN,
            ..Default::default()
        };
        let picked = unsafe { ChooseColorW(&mut cc) };
        if !picked.as_bool() {
            return;
        }
        let value = cc.rgbResult.0;
        let color = [
            (value & 0xff) as u8,
            ((value >> 8) & 0xff) as u8,
            ((value >> 16) & 0xff) as u8,
        ];
        match id {
            ColorId::Main => self.config.color = color,
            ColorId::Outline => self.config.outline_color = color,
        }
        self.commit();
    }

    fn handle_drop(&mut self, hdrop: HDROP) {
        let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
        if count > 0 {
            let len = unsafe { DragQueryFileW(hdrop, 0, None) } as usize;
            let mut buf = vec![0u16; len + 1];
            let copied = unsafe { DragQueryFileW(hdrop, 0, Some(&mut buf)) } as usize;
            if copied > 0 {
                let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..copied]));
                self.load_image_path(&path);
            }
        }
        unsafe {
            DragFinish(hdrop);
        }
    }
}

fn slider_value(cfg: &Config, id: SliderId) -> f32 {
    match id {
        SliderId::Size => cfg.size,
        SliderId::Thickness => cfg.thickness,
        SliderId::Gap => cfg.gap,
        SliderId::Opacity => cfg.opacity * 100.0,
        SliderId::DotSize => cfg.dot_size,
        SliderId::OutlineWidth => cfg.outline_width,
    }
}

fn app_from_hwnd(hwnd: HWND) -> Option<&'static mut SettingsApp> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsApp;
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { &mut *ptr })
    }
}

pub fn run(
    shared: Arc<Shared>,
    config: Config,
    ready: &OverlayReady,
    initial_error: Option<String>,
) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let hinstance = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let class_name = w!("CrosshairLiteSettingsClass");
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let icon = load_app_icon();
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(settings_wndproc),
        hInstance: hinstance.into(),
        hIcon: icon,
        hCursor: cursor,
        lpszClassName: class_name,
        ..Default::default()
    };
    if unsafe { RegisterClassW(&wc) } == 0 {
        return Err(format!(
            "RegisterClassW failed: {}",
            windows::core::Error::from_win32()
        ));
    }

    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut window_rect = RECT {
        left: 0,
        top: 0,
        right: CLIENT_W,
        bottom: CLIENT_H,
    };
    unsafe {
        let _ = AdjustWindowRectEx(&mut window_rect, style, false, WS_EX_APPWINDOW);
    }
    let outer_w = window_rect.right - window_rect.left;
    let outer_h = window_rect.bottom - window_rect.top;

    let mut app = Box::new(SettingsApp::new(
        shared.clone(),
        config,
        ready,
        initial_error,
    ));
    app.outer_w = outer_w;
    app.outer_h = outer_h;
    let app_ptr = Box::into_raw(app);

    let mut work = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    let screen_w = if work.right > work.left {
        work.right - work.left
    } else {
        unsafe { GetSystemMetrics(SM_CXSCREEN) }
    };
    let screen_h = if work.bottom > work.top {
        work.bottom - work.top
    } else {
        unsafe { GetSystemMetrics(SM_CYSCREEN) }
    };
    let x = work.left + (screen_w - outer_w) / 2;
    let y = work.top + (screen_h - outer_h) / 2 - 10;

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name,
            w!("Crosshair Lite - Settings"),
            style,
            x,
            y,
            outer_w,
            outer_h,
            None,
            None,
            hinstance,
            Some(app_ptr as *const c_void),
        )
    };
    let hwnd = match hwnd {
        Ok(hwnd) => hwnd,
        Err(err) => {
            unsafe {
                drop(Box::from_raw(app_ptr));
            }
            return Err(format!("CreateWindowExW failed: {err}"));
        }
    };

    if let Some(app) = app_from_hwnd(hwnd) {
        app.hwnd = hwnd;
        app.shared
            .settings_hwnd
            .store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
        unsafe {
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(20),
                &dark as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
            let corner: i32 = 2;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(33),
                &corner as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
            DragAcceptFiles(hwnd, true);
            let _ = ShowWindow(hwnd, SW_SHOW);
            if !IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = UpdateWindow(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        app.invalidate();
    }

    logf!(
        "settings ready hwnd=0x{:X} outer={}x{} at {},{}",
        hwnd.0 as isize,
        outer_w,
        outer_h,
        x,
        y
    );

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 == 0 || ret.0 == -1 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    logf!("settings message loop ended");
    Ok(())
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if let Some(app) = app_from_hwnd(hwnd) {
                app.paint(dc);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            if let Some(app) = app_from_hwnd(hwnd) {
                app.invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            if let Some(app) = app_from_hwnd(hwnd) {
                app.on_mouse_move(x, y);
                if !app.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    app.tracking_leave = true;
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            if let Some(app) = app_from_hwnd(hwnd) {
                app.tracking_leave = false;
                if app.hover.is_some() {
                    app.hover = None;
                    app.invalidate();
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            if let Some(app) = app_from_hwnd(hwnd) {
                let _ = SetForegroundWindow(hwnd);
                app.on_mouse_down(x, y);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(app) = app_from_hwnd(hwnd) {
                app.on_mouse_up();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if let Some(app) = app_from_hwnd(hwnd) {
                app.drag = None;
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 as u32 & 0xffff) == HTCLIENT as u32 {
                if let Some(app) = app_from_hwnd(hwnd) {
                    let layout = UiLayout::new(&app.config);
                    let hit = layout.hit_test(app_mouse_x(hwnd), app_mouse_y(hwnd));
                    let cursor = match hit {
                        Some(Hit::Slider(_)) => LoadCursorW(None, IDC_SIZEWE).unwrap_or_default(),
                        Some(_) => LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                        None => LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    };
                    SetCursor(cursor);
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DROPFILES => {
            if let Some(app) = app_from_hwnd(hwnd) {
                app.handle_drop(HDROP(wparam.0 as _));
            }
            LRESULT(0)
        }
        WM_APP_STATE_MSG => {
            if let Some(app) = app_from_hwnd(hwnd) {
                app.visible = app.shared.is_visible();
                app.hotkey = app.shared.hotkey();
                app.invalidate();
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            if let Some(app) = app_from_hwnd(hwnd) {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT {
                    x: app.outer_w,
                    y: app.outer_h,
                };
                info.ptMaxTrackSize = POINT {
                    x: app.outer_w,
                    y: app.outer_h,
                };
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            LRESULT(0)
        }
        WM_CLOSE => {
            if let Some(app) = app_from_hwnd(hwnd) {
                if !app.shutting_down {
                    app.shutting_down = true;
                    if app.overlay_hwnd != 0 {
                        let _ = PostMessageW(
                            HWND(app.overlay_hwnd as _),
                            WM_CLOSE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsApp;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn app_mouse_x(hwnd: HWND) -> i32 {
    let mut p = POINT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
        let _ = ScreenToClient(hwnd, &mut p);
    }
    p.x
}

fn app_mouse_y(hwnd: HWND) -> i32 {
    let mut p = POINT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
        let _ = ScreenToClient(hwnd, &mut p);
    }
    p.y
}


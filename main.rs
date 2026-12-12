#![windows_subsystem = "windows"]

mod config;
mod model;
mod render;

use std::cell::RefCell;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::time::SystemTime;

use config::Config;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "BoardExamCountdown";
const NO_WINDOW: u32 = 0x0800_0000;

fn nil<T>() -> T {
    unsafe { std::mem::zeroed() }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ------------------------------------------------------------------ DIB (the window's pixel buffer)
struct Dib {
    hbmp: HBITMAP,
    hdc: HDC,
    bits: *mut u8,
    w: i32,
    h: i32,
}

unsafe fn make_dib(w: i32, h: i32) -> Option<Dib> {
    let screen: HDC = GetDC(nil());
    let mem: HDC = CreateCompatibleDC(screen);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h; // top-down
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB as u32;
    let mut bits: *mut c_void = std::ptr::null_mut();
    let hbmp: HBITMAP = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, nil(), 0);
    ReleaseDC(nil(), screen);
    if bits.is_null() {
        DeleteDC(mem);
        return None;
    }
    SelectObject(mem, hbmp as _);
    Some(Dib { hbmp, hdc: mem, bits: bits as *mut u8, w, h })
}

unsafe fn free_dib(d: &Dib) {
    DeleteDC(d.hdc);
    DeleteObject(d.hbmp as _);
}

// ------------------------------------------------------------------ app state
#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Lock,
    Menu,
    Grip,
    Aim,
    Body,
}

struct App {
    hwnd: usize,
    cfg: Config,
    fonts: render::Fonts,
    font_name: String,
    model: model::Model,
    dpi: f32,
    dib: Option<Dib>,
    mtime: Option<SystemTime>,
    // (cursor at start, scale at start, width px, height px)
    resizing: Option<(POINT, f32, f32, f32)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = RefCell::new(None);
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

fn inside(r: [f32; 4], x: f32, y: f32) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

fn file_mtime() -> Option<SystemTime> {
    std::fs::metadata(config::path()).ok().and_then(|m| m.modified().ok())
}

impl App {
    fn hw(&self) -> HWND {
        self.hwnd as HWND
    }

    fn s(&self) -> f32 {
        self.cfg.scale as f32 * self.dpi
    }

    fn save(&mut self) {
        config::save(&self.cfg);
        self.mtime = file_mtime();
    }

    fn sync_fonts(&mut self) {
        if self.cfg.font != self.font_name {
            if let Some(f) = render::load_fonts(&self.cfg.font) {
                self.fonts = f;
            }
            self.font_name = self.cfg.font.clone();
        }
    }

    fn apply_topmost(&self) {
        unsafe {
            let v: isize = if self.cfg.topmost { -1 } else { -2 };
            let after = v as HWND;
            SetWindowPos(self.hw(), after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn hit(&self, px: i32, py: i32) -> Hit {
        let s = self.s();
        let (x, y) = (px as f32 / s, py as f32 / s);
        let l = render::layout(&self.cfg, self.model.rows.len());
        if inside(l.lock, x, y) {
            Hit::Lock
        } else if inside(l.menu, x, y) {
            Hit::Menu
        } else if !self.cfg.locked && inside(l.grip, x, y) {
            Hit::Grip
        } else if self.cfg.show_aim && inside(l.aim, x, y) {
            Hit::Aim
        } else {
            Hit::Body
        }
    }

    fn present(&mut self) {
        let s = self.s();
        let l = render::layout(&self.cfg, self.model.rows.len());
        let w = (l.w * s).ceil() as i32;
        let h = (l.h * s).ceil() as i32;
        let need = match &self.dib {
            Some(d) => d.w != w || d.h != h,
            None => true,
        };
        if need {
            if let Some(d) = self.dib.take() {
                unsafe { free_dib(&d) };
            }
            self.dib = unsafe { make_dib(w, h) };
        }
        let dib = match &self.dib {
            Some(d) => d,
            None => return,
        };
        unsafe {
            let buf = std::slice::from_raw_parts_mut(dib.bits, (w * h * 4) as usize);
            for b in buf.iter_mut() {
                *b = 0;
            }
            if let Some(pm) = tiny_skia::PixmapMut::from_bytes(buf, w as u32, h as u32) {
                render::render(pm, s, &self.cfg, &self.model, &self.fonts, &l);
            }
            let buf = std::slice::from_raw_parts_mut(dib.bits, (w * h * 4) as usize);
            for px in buf.chunks_exact_mut(4) {
                px.swap(0, 2); // RGBA -> BGRA (both premultiplied)
            }
            let size = SIZE { cx: w, cy: h };
            let src = POINT { x: 0, y: 0 };
            let alpha = (self.cfg.widget_opacity.clamp(0.3, 1.0) * 255.0).round() as u8;
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let screen: HDC = GetDC(nil());
            UpdateLayeredWindow(self.hw(), screen, std::ptr::null(), &size, dib.hdc, &src, 0, &blend, ULW_ALPHA);
            ReleaseDC(nil(), screen);
        }
    }

    fn after_change(&mut self) {
        self.save();
        self.sync_fonts();
        self.model = model::compute(&self.cfg);
        self.present();
    }

    fn save_pos(&mut self) {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(self.hw(), &mut r) != 0 {
                self.cfg.left = Some((r.left as f32 / self.dpi) as f64);
                self.cfg.top = Some((r.top as f32 / self.dpi) as f64);
                self.save();
            }
        }
    }

    fn default_pos(&self) -> (i32, i32) {
        unsafe {
            let l = render::layout(&self.cfg, self.model.rows.len());
            let w = (l.w * self.s()) as i32;
            let mut wa: RECT = std::mem::zeroed();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut c_void, 0);
            let x = (wa.right - w - (24.0 * self.dpi) as i32).max(wa.left);
            (x, wa.top + (30.0 * self.dpi) as i32)
        }
    }

    fn reset_pos(&mut self) {
        self.cfg.scale = 1.0;
        self.model = model::compute(&self.cfg);
        self.present();
        let (x, y) = self.default_pos();
        unsafe {
            SetWindowPos(self.hw(), nil(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.save_pos();
    }

    fn on_tick(&mut self) {
        // pick up edits made to config.json (e.g. in Notepad)
        if let Some(m) = file_mtime() {
            if Some(m) != self.mtime {
                self.mtime = Some(m);
                if let Some(c) = config::load() {
                    self.cfg = c;
                    self.sync_fonts();
                    self.apply_topmost();
                    self.model = model::compute(&self.cfg);
                    self.present();
                    return;
                }
            }
        }
        let m = model::compute(&self.cfg);
        if m != self.model {
            self.model = m;
            self.present();
        }
    }
}

// ------------------------------------------------------------------ menu
const ID_EDIT: usize = 100;
const ID_AIM: usize = 110; // +0..3
const ID_PRESET: usize = 200; // +0..6
const ID_LOCK: usize = 300;
const ID_TOP: usize = 301;
const ID_RESET: usize = 302;
const ID_RUN: usize = 303;
const ID_EXIT: usize = 304;
const ID_LIST: usize = 400;
const ID_SECS: usize = 401;
const ID_AIMPANEL: usize = 402;
const ID_UNLIT: usize = 403;
const ID_SHADOW: usize = 404;
const ID_ROUND: usize = 410;
const ID_SQUARE: usize = 411;
const ID_RADIUS: usize = 420;
const ID_SHINE: usize = 430;
const ID_GLASS: usize = 440;
const ID_WOP: usize = 450;
const ID_SIZE: usize = 460;
const ID_FONT: usize = 470;

const RADII: [f64; 6] = [8.0, 16.0, 24.0, 32.0, 40.0, 52.0];
const SHINES: [f64; 4] = [0.0, 0.5, 1.0, 1.5];
const GLASSES: [f64; 6] = [0.15, 0.30, 0.45, 0.60, 0.75, 0.90];
const WOPS: [f64; 5] = [0.3, 0.5, 0.7, 0.85, 1.0];
const SIZES: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];
const FONTS: [&str; 8] = [
    "Consolas", "Cascadia Mono", "Courier New", "Lucida Console", "Segoe UI", "Bahnschrift", "Arial", "Verdana",
];

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.02
}

unsafe fn add(menu: HMENU, id: usize, text: &str, checked: bool) {
    let w = wide(text);
    let flags = if checked { MF_STRING | MF_CHECKED } else { MF_STRING };
    AppendMenuW(menu, flags, id, w.as_ptr());
}

unsafe fn add_sub(menu: HMENU, sub: HMENU, text: &str) {
    let w = wide(text);
    AppendMenuW(menu, MF_POPUP, sub as usize, w.as_ptr());
}

unsafe fn sep(menu: HMENU) {
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
}

fn startup_enabled() -> bool {
    std::process::Command::new("reg")
        .args(["query", RUN_KEY, "/v", RUN_NAME])
        .creation_flags(NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn set_startup(on: bool) {
    let mut c = std::process::Command::new("reg");
    if on {
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
        c.args(["add", RUN_KEY, "/v", RUN_NAME, "/t", "REG_SZ", "/d", &format!("\"{}\"", exe), "/f"]);
    } else {
        c.args(["delete", RUN_KEY, "/v", RUN_NAME, "/f"]);
    }
    let _ = c.creation_flags(NO_WINDOW).status();
}

unsafe fn show_menu(hwnd: HWND, aim_only: bool) {
    let cfg = match with_app(|a| a.cfg.clone()) {
        Some(c) => c,
        None => return,
    };
    let menu = CreatePopupMenu();

    // mark aim submenu
    let aim_menu = CreatePopupMenu();
    add(aim_menu, ID_AIM, "+ 10", false);
    add(aim_menu, ID_AIM + 1, "- 10", false);
    add(aim_menu, ID_AIM + 2, "+ 1", false);
    add(aim_menu, ID_AIM + 3, "- 1", false);

    if aim_only {
        add(menu, 0, &format!("Mark aim: {} / 500", cfg.aim), false);
        sep(menu);
        add(menu, ID_AIM, "+ 10", false);
        add(menu, ID_AIM + 1, "- 10", false);
        add(menu, ID_AIM + 2, "+ 1", false);
        add(menu, ID_AIM + 3, "- 1", false);
        add(menu, ID_EDIT, "Edit exams / colours / exact values...", false);
    } else {
        add(menu, ID_EDIT, "Edit exams && colours (config file)...", false);
        add_sub(menu, aim_menu, &format!("Set mark aim ({})", cfg.aim));

        let theme = CreatePopupMenu();
        for (i, p) in config::PRESETS.iter().enumerate() {
            add(theme, ID_PRESET + i, p.0, false);
        }
        add_sub(menu, theme, "Theme");

        let lay = CreatePopupMenu();
        add(lay, ID_LIST, "Show exam list", cfg.show_list);
        add(lay, ID_SECS, "Show seconds", cfg.show_seconds);
        add(lay, ID_AIMPANEL, "Show mark aim panel", cfg.show_aim);
        add(lay, ID_UNLIT, "Show unlit dots", cfg.show_unlit);
        add(lay, ID_SHADOW, "Drop shadow", cfg.shadow);
        sep(lay);
        add(lay, ID_ROUND, "Round dots", cfg.dot_shape != "Square");
        add(lay, ID_SQUARE, "Square dots", cfg.dot_shape == "Square");
        sep(lay);
        let sub = CreatePopupMenu();
        for (i, v) in RADII.iter().enumerate() {
            add(sub, ID_RADIUS + i, &format!("{}", v), near(cfg.radius, *v));
        }
        add_sub(lay, sub, "Corner roundness");
        let sub = CreatePopupMenu();
        for (i, v) in SHINES.iter().enumerate() {
            add(sub, ID_SHINE + i, &format!("{:.1}", v), near(cfg.shine, *v));
        }
        add_sub(lay, sub, "Glass shine");
        let sub = CreatePopupMenu();
        for (i, v) in GLASSES.iter().enumerate() {
            add(sub, ID_GLASS + i, &format!("{:.2}", v), near(cfg.tint_opacity, *v));
        }
        add_sub(lay, sub, "Glass opacity");
        let sub = CreatePopupMenu();
        for (i, v) in WOPS.iter().enumerate() {
            add(sub, ID_WOP + i, &format!("{:.2}", v), near(cfg.widget_opacity, *v));
        }
        add_sub(lay, sub, "Widget opacity");
        let sub = CreatePopupMenu();
        for (i, v) in SIZES.iter().enumerate() {
            add(sub, ID_SIZE + i, &format!("{}%", (v * 100.0) as i32), near(cfg.scale, *v));
        }
        add_sub(lay, sub, "Size");
        let sub = CreatePopupMenu();
        for (i, v) in FONTS.iter().enumerate() {
            add(sub, ID_FONT + i, v, cfg.font.eq_ignore_ascii_case(v));
        }
        add_sub(lay, sub, "Font");
        add_sub(menu, lay, "Layout && style");

        sep(menu);
        add(menu, ID_LOCK, "Lock position and size", cfg.locked);
        add(menu, ID_TOP, "Always on top", cfg.topmost);
        add(menu, ID_RESET, "Reset size and position", false);
        sep(menu);
        add(menu, ID_RUN, "Start with Windows", startup_enabled());
        add(menu, ID_EXIT, "Close widget", false);
    }

    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, std::ptr::null());
    DestroyMenu(menu);
    if cmd > 0 {
        handle_cmd(hwnd, cmd as usize);
    }
}

unsafe fn handle_cmd(hwnd: HWND, id: usize) {
    match id {
        ID_EDIT => {
            let _ = std::process::Command::new("notepad").arg(config::path()).spawn();
            return;
        }
        ID_RUN => {
            set_startup(!startup_enabled());
            return;
        }
        ID_EXIT => {
            DestroyWindow(hwnd);
            return;
        }
        _ => {}
    }
    with_app(|a| {
        let mut topmost_changed = false;
        match id {
            i if (ID_AIM..ID_AIM + 4).contains(&i) => {
                let d = [10, -10, 1, -1][i - ID_AIM];
                a.cfg.aim = (a.cfg.aim + d).clamp(0, 500);
            }
            i if (ID_PRESET..ID_PRESET + 7).contains(&i) => {
                let p = config::PRESETS[i - ID_PRESET];
                a.cfg.tint = p.1.to_string();
                a.cfg.tint_opacity = p.2;
                a.cfg.text = p.3.to_string();
                a.cfg.digits = p.3.to_string();
                a.cfg.accent = p.4.to_string();
                a.cfg.edge = "#FFFFFF".to_string();
            }
            ID_LOCK => a.cfg.locked = !a.cfg.locked,
            ID_TOP => {
                a.cfg.topmost = !a.cfg.topmost;
                topmost_changed = true;
            }
            ID_RESET => {
                a.reset_pos();
                return;
            }
            ID_LIST => a.cfg.show_list = !a.cfg.show_list,
            ID_SECS => a.cfg.show_seconds = !a.cfg.show_seconds,
            ID_AIMPANEL => a.cfg.show_aim = !a.cfg.show_aim,
            ID_UNLIT => a.cfg.show_unlit = !a.cfg.show_unlit,
            ID_SHADOW => a.cfg.shadow = !a.cfg.shadow,
            ID_ROUND => a.cfg.dot_shape = "Round".to_string(),
            ID_SQUARE => a.cfg.dot_shape = "Square".to_string(),
            i if (ID_RADIUS..ID_RADIUS + 6).contains(&i) => a.cfg.radius = RADII[i - ID_RADIUS],
            i if (ID_SHINE..ID_SHINE + 4).contains(&i) => a.cfg.shine = SHINES[i - ID_SHINE],
            i if (ID_GLASS..ID_GLASS + 6).contains(&i) => a.cfg.tint_opacity = GLASSES[i - ID_GLASS],
            i if (ID_WOP..ID_WOP + 5).contains(&i) => a.cfg.widget_opacity = WOPS[i - ID_WOP],
            i if (ID_SIZE..ID_SIZE + 7).contains(&i) => a.cfg.scale = SIZES[i - ID_SIZE],
            i if (ID_FONT..ID_FONT + 8).contains(&i) => a.cfg.font = FONTS[i - ID_FONT].to_string(),
            _ => return,
        }
        a.after_change();
        if topmost_changed {
            a.apply_topmost();
        }
    });
}

// ------------------------------------------------------------------ window procedure
fn xy(lparam: LPARAM) -> (i32, i32) {
    ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let (x, y) = xy(lparam);
            let hit = with_app(|a| a.hit(x, y)).unwrap_or(Hit::Body);
            match hit {
                Hit::Lock => {
                    with_app(|a| {
                        a.cfg.locked = !a.cfg.locked;
                        a.save();
                        a.present();
                    });
                }
                Hit::Menu => show_menu(hwnd, false),
                Hit::Grip => {
                    with_app(|a| {
                        let mut p: POINT = std::mem::zeroed();
                        GetCursorPos(&mut p);
                        let (w, h) = match &a.dib {
                            Some(d) => (d.w as f32, d.h as f32),
                            None => (1.0, 1.0),
                        };
                        a.resizing = Some((p, a.cfg.scale as f32, w, h));
                    });
                    SetCapture(hwnd);
                }
                _ => {
                    let locked = with_app(|a| a.cfg.locked).unwrap_or(false);
                    if !locked {
                        ReleaseCapture();
                        SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
                    }
                }
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = xy(lparam);
            if with_app(|a| a.hit(x, y)) == Some(Hit::Aim) {
                show_menu(hwnd, true);
            }
            0
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                if let Some((p0, s0, w0, h0)) = a.resizing {
                    let mut p: POINT = std::mem::zeroed();
                    GetCursorPos(&mut p);
                    let dx = (p.x - p0.x) as f32;
                    let dy = (p.y - p0.y) as f32;
                    let d = (dx + dy * w0 / h0) / 2.0;
                    let ns = (s0 * (w0 + d) / w0).clamp(0.5, 3.0);
                    a.cfg.scale = ns as f64;
                    a.present();
                }
            });
            0
        }
        WM_LBUTTONUP => {
            let was = with_app(|a| {
                let r = a.resizing.take().is_some();
                if r {
                    a.cfg.scale = (a.cfg.scale * 1000.0).round() / 1000.0;
                    a.save();
                }
                r
            })
            .unwrap_or(false);
            if was {
                ReleaseCapture();
            }
            0
        }
        WM_RBUTTONUP => {
            show_menu(hwnd, false);
            0
        }
        WM_MOUSEWHEEL => {
            let ctrl = (wparam & 0xFFFF) & 0x0008 != 0;
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            if ctrl {
                with_app(|a| {
                    if !a.cfg.locked {
                        let step = if delta > 0 { 0.05 } else { -0.05 };
                        a.cfg.scale = ((a.cfg.scale + step) * 100.0).round() / 100.0;
                        a.cfg.scale = a.cfg.scale.clamp(0.5, 3.0);
                        a.save();
                        a.present();
                    }
                });
            }
            0
        }
        WM_SETCURSOR => {
            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            ScreenToClient(hwnd, &mut pt);
            let hit = with_app(|a| a.hit(pt.x, pt.y)).unwrap_or(Hit::Body);
            let id = match hit {
                Hit::Grip => IDC_SIZENWSE,
                Hit::Lock | Hit::Menu | Hit::Aim => IDC_HAND,
                Hit::Body => IDC_ARROW,
            };
            SetCursor(LoadCursorW(nil(), id));
            1
        }
        WM_EXITSIZEMOVE => {
            with_app(|a| a.save_pos());
            0
        }
        WM_TIMER => {
            with_app(|a| a.on_tick());
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ------------------------------------------------------------------ main
fn main() {
    unsafe {
        SetProcessDPIAware();
        let dpi = (GetDpiForSystem() as f32 / 96.0).max(1.0);

        let first_run = !config::exists();
        let cfg = config::load().unwrap_or_default();
        if first_run {
            config::save(&cfg);
        }
        let fonts = match render::load_fonts(&cfg.font) {
            Some(f) => f,
            None => return,
        };
        let model = model::compute(&cfg);

        let hinst = GetModuleHandleW(std::ptr::null());
        let class_name = wide("BoardExamCountdownRust");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.style = CS_DBLCLKS;
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(nil(), IDC_ARROW);
        wc.lpszClassName = class_name.as_ptr();
        RegisterClassW(&wc);

        let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW;
        if cfg.topmost {
            ex |= WS_EX_TOPMOST;
        }
        let title = wide("Board Exam Countdown");
        let hwnd = CreateWindowExW(
            ex, class_name.as_ptr(), title.as_ptr(), WS_POPUP,
            0, 0, 10, 10, nil(), nil(), hinst, std::ptr::null(),
        );
        if hwnd as usize == 0 {
            return;
        }

        let mut app = App {
            hwnd: hwnd as usize,
            font_name: cfg.font.clone(),
            cfg,
            fonts,
            model,
            dpi,
            dib: None,
            mtime: file_mtime(),
            resizing: None,
        };

        // restore position (or default top-right), keep it on-screen
        let (dx, dy) = app.default_pos();
        let vl = GetSystemMetrics(SM_XVIRTUALSCREEN) as f32;
        let vt = GetSystemMetrics(SM_YVIRTUALSCREEN) as f32;
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32;
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32;
        let (mut x, mut y) = (dx, dy);
        if let (Some(l), Some(t)) = (app.cfg.left, app.cfg.top) {
            let (lp, tp) = (l as f32 * dpi, t as f32 * dpi);
            if lp >= vl && lp <= vl + vw - 60.0 && tp >= vt && tp <= vt + vh - 60.0 {
                x = lp as i32;
                y = tp as i32;
            }
        }
        SetWindowPos(hwnd, nil(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        app.present();

        APP.with(|a| *a.borrow_mut() = Some(app));
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, 1, 1000, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, nil(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

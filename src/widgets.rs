//! Виджеты рабочего стола: часы и дата, мини-плеер, система (CPU / RAM / диск).
//!
//! Каждый виджет — отдельное прозрачное окно (`UpdateLayeredWindow` с BGRA DIB-секцией):
//! работает одинаково чисто на NVIDIA, AMD и Intel, без чёрного квадрата OpenGL.
//! Виджеты можно свободно перетаскивать мышью (позиция сохраняется в settings.json),
//! в полноэкранных играх они сами прячутся. По умолчанию лежат на рабочем столе (`HWND_BOTTOM`),
//! а при включённом «Поверх окон» — держатся сверху.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub clock: bool,
    pub music: bool,
    pub sys: bool,
    pub on_top: bool,
    pub clock_pos: [i32; 2],
    pub music_pos: [i32; 2],
    pub sys_pos: [i32; 2],
    /// стиль из настроек островка
    pub accent: [u8; 3],
    pub bg: [u8; 3],
    pub alpha: f32,
    pub radius: f32,
    /// данные для мини-плеера
    pub track_title: String,
    pub track_artist: String,
    pub track_playing: bool,
    pub track_progress: f32,
    /// данные для системного виджета
    pub cpu: f32,
    pub ram_used: f64,
    pub ram_total: f64,
    pub disk_free: f64,
    pub disk_total: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Clock,
    Music,
    Sys,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static MOVED: Mutex<Vec<(Kind, [i32; 2])>> = Mutex::new(Vec::new());
static STARTED: AtomicBool = AtomicBool::new(false);

pub fn set(s: State) {
    let active = s.clock || s.music || s.sys;
    if let Ok(mut cur) = STATE.lock() {
        *cur = Some(s);
    }
    if active && !STARTED.swap(true, Ordering::Relaxed) {
        let _ = std::thread::Builder::new().name("widgets".into()).spawn(run);
    }
}

/// Забрать новые позиции виджетов, если пользователь их перетаскивал.
pub fn take_moves() -> Vec<(Kind, [i32; 2])> {
    if let Ok(mut m) = MOVED.lock() {
        std::mem::take(&mut *m)
    } else {
        Vec::new()
    }
}

// ---------------------------------------------------------------- холст DIB

struct Dib {
    w: i32,
    h: i32,
    px: *mut u32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl Dib {
    fn new(w: i32, h: i32) -> Option<Dib> {
        unsafe {
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let dc = CreateCompatibleDC(HDC::default());
            if dc.is_invalid() {
                return None;
            }
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, windows::Win32::Foundation::HANDLE::default(), 0).ok()?;
            if bits.is_null() {
                let _ = DeleteObject(bmp);
                let _ = DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            std::ptr::write_bytes(bits, 0, (w * h * 4) as usize);
            Some(Dib { w, h, px: bits as *mut u32, dc, bmp, old })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.px, (self.w * self.h) as usize) }
    }

    fn clear(&mut self) {
        self.pixels().fill(0);
    }

    #[inline]
    fn over(px: &mut u32, r: f32, g: f32, b: f32, a: f32) {
        if a <= 0.003 {
            return;
        }
        let a = a.min(1.0);
        let d = *px;
        let k = 1.0 - a;
        let da = (d >> 24) as f32;
        let dr = ((d >> 16) & 0xFF) as f32;
        let dg = ((d >> 8) & 0xFF) as f32;
        let db = (d & 0xFF) as f32;
        let oa = (a * 255.0 + da * k).min(255.0) as u32;
        let or = (r * a * 255.0 + dr * k).min(255.0) as u32;
        let og = (g * a * 255.0 + dg * k).min(255.0) as u32;
        let ob = (b * a * 255.0 + db * k).min(255.0) as u32;
        *px = (oa << 24) | (or << 16) | (og << 8) | ob;
    }

    /// Скруглённый прямоугольник (сглаженный SDF) с тонкой светлой каймой.
    fn round_card(&mut self, bg: [u8; 3], alpha: f32, radius: f32, rim_a: f32) {
        let (w, h) = (self.w, self.h);
        let hw = w as f32 * 0.5 - 1.0;
        let hh = h as f32 * 0.5 - 1.0;
        let r = radius.clamp(8.0, hh.min(hw));
        let (br, bgc, bb) = (bg[0] as f32 / 255.0, bg[1] as f32 / 255.0, bg[2] as f32 / 255.0);
        let px = self.pixels();
        for y in 0..h {
            let py = (y as f32 + 0.5 - h as f32 * 0.5).abs() - (hh - r);
            for x in 0..w {
                let pxc = (x as f32 + 0.5 - w as f32 * 0.5).abs() - (hw - r);
                let ox = pxc.max(0.0);
                let oy = py.max(0.0);
                let d = (ox * ox + oy * oy).sqrt() + pxc.max(py).min(0.0) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    // Лёгкий верхний градиент стекла
                    let yt = y as f32 / h.max(1) as f32;
                    let lift = (1.0 - yt) * 0.055;
                    Self::over(&mut px[(y * w + x) as usize], (br + lift).min(1.0), (bgc + lift).min(1.0), (bb + lift * 1.15).min(1.0), alpha * cov);
                    // Тонкая кромка 1 px
                    if d > -1.35 && d < 0.35 && rim_a > 0.01 {
                        let rc = (1.0 - (d + 0.5).abs()).clamp(0.0, 1.0);
                        Self::over(&mut px[(y * w + x) as usize], 0.94, 0.96, 1.0, rim_a * rc * cov);
                    }
                }
            }
        }
    }

    /// Горизонтальная полоса-прогресс со скруглёнными краями.
    fn bar(&mut self, x0: i32, y0: i32, bw: i32, bh: i32, frac: f32, col: [u8; 3]) {
        let frac = frac.clamp(0.0, 1.0);
        let fill_w = (bw as f32 * frac).round() as i32;
        let (w, h) = (self.w, self.h);
        let r = bh as f32 * 0.5;
        let (cr, cg, cb) = (col[0] as f32 / 255.0, col[1] as f32 / 255.0, col[2] as f32 / 255.0);
        let px = self.pixels();
        for y in y0.max(0)..(y0 + bh).min(h) {
            let cy = y0 as f32 + r;
            let dy = y as f32 + 0.5 - cy;
            for x in x0.max(0)..(x0 + bw).min(w) {
                let lx = (x - x0) as f32 + 0.5;
                let end_d = if lx < r {
                    r - (lx * lx + dy * dy).sqrt().min(r + 1.0)
                } else {
                    1.0
                };
                let _ = end_d;
                let idx = (y * w + x) as usize;
                Self::over(&mut px[idx], 1.0, 1.0, 1.0, 0.14);
                if x < x0 + fill_w {
                    Self::over(&mut px[idx], cr, cg, cb, 0.92);
                }
            }
        }
    }

    /// Рисует текст поверх DIB через GDI, восстанавливая premultiplied альфу в области текста.
    fn text(&mut self, x: i32, y: i32, text: &str, size_px: i32, weight: i32, rgb: [u8; 3], right_align: bool, max_w: i32) {
        if text.is_empty() {
            return;
        }
        unsafe {
            let font = CreateFontW(
                -size_px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                ANTIALIASED_QUALITY.0 as u32,
                DEFAULT_PITCH.0 as u32,
                w!("Segoe UI"),
            );
            let old_f = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT);
            // GDI сбрасывает alpha-байт у затронутых пикселей — рисуем в отдельный чёрный слой-маску,
            // чтобы потом корректно смешать текст с premultiplied BGRA.
            let mut mask = Dib::new(self.w, self.h);
            if let Some(m) = mask.as_mut() {
                let mf = SelectObject(m.dc, font);
                SetBkMode(m.dc, TRANSPARENT);
                SetTextColor(m.dc, COLORREF(0x00FF_FFFF));
                let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
                let mut rc = windows::Win32::Foundation::RECT {
                    left: if right_align { (x - max_w).max(0) } else { x },
                    top: y,
                    right: if right_align { x } else { (x + max_w).min(self.w) },
                    bottom: (y + size_px + 12).min(self.h),
                };
                let flags = DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | if right_align { DT_RIGHT } else { DT_LEFT };
                let mut wmut = wide;
                let wlen = wmut.len() - 1;
                DrawTextW(m.dc, &mut wmut[..wlen], &mut rc, flags);
                SelectObject(m.dc, mf);

                let (tr, tg, tb) = (rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0);
                let dst = self.pixels();
                let src = m.pixels();
                for i in 0..dst.len() {
                    let s = src[i];
                    let lum = (s & 0xFF) as f32 / 255.0;
                    if lum > 0.02 {
                        Self::over(&mut dst[i], tr, tg, tb, lum);
                    }
                }
                m.free();
            }
            SelectObject(self.dc, old_f);
            let _ = DeleteObject(font);
        }
    }

    fn free(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp);
            let _ = DeleteDC(self.dc);
        }
    }
}

// ---------------------------------------------------------------- рендер виджетов

fn ru_date() -> String {
    use chrono::Datelike;
    let now = chrono::Local::now();
    let wd = match now.weekday() {
        chrono::Weekday::Mon => "Пн",
        chrono::Weekday::Tue => "Вт",
        chrono::Weekday::Wed => "Ср",
        chrono::Weekday::Thu => "Чт",
        chrono::Weekday::Fri => "Пт",
        chrono::Weekday::Sat => "Сб",
        chrono::Weekday::Sun => "Вс",
    };
    let mon = match now.month() {
        1 => "января",
        2 => "февраля",
        3 => "марта",
        4 => "апреля",
        5 => "мая",
        6 => "июня",
        7 => "июля",
        8 => "августа",
        9 => "сентября",
        10 => "октября",
        11 => "ноября",
        12 => "декабря",
        _ => "",
    };
    format!("{wd}, {} {mon}", now.day())
}

fn draw_clock(dib: &mut Dib, s: &State) {
    dib.clear();
    dib.round_card(s.bg, s.alpha, s.radius, 0.16);
    let now = chrono::Local::now();
    let time = now.format("%H:%M").to_string();
    let date = ru_date();
    dib.text(22, 16, &time, 52, 600, [244, 246, 250], false, dib.w - 44);
    dib.text(24, 74, &date, 14, 500, s.accent, false, dib.w - 48);
}

fn draw_music(dib: &mut Dib, s: &State) {
    dib.clear();
    dib.round_card(s.bg, s.alpha, s.radius, 0.16);
    let title = if s.track_title.is_empty() { "Ничего не играет" } else { s.track_title.as_str() };
    let artist = if s.track_artist.is_empty() { "Мини-плеер" } else { s.track_artist.as_str() };
    let tag = if s.track_playing { "ИГРАЕТ" } else { "ПАУЗА" };
    dib.text(18, 12, tag, 10, 700, s.accent, false, 120);
    dib.text(18, 28, title, 17, 600, [244, 246, 250], false, dib.w - 36);
    dib.text(18, 50, artist, 13, 400, [156, 162, 176], false, dib.w - 36);
    dib.bar(18, 76, dib.w - 36, 4, s.track_progress, s.accent);
}

fn draw_sys(dib: &mut Dib, s: &State) {
    dib.clear();
    dib.round_card(s.bg, s.alpha, s.radius, 0.16);
    dib.text(18, 12, "СИСТЕМА", 10, 700, [156, 162, 176], false, 120);
    let cpu = s.cpu.clamp(0.0, 100.0);
    let ram_frac = if s.ram_total > 0.0 { (s.ram_used / s.ram_total) as f32 } else { 0.0 };
    let disk_frac = if s.disk_total > 0.0 { ((s.disk_total - s.disk_free) / s.disk_total) as f32 } else { 0.0 };
    let rows = [
        ("CPU", format!("{cpu:.0}%"), cpu / 100.0, s.accent),
        ("RAM", format!("{:.1} / {:.0} ГБ", s.ram_used, s.ram_total), ram_frac, [130, 190, 255]),
        ("Диск", format!("{:.0} ГБ своб.", s.disk_free), disk_frac, [120, 214, 174]),
    ];
    for (i, (label, val, frac, col)) in rows.iter().enumerate() {
        let y = 30 + i as i32 * 28;
        dib.text(18, y, label, 12, 600, [224, 228, 236], false, 60);
        dib.text(dib.w - 18, y, val, 12, 500, [176, 182, 196], true, 120);
        dib.bar(18, y + 17, dib.w - 36, 4, *frac, *col);
    }
}

// ---------------------------------------------------------------- окно + перетаскивание

unsafe extern "system" fn wnd_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            // Всё окно можно перетаскивать за любую точку
            LRESULT(HTCAPTION as isize)
        }
        WM_EXITSIZEMOVE => {
            let mut rc = windows::Win32::Foundation::RECT::default();
            if GetWindowRect(h, &mut rc).is_ok() {
                let kind_id = GetWindowLongPtrW(h, GWLP_USERDATA);
                let kind = match kind_id {
                    1 => Some(Kind::Clock),
                    2 => Some(Kind::Music),
                    3 => Some(Kind::Sys),
                    _ => None,
                };
                if let Some(k) = kind {
                    if let Ok(mut q) = MOVED.lock() {
                        q.push((k, [rc.left, rc.top]));
                    }
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

struct Slot {
    kind_id: isize,
    class: PCWSTR,
    w: i32,
    h: i32,
    hwnd: Option<HWND>,
    dib: Option<Dib>,
    pos: [i32; 2],
    last_on_top: Option<bool>,
}

impl Slot {
    fn new(kind_id: isize, class: PCWSTR, w: i32, h: i32) -> Self {
        Self { kind_id, class, w, h, hwnd: None, dib: None, pos: [40, 40], last_on_top: None }
    }

    fn ensure(&mut self, pos: [i32; 2]) -> Option<(HWND, &mut Dib)> {
        if self.hwnd.is_none() {
            unsafe {
                let inst = GetModuleHandleW(None).ok()?;
                let wc = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: HINSTANCE::from(inst), lpszClassName: self.class, ..Default::default() };
                RegisterClassW(&wc);
                let h = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    self.class,
                    w!("Островок — виджет"),
                    WS_POPUP,
                    pos[0],
                    pos[1],
                    self.w,
                    self.h,
                    None,
                    None,
                    HINSTANCE::from(inst),
                    None,
                )
                .ok()?;
                SetWindowLongPtrW(h, GWLP_USERDATA, self.kind_id);
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                self.hwnd = Some(h);
                self.pos = pos;
                self.last_on_top = None;
            }
        }
        if self.dib.is_none() {
            self.dib = Dib::new(self.w, self.h);
        }
        let h = self.hwnd?;
        let d = self.dib.as_mut()?;
        Some((h, d))
    }

    fn present(&mut self, pos: [i32; 2], on_top: bool) {
        let (Some(h), Some(d)) = (self.hwnd, self.dib.as_ref()) else { return };
        unsafe {
            let screen = GetDC(None);
            let mut rc = windows::Win32::Foundation::RECT::default();
            let cur = if GetWindowRect(h, &mut rc).is_ok() { [rc.left, rc.top] } else { pos };
            let pt = POINT { x: cur[0], y: cur[1] };
            let size = SIZE { cx: d.w, cy: d.h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(h, screen, Some(&pt), Some(&size), d.dc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(None, screen);
            if self.last_on_top != Some(on_top) {
                let z = if on_top { HWND_TOPMOST } else { HWND_BOTTOM };
                let _ = SetWindowPos(h, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                self.last_on_top = Some(on_top);
            }
        }
    }

    fn drop_win(&mut self) {
        if let Some(mut d) = self.dib.take() {
            d.free();
        }
        if let Some(h) = self.hwnd.take() {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
        self.last_on_top = None;
    }
}

fn run() {
    let mut clock = Slot::new(1, w!("OstrovokWidgetClock"), 220, 108);
    let mut music = Slot::new(2, w!("OstrovokWidgetMusic"), 264, 96);
    let mut sys = Slot::new(3, w!("OstrovokWidgetSys"), 240, 120);
    let mut last_draw = Instant::now() - Duration::from_secs(2);
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
            }
        }
        let st = STATE.lock().ok().and_then(|g| g.clone());
        let Some(s) = st else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let hide_all = crate::quiet::in_game();
        if last_draw.elapsed() >= Duration::from_millis(500) {
            last_draw = Instant::now();
            if s.clock && !hide_all {
                if let Some((_h, d)) = clock.ensure(s.clock_pos) {
                    draw_clock(d, &s);
                    clock.present(s.clock_pos, s.on_top);
                }
            } else {
                clock.drop_win();
            }
            if s.music && !hide_all {
                if let Some((_h, d)) = music.ensure(s.music_pos) {
                    draw_music(d, &s);
                    music.present(s.music_pos, s.on_top);
                }
            } else {
                music.drop_win();
            }
            if s.sys && !hide_all {
                if let Some((_h, d)) = sys.ensure(s.sys_pos) {
                    draw_sys(d, &s);
                    sys.present(s.sys_pos, s.on_top);
                }
            } else {
                sys.drop_win();
            }
        }
        let any = !hide_all && (s.clock || s.music || s.sys);
        std::thread::sleep(Duration::from_millis(if any { 40 } else { 300 }));
    }
}

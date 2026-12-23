//! Новогоднее настроение на всю Windows: тихий снег с глубиной и тёплая гирлянда-нить над панелью задач.
//!
//! Рисует отдельное окно на мониторе острова: прозрачное (UpdateLayeredWindow — работает на любой
//! видеокарте, без чёрного фона, который даёт прозрачное OpenGL-окно на AMD/Intel), сквозь него
//! проходят щелчки и оно не берёт фокус.
//! Рисование — на процессоре, но стираются только места, где что-то было:
//! когда идёт одна гирлянда, окно сжимается до полосы над панелью задач и обновляется 12 раз в секунду.
//! В полноэкранной игре, на экране блокировки и при выключенном настроении окна нет совсем, а поток спит.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Что хочет интерфейс острова (ставится каждый кадр, дёшево).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Want {
    /// новогоднее настроение включено и сейчас сезон
    pub on: bool,
    pub snow: bool,
    /// снег только когда активен рабочий стол (а не поверх программ)
    pub desk_only: bool,
    /// сугробы на верхнем крае видимых окон
    pub win_snow: bool,
    pub garland: bool,
    /// точка на мониторе острова (пиксели экрана)
    pub at: (i32, i32),
}

static WANT: Mutex<Want> = Mutex::new(Want { on: false, snow: false, desk_only: false, win_snow: false, garland: false, at: (0, 0) });
static STARTED: AtomicBool = AtomicBool::new(false);

pub fn set(w: Want) {
    if let Ok(mut cur) = WANT.lock() {
        *cur = w;
    }
    if w.on && (w.snow || w.garland || w.win_snow) && !STARTED.swap(true, Ordering::Relaxed) {
        let _ = std::thread::Builder::new().name("winter".into()).spawn(run);
    }
}

/// Новогодний сезон: с 20 ноября по 14 января (старый Новый год).
pub fn season(month: u32, day: u32) -> bool {
    (month == 11 && day >= 20) || month == 12 || (month == 1 && day <= 14)
}

/// Строка для главной: «до Нового года 33 дня», «Новый год — завтра», «С Новым годом!».
pub fn countdown_line(date: chrono::NaiveDate) -> Option<String> {
    use chrono::Datelike;
    if !season(date.month(), date.day()) {
        return None;
    }
    if date.month() == 1 {
        return Some("С Новым годом!".into());
    }
    let ny = chrono::NaiveDate::from_ymd_opt(date.year() + 1, 1, 1)?;
    let days = (ny - date).num_days();
    Some(match days {
        1 => "Новый год — завтра".into(),
        n => format!("до Нового года {}", crate::count_ru(n as usize, ["день", "дня", "дней"])),
    })
}

/// Обратный отсчёт в пилюле: секунды до полуночи в последнюю минуту 31 декабря.
pub fn last_seconds(month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Option<u32> {
    (month == 12 && day == 31 && hour == 23 && minute == 59).then(|| 60 - second)
}

/// «С Новым годом!» в пилюле: первые 10 минут 1 января.
pub fn greeting_time(month: u32, day: u32, hour: u32, minute: u32) -> bool {
    month == 1 && day == 1 && hour == 0 && minute < 10
}

// ---------------------------------------------------------------- рисование

/// Холст: DIB-секция, пиксели BGRA с умноженной альфой. Координаты рисования — от левого верхнего
/// угла монитора; холст может покрывать только полосу монитора (сдвиг oy).
struct Canvas {
    w: i32,
    h: i32,
    oy: i32,
    px: *mut u32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    /// где рисовали в прошлом кадре (в координатах холста) — только это и стираем
    dirty: Vec<[i32; 4]>,
}

impl Canvas {
    fn new(w: i32, h: i32, oy: i32) -> Option<Canvas> {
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
            let bmp = match CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, windows::Win32::Foundation::HANDLE::default(), 0) {
                Ok(b) if !bits.is_null() => b,
                Ok(b) => {
                    let _ = DeleteObject(b);
                    let _ = DeleteDC(dc);
                    return None;
                }
                Err(_) => {
                    let _ = DeleteDC(dc);
                    return None;
                }
            };
            let old = SelectObject(dc, bmp);
            let px = bits as *mut u32;
            std::ptr::write_bytes(px, 0, (w * h) as usize);
            Some(Canvas { w, h, oy, px, dc, bmp, old, dirty: Vec::new() })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: px указывает на w*h пикселей DIB-секции, живущей вместе с холстом
        unsafe { std::slice::from_raw_parts_mut(self.px, (self.w * self.h) as usize) }
    }

    /// Стирает всё нарисованное в прошлом кадре.
    fn clear_dirty(&mut self) {
        let mut rects = std::mem::take(&mut self.dirty);
        let w = self.w as usize;
        let px = self.pixels();
        for [x0, y0, x1, y1] in &rects {
            for y in *y0..*y1 {
                let row = y as usize * w;
                px[row + *x0 as usize..row + *x1 as usize].fill(0);
            }
        }
        rects.clear();
        self.dirty = rects;
    }

    /// Прямоугольник в координатах монитора → обрезанный по холсту; None — вне холста.
    fn clip(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<[i32; 4]> {
        let r = [
            (x0.floor() as i32).max(0),
            ((y0.floor() as i32) - self.oy).max(0),
            (x1.ceil() as i32).min(self.w),
            ((y1.ceil() as i32) - self.oy).min(self.h),
        ];
        (r[0] < r[2] && r[1] < r[3]).then_some(r)
    }

    fn mark(&mut self, r: [i32; 4]) {
        self.dirty.push(r);
    }

    /// Наложить цвет (0…1) с непрозрачностью a поверх пикселя.
    #[inline]
    fn over(px: &mut u32, c: [f32; 3], a: f32) {
        if a <= 0.002 {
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
        let or = (c[0] * a * 255.0 + dr * k).min(255.0) as u32;
        let og = (c[1] * a * 255.0 + dg * k).min(255.0) as u32;
        let ob = (c[2] * a * 255.0 + db * k).min(255.0) as u32;
        *px = (oa << 24) | (or << 16) | (og << 8) | ob;
    }

    /// Круг с мягким краем шириной soft.
    fn disc(&mut self, cx: f32, cy: f32, r: f32, c: [f32; 3], a: f32, soft: f32) {
        if a <= 0.004 {
            return;
        }
        let e = r + soft + 1.0;
        let Some(b) = self.clip(cx - e, cy - e, cx + e, cy + e) else { return };
        self.mark(b);
        let (w, oy) = (self.w as usize, self.oy as f32);
        let px = self.pixels();
        for y in b[1]..b[3] {
            let dy = y as f32 + oy + 0.5 - cy;
            for x in b[0]..b[2] {
                let dx = x as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = ((r - d) / soft.max(0.5) + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    Self::over(&mut px[y as usize * w + x as usize], c, a * cov);
                }
            }
        }
    }

    /// Мягкое пятно с гауссовым спадом: видимый радиус около r, без резкого края.
    fn blob(&mut self, cx: f32, cy: f32, r: f32, c: [f32; 3], a: f32) {
        if a <= 0.004 {
            return;
        }
        let e = r * 2.0;
        let Some(b) = self.clip(cx - e, cy - e, cx + e, cy + e) else { return };
        self.mark(b);
        let (w, oy) = (self.w as usize, self.oy as f32);
        let inv = 1.0 / (r * r);
        let px = self.pixels();
        for y in b[1]..b[3] {
            let dy = y as f32 + oy + 0.5 - cy;
            for x in b[0]..b[2] {
                let dx = x as f32 + 0.5 - cx;
                let t2 = (dx * dx + dy * dy) * inv;
                if t2 < 4.0 {
                    Self::over(&mut px[y as usize * w + x as usize], c, a * (-1.8 * t2).exp());
                }
            }
        }
    }

    /// Снежинка-кристалл с центром (cx, cy): шесть лучей длины len, на крупных — по две пары веточек.
    /// Снежинка симметрична, поэтому каждый пиксель сводится к сектору одного луча (угол по модулю 60°,
    /// отражение по оси луча) — и проверяется только против трёх отрезков, а не тридцати.
    #[allow(clippy::too_many_arguments)]
    fn crystal(&mut self, cx: f32, cy: f32, len: f32, rot: f32, branchy: bool, width: f32, c: [f32; 3], a: f32) {
        if a <= 0.004 {
            return;
        }
        let reach = len + width + 1.0;
        let Some(b) = self.clip(cx - reach, cy - reach, cx + reach, cy + reach) else { return };
        self.mark(b);
        let (bs, bc) = 0.85f32.sin_cos();
        let mut segs = [[0.0, 0.0, len, 0.0]; 3];
        let mut n = 1;
        if branchy {
            for (at, bl) in [(0.5, 0.34), (0.78, 0.2)] {
                segs[n] = [len * at, 0.0, len * at + bc * len * bl, bs * len * bl];
                n += 1;
            }
        }
        let segs = &segs[..n];
        let (w, oy) = (self.w as usize, self.oy as f32);
        let half = width * 0.5;
        let reach2 = reach * reach;
        const SECTOR: f32 = std::f32::consts::FRAC_PI_3;
        let px = self.pixels();
        for y in b[1]..b[3] {
            let py = y as f32 + oy + 0.5 - cy;
            for x in b[0]..b[2] {
                let qx0 = x as f32 + 0.5 - cx;
                let r2 = qx0 * qx0 + py * py;
                if r2 > reach2 {
                    continue;
                }
                let r = r2.sqrt();
                let mut ang = py.atan2(qx0) - rot;
                ang -= (ang / SECTOR).round() * SECTOR;
                let (sn, cs) = ang.abs().sin_cos();
                let (lx, ly) = (r * cs, r * sn);
                let mut d = f32::MAX;
                for g in segs {
                    let (ex, ey) = (g[2] - g[0], g[3] - g[1]);
                    let (qx, qy) = (lx - g[0], ly - g[1]);
                    let l2 = ex * ex + ey * ey;
                    let t = if l2 > 0.0 { ((qx * ex + qy * ey) / l2).clamp(0.0, 1.0) } else { 0.0 };
                    let (dx, dy) = (qx - ex * t, qy - ey * t);
                    d = d.min(dx * dx + dy * dy);
                }
                let cov = (half + 0.5 - d.sqrt()).clamp(0.0, 1.0);
                if cov > 0.0 {
                    Self::over(&mut px[y as usize * w + x as usize], c, a * cov);
                }
            }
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

/// Простой генератор случайных чисел (xorshift) — точность тут не нужна.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

/// Снежинка-кристалл: шесть лучей с веточками, медленно поворачивается на лету.
/// Мелкие — простые звёздочки, крупные — с веточками; крупные падают быстрее и сильнее сносятся ветром.
struct Flake {
    x: f32,
    y: f32,
    /// длина луча
    len: f32,
    vy: f32,
    sway: f32,
    freq: f32,
    phase: f32,
    a: f32,
    rot: f32,
    spin: f32,
}

const SNOW: [f32; 3] = [0.93, 0.97, 1.0];

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Сцена в координатах монитора острова.
struct Scene {
    w: f32,
    h: f32,
    /// линия, над которой висит гирлянда: верх панели задач (или низ экрана)
    line: f32,
    s: f32,
    flakes: Vec<Flake>,
    light_seed: Vec<(f32, f32)>,
    rng: Rng,
    t: f32,
}

/// Открытый участок верхнего края окна (в координатах монитора).
#[derive(Clone, Copy, Debug, PartialEq)]
struct WinSpan {
    id: u64,
    win_l: f32,
    win_r: f32,
    top: f32,
    l: f32,
    r: f32,
    alpha: f32,
}

/// Плавное появление снега после остановки окна (сразу гасится при движении, мягко ложится обратно через 180 мс).
fn snow_alpha(stationary_secs: Option<f32>) -> f32 {
    match stationary_secs {
        None => 1.0,
        Some(s) => smooth(0.18, 0.44, s),
    }
}

/// Вычисляет видимые отрезки верхних границ окон по порядку Z (спереди назад).
fn visible_top_spans(windows: &[(u64, [i32; 4])], mon: [i32; 4], max_spans: usize) -> Vec<WinSpan> {
    let mut occluders: Vec<[i32; 4]> = Vec::new();
    let mut out = Vec::new();
    for &(id, rect) in windows {
        let (wl, wt, wr, wb) = (rect[0], rect[1], rect[2], rect[3]);
        if wr - wl < 120 || wb - wt < 60 {
            continue;
        }
        // рисуем сугробы только на окнах, чей верхний край не упёрт в край монитора
        if wt >= mon[1] + 4 && wt <= mon[3] - 48 && out.len() < max_spans {
            let clip_l = wl.max(mon[0]);
            let clip_r = wr.min(mon[2]);
            if clip_r - clip_l >= 60 {
                let mut segs = vec![(clip_l, clip_r)];
                for occ in &occluders {
                    if occ[1] <= wt + 2 && occ[3] >= wt - 10 {
                        let mut next = Vec::with_capacity(segs.len() + 1);
                        for (a, b) in segs {
                            if occ[2] <= a || occ[0] >= b {
                                next.push((a, b));
                            } else {
                                if occ[0] > a {
                                    next.push((a, occ[0]));
                                }
                                if occ[2] < b {
                                    next.push((occ[2], b));
                                }
                            }
                        }
                        segs = next;
                        if segs.is_empty() {
                            break;
                        }
                    }
                }
                for (a, b) in segs {
                    // отступаем только от реальных скруглённых углов окна, не от места перекрытия
                    let sl = if a == wl { a + 8 } else { a };
                    let sr = if b == wr { b - 8 } else { b };
                    if sr - sl >= 36 && out.len() < max_spans {
                        out.push(WinSpan {
                            id,
                            win_l: (wl - mon[0]) as f32,
                            win_r: (wr - mon[0]) as f32,
                            top: (wt - mon[1]) as f32,
                            l: (sl - mon[0]) as f32,
                            r: (sr - mon[0]) as f32,
                            alpha: 1.0,
                        });
                    }
                }
            }
        }
        // само окно (включая развёрнутые) учитываем как перекрывающее для окон глубже
        if wr > mon[0] && wl < mon[2] && wb > mon[1] && wt < mon[3] {
            occluders.push(rect);
        }
    }
    out
}

fn collect_windows_raw(own_pid: u32) -> Vec<(u64, [i32; 4])> {
    let mut wins: Vec<(u64, [i32; 4])> = Vec::with_capacity(24);
    unsafe {
        let mut h = GetTopWindow(None).unwrap_or_default();
        let mut seen = 0usize;
        while !h.0.is_null() && seen < 80 {
            seen += 1;
            let cur = h;
            h = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
            if !IsWindowVisible(cur).as_bool() || IsIconic(cur).as_bool() {
                continue;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(cur, Some(&mut pid));
            if pid == own_pid {
                continue;
            }
            let ex = GetWindowLongW(cur, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOOLWINDOW.0) != 0 || (ex & WS_EX_TRANSPARENT.0) != 0 {
                continue;
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(cur, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, std::mem::size_of::<u32>() as u32).is_ok() && cloaked != 0 {
                continue;
            }
            let mut buf = [0u16; 64];
            let n = GetClassNameW(cur, &mut buf) as usize;
            let cls = String::from_utf16_lossy(&buf[..n]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "OstrovokWinter"
                    | "ApplicationFrameInputSinkWindow"
                    | "Windows.UI.Core.CoreWindow"
            ) {
                continue;
            }
            let mut rc = RECT::default();
            let got = DwmGetWindowAttribute(cur, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rc as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32).is_ok()
                || GetWindowRect(cur, &mut rc).is_ok();
            if !got {
                continue;
            }
            wins.push((cur.0 as usize as u64, [rc.left, rc.top, rc.right, rc.bottom]));
        }
    }
    wins
}

fn collect_window_spans(
    mon: [i32; 4],
    own_pid: u32,
    motion: &mut std::collections::HashMap<u64, ([i32; 4], Option<Instant>)>,
    seeded: &mut bool,
    now: Instant,
) -> (Vec<WinSpan>, bool) {
    let wins = collect_windows_raw(own_pid);
    let mut alive = std::collections::HashSet::with_capacity(wins.len());
    let mut any_moving = false;
    for &(id, rect) in &wins {
        alive.insert(id);
        match motion.get_mut(&id) {
            Some((prev, moved_at)) => {
                if *prev != rect {
                    *prev = rect;
                    *moved_at = Some(now);
                    any_moving = true;
                } else if let Some(t) = *moved_at {
                    let s = now.duration_since(t).as_secs_f32();
                    if s < 0.50 {
                        any_moving = true;
                    } else {
                        *moved_at = None;
                    }
                }
            }
            None => {
                // при первом скане показываем снег сразу; на свежеоткрытом окне — плавно оседает
                let moved_at = if *seeded { Some(now) } else { None };
                if moved_at.is_some() {
                    any_moving = true;
                }
                motion.insert(id, (rect, moved_at));
            }
        }
    }
    motion.retain(|id, _| alive.contains(id));
    *seeded = true;
    let mut spans = visible_top_spans(&wins, mon, 20);
    spans.retain_mut(|sp| {
        let stationary = motion.get(&sp.id).and_then(|(_, m)| m.map(|t| now.duration_since(t).as_secs_f32()));
        sp.alpha = snow_alpha(stationary);
        sp.alpha > 0.01
    });
    (spans, any_moving)
}

impl Scene {
    fn new(w: i32, h: i32, line: i32) -> Scene {
        let s = (h as f32 / 1080.0).clamp(1.0, 3.0);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ ((w as u64) << 20) ^ h as u64);
        let light_seed = (0..512).map(|_| (rng.range(0.5, 1.4), rng.range(0.0, std::f32::consts::TAU))).collect();
        Scene { w: w as f32, h: h as f32, line: line as f32, s, flakes: Vec::new(), light_seed, rng, t: 0.0 }
    }

    fn target_flakes(&self) -> usize {
        ((self.w * self.h) / (1920.0 * 1080.0) * 34.0) as usize
    }

    /// Нужна ли полноэкранная картинка (иначе хватит полосы у панели задач).
    fn needs_full(&self, snowing: bool) -> bool {
        snowing || !self.flakes.is_empty()
    }

    fn spawn_flake(&mut self) -> Flake {
        let s = self.s;
        // размер: больше мелких, крупные редки
        let k = self.rng.next().powf(1.6);
        let len = 3.2 + 7.5 * k;
        let spin = self.rng.range(0.15, 0.6) * if self.rng.next() < 0.5 { -1.0 } else { 1.0 };
        Flake {
            x: self.rng.range(-20.0, self.w + 20.0),
            y: self.rng.range(-30.0 * s, -10.0),
            len: len * s,
            vy: (18.0 + 26.0 * k) * s * self.rng.range(0.9, 1.1),
            sway: self.rng.range(8.0, 22.0) * s,
            freq: self.rng.range(0.15, 0.45),
            phase: self.rng.range(0.0, std::f32::consts::TAU),
            a: 0.5 + 0.35 * k,
            rot: self.rng.range(0.0, std::f32::consts::TAU),
            spin,
        }
    }

    fn step(&mut self, dt: f32, snowing: bool) {
        self.t += dt;
        let s = self.s;
        let target = self.target_flakes();
        if snowing && self.flakes.len() < target {
            // снегопад начинается постепенно, а не стеной
            let n = ((target as f32 * dt / 5.0).ceil() as usize).min(target - self.flakes.len());
            for _ in 0..n {
                let f = self.spawn_flake();
                self.flakes.push(f);
            }
        }
        let wind = (7.0 * (self.t * 0.06).sin() + 4.0 * (self.t * 0.021 + 1.0).sin()) * s;
        let (w, h, t) = (self.w, self.h, self.t);
        self.flakes.retain_mut(|f| {
            f.y += f.vy * dt;
            // крупные (ближние) сносит ветром сильнее — так видна глубина
            let near = 0.5 + f.len / (10.7 * s);
            f.rot += f.spin * dt;
            f.x += (wind * near + f.sway * f.freq * std::f32::consts::TAU * (f.freq * std::f32::consts::TAU * t + f.phase).cos() * 0.3) * dt;
            f.y < h + 30.0 && f.x > -80.0 && f.x < w + 80.0
        });
    }

    fn draw(&mut self, cv: &mut Canvas, garland: bool, spans: &[WinSpan]) {
        cv.clear_dirty();
        let s = self.s;
        let h = self.h;
        if !spans.is_empty() {
            self.draw_win_snow(cv, spans);
        }
        for f in &self.flakes {
            // появляются сверху и растворяются у низа экрана, а не обрываются
            let fade = smooth(0.0, 90.0 * s, f.y) * (1.0 - smooth(h * 0.8, h, f.y));
            if fade <= 0.01 {
                continue;
            }
            // лёгкий ореол — снежинка светится, а не выглядит вырезанной
            cv.blob(f.x, f.y, f.len * 0.8, SNOW, 0.07 * f.a * fade);
            let width = (0.55 + f.len * 0.035) * s.sqrt();
            cv.crystal(f.x, f.y, f.len, f.rot, f.len > 5.0 * s, width, SNOW, f.a * fade);
            cv.disc(f.x, f.y, width * 0.9, SNOW, f.a * fade, 0.6);
        }
        if garland {
            self.draw_garland(cv);
        }
    }

    /// Аккуратные сугробы, лежащие на верхнем крае видимых окон (узор привязан к конкретному окну).
    fn draw_win_snow(&self, cv: &mut Canvas, spans: &[WinSpan]) {
        let s = self.s;
        let max_up = 9.5 * s;
        let max_dn = 6.5 * s;
        for sp in spans {
            if sp.alpha <= 0.01 {
                continue;
            }
            let fade_a = sp.alpha.clamp(0.0, 1.0);
            let Some(b) = cv.clip(sp.l - 1.0, sp.top - max_up, sp.r + 1.0, sp.top + max_dn) else { continue };
            cv.mark(b);
            let h0 = (sp.id.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as f32 / u32::MAX as f32;
            let p1 = h0 * std::f32::consts::TAU;
            let p2 = p1 * 1.73 + 1.2;
            let p3 = p1 * 2.91 + 0.7;
            let win_w = (sp.win_r - sp.win_l).max(1.0);
            let (cw, oy) = (cv.w as usize, cv.oy as f32);
            let px = cv.pixels();
            for x in b[0]..b[2] {
                let fx = x as f32 + 0.5;
                if fx < sp.l || fx > sp.r {
                    continue;
                }
                let lx = fx - sp.win_l;
                // плавные сугробы, сходящие на нет к настоящим скруглённым углам окна
                let end_taper = smooth(sp.win_l + 5.0 * s, sp.win_l + 24.0 * s, fx) * (1.0 - smooth(sp.win_r - 24.0 * s, sp.win_r - 5.0 * s, fx));
                if end_taper <= 0.01 {
                    continue;
                }
                let wave = 0.50
                    + 0.24 * (lx / (46.0 * s) + p1).sin()
                    + 0.16 * (lx / (21.0 * s) + p2).sin()
                    + 0.10 * (lx / (11.5 * s) + p3).sin();
                // верхняя горка сугроба и лёгкий наплыв вниз на кромку окна
                let up = (2.0 + 4.6 * wave) * s * end_taper;
                let dn = (0.8 + 1.3 * (0.5 + 0.5 * (lx / (29.0 * s) + p2).cos())) * s * end_taper;
                // изредка маленькие сосульки на широких участках
                let icicle_phase = (lx / (115.0 * s) + h0 * 5.0).sin();
                let icicle = if win_w > 220.0 * s && icicle_phase > 0.965 {
                    let k = ((icicle_phase - 0.965) / 0.035).clamp(0.0, 1.0);
                    k * k * 3.6 * s * end_taper
                } else {
                    0.0
                };
                let y_top = sp.top - up;
                let y_bot = sp.top + dn + icicle;
                // редкий тихий блеск на гребне
                let spark = ((lx / (17.0 * s) + p3).sin() * (self.t * 1.4 + lx * 0.07 + p1).sin()).max(0.0).powi(10);
                for y in b[1]..b[3] {
                    let fy = y as f32 + oy + 0.5;
                    // мягкая контактная тень под снегом — читается даже на белых заголовках
                    if fy >= sp.top + dn * 0.55 && fy <= sp.top + dn + 1.7 * s {
                        let st = 1.0 - ((fy - (sp.top + dn * 0.55)) / (dn * 0.45 + 1.7 * s)).clamp(0.0, 1.0);
                        Canvas::over(&mut px[y as usize * cw + x as usize], [0.08, 0.12, 0.20], 0.28 * st * end_taper * fade_a);
                    }
                    let d_top = fy - y_top;
                    let d_bot = y_bot - fy;
                    let cov = (d_top.min(d_bot) + 0.65).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let t = ((fy - y_top) / (y_bot - y_top).max(0.5)).clamp(0.0, 1.0);
                        let is_ice = fy > sp.top + dn;
                        let col = if is_ice {
                            [0.86, 0.94, 1.0]
                        } else {
                            // светлый тёпло-белый гребень и холодная нижняя кромка
                            let sh = t * t;
                            [0.99 - 0.14 * sh, 0.995 - 0.09 * sh, 1.0 - 0.02 * sh]
                        };
                        let alpha = if is_ice { 0.58 * cov } else { (0.86 + 0.10 * (1.0 - t)) * cov } * fade_a;
                        Canvas::over(&mut px[y as usize * cw + x as usize], col, alpha);
                        // яркий микро-блик по самому верху сугроба
                        if !is_ice && d_top >= -0.3 && d_top <= 1.2 * s {
                            let crest = 1.0 - (d_top / (1.2 * s)).clamp(0.0, 1.0);
                            Canvas::over(&mut px[y as usize * cw + x as usize], [1.0, 1.0, 1.0], (0.35 + 0.55 * spark) * crest * cov * fade_a);
                        }
                    }
                }
            }
        }
    }

    /// Нежная тонкая нить-роса с крошечными тёплыми микро-светодиодами (без огромных ламп).
    fn draw_garland(&mut self, cv: &mut Canvas) {
        let s = self.s;
        let top = self.line - 18.0 * s;
        let sag = 8.5 * s;
        let n = (self.w / (270.0 * s)).round().max(1.0);
        let span = self.w / n;
        let wire_y = |x: f32| {
            let u = (x / span).fract() * 2.0 - 1.0;
            top + sag * (1.0 - u * u)
        };
        // сверхтонкая проволока с мягким краем
        if let Some(b) = cv.clip(0.0, top - 1.5, self.w, top + sag + 3.0 * s) {
            cv.mark(b);
            let (w, oy) = (cv.w as usize, cv.oy as f32);
            let th = 0.48 * s;
            let px = cv.pixels();
            for x in b[0]..b[2] {
                let wy = wire_y(x as f32 + 0.5);
                for y in b[1]..b[3] {
                    let fy = y as f32 + oy + 0.5;
                    let cov = (th + 0.45 - (fy - wy).abs()).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        Canvas::over(&mut px[y as usize * w + x as usize], [0.22, 0.21, 0.20], 0.46 * cov);
                    }
                }
            }
        }
        // едва заметные крепления в вершинах дуг
        let mut anchor_x = 0.0;
        while anchor_x <= self.w + 1.0 {
            cv.disc(anchor_x, top, 0.95 * s, [0.20, 0.19, 0.18], 0.62, 0.45 * s);
            anchor_x += span;
        }
        // спокойная палитра микро-диодов: шампанское, тёплый белый, жемчуг, мягкий мёд
        const PALETTE: [([f32; 3], [f32; 3]); 4] = [
            ([1.00, 0.84, 0.58], [1.00, 0.98, 0.93]),
            ([1.00, 0.92, 0.78], [1.00, 0.99, 0.96]),
            ([0.96, 0.94, 1.00], [1.00, 1.00, 1.00]),
            ([1.00, 0.78, 0.46], [1.00, 0.96, 0.88]),
        ];
        let step = 24.0 * s;
        let count = (self.w / step) as usize + 1;
        for i in 0..count {
            let x = (i as f32 + 0.5) * step;
            if x > self.w + 10.0 {
                break;
            }
            let wy = wire_y(x);
            let (speed, phase) = self.light_seed[i % self.light_seed.len()];
            let drop = (0.6 + 1.4 * ((i as f32 * 1.91).sin().abs())) * s;
            let breathe = 0.74 + 0.26 * (self.t * speed * 0.85 + phase).sin();
            let wave = ((x / (560.0 * s)) - self.t * 0.24).sin().max(0.0).powi(8);
            let b = (breathe + 0.26 * wave).min(1.0);
            let (glow, hot) = PALETTE[i % PALETTE.len()];
            let ly = wy + drop;

            // деликатное сияние (маленький ореол, без рыжих пятен)
            cv.blob(x, ly, 9.0 * s, glow, 0.068 * b);
            cv.blob(x, ly, 4.0 * s, glow, 0.22 * b);
            // сам микро-диод «капля росы» + острая белая сердцевина
            cv.disc(x, ly, 1.15 * s, hot, 0.94 * b, 0.55 * s);
            cv.disc(x, ly, 0.55 * s, [1.0, 1.0, 1.0], 0.96 * b, 0.35 * s);
        }
    }
}

// ---------------------------------------------------------------- окно

unsafe extern "system" fn wnd_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(h, msg, wp, lp)
}

/// Окно создаётся, только когда есть что показать, и уничтожается в игре и при выключении:
/// спрятанное, но живое окно «поверх всех» во время игры античиты могли бы принять за оверлей.
/// От записи экрана его не прячем — обычное окно, снег виден и на скриншотах.
fn create_window() -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let wc = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: HINSTANCE::from(inst), lpszClassName: w!("OstrovokWinter"), ..Default::default() };
        // повторная регистрация после пересоздания окна вернёт 0 — класс уже есть, это не ошибка
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("OstrovokWinter"),
            w!("Островок — зима"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            HINSTANCE::from(inst),
            None,
        )
        .ok()
    }
}

/// Монитор для точки и линия гирлянды относительно его верха.
fn monitor(at: (i32, i32)) -> ([i32; 4], i32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let (m, wk) = (mi.rcMonitor, mi.rcWork);
            // панель задач снизу — линия по её верху; иначе — низ экрана
            let line = if wk.bottom < m.bottom && wk.left == m.left && wk.right == m.right { wk.bottom } else { m.bottom };
            ([m.left, m.top, m.right, m.bottom], line - m.top)
        } else {
            let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            ([0, 0, w, h], h)
        }
    }
}

fn desktop_active() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut buf = [0u16; 32];
        let n = GetClassNameW(fg, &mut buf) as usize;
        matches!(String::from_utf16_lossy(&buf[..n]).as_str(), "Progman" | "WorkerW")
    }
}

/// Экран заблокирован (на защищённом рабочем столе активного окна нет).
fn screen_away() -> bool {
    unsafe { GetForegroundWindow().0.is_null() }
}

/// Уничтожить окно и освободить холст.
fn drop_window(hwnd: &mut Option<HWND>, canvas: &mut Option<Canvas>) {
    if let Some(mut c) = canvas.take() {
        c.free();
    }
    if let Some(h) = hwnd.take() {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

fn run() {
    let mut hwnd: Option<HWND> = None;
    let mut canvas: Option<Canvas> = None;
    let mut scene: Option<(Scene, [i32; 4], i32)> = None;
    let mut shown = false;
    let mut last = Instant::now();
    let mut away_since: Option<Instant> = None;
    let mut create_failed = false;
    let mut game_at = Instant::now() - Duration::from_secs(1);
    let mut game_any = false;
    let mut motion: std::collections::HashMap<u64, ([i32; 4], Option<Instant>)> = std::collections::HashMap::new();
    let mut seeded = false;
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
            }
        }
        let want = WANT.lock().map(|w| *w).unwrap_or_default();
        // экран блокировки: короткие «нет активного окна» бывают и при переключении — ждём 2 с
        let away = if screen_away() {
            away_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2)
        } else {
            away_since = None;
            false
        };
        // игра на любом мониторе — сразу, без задержки, которой интерфейс сглаживает мигание острова
        // (опрос окон — два раза в секунду, не каждый кадр)
        if game_at.elapsed() >= Duration::from_millis(500) {
            game_at = Instant::now();
            // (тестовая копия на втором мониторе снимается и при игре на основном)
            game_any = !crate::test_mode() && crate::sys::fullscreen_app_active();
        }
        let game = crate::quiet::in_game() || game_any;
        let (mon, line) = monitor(want.at);
        let (w, h) = (mon[2] - mon[0], mon[3] - mon[1]);
        if !want.on || away || game || w <= 0 || h <= 0 {
            drop_window(&mut hwnd, &mut canvas);
            shown = false;
            if !want.on {
                // выключили — забываем сцену: при включении снег начнётся заново
                scene = None;
            }
            std::thread::sleep(Duration::from_millis(400));
            last = Instant::now();
            continue;
        }
        let desk_ok = !want.desk_only || desktop_active();
        let snowing = want.snow && desk_ok;
        if scene.as_ref().is_none_or(|(_, m, l)| *m != mon || *l != line) {
            scene = Some((Scene::new(w, h, line), mon, line));
        }
        let Some((sc, _, _)) = scene.as_mut() else { continue };
        if !desk_ok || !want.snow {
            // «только на рабочем столе»: открыли программу — снег над ней не доигрывает минуту
            sc.flakes.clear();
        }
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        sc.step(dt, snowing);
        let own_pid = std::process::id();
        let (spans, any_moving) = if want.win_snow {
            collect_window_spans(mon, own_pid, &mut motion, &mut seeded, Instant::now())
        } else {
            motion.clear();
            seeded = false;
            (Vec::new(), false)
        };
        let full = sc.needs_full(snowing);
        if !full && !want.garland && spans.is_empty() {
            if any_moving {
                // окно тащат прямо сейчас — быстро стираем старый кадр и ждём остановки
                if let Some(cv) = canvas.as_mut() {
                    cv.clear_dirty();
                    if let Some(win) = hwnd {
                        unsafe {
                            let screen = GetDC(None);
                            let pt = POINT { x: mon[0], y: mon[1] + cv.oy };
                            let size = SIZE { cx: cv.w, cy: cv.h };
                            let src = POINT { x: 0, y: 0 };
                            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                            let _ = UpdateLayeredWindow(win, screen, Some(&pt), Some(&size), cv.dc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                            ReleaseDC(None, screen);
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(16));
                continue;
            }
            drop_window(&mut hwnd, &mut canvas);
            shown = false;
            std::thread::sleep(Duration::from_millis(220));
            continue;
        }
        // окно: весь монитор при снегопаде, иначе минимальная полоса под гирлянду и/или сугробы (шаг 32 px)
        let (oy, ch) = if full {
            (0, h)
        } else {
            let mut min_y = h;
            let mut max_y = 0;
            if want.garland {
                min_y = min_y.min(((line as f32 - 42.0 * sc.s) as i32).max(0));
                max_y = max_y.max(((line as f32 + 12.0 * sc.s) as i32).min(h));
            }
            for sp in &spans {
                min_y = min_y.min(((sp.top - 12.0 * sc.s) as i32).max(0));
                max_y = max_y.max(((sp.top + 10.0 * sc.s) as i32).min(h));
            }
            let top = (min_y & !31).clamp(0, (h - 1).max(0));
            let bot = ((max_y + 31) & !31).clamp(top + 1, h);
            (top, bot - top)
        };
        if hwnd.is_none() {
            hwnd = create_window();
            if hwnd.is_none() {
                if !create_failed {
                    crate::store::log_err("зима: не удалось создать окно");
                    create_failed = true;
                }
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
        }
        let Some(win) = hwnd else { continue };
        if canvas.as_ref().is_none_or(|c| c.w != w || c.h != ch || c.oy != oy) {
            if let Some(mut c) = canvas.take() {
                c.free();
            }
            canvas = Canvas::new(w, ch.max(1), oy);
        }
        let Some(cv) = canvas.as_mut() else {
            std::thread::sleep(Duration::from_millis(1000));
            continue;
        };
        sc.draw(cv, want.garland, &spans);
        unsafe {
            let screen = GetDC(None);
            let pt = POINT { x: mon[0], y: mon[1] + oy };
            let size = SIZE { cx: cv.w, cy: cv.h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(win, screen, Some(&pt), Some(&size), cv.dc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(None, screen);
            if !shown {
                let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
                shown = true;
            }
        }
        let frame = if any_moving {
            Duration::from_millis(16)
        } else if full {
            Duration::from_millis(50)
        } else if !spans.is_empty() {
            Duration::from_millis(65)
        } else {
            Duration::from_millis(80)
        };
        std::thread::sleep(frame.saturating_sub(last.elapsed()));
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn season_bounds() {
        assert!(!season(11, 19));
        assert!(season(11, 20));
        assert!(season(12, 31));
        assert!(season(1, 14));
        assert!(!season(1, 15));
        assert!(!season(7, 1));
    }

    #[test]
    fn countdown_text() {
        let d = |m, day| chrono::NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        assert_eq!(countdown_line(d(11, 29)).as_deref(), Some("до Нового года 33 дня"));
        assert_eq!(countdown_line(d(12, 30)).as_deref(), Some("до Нового года 2 дня"));
        assert_eq!(countdown_line(d(12, 31)).as_deref(), Some("Новый год — завтра"));
        assert_eq!(countdown_line(d(12, 11)).as_deref(), Some("до Нового года 21 день"));
        assert_eq!(countdown_line(d(1, 3)).as_deref(), Some("С Новым годом!"));
        assert_eq!(countdown_line(d(11, 1)), None);
    }

    #[test]
    fn last_minute() {
        assert_eq!(last_seconds(12, 31, 23, 59, 50), Some(10));
        assert_eq!(last_seconds(12, 31, 23, 59, 0), Some(60));
        assert_eq!(last_seconds(12, 31, 23, 58, 59), None);
        assert!(greeting_time(1, 1, 0, 9));
        assert!(!greeting_time(1, 1, 0, 10));
    }

    #[test]
    fn snow_starts_gently_and_clears() {
        let mut sc = Scene::new(400, 300, 260);
        sc.step(1.0 / 25.0, true);
        assert!(sc.flakes.len() < sc.target_flakes().max(2), "снегопад начинается постепенно");
        for _ in 0..25 * 20 {
            sc.step(1.0 / 25.0, true);
        }
        assert!(!sc.flakes.is_empty());
        assert!(sc.flakes.len() <= sc.target_flakes());
        // снег выключили — снежинки долетают и окно может сжаться до полосы гирлянды
        for _ in 0..25 * 120 {
            sc.step(1.0 / 25.0, false);
        }
        assert!(sc.flakes.is_empty());
        assert!(!sc.needs_full(false));
    }

    #[test]
    fn win_snow_occlusion_and_skip_maximized() {
        let mon = [0, 0, 1920, 1080];
        let wins = [
            // развёрнутое сбоку слева перекрывает часть нижнего окна, но само у края экрана — без сугроба
            (1, [0, 0, 500, 1040]),
            // переднее окно посередине
            (2, [400, 140, 1000, 620]),
            // окно сзади: его верх перекрыт окном 2 по [400..1000]
            (3, [200, 160, 1300, 700]),
        ];
        let spans = visible_top_spans(&wins, mon, 10);
        // окно 1 пропущено (у mon.top), но перекрывает [400..500] окна 2; у окна 3 — только справа от 1000
        assert_eq!(spans.len(), 2);
        assert_eq!((spans[0].id, spans[0].l as i32, spans[0].r as i32), (2, 500, 992));
        assert_eq!((spans[1].id, spans[1].l as i32, spans[1].r as i32), (3, 1000, 1292));
    }

    #[test]
    fn snow_alpha_hides_while_moving() {
        assert_eq!(snow_alpha(None), 1.0);
        assert_eq!(snow_alpha(Some(0.0)), 0.0);
        assert_eq!(snow_alpha(Some(0.15)), 0.0);
        let mid = snow_alpha(Some(0.31));
        assert!(mid > 0.0 && mid < 1.0);
        assert_eq!(snow_alpha(Some(0.5)), 1.0);
    }
}

#[cfg(test)]
mod render_dump {
    use super::*;

    /// Рисует полосу гирлянды поверх тёмного и светлого фона в PNG (OSTROVOK_DUMP=путь).
    #[test]
    #[ignore]
    fn dump_garland() {
        let Some(path) = std::env::var_os("OSTROVOK_DUMP") else { return };
        let (w, h, line) = (900, 64, 54);
        let mut sc = Scene::new(w, 1080, line);
        sc.t = 3.0;
        let mut cv = Canvas::new(w, h, 0).unwrap();
        sc.draw(&mut cv, true, &[]);
        let mut img = image::RgbImage::new(w as u32, h as u32);
        let mut bad = 0;
        for (i, p) in cv.pixels().iter().enumerate() {
            let (a, r, g, b) = ((p >> 24) & 255, (p >> 16) & 255, (p >> 8) & 255, p & 255);
            if r > a || g > a || b > a {
                bad += 1;
            }
            let bg = if (i % w as usize) < 450 { 22 } else { 215 };
            let mix = |c: u32| (c + bg * (255 - a) / 255).min(255) as u8;
            img.put_pixel((i % w as usize) as u32, (i / w as usize) as u32, image::Rgb([mix(r), mix(g), mix(b)]));
        }
        img.save(path).unwrap();
        assert_eq!(bad, 0, "цвет больше альфы — неверная умноженная альфа");
    }

    /// Рисует сугробы на условных окнах (тёмном, светлом и частично перекрытом) в PNG (OSTROVOK_DUMP_WINSNOW=путь).
    #[test]
    #[ignore]
    fn dump_win_snow() {
        let Some(path) = std::env::var_os("OSTROVOK_DUMP_WINSNOW") else { return };
        let (w, h) = (900, 260);
        let mut sc = Scene::new(w, 1080, 1080);
        sc.t = 1.5;
        let wins = [(10, [40, 50, 420, 230]), (20, [340, 105, 840, 240])];
        let spans = visible_top_spans(&wins, [0, 0, w, h], 10);
        let mut cv = Canvas::new(w, h, 0).unwrap();
        sc.draw(&mut cv, false, &spans);
        let mut img = image::RgbImage::new(w as u32, h as u32);
        let mut bad = 0;
        for (i, p) in cv.pixels().iter().enumerate() {
            let (x, y) = ((i % w as usize) as i32, (i / w as usize) as i32);
            let (a, r, g, b) = ((p >> 24) & 255, (p >> 16) & 255, (p >> 8) & 255, p & 255);
            if r > a || g > a || b > a {
                bad += 1;
            }
            // фон: рабочий стол + тёмное переднее окно + светлое заднее окно
            let bg = if (40..420).contains(&x) && (50..230).contains(&y) {
                [28u32, 30, 36]
            } else if (340..840).contains(&x) && (105..240).contains(&y) {
                [235u32, 237, 240]
            } else {
                [18u32, 22, 30]
            };
            let mix = |c: u32, b: u32| (c + b * (255 - a) / 255).min(255) as u8;
            img.put_pixel(x as u32, y as u32, image::Rgb([mix(r, bg[0]), mix(g, bg[1]), mix(b, bg[2])]));
        }
        img.save(path).unwrap();
        assert_eq!(bad, 0, "цвет больше альфы — неверная умноженная альфа");
    }
}

#[cfg(test)]
mod snow_dump {
    use super::*;

    /// Крупный план снежинок поверх тёмного и светлого фона в PNG (OSTROVOK_DUMP_SNOW=путь).
    #[test]
    #[ignore]
    fn dump_snow() {
        let Some(path) = std::env::var_os("OSTROVOK_DUMP_SNOW") else { return };
        let (w, h) = (600, 300);
        let mut sc = Scene::new(w, 1080, 1080);
        for i in 0..12 {
            let mut f = sc.spawn_flake();
            f.x = 50.0 + (i % 6) as f32 * 100.0;
            f.y = 300.0 + (i / 6) as f32 * 150.0 - 225.0 + 300.0;
            f.len = (3.2 + 7.5 * (i as f32 / 11.0)) * sc.s;
            f.a = 0.5 + 0.35 * (i as f32 / 11.0);
            sc.flakes.push(f);
        }
        for f in &mut sc.flakes {
            f.y -= 300.0;
        }
        let mut cv = Canvas::new(w, h, 0).unwrap();
        sc.draw(&mut cv, false, &[]);
        let mut img = image::RgbImage::new(w as u32, h as u32);
        for (i, p) in cv.pixels().iter().enumerate() {
            let (a, r, g, b) = ((p >> 24) & 255, (p >> 16) & 255, (p >> 8) & 255, p & 255);
            let bg = if (i / w as usize) < 150 { 28 } else { 70 };
            let mix = |c: u32| (c + bg * (255 - a) / 255).min(255) as u8;
            img.put_pixel((i % w as usize) as u32, (i / w as usize) as u32, image::Rgb([mix(r), mix(g), mix(b)]));
        }
        img.save(path).unwrap();
    }
}

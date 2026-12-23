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
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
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
    pub garland: bool,
    /// точка на мониторе острова (пиксели экрана)
    pub at: (i32, i32),
}

static WANT: Mutex<Want> = Mutex::new(Want { on: false, snow: false, desk_only: false, garland: false, at: (0, 0) });
static STARTED: AtomicBool = AtomicBool::new(false);

pub fn set(w: Want) {
    if let Ok(mut cur) = WANT.lock() {
        *cur = w;
    }
    if w.on && !STARTED.swap(true, Ordering::Relaxed) {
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

    /// Отрезок с мягким краем шириной width (в координатах монитора).
    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: [f32; 3], a: f32) {
        if a <= 0.004 {
            return;
        }
        let pad = width * 0.5 + 1.5;
        let Some(b) = self.clip(x0.min(x1) - pad, y0.min(y1) - pad, x0.max(x1) + pad, y0.max(y1) + pad) else { return };
        self.mark(b);
        let (w, oy) = (self.w as usize, self.oy as f32);
        let (ex, ey) = (x1 - x0, y1 - y0);
        let l2 = ex * ex + ey * ey;
        let half = width * 0.5;
        let px = self.pixels();
        for y in b[1]..b[3] {
            let py = y as f32 + oy + 0.5;
            for x in b[0]..b[2] {
                let qx = x as f32 + 0.5 - x0;
                let qy = py - y0;
                let t = if l2 > 0.0 { ((qx * ex + qy * ey) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let d = ((qx - ex * t).powi(2) + (qy - ey * t).powi(2)).sqrt();
                let cov = (half + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    Self::over(&mut px[y as usize * w + x as usize], c, a * cov);
                }
            }
        }
    }

    /// Скруглённый цоколь лампочки (cx, top_y, half_w, h).
    fn cap(&mut self, cx: f32, top_y: f32, hw: f32, h: f32, c: [f32; 3], a: f32) {
        if a <= 0.004 {
            return;
        }
        let Some(b) = self.clip(cx - hw - 1.5, top_y - 1.5, cx + hw + 1.5, top_y + h + 1.5) else { return };
        self.mark(b);
        let (w, oy) = (self.w as usize, self.oy as f32);
        let cy = top_y + h * 0.5;
        let hh = h * 0.5;
        let r = 0.85 * hw.min(hh);
        let px = self.pixels();
        for y in b[1]..b[3] {
            let dy = (y as f32 + oy + 0.5 - cy).abs() - (hh - r);
            for x in b[0]..b[2] {
                let dx = (x as f32 + 0.5 - cx).abs() - (hw - r);
                let d = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    Self::over(&mut px[y as usize * w + x as usize], c, a * cov);
                }
            }
        }
    }

    /// Миниатюрная стеклянная лампа-капля (подвешена вертикально от neck_y вниз на len).
    fn bulb_glass(&mut self, cx: f32, neck_y: f32, r_bot: f32, r_top: f32, len: f32, glow: [f32; 3], hot: [f32; 3], b_val: f32) {
        if b_val <= 0.004 {
            return;
        }
        let pad = r_bot + 2.0;
        let Some(b) = self.clip(cx - pad, neck_y - 1.5, cx + pad, neck_y + len + r_bot + 2.0) else { return };
        self.mark(b);
        let (w, oy) = (self.w as usize, self.oy as f32);
        let px = self.pixels();
        for y in b[1]..b[3] {
            let py = y as f32 + oy + 0.5;
            let ty = ((py - neck_y) / len).clamp(0.0, 1.0);
            // профиль груши: узкая горловина, плавно расширяется к скруглённому донышку
            let s = ty * ty * (3.0 - 2.0 * ty);
            let rad = r_top + (r_bot - r_top) * s;
            let seg_y = neck_y + len * ty;
            let dy = py - seg_y;
            for x in b[0]..b[2] {
                let dx = x as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt() - rad;
                let cov = (0.6 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                // толщина стекла: центр ярче, края чуть теплее/насыщеннее
                let edge = ((-d) / rad.max(0.5)).clamp(0.0, 1.0);
                let core = edge.powf(0.55);
                let col = [
                    (glow[0] * (1.0 - core * 0.58) + hot[0] * core * 0.58).min(1.0),
                    (glow[1] * (1.0 - core * 0.62) + hot[1] * core * 0.62).min(1.0),
                    (glow[2] * (1.0 - core * 0.68) + hot[2] * core * 0.68).min(1.0),
                ];
                Self::over(&mut px[y as usize * w + x as usize], col, (0.72 + 0.28 * b_val) * cov);
                // блик на левой верхней стенке стекла
                let gx = (dx + r_bot * 0.34) / (r_bot * 0.34);
                let gy = (py - (neck_y + len * 0.68)) / (len * 0.32);
                let glint = (-2.6 * (gx * gx + gy * gy)).exp();
                if glint > 0.08 {
                    Self::over(&mut px[y as usize * w + x as usize], [1.0, 0.99, 0.96], 0.42 * glint * cov);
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

    fn draw(&mut self, cv: &mut Canvas, garland: bool) {
        cv.clear_dirty();
        let s = self.s;
        let h = self.h;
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

    /// Гирлянда: тёмный провисший провод с металлическими цоколями и тёплыми стеклянными лампами-каплями.
    /// Без дешёвых мелких точек и резкого мигания: только мягкое дыхание нитей накаливания и плавная волна.
    fn draw_garland(&mut self, cv: &mut Canvas) {
        let s = self.s;
        let top = self.line - 42.0 * s;
        let sag = 19.0 * s;
        let n = (self.w / (360.0 * s)).round().max(1.0);
        let span = self.w / n;
        // реалистичный провис: плавная цепная дуга (cosh-подобная парабола)
        let wire_y = |x: f32| {
            let u = (x / span).fract() * 2.0 - 1.0;
            top + sag * (1.0 - u * u)
        };
        let wire2_y = |x: f32| {
            let u = (x / span).fract() * 2.0 - 1.0;
            top + 2.0 * s + (sag + 4.0 * s) * (1.0 - u * u)
        };
        // основной и тонкий парный кабель (тёмный провод + еле заметный верхний блик)
        if let Some(b) = cv.clip(0.0, top - 2.0, self.w, top + sag + 8.0 * s) {
            cv.mark(b);
            let (w, oy) = (cv.w as usize, cv.oy as f32);
            let th_main = 0.85 * s;
            let th_sub = 0.45 * s;
            let px = cv.pixels();
            for x in b[0]..b[2] {
                let fx = x as f32 + 0.5;
                let y1 = wire_y(fx);
                let y2 = wire2_y(fx);
                for y in b[1]..b[3] {
                    let fy = y as f32 + oy + 0.5;
                    let d2 = (fy - y2).abs();
                    let c2 = (th_sub + 0.45 - d2).clamp(0.0, 1.0);
                    if c2 > 0.0 {
                        Canvas::over(&mut px[y as usize * w + x as usize], [0.10, 0.10, 0.11], 0.42 * c2);
                    }
                    let d1 = (fy - y1).abs();
                    let c1 = (th_main + 0.45 - d1).clamp(0.0, 1.0);
                    if c1 > 0.0 {
                        let sheen = if fy < y1 { 0.09 } else { 0.0 };
                        Canvas::over(&mut px[y as usize * w + x as usize], [0.09 + sheen, 0.09 + sheen, 0.10 + sheen], 0.82 * c1);
                    }
                }
            }
        }
        // аккуратные тёмные зажимы в точках подвеса дуг
        let mut anchor_x = 0.0;
        while anchor_x <= self.w + 1.0 {
            cv.disc(anchor_x, top + 0.4 * s, 1.9 * s, [0.12, 0.12, 0.13], 0.90, 0.7 * s);
            cv.disc(anchor_x, top + 0.1 * s, 0.7 * s, [0.32, 0.30, 0.28], 0.65, 0.5 * s);
            anchor_x += span;
        }
        // тёплые оттенки ламп Эдисона: янтарь, шампанское, мягкое золото, кремовый
        const PALETTE: [([f32; 3], [f32; 3]); 4] = [
            ([1.00, 0.66, 0.28], [1.00, 0.96, 0.82]),
            ([1.00, 0.74, 0.40], [1.00, 0.97, 0.88]),
            ([0.98, 0.60, 0.24], [1.00, 0.93, 0.76]),
            ([1.00, 0.80, 0.52], [1.00, 0.98, 0.92]),
        ];
        let step = 48.0 * s;
        let count = (self.w / step) as usize + 1;
        for i in 0..count {
            let x = (i as f32 + 0.5) * step;
            if x > self.w + 20.0 {
                break;
            }
            let wy = wire_y(x);
            let (speed, phase) = self.light_seed[i % self.light_seed.len()];
            // мягкий вынос вниз: лёгкая ручная неровность
            let drop = (3.0 + 3.2 * (i as f32 * 2.13).sin().abs()) * s;
            let breathe = 0.78 + 0.22 * (self.t * speed * 0.75 + phase).sin();
            let wave = ((x / (680.0 * s)) - self.t * 0.22).sin().max(0.0).powi(8);
            let b = (breathe + 0.28 * wave).min(1.0);
            let (glow, hot) = PALETTE[i % PALETTE.len()];

            let cap_y = wy + drop;
            let neck_y = cap_y + 2.8 * s;
            let bulb_len = 5.4 * s;
            let bulb_cy = neck_y + bulb_len * 0.82;

            // многослойный оптический ореол (рисуем до стекла и цоколя)
            cv.blob(x, bulb_cy, 26.0 * s, glow, 0.115 * b);
            cv.blob(x, bulb_cy, 11.5 * s, glow, 0.24 * b);
            cv.blob(x, bulb_cy, 5.8 * s, hot, 0.30 * b);

            // короткий вертикальный провод + тёмный цоколь с латунным кольцом
            cv.line(x, wy, x, cap_y + 0.4 * s, 0.9 * s, [0.10, 0.10, 0.11], 0.86);
            cv.cap(x, cap_y, 1.9 * s, 3.0 * s, [0.14, 0.13, 0.12], 0.96);
            cv.cap(x, cap_y + 2.1 * s, 2.15 * s, 0.9 * s, [0.42, 0.34, 0.24], 0.88);

            // сама стеклянная лампа-капля + светящаяся нить накаливания
            cv.bulb_glass(x, neck_y, 3.2 * s, 1.55 * s, bulb_len, glow, hot, b);
            cv.line(x, neck_y + 1.5 * s, x, neck_y + bulb_len * 0.78, 0.75 * s, [1.0, 0.99, 0.92], 0.88 * b);
            cv.disc(x, neck_y + bulb_len * 0.76, 1.05 * s, [1.0, 0.99, 0.94], 0.92 * b, 0.9 * s);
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
        let full = sc.needs_full(snowing);
        if !full && !want.garland {
            drop_window(&mut hwnd, &mut canvas);
            shown = false;
            std::thread::sleep(Duration::from_millis(400));
            continue;
        }
        // окно: весь монитор, когда идёт снег, иначе — полоса у панели задач (со свечением огоньков)
        let (oy, ch) = if full {
            (0, h)
        } else {
            let top = ((line as f32 - 86.0 * sc.s) as i32).clamp(0, (h - 1).max(0));
            (top, ((line as f32 + 12.0 * sc.s) as i32).min(h) - top)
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
        sc.draw(cv, want.garland);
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
        let frame = if full { Duration::from_millis(50) } else { Duration::from_millis(80) };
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
}

#[cfg(test)]
mod render_dump {
    use super::*;

    /// Рисует полосу гирлянды поверх серого фона в PNG (OSTROVOK_DUMP=путь) — для глазной проверки.
    #[test]
    #[ignore]
    fn dump_garland() {
        let Some(path) = std::env::var_os("OSTROVOK_DUMP") else { return };
        let (w, h, line) = (900, 120, 110);
        let mut sc = Scene::new(w, 1080, line);
        sc.t = 3.0;
        let mut cv = Canvas::new(w, h, 0).unwrap();
        sc.draw(&mut cv, true);
        let mut img = image::RgbImage::new(w as u32, h as u32);
        let mut bad = 0;
        for (i, p) in cv.pixels().iter().enumerate() {
            let (a, r, g, b) = ((p >> 24) & 255, (p >> 16) & 255, (p >> 8) & 255, p & 255);
            if r > a || g > a || b > a {
                bad += 1;
            }
            let bg = if (i % w as usize) < 450 { 30 } else { 200 };
            let mix = |c: u32| (c + bg * (255 - a) / 255).min(255) as u8;
            img.put_pixel((i % w as usize) as u32, (i / w as usize) as u32, image::Rgb([mix(r), mix(g), mix(b)]));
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
        sc.draw(&mut cv, false);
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

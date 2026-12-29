#![windows_subsystem = "windows"]
//! Островок — живая панель в верхней части экрана Windows.

mod fx;
mod game;
mod glass;
mod install;
mod meter;
mod place;
mod quiet;
mod sound;
mod live;
mod media;
mod pult;
mod store;
mod update;
mod sys;
mod weather;
mod free;
mod winter;
mod widgets;

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Pos2, Rect, RichText, Rounding, Sense, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const WIN_W: f32 = 780.0;
const AI_H: f32 = 620.0;
/// Способ размытия фона по умолчанию: acrylic, blur или off.
const DEFAULT_BLUR: &str = "off";
const TOP: f32 = 6.0;
const PILL_H: f32 = 36.0;
const PANEL_W: f32 = 700.0;
const PANEL_R: f32 = 26.0;
const ROW_H: f32 = 34.0;

/// Основной цвет текста выбранной темы.
fn fg() -> Color32 {
    let c = theme().fg;
    Color32::from_rgb(c[0], c[1], c[2])
}
/// Второй приглушённый цвет для графиков/колец (в тон темы, без кричащей радуги).
fn data2() -> Color32 {
    mix(accent(), fg(), 0.55)
}

/// Цвет смысловой шкалы (температура, нагрузка), мягко вписанный в тему.
fn soften(c: Color32) -> Color32 {
    mix(c, fg(), 0.58)
}

/// Второстепенный цвет текста выбранной темы.
fn dim() -> Color32 {
    let c = theme().dim;
    Color32::from_rgb(c[0], c[1], c[2])
}
/// Тема оформления: название, цвет акцента и оттенок тёмного стекла.
struct Theme {
    name: &'static str,
    accent: [u8; 3],
    glass: [u8; 3],
    fg: [u8; 3],
    dim: [u8; 3],
    flat: bool,
}

const DARK_FG: [u8; 3] = [244, 246, 250];
const DARK_DIM: [u8; 3] = [148, 154, 166];

const THEMES: [Theme; 9] = [
    Theme { name: "Графит", accent: [214, 218, 226], glass: [14, 15, 18], fg: DARK_FG, dim: DARK_DIM, flat: false },
    Theme { name: "OLED", accent: [240, 242, 246], glass: [4, 4, 6], fg: [248, 249, 252], dim: [138, 142, 152], flat: true },
    Theme { name: "Сланец", accent: [138, 162, 198], glass: [12, 14, 20], fg: DARK_FG, dim: [144, 152, 166], flat: false },
    Theme { name: "Шалфей", accent: [132, 178, 152], glass: [11, 15, 14], fg: DARK_FG, dim: [144, 156, 152], flat: false },
    Theme { name: "Песок", accent: [202, 168, 128], glass: [17, 15, 13], fg: [246, 242, 236], dim: [158, 152, 144], flat: false },
    Theme { name: "Бордо", accent: [198, 128, 142], glass: [17, 12, 14], fg: [246, 242, 244], dim: [160, 148, 152], flat: false },
    Theme { name: "Кобальт", accent: [112, 148, 216], glass: [10, 13, 22], fg: DARK_FG, dim: [142, 150, 168], flat: false },
    Theme { name: "Дым", accent: [176, 174, 172], glass: [16, 16, 16], fg: [242, 242, 240], dim: [146, 144, 142], flat: false },
    Theme { name: "Гранит", accent: [150, 156, 168], glass: [10, 11, 14], fg: DARK_FG, dim: [140, 144, 154], flat: false },
];

/// Номер выбранной темы. Цвета читают отовсюду, поэтому он общий.
static THEME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Переопределение цвета акцента (0 — из темы, иначе 0x01_RRGGBB).
static CUSTOM_ACCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Переопределение цвета стекла (0 — из темы, иначе 0x01_RRGGBB).
static CUSTOM_BG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn pack_rgb(c: Option<[u8; 3]>) -> u32 {
    match c {
        Some([r, g, b]) => 0x0100_0000 | ((r as u32) << 16) | ((g as u32) << 8) | b as u32,
        None => 0,
    }
}

fn unpack_rgb(v: u32) -> Option<[u8; 3]> {
    if v & 0x0100_0000 != 0 {
        Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    } else {
        None
    }
}

fn theme() -> &'static Theme {
    &THEMES[THEME.load(Ordering::Relaxed).min(THEMES.len() - 1)]
}

/// Цвет акцента (свой или выбранной темы).
fn accent() -> Color32 {
    let a = unpack_rgb(CUSTOM_ACCENT.load(Ordering::Relaxed)).unwrap_or_else(|| theme().accent);
    Color32::from_rgb(a[0], a[1], a[2])
}

/// Цвет стекла (свой или выбранной темы).
fn glass_rgb() -> [u8; 3] {
    unpack_rgb(CUSTOM_BG.load(Ordering::Relaxed)).unwrap_or_else(|| theme().glass)
}
const BG: Color32 = Color32::from_rgb(14, 15, 18);

/// Цвет с обычной прозрачностью (без пересчёта в линейное пространство).
fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let m = |c: u8| (c as u16 * a as u16 / 255) as u8;
    Color32::from_rgba_premultiplied(m(r), m(g), m(b), a)
}

/// Полупрозрачный белый для кнопок и карточек на стекле.
fn tint(a: u8) -> Color32 {
    rgba(255, 255, 255, a / 2 + 6)
}

/// Контур скруглённого прямоугольника, сдвинутый внутрь на inset: точки и внешние нормали.
fn contour(rect: Rect, r: f32, inset: f32, n: usize) -> Vec<(Pos2, Vec2)> {
    let core = rect.shrink(r);
    let ri = (r - inset).max(0.0);
    let corners = [(core.left_top(), 180.0f32), (core.right_top(), 270.0), (core.right_bottom(), 0.0), (core.left_bottom(), 90.0)];
    let mut out = Vec::with_capacity(4 * (n + 1));
    for (c, start) in corners {
        for i in 0..=n {
            let a = (start + 90.0 * i as f32 / n as f32).to_radians();
            let dir = vec2(a.cos(), a.sin());
            out.push((c + dir * ri, dir));
        }
    }
    out
}

/// Тестовый запуск (OSTROVOK_TEST): окно за пределами экрана, не поверх остальных, без горячей клавиши.
/// Нужен, чтобы проверять вёрстку в фоне и не мешать тому, что открыто на экране.
fn test_mode() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("OSTROVOK_TEST").is_some())
}

/// Пружина: значение догоняет цель и немного колеблется. Параметры и шаг — как в Atoll (Services/Spring.cs, MIT).
#[derive(Clone, Copy)]
struct Spr {
    v: f32,
    vel: f32,
    target: f32,
    k: f32,
    d: f32,
    eps: f32,
}

impl Spr {
    const fn new(v: f32, k: f32, d: f32, eps: f32) -> Self {
        Self { v, vel: 0.0, target: v, k, d, eps }
    }

    fn settled(&self) -> bool {
        (self.target - self.v).abs() < self.eps && self.vel.abs() < self.eps * 3.0
    }

    fn step(&mut self, dt: f32) {
        let n = (dt / 0.004).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as usize {
            self.vel += (self.k * (self.target - self.v) - self.d * self.vel) * h;
            self.v += self.vel * h;
        }
        if self.settled() {
            self.v = self.target;
            self.vel = 0.0;
        }
    }
}

/// Живое уведомление: на несколько секунд пилюля становится карточкой со значком, заголовком и текстом.
/// Только что сделанный снимок экрана: его показывают карточкой с действиями.
struct ShotCard {
    path: String,
    tex: egui::TextureHandle,
    size: (usize, usize),
    /// сам снимок — для распознавания текста
    rgba: Arc<Vec<u8>>,
    /// когда карточка сама свернётся, если её не тронули
    until: Instant,
    /// прежние файлы этого же снимка (исходник до разметки) — «Удалить» стирает и их
    earlier: Vec<String>,
}

/// Картинка из истории буфера: полный размер — чтобы вернуть в буфер, миниатюра — для показа.
struct ClipImg {
    w: usize,
    h: usize,
    px: Vec<u8>,
    hash: u64,
    tex: egui::TextureHandle,
}

/// Быстрый отпечаток картинки: FNV по каждой 97-й точке и размеру — чтобы не хранить одинаковые снимки дважды.
fn img_hash(px: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64 ^ px.len() as u64;
    for b in px.iter().step_by(97) {
        h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    h
}

/// Размер миниатюры в полосе: высота фиксирована, соотношение сторон зажато между 3:4 и 16:9.
fn thumb_size(w: usize, h: usize, height: f32) -> Vec2 {
    if w == 0 || h == 0 {
        return vec2(0.0, 0.0);
    }
    vec2(height * (w as f32 / h as f32).clamp(0.75, 16.0 / 9.0), height)
}

#[cfg(test)]
mod calc_layout_tests {
    use super::*;
    #[test]
    fn candidates() {
        assert!(!calc_candidate("скидка 10%"));
        assert!(calc_candidate("10%"));
        assert!(calc_candidate("50% от 300"));
        assert!(!calc_candidate("работа от 5"));
        assert!(calc_candidate("2^3"));
        assert!(!calc_candidate("привет"));
    }
    #[test]
    fn layout_shift() {
        assert_eq!(fix_layout("J<TL"), "ОБЕД");
        assert_eq!(fix_layout("{jhjij"), "Хорошо");
        assert_eq!(fix_layout("ytn'"), "нетэ"); // ' после буквы — это «э»
        assert_eq!(fix_layout("ytn"), "нет");
        assert_eq!(fix_layout("ghbdtn, vbh"), "привет, мир");
        assert_eq!(fix_layout("ghbdtn 😀"), "привет 😀");
        assert_eq!(fix_layout("ОБЕД"), "J<TL");
        assert_eq!(map_key('{', true), Some('Х'));
        assert_eq!(map_key('Х', false), Some('{'));
        assert_eq!(swap_layout("J<TL"), "Обед");
    }
    #[test]
    fn percent_question() {
        assert!(calc_candidate("сколько процентов 30 от 200"));
        assert!(calc_candidate("30 от 200 в процентах"));
        assert!(calc_candidate("15%от200"));
        assert!(calc_candidate("15 процентов от 200"));
        assert!(!calc_candidate("скидка 10%"));
        assert_eq!(calc_answer("сколько процентов 30 от 200").as_deref(), Some("15%"));
        assert_eq!(calc_answer("30 от 200 в процентах").as_deref(), Some("15%"));
        assert_eq!(calc_answer("15 процентов от 200").as_deref(), Some("30"));
        assert_eq!(calc_answer("сколько процентов 30 от 0"), None);
    }
    #[test]
    fn layout_symbols() {
        let pairs = [('/', '.'), ('?', ','), ('@', '"'), ('#', '№'), ('$', ';'), ('^', ':'), ('&', '?')];
        for (en, ru) in pairs {
            assert_eq!(map_key(en, true), Some(ru), "{en} -> ru");
            assert_eq!(map_key(ru, false), Some(en), "{ru} -> en");
        }
        // буквенные клавиши не пострадали
        assert_eq!(map_key(',', true), Some('б'));
        assert_eq!(map_key('.', true), Some('ю'));
        assert_eq!(map_key('"', true), Some('Э'));
        assert_eq!(map_key(';', true), Some('ж'));
    }
    #[test]
    fn layout_per_word() {
        assert_eq!(fix_layout("привет ghbdtn"), "привет привет");
        assert_eq!(fix_layout("ghbdtn привет"), "привет привет");
        // «,» и «.» внутри слова — б/ю, в конце слова — знак препинания
        assert_eq!(fix_layout("j,tl"), "обед");
        assert_eq!(fix_layout("lj,hjt enhj."), "доброе утро.");
        assert_eq!(fix_layout("rfr ltkf?"), "как дела?");
        // обратно: знаки в конце слова остаются
        assert_eq!(fix_layout("руддщ, цщкдв."), "hello, world.");
        // направление строки поиска — по большинству букв
        assert_eq!(swap_layout("тщеуpad"), "notepad");
        assert_eq!(swap_layout("ghbdеn"), "привет");
    }
}

#[cfg(test)]
mod clip_img_tests {
    use super::*;
    #[test]
    fn thumbs_and_hashes() {
        assert_eq!(thumb_size(1920, 1080, 54.0), vec2(96.0, 54.0));
        assert_eq!(thumb_size(100, 1000, 54.0), vec2(40.5, 54.0));
        assert_eq!(thumb_size(0, 10, 54.0), vec2(0.0, 0.0));
        let a = vec![7u8; 4000];
        let mut b = a.clone();
        assert_eq!(img_hash(&a), img_hash(&a.clone()));
        b[97 * 3] = 9;
        assert_ne!(img_hash(&a), img_hash(&b));
        assert_ne!(img_hash(&a), img_hash(&a[..3996]));
    }
}

struct InboxItem {
    app: String,
    title: String,
    body: String,
    color: [u8; 3],
    at: chrono::DateTime<chrono::Local>,
}

/// Мессенджеры во входящих: имя, сколько сообщений, цвет — в порядке первого (самого свежего) сообщения.
fn inbox_apps(list: &[InboxItem]) -> Vec<(String, usize, [u8; 3])> {
    let mut by_app: Vec<(String, usize, [u8; 3])> = Vec::new();
    for it in list {
        match by_app.iter_mut().find(|a| a.0 == it.app) {
            Some(a) => a.1 += 1,
            None => by_app.push((it.app.clone(), 1, it.color)),
        }
    }
    by_app
}

/// Номера сообщений, которые видны при фильтре по мессенджеру (None — все).
fn inbox_visible(list: &[InboxItem], app: Option<&str>) -> Vec<usize> {
    (0..list.len()).filter(|&i| app.is_none_or(|a| list[i].app == a)).collect()
}

fn badge_text(n: usize) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

fn badge_w(ctx: &egui::Context, n: usize) -> f32 {
    (ctx.fonts(|f| f.layout_no_wrap(badge_text(n), semi(11.5), fg()).size().x) + 12.0).max(18.0)
}

/// «5 сообщений», «1 сообщение», «22 сообщения».
fn count_ru(n: usize, forms: [&str; 3]) -> String {
    let form = match (n % 10, n % 100) {
        (_, 11..=14) => forms[2],
        (1, _) => forms[0],
        (2..=4, _) => forms[1],
        _ => forms[2],
    };
    format!("{n} {form}")
}

/// Сколько прошло: «только что», «14 мин», «2 ч», дальше — время по часам.
fn ago_ru(mins: i64, clock: &str) -> String {
    match mins {
        i64::MIN..=0 => "только что".into(),
        1..=59 => format!("{mins} мин"),
        60..=359 => format!("{} ч", mins / 60),
        _ => clock.to_string(),
    }
}

#[cfg(test)]
mod inbox_tests {
    use super::*;
    #[test]
    fn russian_counts() {
        let f = ["сообщение", "сообщения", "сообщений"];
        assert_eq!(count_ru(1, f), "1 сообщение");
        assert_eq!(count_ru(3, f), "3 сообщения");
        assert_eq!(count_ru(5, f), "5 сообщений");
        assert_eq!(count_ru(11, f), "11 сообщений");
        assert_eq!(count_ru(21, f), "21 сообщение");
        assert_eq!(count_ru(112, f), "112 сообщений");
        assert_eq!(ago_ru(0, "12:00"), "только что");
        assert_eq!(ago_ru(14, "12:00"), "14 мин");
        assert_eq!(ago_ru(95, "12:00"), "1 ч");
        assert_eq!(ago_ru(400, "05:20"), "05:20");
    }
}

struct Toast {
    glyph: &'static str,
    color: [u8; 3],
    title: String,
    text: String,
    until: Instant,
    /// показать обложку трека вместо значка
    cover: bool,
    /// шкала вместо текста (громкость), 0…1
    level: Option<f32>,
    /// маленькая всплывашка в одну строку: громкость, раскладка
    compact: bool,
}

/// Как контур острова отклоняется от ровной капсулы в этом кадре.
#[derive(Clone, Copy, Default)]
struct Warp {
    /// 0…1 — насколько тело тянется к курсору
    reach: f32,
    cursor: Pos2,
    /// высота волны, бегущей по краю, и её фаза
    ripple: f32,
    phase: f32,
    /// «капли» по нижней кромке под музыку
    drip: f32,
    drip_phase: f32,
}

impl Warp {
    /// pos и n — точка ровного контура и её нормаль, s — доля пути вдоль контура (0…1).
    fn apply(&self, rect: Rect, pos: Pos2, n: Vec2, s: f32) -> Pos2 {
        let (w, h) = (rect.width().max(1.0), rect.height().max(1.0));
        let yrel = ((pos.y - rect.top()) / h).clamp(0.0, 1.0);
        let mut out = pos;
        if self.reach > 0.01 {
            // всё тело течёт к курсору: сильнее всего та сторона, что к нему обращена; верх держится на месте
            let to = self.cursor - rect.center();
            let g = if to.length() > 1.0 { to.normalized() } else { vec2(0.0, 1.0) };
            let dist = (self.cursor - pos).length();
            let facing = n.dot(g).max(0.0);
            let facing = facing * facing * (3.0 - 2.0 * facing);
            let spread = 60.0 + w * 0.45;
            let near = 1.0 / (1.0 + (dist / spread) * (dist / spread));
            out += g * (18.0 * self.reach * (0.12 + 0.88 * facing) * near * yrel.powf(0.8));
        }
        if self.ripple > 0.03 {
            let waves = ((2.0 * (w + h)) / 150.0).round().max(3.0);
            out += n * (self.ripple * (0.3 + 0.7 * yrel) * (std::f32::consts::TAU * waves * s - self.phase).sin());
        }
        if self.drip > 0.0 && n.y > 0.7 {
            let t = ((pos.x - rect.left()) / w).clamp(0.0, 1.0);
            let env = (std::f32::consts::PI * t).sin();
            out.y += (self.drip * env * (0.55 + 0.45 * (t * 9.0 + self.drip_phase).sin() * (t * 4.0 - self.drip_phase * 0.7).cos())).max(0.0);
        }
        out
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Pill,
    Panel,
    Palette,
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Home,
    Music,
    Control,
    /// «Пульт»: яркость, громкость, «Не беспокоить», батарея, Bluetooth
    Pult,
    Weather,
    Clip,
    Inbox,
    /// карточка только что сделанного снимка экрана
    Shot,
    System,
    Sound,
    /// «Игра»: пинг, джиттер, что мешает играть, сводка игры
    Game,
    Settings,
}

#[derive(PartialEq, Clone, Copy)]
enum Emotion {
    Normal,
    Happy,
    Love,
    Angry,
    Surprised,
    Cool,
    Sleepy,
}

enum Msg {
    Note(String),
    City(u64, u64, f64, f64, String, String),
    /// неудача поиска города: (номер запроса, текст)
    CityFailed(u64, String),
    Weather(u64, weather::Now),
    WeatherFailed(u64, String),
    /// снимок области пришёл из буфера обмена: ширина, высота, точки
    Shot(usize, usize, Vec<u8>),
    /// снимок сохранён в фоне (PNG 4K кодируется долго — окно не ждёт): точки и путь или ошибка
    ShotSaved(usize, usize, Vec<u8>, Result<String, String>),
    Download(String),
    Notice(live::Notice),
    Lyrics(String, Vec<(f64, String)>),
    /// значок программы для строки поиска, загруженный в фоне: путь и точки
    Icon(u64, String, Option<(usize, usize, Vec<u8>)>),
    /// воркер значков взялся за путь: (поколение, путь, сетевой ли)
    IconStart(u64, String, bool),
    /// картинка из буфера обмена, прочитанная в фоне
    ClipImg(usize, usize, Vec<u8>),
    /// глобальный бинд точного переключения устройства вывода звука
    AudioSwitch(String),
}

#[derive(Clone)]
enum Action {
    Launch(String),
    Url(String),
    Copy(String),
}

/// Запоминать ли запрос в «Недавнем»: программы, сайты и ответы.
fn recent_worthy(a: &Action) -> bool {
    matches!(a, Action::Launch(_) | Action::Url(_) | Action::Copy(_))
}

/// Кладёт запрос в начало «Недавнего»: без повторов (без учёта регистра), не больше пяти, до 60 символов.
fn push_recent(list: &mut Vec<String>, q: &str) {
    let q = q.trim();
    if q.is_empty() || q.chars().count() > 60 {
        return;
    }
    let low = q.to_lowercase();
    list.retain(|r| r.to_lowercase() != low);
    list.insert(0, q.to_string());
    list.truncate(5);
}


struct Item {
    title: String,
    sub: String,
    action: Action,
}

enum Seg {
    Thumb,
    Track(String),
    /// живая караоке-строка: текст, доля пропетого 0…1, появление строки 0…1
    Lyric { text: String, progress: f32, fresh: f32 },
    Eq,
    Text(String, Color32),
    /// непрочитанные сообщения: число на цветной капсуле мессенджера
    Badge(usize, Color32),
    /// заряд кончается: процент и идёт ли зарядка
    Battery(u8, bool),
    /// микрофон или камера заняты: точка, как на телефоне (true — камера, зелёная; иначе микрофон, оранжевая)
    InUse(bool),
}

const NET_ALARM: Duration = Duration::from_secs(10);

fn rain_soon(hours: &[weather::Hour], now_hour: u32) -> Option<(u8, bool)> {
    let near: Vec<&weather::Hour> = hours.iter().take(3).filter(|h| h.hour == now_hour % 24 || h.hour == (now_hour + 1) % 24).collect();
    let top = near.iter().max_by(|a, b| a.rain.total_cmp(&b.rain))?;
    (top.rain >= 50.0).then(|| (top.rain.round().min(100.0) as u8, matches!(top.code, 71..=77 | 85 | 86)))
}

fn fmt_gone(s: u64) -> String {
    if s < 60 {
        format!("{s} с")
    } else if s < 3600 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{} ч {:02} м", s / 3600, s % 3600 / 60)
    }
}

struct Probe<T> {
    rx: Option<std::sync::mpsc::Receiver<T>>,
    at: Option<Instant>,
}

impl<T: Send + 'static> Probe<T> {
    fn new() -> Self {
        Probe { rx: None, at: None }
    }

    fn kick(&mut self, every: Duration, ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) {
        if self.rx.is_some() || self.at.is_some_and(|t| t.elapsed() < every) {
            return;
        }
        self.at = Some(Instant::now());
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let com = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) }.is_ok();
            let v = f();
            if com {
                unsafe { windows::Win32::System::Com::CoUninitialize() };
            }
            let _ = tx.send(v);
            ctx.request_repaint();
        });
    }

    fn take(&mut self) -> Option<T> {
        match self.rx.as_ref()?.try_recv() {
            Ok(v) => {
                self.rx = None;
                Some(v)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                None
            }
        }
    }

    fn reset(&mut self) {
        self.rx = None;
        self.at = Some(Instant::now());
    }
}

struct App {
    mode: Mode,
    tab: Tab,
    size: Vec2,
    passthrough: Option<bool>,
    hidden: bool,
    outside_since: Option<Instant>,
    last_slow: Instant,

    emotion: Emotion,
    emotion_until: Instant,
    next_blink: Instant,
    blink_until: Instant,

    note: Option<(String, Instant)>,

    media: Arc<Mutex<media::State>>,
    media_tx: mpsc::Sender<media::Cmd>,
    media_now: Option<media::Info>,
    thumb: Option<egui::TextureHandle>,
    thumb_gen: u64,

    weather: Option<weather::Now>,
    weather_at: Option<Instant>,
    weather_err: Option<String>,
    weather_fails: u32,
    /// поколение запросов погоды: ответы для прежнего города отбрасываются
    weather_gen: u64,
    /// номер последнего запроса города: принимается только ответ на него
    city_req: u64,
    cfg: store::Settings,
    city_edit: String,
    autostart: bool,

    clipboard: Option<arboard::Clipboard>,
    clips: Vec<String>,
    clip_query: String,
    shot_card: Option<ShotCard>,
    /// рамки разметки на снимке (в его координатах) и начало протягивания по миниатюре
    shot_marks: Vec<[u32; 4]>,
    shot_drag: Option<Pos2>,
    clip_seq: u32,

    hotkey: Arc<AtomicBool>,
    hotkey_name: &'static str,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,

    apps: Arc<Mutex<Vec<(String, String)>>>,
    /// готовый новый список программ (поколение, список) — применяем, когда палитра закрыта
    apps_next: Arc<Mutex<Option<(u64, Vec<(String, String)>)>>>,
    apps_gen: Arc<AtomicU64>,
    apps_building: Arc<AtomicBool>,
    apps_at: Instant,
    query: String,
    results: Vec<Item>,
    sel: usize,
    focus_query: bool,
    palette_at: Instant,

    shot: Option<u8>,

    vel: Vec2,
    sticky: bool,
    /// корпус на видеокарте; None — видеокарта не справилась, рисуем по-старому
    fx: Option<Arc<fx::Fx>>,
    /// производитель видеокарты (GL_VENDOR) и включён ли режим совместимости окна (см. compat_window)
    gpu: String,
    compat_win: bool,
    /// последняя форма окна в режиме совместимости — регион меняем только когда она изменилась
    shape_last: Vec<sys::ShapePart>,
    /// сколько ждать следующий кадр, если ввода не было (см. начало update)
    pace: Duration,
    // капли, отпочковавшиеся от пилюли: таймер и звонок
    bub_timer: Spr,
    bub_call: Spr,
    bub_clip: Spr,
    bub_dl: Spr,
    /// последняя подпись капли загрузки — чтобы она не пустела, пока капля втягивается
    dl_text: String,
    /// идущая загрузка: сколько байт скачано и скорость, байт в секунду
    dl: Arc<Mutex<Option<(u64, f32)>>>,
    hint: Option<Hint>,
    hint_until: Instant,
    clip_skip: bool,
    bubbles: Vec<(Rect, f32, u8, String)>,
    // остров-колба: высота и скорость поверхности жидкости по столбцам, уровень, место пилюли в окне
    liq_h: Vec<f32>,
    liq_v: Vec<f32>,
    level: f32,
    last_cx: f32,
    pill_rect: Rect,
    // удобства Windows
    ctl_at: Instant,
    vol: Option<(f32, bool)>,
    mic: Option<bool>,
    bin: (i64, i64),
    light_theme: Option<bool>,
    mixer: Vec<sys::AppVol>,
    /// когда последний раз слали громкость программы и что ещё не отправлено (путь, уровень)
    mix_push: (Option<Instant>, Option<(String, f32)>),
    /// с какого времени буфер с метками занят другой программой (повтор без ожидания)
    clip_busy: Option<Instant>,
    /// живой звук компьютера: источник и сглаженные столбики эквалайзера
    sound: sound::Sound,
    bars: [f32; sound::BANDS],
    beat: f32,
    /// какие программы сейчас звучат — для подписи, когда плеер молчит
    sounding: (String, Instant),
    mixer_at: Instant,
    /// громкость до «тихого режима» на странице «Звук»
    quiet_prev: Option<f32>,
    sheen_at: Instant,
    hover_was: bool,
    awake: bool,
    /// состояние «Пульта» (заполняет фоновый поток pult::start)
    pult: Arc<Mutex<pult::State>>,
    /// «Игра»: замер сети, помехи, игровые сессии (заполняют потоки game::start)
    game: Arc<Mutex<game::State>>,
    /// идёт игра: остров сам ничего не показывает и не забирает фокус
    game_quiet: bool,
    /// какую страницу открыть щелчком по висящей плашке (сводка игры → «Игра»)
    toast_tab: Option<Tab>,
    last_fg: isize,
    album: Option<[u8; 3]>,
    live: live::Live,
    /// последние уведомления мессенджеров, новые сверху; живут только в памяти
    inbox: Vec<InboxItem>,
    /// фильтр входящих по мессенджеру (None — все)
    inbox_filter: Option<String>,
    /// сколько пришло с тех пор, как открывали страницу «Уведомления»
    inbox_unread: usize,
    /// последние картинки из буфера обмена (только в памяти)
    clip_imgs: Vec<ClipImg>,
    /// город уже перепроверен на совпадение с часовым поясом
    city_rechecked: bool,
    /// запущен из %LOCALAPPDATA%\Programs\Ostrovok
    is_installed: bool,
    call_since: Option<Instant>,
    toast: Option<Toast>,
    last_track: String,
    app_icons: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// очередь фоновой загрузки значков (поток создаётся при первом запросе)
    icon_tx: Option<mpsc::Sender<String>>,
    icon_pending: std::collections::HashSet<String>,
    icon_failed: std::collections::HashMap<String, Instant>,
    icon_gen: u64,
    /// путь, над которым сейчас работает воркер: с какого момента и сколько ему ждать
    icon_current: Option<(String, Instant, Duration)>,
    /// сколько раз воркер зависал на пути
    icon_strikes: std::collections::HashMap<String, u8>,
    /// пути, на которых завис поток значков, — больше не запрашиваем; и сколько потоков брошено
    icon_stuck: std::collections::HashSet<String>,
    icon_abandoned: usize,
    // «жидкая» физика
    jelly: Spr,
    reach: Spr,
    lean_s: Spr,
    reach_cursor: Pos2,
    ripple: f32,
    ripple_phase: f32,
    drip_phase: f32,
    warp: Warp,
    glow: Option<(Color32, Instant)>,
    // жидкое стекло: снимок фона под островом
    lens_tx: std::sync::mpsc::Sender<glass::Req>,
    lens_rx: std::sync::mpsc::Receiver<glass::Frame>,
    lens_tex: Option<egui::TextureHandle>,
    /// область снимка в координатах поля и в координатах окна
    lens_cap: Option<Rect>,
    lens_draw: Option<Rect>,
    lens_key: [i32; 5],
    lens_at: Instant,
    lens_busy: bool,
    excluded: Option<bool>,
    capture_req: Option<bool>,
    app_query: Option<String>,
    confirm: Option<(&'static str, Instant)>,
    /// отложенная блокировка или сон: действие, когда, предупредили ли за минуту
    power_timer: Option<(&'static str, Instant, bool)>,
    /// что выбрано для отложенного действия: "lock" или "sleep"
    power_pick: &'static str,
    was_foreground: bool,
    /// палитра была открыта в прошлом кадре (чистка значков при закрытии)
    palette_was_open: bool,
    pick_at: Option<Instant>,
    lyrics: Vec<(f64, String)>,
    lyrics_key: String,
    /// активные устройства вывода звука, опрос в фоне и глобальные бинды переключения
    audio_outs: Vec<sys::AudioOut>,
    audio_outs_at: Instant,
    audio_outs_probe: Probe<Vec<sys::AudioOut>>,
    audio_hk: sys::AudioHotkeys,
    audio_bind_target: Option<String>,
    audio_bind_hint: Option<String>,
    /// системное размытие фона включено (None — ещё не пробовали)
    acrylic: Option<bool>,
    /// последнее заданное положение и размер настоящего окна
    win_last: Option<[i32; 4]>,
    /// размер окна, пока идёт анимация: только растёт, уменьшается через WIN_SHRINK_AFTER после её конца
    win_span: Option<Rect>,
    win_busy_at: Instant,
    /// сколько точек добавить к высоте страницы, чтобы влезло содержимое (см. page_grow_next)
    page_grow: std::collections::HashMap<u8, f32>,
    /// пружина размера острова пришла к цели (в этом кадре)
    size_settled: bool,
    /// интернет: 1 есть, 2 нет, 0 неизвестно (sys::spawn_net_watch) и с какого момента его нет
    inet: Arc<std::sync::atomic::AtomicU8>,
    net_down: Option<Instant>,
    /// интернет хоть раз был с запуска (иначе «нет сети» не поднимаем)
    inet_seen: bool,
    /// последний «матч найден»: окно и когда — повторное мигание того же окна не бипает заново
    match_last: Option<(isize, Instant)>,
    /// «матч найден»: название игры, её окно, когда замигала (MATCH_ACCEPT)
    match_found: Option<(String, isize, Instant)>,
    /// итог последней игры: короткая строка, цвет уровня сети, когда закончилась (GAME_RECAP)
    last_game: Option<(String, [u8; 3], Instant)>,
    /// когда был прошлый кадр (свой шаг времени, см. update)
    frame_at: Instant,
    /// где был курсор в прошлом кадре (в координатах поля) — стоящий курсор не требует кадров
    cursor_seen: Option<Pos2>,
    cursor_moved_at: Option<Instant>,
    /// фоновые опросы корзины и звуковых программ (см. Probe)
    /// бесплатные игры (Steam первым, потом Epic) и их фоновый опрос: раз в 3 часа, после ошибки — через 10 минут
    freebies: Vec<free::Game>,
    free_probe: Probe<Result<Vec<free::Game>, String>>,
    free_ok: bool,
    /// плашка о новой раздаче в Steam ждёт, пока кончится игра: (заголовок, текст)
    free_pending: Option<(String, String)>,
    /// кто сейчас держит микрофон и камеру (журнал Windows), опрос раз в 2 секунды
    in_use: (Vec<String>, Vec<String>),
    in_use_probe: Probe<(Vec<String>, Vec<String>)>,
    bin_probe: Probe<(i64, i64)>,
    mixer_probe: Probe<Vec<sys::AppVol>>,
    /// подсказки для строк буфера (см. cached_hint)
    hint_cache: std::collections::HashMap<String, Option<Hint>>,
    /// окно ставим сами через SetWindowPos — тогда рисуем от запрошенного места, а не от устаревшего inner_rect
    win_by_hwnd: bool,
    /// сырое «полноэкранное приложение» и с какого момента оно не меняется (задержка против мигания)
    fs_raw: bool,
    fs_since: Instant,
    /// начало поля острова в пикселях экрана, если остров перетащили (None — по центру сверху)
    spot: Option<[f32; 2]>,
    /// идёт нажатие на остров: где нажали, откуда поле, тронулось ли
    drag: Option<([f32; 2], [f32; 2], bool)>,
    drag_snap: Option<place::SnapResult>,
    /// перетаскивание только что кончилось — щелчок в этом кадре не считается
    drag_eat: bool,
    drag_eat_until: Option<Instant>,
    /// на мониторе острова сейчас полноэкранное приложение (считается раз за кадр)
    fs_now: bool,
    /// эквалайзер в пилюле: уровень устройства вывода, когда опрашивали, текущие и целевые высоты
    vu: Option<sys::Meter>,
    meter_at: Instant,
    eq: [f32; meter::N],
    eq_target: [f32; meter::N],
    eq_last: Instant,
    eq_epoch: Instant,
    /// после неудачного открытия устройства не пробуем снова до этого момента
    vu_retry: Instant,
    /// уровень по пикам 0…1 — для свечения, когда захват звука выключен
    vu_level: f32,
    vu_avg: f32,
    /// когда пики в последний раз были громче шороха
    vu_heard: Option<Instant>,
    /// OSTROVOK_EQ_DEMO в тестовом запуске: столбики пляшут без звука — для снимка
    eq_demo: bool,
    /// масштаб, при котором ставили окно
    win_ppp: f32,

    tab_seen: Tab,
    tab_at: Instant,
    tab_dir: f32,
    mode_seen: Mode,
    mode_at: Instant,
    last_active: Instant,
    unread_seen: usize,
    track_seen: String,
    slim_k: f32,
    slim_demo: bool,

    meter: sys::CpuMeter,
    stats: sys::Stats,
    stats_at: Instant,
    /// нагрузка за последние минуты: доля процессора и памяти на каждый замер
    load_hist: std::collections::VecDeque<(f32, f32)>,
    /// самые прожорливые по памяти программы — считаются в стороне, пока открыт «Монитор»
    procs: Arc<Mutex<Vec<(String, u64)>>>,
    procs_at: Instant,
    /// топ по процессору и прошлый снимок времени процессов, по которому он считается
    procs_cpu: Arc<Mutex<Vec<(String, f32)>>>,
    cpu_snap: Arc<Mutex<Option<(std::collections::HashMap<String, u64>, Instant)>>>,
    /// правая карточка монитора показывает процессор, а не память
    procs_by_cpu: bool,
    /// самообновление: состояние проверки, время следующей и момент установки
    upd: Arc<Mutex<update::State>>,
    upd_at: Instant,
    /// когда в последний раз проверяли обновление (в игре проверка ждёт, но не дольше quiet::UPDATE_MAX_DEFER)
    upd_checked: Instant,
    /// идёт представление обновления: когда началось, какая версия и где её файл (пустой путь — проверочный прогон)
    upd_anim: Option<(Instant, String, std::path::PathBuf)>,
    /// форма острова, которую диктует представление, и его сдвиг по высоте
    upd_shape: Option<Vec2>,
    drop_y: f32,
    /// новая версия «падает» на место после перезапуска
    arrive_at: Option<Instant>,
    arrive_done: bool,
    /// громкость и раскладка из потока наблюдения и то, что уже показано
    watch: Arc<Mutex<sys::Watch>>,
    watch_seen: Option<sys::Watch>,
    clear_saved: u8,
    /// первое знакомство: номер следующей подсказки и когда её показать
    intro: Option<(usize, Instant)>,
    mem_hot: u8,
    mem_alert_at: Option<Instant>,
    kill_arm: Option<(String, Instant)>,
    /// скорость сети, байт в секунду: приём и отдача
    net: (f32, f32),
    net_prev: Option<(u64, u64, Instant)>,
    /// сглаженная загрузка процессора — для текста, чтобы не мигал
    cpu_smooth: f32,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        setup_fonts(ctx);
        setup_style(ctx);

        let (media, media_tx) = media::spawn();
        let hotkey = Arc::new(AtomicBool::new(false));
        let hotkey_name = if test_mode() { "Alt + Space" } else { sys::spawn_hotkey(hotkey.clone(), ctx.clone()) };
        let (tx, rx) = mpsc::channel();

        let apps = Arc::new(Mutex::new(Vec::new()));

        let dl: Arc<Mutex<Option<(u64, f32)>>> = Default::default();
        if std::env::var_os("OSTROVOK_DL").is_some() {
            *dl.lock().unwrap() = Some((36 << 20, 2.4 * 1048576.0));
        }
        if !test_mode() {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            sys::spawn_downloads(
                move |name| {
                    let _ = tx.send(Msg::Download(name));
                    ctx.request_repaint();
                },
                dl.clone(),
            );
        }
        let (lens_tx, lens_rx) = glass::spawn(ctx.clone());
        let fx = cc.gl.as_ref().and_then(|gl| fx::Fx::new(gl)).map(Arc::new);
        // видеокарта: на AMD/Intel прозрачное окно со стилем LAYERED рисуется с чёрным фоном
        let gpu = cc.gl.as_ref().map(|gl| {
            use eframe::glow::HasContext;
            unsafe { gl.get_parameter_string(eframe::glow::VENDOR) }
        }).unwrap_or_default();
        let mut cfg = store::Settings::load();
        // автозапуск: если его не выключали галочкой, а записи в реестре нет (антивирус стёр) или она
        // ведёт на старый файл — восстанавливаем, иначе остров молча перестаёт стартовать с Windows
        if store::heal_autostart(!cfg.no_autostart) {
            store::log_err("автозапуск восстановлен: записи не было или она вела на другой файл");
        }
        let spot0 = if test_mode() { None } else { restore_spot(&cfg.spots) };
        // разовый переход на тему «Графит» (0) и адекватную плотность стекла при обновлении с 0.2.x
        if !test_mode() && !cfg.graphite_v3 {
            cfg.theme = 0;
            if cfg.clear == 0 || cfg.clear > 92 {
                cfg.clear = 86;
            }
            cfg.graphite_v3 = true;
            cfg.save();
        }
        THEME.store((cfg.theme as usize).min(THEMES.len() - 1), Ordering::Relaxed);
        CUSTOM_ACCENT.store(pack_rgb(cfg.custom_accent), Ordering::Relaxed);
        CUSTOM_BG.store(pack_rgb(cfg.custom_bg), Ordering::Relaxed);
        if let Some(t) = std::env::var("OSTROVOK_THEME").ok().and_then(|v| v.parse::<usize>().ok()) {
            THEME.store(t.min(THEMES.len() - 1), Ordering::Relaxed);
        }
        let live = {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            live::spawn(cfg.mirror && !test_mode(), move |notice| {
                let _ = tx.send(Msg::Notice(notice));
                ctx.request_repaint();
            })
        };
        let now = Instant::now();
        let audio_hk = {
            let init_binds = if test_mode() {
                Vec::new()
            } else {
                cfg.audio_binds.iter().map(|b| (b.id.clone(), b.mods, b.vk)).collect()
            };
            let (tx, ctx) = (tx.clone(), ctx.clone());
            sys::spawn_audio_hotkeys(init_binds, move |dev_id| {
                let _ = tx.send(Msg::AudioSwitch(dev_id));
                ctx.request_repaint();
            })
        };
        let mut app = Self {
            mode: Mode::Pill,
            tab: Tab::Home,
            size: vec2(150.0, PILL_H),
            passthrough: None,
            hidden: false,
            outside_since: None,
            last_slow: now,
            emotion: Emotion::Normal,
            emotion_until: now,
            next_blink: now + Duration::from_secs(3),
            blink_until: now,
            note: None,
            media,
            media_tx,
            media_now: None,
            thumb: None,
            thumb_gen: 0,
            weather: None,
            weather_at: None,
            weather_err: None,
            weather_fails: 0,
            weather_gen: 0,
            city_req: 0,
            city_edit: cfg.city.clone(),
            cfg,
            autostart: store::autostart_enabled(),
            clipboard: arboard::Clipboard::new().ok(),
            clips: Vec::new(),
            clip_query: String::new(),
            shot_card: None,
            shot_marks: Vec::new(),
            shot_drag: None,
            clip_seq: sys::clipboard_seq(),
            hotkey,
            hotkey_name,
            tx,
            rx,
            apps,
            apps_next: Default::default(),
            apps_gen: Default::default(),
            apps_building: Default::default(),
            apps_at: Instant::now(),
            query: String::new(),
            results: Vec::new(),
            sel: 0,
            focus_query: false,
            palette_at: now,
            shot: None,
            vel: Vec2::ZERO,
            sticky: false,
            fx,
            compat_win: false,
            shape_last: Vec::new(),
            pace: MIN_FRAME_GAP,
            gpu,
            bub_timer: Spr::new(0.0, 230.0, 17.0, 0.004),
            bub_call: Spr::new(0.0, 230.0, 17.0, 0.004),
            bub_clip: Spr::new(0.0, 230.0, 17.0, 0.004),
            bub_dl: Spr::new(0.0, 230.0, 17.0, 0.004),
            dl: dl.clone(),
            dl_text: String::new(),
            hint: None,
            hint_until: Instant::now(),
            clip_skip: false,
            bubbles: Vec::new(),
            liq_h: vec![0.0; 72],
            liq_v: vec![0.0; 72],
            level: 0.35,
            last_cx: 0.0,
            pill_rect: Rect::NOTHING,
            ctl_at: now,
            mixer: Vec::new(),
            mix_push: (None, None),
            clip_busy: None,
            sound: sound::Sound::spawn(),
            bars: [0.0; sound::BANDS],
            beat: 0.0,
            sounding: (String::new(), now),
            mixer_at: now.checked_sub(Duration::from_secs(5)).unwrap_or(now),
            quiet_prev: None,
            sheen_at: now,
            hover_was: false,
            vol: None,
            mic: None,
            bin: (0, 0),
            light_theme: None,
            awake: false,
            pult: Default::default(),
            game: Default::default(),
            game_quiet: false,
            toast_tab: None,
            last_fg: 0,
            album: None,
            live,
            inbox: Vec::new(),
            inbox_filter: None,
            inbox_unread: 0,
            clip_imgs: Vec::new(),
            city_rechecked: false,
            is_installed: install::installed(),
            call_since: None,
            toast: None,
            last_track: String::new(),
            app_icons: std::collections::HashMap::new(),
            icon_tx: None,
            icon_pending: Default::default(),
            icon_failed: Default::default(),
            icon_gen: 0,
            icon_current: None,
            icon_strikes: Default::default(),
            icon_stuck: Default::default(),
            icon_abandoned: 0,
            jelly: Spr::new(1.0, 420.0, 12.0, 0.0015),
            reach: Spr::new(0.0, 210.0, 17.0, 0.004),
            lean_s: Spr::new(0.0, 190.0, 16.0, 0.03),
            reach_cursor: pos2(WIN_W / 2.0, TOP + PILL_H),
            ripple: 0.0,
            ripple_phase: 0.0,
            drip_phase: 0.0,
            warp: Warp::default(),
            glow: None,
            lens_tx,
            lens_rx,
            lens_tex: None,
            lens_cap: None,
            lens_draw: None,
            lens_key: [0; 5],
            lens_at: now,
            lens_busy: false,
            excluded: None,
            capture_req: None,
            app_query: None,
            confirm: None,
            power_timer: None,
            power_pick: "sleep",
            was_foreground: false,
            palette_was_open: false,
            pick_at: None,
            lyrics: Vec::new(),
            lyrics_key: String::new(),
            audio_outs: Vec::new(),
            audio_outs_at: now - Duration::from_secs(10),
            audio_outs_probe: Probe::new(),
            audio_hk,
            audio_bind_target: None,
            audio_bind_hint: None,
            acrylic: None,
            win_last: None,
            win_span: None,
            win_busy_at: Instant::now(),
            hint_cache: Default::default(),
            freebies: Vec::new(),
            free_probe: Probe::new(),
            free_ok: false,
            free_pending: None,
            in_use: Default::default(),
            in_use_probe: Probe::new(),
            bin_probe: Probe::new(),
            frame_at: Instant::now(),
            last_game: None,
            match_found: None,
            inet: Default::default(),
            net_down: None,
            inet_seen: false,
            match_last: None,
            cursor_seen: None,
            cursor_moved_at: None,
            mixer_probe: Probe::new(),
            page_grow: Default::default(),
            size_settled: false,
            win_by_hwnd: false,
            fs_raw: false,
            fs_since: Instant::now(),
            spot: spot0,
            drag: None,
            drag_snap: None,
            drag_eat: false,
            drag_eat_until: None,
            fs_now: false,
            vu: None,
            meter_at: Instant::now(),
            eq: [0.0; meter::N],
            eq_target: [0.0; meter::N],
            eq_last: Instant::now(),
            eq_epoch: Instant::now(),
            vu_retry: Instant::now(),
            vu_level: 0.0,
            vu_avg: 0.0,
            vu_heard: None,
            eq_demo: test_mode() && std::env::var_os("OSTROVOK_EQ_DEMO").is_some(),
            win_ppp: 0.0,
            tab_seen: Tab::Home,
            tab_at: now,
            tab_dir: 1.0,
            mode_seen: Mode::Pill,
            mode_at: now,
            last_active: now,
            unread_seen: 0,
            track_seen: String::new(),
            slim_k: 0.0,
            slim_demo: test_mode() && std::env::var_os("OSTROVOK_SLIM").is_some(),
            meter: sys::CpuMeter::default(),
            stats: sys::Stats::default(),
            stats_at: now,
            load_hist: Default::default(),
            procs: Default::default(),
            procs_cpu: Default::default(),
            cpu_snap: Default::default(),
            procs_by_cpu: false,
            procs_at: now.checked_sub(Duration::from_secs(60)).unwrap_or(now),
            upd: Default::default(),
            upd_at: now + Duration::from_secs(15),
            upd_checked: now,
            upd_anim: (test_mode() && std::env::var_os("OSTROVOK_UPD_ANIM").is_some()).then(|| (now + Duration::from_secs(3), "0.1.17".to_string(), std::path::PathBuf::new())),
            upd_shape: None,
            drop_y: 0.0,
            arrive_at: std::env::args().any(|a| a == "--updated").then_some(now),
            arrive_done: false,
            watch: {
                let c = cc.egui_ctx.clone();
                sys::spawn_watch(move || c.request_repaint())
            },
            watch_seen: None,
            clear_saved: 0,
            intro: (test_mode() && std::env::var_os("OSTROVOK_INTRO").is_some()).then_some((0, now)),
            mem_hot: 0,
            mem_alert_at: None,
            kill_arm: None,
            net: (0.0, 0.0),
            net_prev: None,
            cpu_smooth: 0.0,
        };
        if test_mode() {
            // только для проверки вёрстки: выбрать персонажа и показать уведомление, ничего не сохраняя
            if let Some(c) = std::env::var("OSTROVOK_CHAR").ok().and_then(|v| v.parse::<u8>().ok()) {
                app.cfg.character = c;
            }
            if std::env::var_os("OSTROVOK_TOAST").is_some() {
                app.show_toast("\u{E896}", [0x3A, 0x9B, 0xFF], "Загрузка завершена", "otchet-za-noyabr.pdf", 30, false);
            }
            // для снимков плашки после игры: OSTROVOK_GAME_TOAST=1 (образец сводки, щелчок открывает «Игру»)
            // для снимков: «матч найден» (OSTROVOK_MATCH=1) и «нет сети» 42 с (OSTROVOK_NETDOWN=1)
            if std::env::var_os("OSTROVOK_MATCH").is_some() {
                app.match_found = Some(("CS2".into(), 0, Instant::now()));
            }
            if std::env::var_os("OSTROVOK_NETDOWN").is_some() {
                app.net_down = Instant::now().checked_sub(Duration::from_secs(42));
                app.inet.store(2, Ordering::Relaxed);
                app.inet_seen = true;
            }
            if std::env::var_os("OSTROVOK_GAME_TOAST").is_some() {
                app.show_game_summary(&game::demo_summary());
                // как у OSTROVOK_TOAST: висит дольше, чтобы успеть снять
                if let Some(t) = &mut app.toast {
                    t.until = Instant::now() + Duration::from_secs(30);
                }
            }
        }
        // для снимков точки «занято»: OSTROVOK_INUSE=mic | cam
        if let Some(v) = std::env::var("OSTROVOK_INUSE").ok().filter(|_| test_mode()) {
            app.in_use = if v == "cam" { (vec!["Discord".into()], vec!["Chrome".into()]) } else { (vec!["Discord".into()], Vec::new()) };
        }
        // для снимков пилюли со значком непрочитанных: OSTROVOK_UNREAD=3
        if let Some(n) = std::env::var("OSTROVOK_UNREAD").ok().and_then(|v| v.parse::<usize>().ok()).filter(|_| test_mode()) {
            for _ in 0..n {
                app.push_inbox(live::Notice { app: "Telegram".into(), title: "Мирон".into(), body: "привет".into() }, [0x2A, 0xAB, 0xEE]);
            }
        }
        // для снимков страницы «Звук» во включённом тихом режиме: OSTROVOK_QUIET=1
        if test_mode() && std::env::var_os("OSTROVOK_QUIET").is_some() {
            app.quiet_prev = Some(0.6);
        }
        if let Ok(t) = std::env::var("OSTROVOK_HINT") {
            app.hint = smart_hint(&t);
            app.hint_until = Instant::now() + Duration::from_secs(60);
        }
        // проверочная копия не трогает файлы обновления настоящего острова
        if !test_mode() {
            update::cleanup();
        }
        if !test_mode() && app.cfg.last_version != env!("CARGO_PKG_VERSION") {
            if !app.cfg.last_version.is_empty() {
                // вторая строка — что нового, если описание релиза сохранилось при загрузке
                let news = update::whats_new().unwrap_or_else(|| "установлена новая версия".to_string());
                app.show_toast("\u{E930}", [0x7B, 0xE0, 0x9A], concat!("Островок обновлён до ", env!("CARGO_PKG_VERSION")), &news, 9, false);
            } else {
                // самый первый запуск: коротко показываем, что остров умеет
                app.intro = Some((0, Instant::now() + Duration::from_secs(2)));
            }
            app.cfg.last_version = env!("CARGO_PKG_VERSION").to_string();
            app.cfg.save();
        }
        pult::start(app.pult.clone(), cc.egui_ctx.clone());
        // интернет: «нет сети» в пилюле (в проверочном запуске не следим — у разработчика сеть своя)
        if !test_mode() || std::env::var_os("OSTROVOK_NET").is_some() {
            sys::spawn_net_watch(app.inet.clone(), cc.egui_ctx.clone());
        }
        // в тестовом запуске игры не ловятся: остров не замолкает из-за настоящей игры разработчика
        game::start(app.game.clone(), cc.egui_ctx.clone(), !test_mode());
        if let Ok(demo) = std::env::var("OSTROVOK_DEMO") {
            app.mode = Mode::Panel;
            app.sticky = true;
            app.tab = match demo.as_str() {
                "shot" => {
                    if let Ok((w, h, px)) = sys::capture_screen() {
                        app.show_shot(&cc.egui_ctx, w, h, px, r"C:\Users\user\Pictures\Островок\Снимок.png".into());
                    }
                    Tab::Shot
                }
                "control" => Tab::Control,
                "pult" => {
                    let mut s = lock(&app.pult);
                    s.frozen = true;
                    s.brightness = Some(70);
                    s.battery = Some(pult::Battery { pct: 64, charging: false, secs_left: Some(2 * 3600 + 40 * 60) });
                    s.devices = vec![
                        pult::BtDevice { name: "Sony WH-1000XM4".into(), battery: Some(80) },
                        pult::BtDevice { name: "MX Master 3".into(), battery: Some(35) },
                        pult::BtDevice { name: "Xbox Wireless Controller".into(), battery: None },
                    ];
                    drop(s);
                    Tab::Pult
                }
                "game" => {
                    let mut s = lock(&app.game);
                    s.frozen = true;
                    game::fill_demo(&mut s);
                    drop(s);
                    Tab::Game
                }
                "inbox" => {
                    let samples = [
                        ("Telegram", "Мирон", "скинь потом ту ссылку на релиз", [0x2A, 0xAB, 0xEE], 2),
                        ("Discord", "#general · Лёша", "кто сегодня в кс? собираем пятёрку к девяти", [0x58, 0x65, 0xF2], 14),
                        ("Telegram", "Steam", "Скидка 70% на игру из вашего списка желаемого", [0x2A, 0xAB, 0xEE], 47),
                    ];
                    for (app_name, title, body, color, mins) in samples.into_iter().rev() {
                        app.push_inbox(live::Notice { app: app_name.into(), title: title.into(), body: body.into() }, color);
                        app.inbox[0].at = chrono::Local::now() - chrono::Duration::minutes(mins);
                    }
                    Tab::Inbox
                }
                "home-inbox" => {
                    let samples = [
                        ("Discord", "Projarka21", "Отправлен image.png", [0x58, 0x65, 0xF2], 2),
                        ("Discord", "Wipe Feed", "@here новый пост", [0x58, 0x65, 0xF2], 12),
                        ("Telegram", "Мирон", "го в кс вечером?", [0x2A, 0xAB, 0xEE], 25),
                        ("Steam", "Друзья", "приглашение в лобби", [0x66, 0xC0, 0xF4], 40),
                    ];
                    for (app_name, title, body, color, mins) in samples.into_iter().rev() {
                        app.push_inbox(live::Notice { app: app_name.into(), title: title.into(), body: body.into() }, color);
                        app.inbox[0].at = chrono::Local::now() - chrono::Duration::minutes(mins);
                    }
                    app.weather = Some(weather::Now {
                        temp: 8.0,
                        code: 61,
                        utc_offset: 3600,
                        feels: 6.0,
                        wind: 4.0,
                        humidity: 85.0,
                        sunrise: String::new(),
                        sunset: String::new(),
                        hours: vec![weather::Hour { hour: { use chrono::Timelike; chrono::Local::now().hour() }, temp: 8.0, code: 61, rain: 88.0 }],
                        days: Vec::new(),
                        city: "Минден".into(),
                    });
                    Tab::Home
                }
                "music" => Tab::Music,
                "weather" => Tab::Weather,
                "clip" => Tab::Clip,
                "system" => Tab::System,
                "sound" => Tab::Sound,
                "settings" => Tab::Settings,
                _ => Tab::Home,
            };
            app.tab_seen = app.tab;
        }
        app.spawn_index(ctx, true);
        app
    }

    /// Перечитывает список программ в фоне. quick — сначала быстрый список без целей ярлыков.
    /// Готовый список кладётся в apps_next и применяется в update одним присваиванием.
    fn spawn_index(&mut self, ctx: &egui::Context, quick: bool) {
        self.apps_at = Instant::now();
        self.apps_building.store(true, Ordering::Relaxed);
        let gen = self.apps_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let (cur, building, next, ctx) = (self.apps_gen.clone(), self.apps_building.clone(), self.apps_next.clone(), ctx.clone());
        std::thread::spawn(move || {
            let offer = |list: Vec<(String, String)>| {
                if cur.load(Ordering::Relaxed) == gen {
                    *lock(&next) = Some((gen, list));
                    ctx.request_repaint();
                }
            };
            // при панике потока флаг сборки всё равно снимается, иначе переиндексация встанет навсегда
            struct Done(Arc<AtomicU64>, Arc<AtomicBool>, u64);
            impl Drop for Done {
                fn drop(&mut self) {
                    if self.0.load(Ordering::Relaxed) == self.2 {
                        self.1.store(false, Ordering::Relaxed);
                    }
                }
            }
            let _done = Done(cur.clone(), building, gen);
            let raw = sys::scan_lnks();
            if quick {
                offer(raw.clone());
            }
            offer(sys::resolve_apps(raw));
        });
    }

    /// Применяет готовый список программ (не во время открытой палитры) и раз в 10 минут запускает переиндексацию.
    fn tick_index(&mut self, ctx: &egui::Context, now: Instant) {
        let palette_open = self.mode == Mode::Palette;
        let mut next = lock(&self.apps_next);
        let empty = lock(&self.apps).is_empty();
        if next.as_ref().is_some_and(|(gen, _)| should_publish(*gen, self.apps_gen.load(Ordering::Relaxed), palette_open, empty)) {
            let (_, list) = next.take().unwrap();
            drop(next);
            *lock(&self.apps) = list;
            if palette_open {
                // первый список пришёл при открытой палитре — сразу пересобираем выдачу
                self.build_results();
            }
        } else {
            drop(next);
        }
        if quiet::allowed(quiet::Job::Reindex, self.fs_now) && should_reindex(self.apps_building.load(Ordering::Relaxed), self.apps_at, now) {
            self.spawn_index(ctx, false);
        }
    }

    fn notify(&mut self, text: &str) {
        let mut t: String = text.chars().take(52).collect();
        if text.chars().count() > 52 {
            t.push('…');
        }
        self.note = Some((t, Instant::now() + Duration::from_secs(4)));
        self.ripple = (self.ripple + 4.0).min(7.0);
        self.glow = Some((accent(), Instant::now()));
    }

    fn show_toast(&mut self, glyph: &'static str, color: [u8; 3], title: &str, text: &str, secs: u64, cover: bool) {
        // идёт игра: остров молчит (напоминания копятся в held_reminder, сводка — после игры)
        if self.game_quiet {
            return;
        }
        let short = |v: &str, n: usize| -> String {
            let mut out: String = v.chars().take(n).collect();
            if v.chars().count() > n {
                out.push('…');
            }
            out
        };
        // карточку напоминания ничто, кроме другого напоминания, не перебивает, пока она не истекла:
        // раньше сообщение из мессенджера или смена трека стирали её текст через секунду
        const REMIND: &str = "\u{E823}";
        // таймер и «Фокус» пользователь запускал сам — их карточки проходят всегда
        const TIMER: &str = "\u{E916}";
        if glyph != REMIND && glyph != TIMER && self.toast.as_ref().is_some_and(|t| t.glyph == REMIND && t.until > Instant::now()) {
            return;
        }
        self.toast_tab = None;
        self.toast = Some(Toast { glyph, color, title: short(title, 44), text: short(text, 56), until: Instant::now() + Duration::from_secs(secs), cover, level: None, compact: false });
        self.ripple = (self.ripple + 4.0).min(7.0);
        self.jelly.vel += 0.7;
        self.glow = Some((Color32::from_rgb(color[0], color[1], color[2]), Instant::now()));
        self.emotion = Emotion::Happy;
        self.emotion_until = Instant::now() + Duration::from_millis(1600);
    }

    /// Маленькая всплывашка в пилюле (громкость, раскладка). Важное уведомление она не перебивает.
    fn show_hud(&mut self, glyph: &'static str, color: [u8; 3], title: String, level: Option<f32>, ms: u64) {
        if self.game_quiet || self.toast.as_ref().is_some_and(|t| !t.compact) {
            return;
        }
        self.toast_tab = None;
        self.toast = Some(Toast { glyph, color, title, text: String::new(), until: Instant::now() + Duration::from_millis(ms), cover: false, level, compact: true });
    }

    /// Плашка после игры; щелчок по ней открывает «Игру».
    fn show_game_summary(&mut self, s: &game::Summary) {
        // итог помним 10 минут: при плохой сети показываем реальные потери/пик, а не только медиану
        self.last_game = Some((game_pill_text(&s.title, s.secs, game::pill_net_note(s).as_deref()), game::level_rgb(s.level), Instant::now()));
        if self.game_quiet {
            return;
        }
        let (title, text) = game::summary_toast(s);
        self.show_toast("\u{E7FC}", game::level_rgb(s.level), &title, &text, 8, false);
        self.toast_tab = Some(Tab::Game);
    }

    /// Щелчок по пилюле: панель, а если висит плашка со своей страницей — сразу на неё.
    /// Маленькая всплывашка (громкость, шкала обновления) плашку не заменяет: её ставят и в обход show_toast.
    fn open_panel_from_pill(&mut self) {
        // идёт «матч найден» — щелчок разворачивает игру, а не открывает панель
        if let Some((_, h, _)) = self.match_found.take() {
            sys::focus_window(h);
            return;
        }
        self.mode = Mode::Panel;
        if let Some(t) = self.toast.as_ref().filter(|t| !t.compact).and(self.toast_tab) {
            self.tab = t;
            self.toast = None;
            self.toast_tab = None;
        }
    }

    fn run_action(&mut self, id: &str, ctx: &egui::Context) {
        match id {
            "region" => {
                let seq0 = sys::clipboard_seq();
                sys::open("ms-screenclip:");
                self.mode = Mode::Pill;
                self.notify("Выделите область на экране");
                let (tx, ctx) = (self.tx.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_secs(90) {
                        std::thread::sleep(Duration::from_millis(300));
                        if sys::clipboard_seq() == seq0 {
                            continue;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                        if let Some(img) = arboard::Clipboard::new().ok().and_then(|mut cb| cb.get_image().ok()) {
                            let _ = tx.send(Msg::Shot(img.width, img.height, img.bytes.into_owned()));
                            ctx.request_repaint();
                        }
                        return;
                    }
                });
            }
            "full" => {
                self.mode = Mode::Pill;
                self.shot = Some(6);
            }
            "ocr" => self.ocr_from_snip(ctx),
            "picker" => {
                self.mode = Mode::Pill;
                self.pick_at = Some(Instant::now() + Duration::from_secs(3));
            }
            "cleantext" => match self.clipboard.as_mut().and_then(|cb| cb.get_text().ok()) {
                Some(text) if !text.is_empty() => {
                    self.set_clipboard(&text);
                    self.notify("Оформление убрано — в буфере чистый текст");
                }
                _ => self.notify("В буфере нет текста"),
            },
            "command" => self.toggle_palette(ctx),
            _ => {}
        }
    }

    fn set_clipboard(&mut self, text: &str) {
        self.clip_skip = true;
        if let Some(cb) = &mut self.clipboard {
            let _ = cb.set_text(text.to_string());
        }
    }

    fn toggle_palette(&mut self, ctx: &egui::Context) {
        if self.mode == Mode::Palette {
            self.mode = Mode::Pill;
            return;
        }
        self.mode = Mode::Palette;
        self.query.clear();
        self.results.clear();
        self.sel = 0;
        self.focus_query = true;
        self.palette_at = Instant::now();
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn refresh_weather(&mut self, ctx: &egui::Context) {
        self.weather_at = Some(Instant::now());
        let (Some(lat), Some(lon)) = (self.cfg.lat, self.cfg.lon) else { return };
        let gen = self.weather_gen;
        // координаты, сохранённые старой версией, могли указать на одноимённый город за океаном
        // (Минден в США вместо Германии). Один раз за запуск переспрашиваем город с учётом часового пояса.
        if !self.city_rechecked && !self.cfg.city_checked && !self.cfg.city.trim().is_empty() && !weather::fits_zone(lon, weather::local_offset_hours()) {
            self.city_rechecked = true;
            // проверяем один раз за всю жизнь настроек: город, выбранный вручную после этого, не трогаем
            self.cfg.city_checked = true;
            self.cfg.save();
            let req = self.city_req;
            let (tx, ctx, city) = (self.tx.clone(), ctx.clone(), self.cfg.city.clone());
            std::thread::spawn(move || {
                if let Ok(Some((la, lo, name))) = weather::geocode(&city) {
                    if weather::fits_zone(lo, weather::local_offset_hours()) {
                        let _ = tx.send(Msg::City(gen, req, la, lo, name, city));
                        ctx.request_repaint();
                    }
                }
            });
        }
        let (tx, ctx, name) = (self.tx.clone(), ctx.clone(), self.cfg.city_name.clone());
        std::thread::spawn(move || {
            let _ = tx.send(match weather::fetch(lat, lon, &name) {
                Ok(w) => Msg::Weather(gen, w),
                Err(e) => Msg::WeatherFailed(gen, e),
            });
            ctx.request_repaint();
        });
    }

    fn save_city(&mut self, ctx: &egui::Context) {
        self.city_req += 1;
        let req = self.city_req;
        // ответ о новом городе придёт с поколением +1 и только тогда сделает прежние запросы устаревшими:
        // если город не найдётся, текущая погода и её повторы продолжают работать
        let gen = self.weather_gen + 1;
        let city = self.city_edit.trim().to_string();
        if city.is_empty() {
            self.weather_gen = gen;
            self.weather_err = None;
            self.weather_fails = 0;
            self.cfg.city.clear();
            self.cfg.city_name.clear();
            self.cfg.lat = None;
            self.cfg.lon = None;
            self.cfg.save();
            self.weather = None;
            self.notify("Погода отключена");
            return;
        }
        // название сохраним, только когда геокодер найдёт город: иначе остаётся прежнее
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let msg = match weather::geocode(&city) {
                Ok(Some((lat, lon, name))) => Msg::City(gen, req, lat, lon, name, city.clone()),
                Ok(None) => Msg::CityFailed(req, "Город не найден".into()),
                Err(_) => Msg::CityFailed(req, "Нет связи с сервером погоды".into()),
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    /// Запускает системное выделение области, ждёт снимок в буфере и распознаёт на нём текст.
    fn ocr_from_snip(&mut self, ctx: &egui::Context) {
        let seq0 = sys::clipboard_seq();
        sys::open("ms-screenclip:");
        self.mode = Mode::Pill;
        self.notify("Выделите область с текстом");
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let start = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(300));
                if start.elapsed() > Duration::from_secs(60) {
                    return;
                }
                if sys::clipboard_seq() == seq0 {
                    continue;
                }
                std::thread::sleep(Duration::from_millis(250));
                let res = (|| -> Result<usize, String> {
                    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
                    let img = cb.get_image().map_err(|_| "В буфере нет снимка".to_string())?;
                    let text = sys::ocr(img.width, img.height, &img.bytes)?;
                    if text.is_empty() {
                        return Err("Текст не найден".into());
                    }
                    let n = text.chars().count();
                    cb.set_text(text).map_err(|e| e.to_string())?;
                    Ok(n)
                })();
                let _ = tx.send(Msg::Note(match res {
                    Ok(n) => format!("Текст скопирован: {n} симв."),
                    Err(e) => e,
                }));
                ctx.request_repaint();
                return;
            }
        });
    }

    fn build_results(&mut self) {
        self.results.clear();
        let q = self.query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let low = q.to_lowercase();

        let is_expr = calc_candidate(&q);
        if is_expr {
            if let Some(s) = calc_answer(&q) {
                self.results.push(Item { title: format!("= {s}"), sub: "скопировать".into(), action: Action::Copy(s) });
            }
        }

        {
            let apps = lock(&self.apps);
            let rank = |low: &str, bias: u8| {
                let low = low.to_string();
                move |a: &(String, String)| {
                    let n = a.0.to_lowercase();
                    if n.starts_with(&low) {
                        Some(bias)
                    } else if n.contains(&format!(" {low}")) {
                        Some(bias + 1)
                    } else if n.contains(&low) {
                        Some(bias + 2)
                    } else {
                        None
                    }
                }
            };
            let direct = rank(&low, 0);
            // набрали в другой раскладке («тщеузфв» вместо «notepad») — ищем и так, но ниже прямых совпадений
            let swapped = swap_layout(&low).to_lowercase();
            let other = rank(&swapped, 3);
            let mut found: Vec<(u8, &(String, String))> = apps
                .iter()
                .filter_map(|a| direct(a).or_else(|| if swapped != low && swapped.chars().count() >= 2 { other(a) } else { None }).map(|r| (r, a)))
                .collect();
            found.sort_by_key(|(r, a)| (*r, a.0.len()));
            for (_, a) in found.into_iter().take(5) {
                self.results.push(Item { title: a.0.clone(), sub: "программа".into(), action: Action::Launch(a.1.clone()) });
            }
        }

        let looks_url = !q.contains(' ') && q.contains('.') && !q.ends_with('.') && !is_expr;
        if looks_url {
            let url = if q.starts_with("http://") || q.starts_with("https://") { q.clone() } else { format!("https://{q}") };
            self.results.push(Item { title: format!("Открыть {q}"), sub: "сайт".into(), action: Action::Url(url) });
        }
        self.results.push(Item {
            title: format!("Искать «{q}» в интернете"),
            sub: "Google".into(),
            action: Action::Url(format!("https://www.google.com/search?q={}", weather::encode(&q))),
        });
        self.results.truncate(7);
    }

    /// Не даёт кэшу значков расти без конца; заодно сбрасывает неудачные (None) — попробуем снова.
    fn prune_icons(&mut self) {
        self.app_icons.retain(|_, v| v.is_some());
        let now = Instant::now();
        self.icon_failed.retain(|_, t| now.saturating_duration_since(*t) < ICON_RETRY);
        let apps = lock(&self.apps);
        let mut keep: std::collections::HashSet<&str> = apps.iter().map(|a| a.1.as_str()).collect();
        keep.extend(self.cfg.apps.iter().map(|a| a.path.as_str()));
        keep.extend(self.mixer.iter().map(|a| a.path.as_str()));
        keep.extend(self.results.iter().filter_map(|r| if let Action::Launch(p) = &r.action { Some(p.as_str()) } else { None }));
        keep.extend(self.icon_pending.iter().map(String::as_str));
        let gone = icon_keys_to_drop(self.app_icons.keys().map(String::as_str), &keep, ICON_LIMIT);
        drop(apps);
        for k in gone {
            self.app_icons.remove(&k);
        }
    }

    /// Значок файла/программы: из кэша или ставит в очередь фоновой загрузки (пока грузится — None).
    fn request_icon(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        if let Some(Some(t)) = self.app_icons.get(path) {
            return Some(t.clone());
        }
        let now = Instant::now();
        if !worker_allowed(self.icon_abandoned, self.icon_stuck.contains(path)) || !should_request(path, false, self.icon_pending.contains(path), self.icon_failed.get(path).copied(), now) {
            return None;
        }
        // один фоновый поток грузит значки по очереди: оболочка Windows не любит параллельных запросов
        let worker = self.icon_tx.get_or_insert_with(|| {
            let (req_tx, req_rx) = mpsc::channel::<String>();
            let (tx, ctx, generation) = (self.tx.clone(), ctx.clone(), self.icon_gen);
            std::thread::spawn(move || {
                unsafe {
                    let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
                }
                // тип диска по корню: опрос отключённого сетевого диска долог, спрашиваем его один раз
                let mut drives: std::collections::HashMap<String, bool> = Default::default();
                for path in req_rx {
                    // пока тип диска неизвестен — даём сетевой предел, чтобы долгий опрос не стал «зависанием»
                    let unc = sys::unc_path(&path);
                    let root = sys::drive_root(&path);
                    let known = root.as_ref().and_then(|r| drives.get(r).copied());
                    let first = icon_initial_remote(unc, root.is_some(), known);
                    let _ = tx.send(Msg::IconStart(generation, path.clone(), first));
                    if let (false, Some(r), None) = (unc, &root, known) {
                        let remote = sys::is_remote_path(&path);
                        // помним только «сетевой»: локальную букву могут переподключить как сетевую
                        if remote {
                            drives.insert(r.clone(), true);
                        }
                        if remote != first {
                            let _ = tx.send(Msg::IconStart(generation, path.clone(), remote));
                        }
                    }
                    let icon = sys::icon_rgba(&path);
                    let _ = tx.send(Msg::Icon(generation, path, icon));
                    ctx.request_repaint();
                }
            });
            req_tx
        });
        if worker.send(path.to_string()).is_ok() {
            self.icon_failed.remove(path);
            self.icon_pending.insert(path.to_string());
        } else {
            // поток значков упал (не завис) — пересоздадим без штрафов
            self.reset_icon_worker(false);
        }
        None
    }

    /// Бросает зависший/упавший поток значков: его ответы станут чужим поколением.
    /// Штраф получает только путь, на котором поток завис; прочие ожидающие просто перезапросятся.
    /// `hung` — поток именно завис; упавший поток штрафа и счёта брошенных не даёт.
    fn reset_icon_worker(&mut self, hung: bool) {
        let now = Instant::now();
        self.icon_tx = None;
        self.icon_gen += 1;
        self.icon_pending.clear();
        let current = self.icon_current.take();
        if let Some((path, _, _)) = current {
            // брошенный поток висит дальше — копить их нельзя, поэтому и предел icon_abandoned;
            // упавший не висит, но путь, на котором он падает, всё равно получает штраф — иначе круг падений
            if icon_reset_penalizes(hung) {
                self.icon_abandoned += 1;
            }
            let strikes = self.icon_strikes.entry(path.clone()).or_insert(0);
            *strikes = strikes.saturating_add(1);
            let strikes = *strikes;
            // icon_failed хранит «время неудачи»: сдвигаем его так, чтобы повтор был через icon_retry_after
            let failed_at = now.checked_add(icon_retry_after(strikes).saturating_sub(ICON_RETRY)).unwrap_or(now);
            self.icon_failed.insert(path.clone(), failed_at);
            if icon_should_ban(strikes) {
                self.icon_strikes.remove(&path);
                self.icon_stuck.insert(path);
            }
        }
    }

    fn run(&mut self, action: Action) {
        self.mode = Mode::Pill;
        match action {
            Action::Launch(p) if !p.starts_with("\\\\") && !std::path::Path::new(&p).exists() => {
                // ярлык удалили после индексации — убираем его из поиска
                lock(&self.apps).retain(|a| a.1 != p);
                if let Some((_, list)) = lock(&self.apps_next).as_mut() {
                    list.retain(|a| a.1 != p);
                }
                self.app_icons.remove(&p);
                self.notify("Ярлык удалён");
            }
            Action::Launch(p) | Action::Url(p) => sys::open(&p),
            Action::Copy(s) if s.is_empty() => {}
            Action::Copy(s) => {
                self.set_clipboard(&s);
                self.notify(&format!("Скопировано: {s}"));
            }
        }
    }

    /// Фоновые дела: сообщения потоков, буфер обмена, таймер, погода, заметки.
    /// Раздачи игр: опрос в фоне; новая раздача в Steam — разовая плашка (Epic раздаёт каждую неделю,
    /// он только на главной, без плашек).
    fn pump_free(&mut self, ctx: &egui::Context) {
        // в проверочном запуске сеть не трогаем — образец даёт OSTROVOK_FREE
        // плашка, отложенная на время игры (во время игры остров молчит), — когда игра кончилась
        // и не поверх карточки «Островок обновлён» (первые 12 с) или напоминания
        let reminder_up = self.toast.as_ref().is_some_and(|t| t.glyph == "\u{E823}" && t.until > Instant::now());
        if !self.game_quiet && !reminder_up && ctx.input(|i| i.time) > 12.0 {
            if let Some((title, text)) = self.free_pending.take() {
                self.show_toast("\u{E7FC}", [0x66, 0xC0, 0xF4], &title, &text, 10, false);
            }
        }
        if test_mode() {
            return;
        }
        let every = Duration::from_secs(if self.free_ok { 3 * 3600 } else { 600 });
        if quiet::allowed(quiet::Job::Weather, self.fs_now) {
            self.free_probe.kick(every, ctx, free::fetch);
        }
        let Some(res) = self.free_probe.take() else { return };
        let Ok(list) = res else {
            self.free_ok = false;
            return;
        };
        self.free_ok = true;
        let fresh: Vec<free::Game> = list.iter().filter(|g| g.store == free::Store::Steam && !self.cfg.free_seen.contains(&g.id)).cloned().collect();
        let mut changed = false;
        for g in &list {
            if !self.cfg.free_seen.contains(&g.id) {
                self.cfg.free_seen.push(g.id.clone());
                changed = true;
            }
        }
        if changed {
            let n = self.cfg.free_seen.len();
            if n > 60 {
                self.cfg.free_seen.drain(..n - 60);
            }
            self.cfg.save();
        }
        if let Some(g) = fresh.first() {
            let more = if fresh.len() > 1 { format!(" и ещё {}", fresh.len() - 1) } else { String::new() };
            self.free_pending = Some(("В Steam раздают бесплатно".into(), format!("{}{more} — забрать на главной", g.title)));
        }
        self.freebies = list;
    }

    fn pump(&mut self, ctx: &egui::Context, now: Instant) {
        self.pump_free(ctx);
        // образец для снимков (OSTROVOK_INUSE) опрос не перетирает
        if !(test_mode() && std::env::var_os("OSTROVOK_INUSE").is_some()) {
            self.in_use_probe.kick(quiet::poll_every(quiet::Src::Live, self.fs_now), ctx, sys::devices_in_use);
        }
        if let Some(v) = self.in_use_probe.take() {
            if v != self.in_use {
                self.in_use = v;
                ctx.request_repaint();
            }
        }
        // последнее значение громкости уходит, даже если панель микшера закрыли сразу после перетаскивания
        if self.mix_push.1.is_some() && should_push(self.mix_push.0, now, !ctx.input(|i| i.pointer.any_down())) {
            if let Some((path, v)) = self.mix_push.1.take() {
                sys::set_app_volume(&path, v);
                self.mix_push.0 = Some(now);
            }
        } else if self.mix_push.1.is_some() {
            ctx.request_repaint_after(MIX_PUSH_EVERY);
        }
        // столбики эквалайзера догоняют звук плавно, без дрожания
        let snd = self.sound.frame();
        for (b, t) in self.bars.iter_mut().zip(snd.bands) {
            *b += (t - *b) * if t > *b { 0.6 } else { 0.25 };
        }
        // «удар» для свечения: из захвата, если он идёт, иначе из пиков устройства (pump_eq)
        self.vu_avg += (self.vu_level - self.vu_avg) * 0.05;
        let bass = if self.sound.active() { snd.bass } else { meter::beat(self.vu_level, self.vu_avg) };
        self.beat += (bass - self.beat) * 0.4;
        // «Пульт»: только что подключённые наушники — короткая плашка в свёрнутом острове
        let fresh: Vec<pult::BtDevice> = {
            let mut s = lock(&self.pult);
            s.visible = self.mode == Mode::Panel && self.tab == Tab::Pult;
            std::mem::take(&mut s.events)
        };
        if let Some(d) = fresh.last() {
            self.show_toast("\u{E7F6}", [0x7B, 0xE0, 0x9A], &pult::headphones_text(d), &d.name, 4, false);
        }
        // «Игра»: страница на экране — замер чаще; идёт игра — остров молчит; игра кончилась — сводка
        let (silent, done) = {
            let mut s = lock(&self.game);
            // спрятанный остров (полноэкранное приложение) страницу не показывает: ни частого замера, ни перерисовок
            s.visible = self.mode == Mode::Panel && self.tab == Tab::Game && !self.hidden;
            // полноэкранное приложение или идёт игра — молчим; сводка подождёт, а не пропадёт молча
            let silent = s.session.is_some() || self.fs_now;
            (silent, if silent { Vec::new() } else { std::mem::take(&mut s.events) })
        };
        self.game_quiet = silent;
        if let Some(sum) = done.last() {
            self.show_game_summary(sum);
        }
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Note(t) => self.notify(&t),
                Msg::Weather(gen, mut w) => {
                    if !weather::reply_fresh(gen, self.weather_gen) {
                        continue;
                    }
                    if test_mode() {
                        if let Ok(city) = std::env::var("OSTROVOK_CITY") {
                            w.city = city;
                        }
                    }
                    self.weather = Some(w);
                    self.weather_err = None;
                    self.weather_fails = 0;
                }
                Msg::WeatherFailed(gen, e) => {
                    if !weather::reply_fresh(gen, self.weather_gen) {
                        continue;
                    }
                    self.weather_err = Some(e);
                    self.weather_fails = self.weather_fails.saturating_add(1);
                }
                Msg::Notice(n) => {
                    // цвет значка — по мессенджеру
                    let low = n.app.to_lowercase();
                    let color = if low.contains("discord") {
                        [0x58, 0x65, 0xF2]
                    } else if low.contains("telegram") {
                        [0x2A, 0xAB, 0xEE]
                    } else if low.contains("whatsapp") {
                        [0x25, 0xD3, 0x66]
                    } else if low.contains("viber") {
                        [0x7D, 0x3D, 0xAF]
                    } else {
                        [0x3A, 0x9B, 0xFF]
                    };
                    let body = if n.body.is_empty() { n.app.clone() } else { n.body.clone() };
                    if pult::should_toast(self.cfg.dnd) {
                        self.show_toast("\u{E8BD}", color, &n.title, &body, 5, false);
                    }
                    self.push_inbox(n, color);
                }
                Msg::Download(name) => self.show_toast("\u{E896}", [0x3A, 0x9B, 0xFF], "Загрузка завершена", &name, 6, false),
                Msg::ClipImg(w, h, px) => self.push_clip_img(ctx, w, h, px),
                Msg::Icon(generation, _, _) if generation != self.icon_gen => {}
                Msg::IconStart(generation, _, _) if generation != self.icon_gen => {}
                Msg::IconStart(_, path, remote) => {
                    let limit = icon_limit(remote);
                    match &mut self.icon_current {
                        // повторный IconStart того же пути — диск оказался сетевым: время то же, предел больше
                        Some((p, _, l)) if *p == path => *l = limit,
                        cur => *cur = Some((path, Instant::now(), limit)),
                    }
                }
                Msg::Icon(_, path, icon) => {
                    self.icon_pending.remove(&path);
                    if self.icon_current.as_ref().is_some_and(|c| c.0 == path) {
                        self.icon_current = None;
                    }
                    self.icon_strikes.remove(&path);
                    match icon {
                        Some((w, h, px)) => {
                            let tex = ctx.load_texture(icon_tex_name(&path), egui::ColorImage::from_rgba_unmultiplied([w, h], &px), egui::TextureOptions::LINEAR);
                            self.icon_failed.remove(&path);
                            self.app_icons.insert(path, Some(tex));
                        }
                        None => {
                            self.app_icons.remove(&path);
                            self.icon_failed.insert(path, Instant::now());
                        }
                    }
                }
                Msg::Lyrics(key, lines) => {
                    if key == self.lyrics_key {
                        self.lyrics = lines;
                    }
                }
                Msg::AudioSwitch(dev_id) => self.switch_audio_output(&dev_id),
                Msg::Shot(w, h, px) => self.save_shot_bg(ctx, w, h, px),
                Msg::ShotSaved(w, h, px, res) => match res {
                    // файл пишется секунду-другую: если за это время открыли поиск или размечают
                    // прошлый снимок, не выдёргиваем человека — только сообщаем
                    Ok(path) if self.mode == Mode::Palette || (self.mode == Mode::Panel && self.tab == Tab::Shot && (self.shot_drag.is_some() || !self.shot_marks.is_empty())) => {
                        self.notify(&format!("Снимок сохранён: {}", std::path::Path::new(&path).file_name().map_or(String::new(), |n| n.to_string_lossy().to_string())));
                    }
                    Ok(path) => self.show_shot(ctx, w, h, px, path),
                    Err(e) => self.notify(&format!("Ошибка: {e}")),
                },
                Msg::CityFailed(req, text) => {
                    if req == self.city_req {
                        self.notify(&text);
                    }
                }
                Msg::City(gen, req, lat, lon, name, query) => {
                    if !weather::city_reply_accept(gen, self.weather_gen, req, self.city_req) {
                        continue;
                    }
                    if gen != self.weather_gen {
                        // принят новый город: свежий счётчик сбоев, без чужой ошибки
                        self.weather_gen = gen;
                        self.weather_err = None;
                        self.weather_fails = 0;
                    }
                    apply_city(&mut self.cfg, &query, lat, lon, &name);
                    self.cfg.save();
                    self.notify(&format!("Город: {name}"));
                    self.refresh_weather(ctx);
                }
            }
        }
        let icon_now = Instant::now();
        if self.icon_current.as_ref().is_some_and(|(_, started, limit)| icon_overdue(*started, icon_now, *limit)) {
            self.reset_icon_worker(true);
        }
        if let Some((_, started, limit)) = &self.icon_current {
            // проснуться ровно к сроку текущего пути
            ctx.request_repaint_after(limit.saturating_sub(icon_now.saturating_duration_since(*started)));
        } else if !self.icon_pending.is_empty() {
            ctx.request_repaint_after(ICON_STALL_LOCAL);
        }
        // поверх полноэкранной игры Alt+Пробел не раскрывает поиск и не забирает фокус (флаг всё равно
        // сбрасывается: swap стоит первым); вышли из игры на рабочий стол — поиск работает, хоть сессия и не кончилась
        if self.hotkey.swap(false, Ordering::Relaxed) && !self.fs_now {
            self.toggle_palette(ctx);
        }
        if self.toast.as_ref().is_some_and(|t| now >= t.until) {
            self.toast = None;
            self.toast_tab = None;
        }
        // новый трек — живое уведомление «сейчас играет»
        if let Some(m) = &self.media_now {
            let key = format!("{}|{}", m.artist, m.title);
            if m.playing && key != self.last_track {
                let first = self.last_track.is_empty();
                self.last_track = key;
                if !first && self.mode == Mode::Pill {
                    let (title, artist) = (m.title.clone(), m.artist.clone());
                    self.show_toast("\u{E8D6}", [185, 164, 255], &title, &artist, 4, true);
                }
            }
        }
        if self.note.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.note = None;
        }
        if self.emotion != Emotion::Normal && now >= self.emotion_until {
            self.emotion = Emotion::Normal;
        }
        if now >= self.next_blink {
            self.blink_until = now + Duration::from_millis(130);
            self.next_blink = now + Duration::from_millis(2500 + (now.elapsed().subsec_nanos() as u64 + self.clip_seq as u64 * 977) % 3500);
        }

        {
            let st = self.media.lock().unwrap();
            self.media_now = st.info.clone();
            // для снимков страницы проекта: название того, что играет у автора, в кадр не попадает
            if test_mode() && std::env::var_os("OSTROVOK_NOMEDIA").is_some() {
                self.media_now = None;
            }
            // проверка вида пилюли без плеера: OSTROVOK_TRACK=«название»
            if let (None, Ok(t)) = (&self.media_now, std::env::var("OSTROVOK_TRACK")) {
                self.media_now = Some(media::Info { title: media::clean_title(t.split(" — ").next().unwrap_or(&t)), artist: t.split_once(" — ").map_or("Исполнитель".into(), |p| p.1.to_string()), playing: true, pos: 64.0, dur: 200.0, at: Instant::now() });
            }
            if st.thumb_gen != self.thumb_gen {
                self.thumb_gen = st.thumb_gen;
                self.album = st.accent;
                self.thumb = st.thumb.as_ref().map(|(w, h, px)| {
                    ctx.load_texture("cover", egui::ColorImage::from_rgba_unmultiplied([*w, *h], px), egui::TextureOptions::LINEAR)
                });
            }
        }

        // текст песни — сетевой запрос: в игре откладываем (ключ не меняется, запрос уйдёт после игры),
        // но текст прошлого трека не показываем
        if self.cfg.lyrics && !quiet::allowed(quiet::Job::Lyrics, self.fs_now) {
            if self.media_now.as_ref().is_some_and(|m| format!("{}|{}", m.artist, m.title) != self.lyrics_key) {
                self.lyrics.clear();
            }
        } else if self.cfg.lyrics {
            if let Some(m) = &self.media_now {
                let key = format!("{}|{}", m.artist, m.title);
                if key != self.lyrics_key {
                    self.lyrics_key = key.clone();
                    self.lyrics.clear();
                    let (tx, artist, title, dur) = (self.tx.clone(), m.artist.clone(), m.title.clone(), m.dur);
                    std::thread::spawn(move || {
                        if let Some(lines) = media::fetch_lyrics(&artist, &title, dur) {
                            let _ = tx.send(Msg::Lyrics(key, lines));
                        }
                    });
                }
            }
        }

        // проверка вида всплывашек на тестовой копии: OSTROVOK_HUD=vol или lang
        if test_mode() && self.toast.is_none() {
            match std::env::var("OSTROVOK_HUD").as_deref() {
                Ok("vol") => self.show_hud("\u{E767}", [185, 164, 255], String::new(), Some(0.64), 60_000),
                Ok("lang") => self.show_hud("\u{E765}", [0x8F, 0xD3, 0xFF], "Русский".to_string(), None, 60_000),
                _ => {}
            }
        }
        // громкость и раскладка всплывают в пилюле, когда меняются
        let w = *self.watch.lock().unwrap();
        if let Some(prev) = self.watch_seen.replace(w) {
            if !self.cfg.no_hud && self.mode == Mode::Pill && !test_mode() {
                if w.ok && prev.ok && ((w.vol - prev.vol).abs() > 0.004 || w.muted != prev.muted) {
                    let a = accent();
                    let quiet = w.muted || w.vol < 0.005;
                    self.show_hud(if quiet { "\u{E74F}" } else { "\u{E767}" }, [a.r(), a.g(), a.b()], String::new(), Some(if w.muted { 0.0 } else { w.vol }), 1400);
                } else if w.layout != prev.layout && w.layout != 0 && prev.layout != 0 {
                    let name = match w.layout {
                        0x419 => "Русский".to_string(),
                        0x409 | 0x809 => "English".to_string(),
                        0x422 => "Українська".to_string(),
                        0x423 => "Беларуская".to_string(),
                        0x43F => "Қазақша".to_string(),
                        0x407 => "Deutsch".to_string(),
                        other => format!("Раскладка {other:04X}"),
                    };
                    self.show_hud("\u{E765}", [0x8F, 0xD3, 0xFF], name, None, 1100);
                }
            }
        }

        // захват звука (cpal) — только пока на экране спектр панели и не идёт игра; проверяем каждый кадр,
        // чтобы при закрытии панели устройство отпускалось сразу (fs_now — из последней медленной проверки, ≤ 0,4 с)
        let spectrum = self.mode == Mode::Panel && (self.tab == Tab::Music || (self.tab == Tab::Home && self.media_now.is_none()));
        self.sound.set_listen(quiet::sound_capture(self.fs_now, spectrum));
        // эквалайзер — каждый кадр (опрос до 30 раз/с)
        self.pump_eq(ctx, now);
        // «матч найден»: замигало окно знакомой игры (только когда она свёрнута и не в первые 60 с после запуска)
        if let Some(h) = sys::take_flash() {
            let exe = sys::window_exe(h);
            let repeat = self.match_last.is_some_and(|(w, t)| w == h && now.duration_since(t) < Duration::from_secs(60));
            let is_fg = sys::window_is_foreground(h);
            let age_secs = sys::window_process_age(h).map(|d| d.as_secs_f64());
            if match_flash_valid(game::is_matchmaking_game(&exe), repeat, is_fg, age_secs) {
                self.match_found = Some((game::game_title(&exe), h, now));
                self.match_last = Some((h, now));
                sys::beep();
                self.jelly.vel += 1.2;
                self.ripple = (self.ripple + 4.0).min(7.0);
            }
        }
        // интернет пропал / вернулся (поток sys::spawn_net_watch; 0 — неизвестно, ничего не меняем)
        match self.inet.load(Ordering::Relaxed) {
            // тревога — только если интернет был и пропал: компьютер без сети с самого запуска
            // не должен вечно гореть красным
            2 if self.inet_seen => {
                let since = *self.net_down.get_or_insert(now);
                if now.duration_since(since) >= NET_ALARM {
                    ctx.request_repaint_after(Duration::from_secs(1));
                }
            }
            1 => {
                self.inet_seen = true;
                if let Some(since) = self.net_down.take() {
                    let secs = now.duration_since(since).as_secs();
                    if secs >= NET_ALARM.as_secs() {
                        self.show_toast("\u{E701}", [0x7B, 0xE0, 0x9A], "Сеть вернулась", &format!("её не было {}", fmt_gone(secs)), 5, false);
                    }
                }
            }
            _ => {}
        }
        if let Some(m) = &self.match_found {
            // время на принятие вышло или игру уже развернули сами
            if now.duration_since(m.2) > MATCH_ACCEPT || (m.1 != 0 && sys::foreground_other() == m.1) {
                self.match_found = None;
            } else {
                // отсчёт секунд в пилюле
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if now.duration_since(self.last_slow) < Duration::from_millis(400) {
            return;
        }
        self.last_slow = now;

        // самообновление: проверка раз в минуту, установка — когда остров свёрнут и его не трогают
        let upd_on = !self.cfg.no_update && (!test_mode() || std::env::var_os("OSTROVOK_FAKE_VERSION").is_some());
        if upd_on && quiet::update_due(now >= self.upd_at, self.fs_now, now.duration_since(self.upd_checked)) {
            self.upd_at = now + Duration::from_secs(60);
            self.upd_checked = now;
            let c = ctx.clone();
            update::spawn(self.upd.clone(), move || c.request_repaint());
        }
        let ready = match &*self.upd.lock().unwrap() {
            update::State::Ready(v, p) => Some((v.clone(), p.clone())),
            _ => None,
        };
        if let (Some((version, path)), true) = (ready, upd_on) {
            // во время игры или другого полноэкранного приложения остров не перезапускается:
            // новое окно может отобрать у игры фокус, и она свернётся. Обновление подождёт.
            if self.upd_anim.is_none() && self.mode == Mode::Pill && !self.hover_was && self.toast.is_none() && !self.hidden && !sys::fullscreen_app_active() {
                self.upd_anim = Some((now, version, path));
            }
        }

        if let Some((step, at)) = self.intro {
            const STEPS: [(&str, &str, &str); 5] = [
                ("\u{E76E}", "Привет! Это Островок", "щёлкните по нему — раскроется панель"),
                ("\u{E767}", "Колесо мыши над островом", "меняет громкость"),
                ("\u{E721}", "Alt + Пробел", "поиск программ, примеры и конвертер"),
                ("\u{E8B7}", "Перетащите файл на остров", "он останется на полке под рукой"),
                ("\u{E713}", "Темы, персонаж и прозрачность", "в настройках — значок шестерёнки"),
            ];
            // в игре шаги знакомства ждут, иначе «сгорели» бы молча
            if now >= at && self.toast.is_none() && self.mode == Mode::Pill && !self.game_quiet {
                match STEPS.get(step) {
                    Some((glyph, title, text)) => {
                        let a = accent();
                        self.show_toast(glyph, [a.r(), a.g(), a.b()], title, text, 5, false);
                        self.intro = Some((step + 1, now + Duration::from_millis(5600)));
                    }
                    None => self.intro = None,
                }
            }
        }

        let seq = sys::clipboard_seq();
        let private = if seq != self.clip_seq { sys::clipboard_private() } else { Some(false) };
        if private.is_none() {
            // буфер с метками занят другой программой — не ждём; сначала часто, потом раз в секунду
            let since = *self.clip_busy.get_or_insert(now);
            ctx.request_repaint_after(quiet::repaint_after(self.fs_now, false, clip_busy_retry(now.saturating_duration_since(since))));
        } else if {
            self.clip_busy = None;
            seq != self.clip_seq && private == Some(true)
        } {
            // пароль из менеджера паролей и прочие помеченные секреты не запоминаем
            self.clip_seq = seq;
            self.clip_skip = false;
        } else if let Some(text) = (seq != self.clip_seq)
            .then(|| self.clipboard.as_mut().map(|cb| cb.get_text()))
            // буфер мог смениться между проверкой меток и чтением — тогда разберём его заново на следующем кадре
            .filter(|_| sys::clipboard_seq() == seq)
        {
            self.clip_seq = seq;
            if !matches!(text, Some(Ok(_))) {
                // в буфере не текст — возможно, картинка (снимок экрана, «копировать изображение»)
                if !std::mem::take(&mut self.clip_skip) {
                    // большой снимок (4K — десятки мегабайт) читаем в фоне, чтобы интерфейс не дёргался
                    let (tx, ctx2) = (self.tx.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let Ok(mut cb) = arboard::Clipboard::new() else { return };
                        let Ok(img) = cb.get_image() else { return };
                        if img.width > 0 && img.height > 0 && img.bytes.len() < 40_000_000 {
                            let _ = tx.send(Msg::ClipImg(img.width, img.height, img.bytes.into_owned()));
                            ctx2.request_repaint();
                        }
                    });
                }
            }
            if let Some(Ok(t)) = text {
                if !t.trim().is_empty() && t.len() < 200_000 {
                    // своё же копирование подсказку не вызывает
                    if std::mem::take(&mut self.clip_skip) {
                    } else if let Some(h) = smart_hint(&t) {
                        self.hint = Some(h);
                        self.hint_until = now + Duration::from_secs(8);
                    }
                    self.clips.retain(|c| c != &t);
                    self.clips.insert(0, t);
                    self.clips.truncate(30);
                }
            }
        }

        if let Some(at) = self.pick_at {
            if now >= at {
                self.pick_at = None;
                match sys::pixel_at_cursor() {
                    Some(hex) => {
                        self.set_clipboard(&hex);
                        self.notify(&format!("Цвет {hex} скопирован"));
                    }
                    None => self.notify("Не удалось прочитать цвет"),
                }
            } else {
                let left = at.duration_since(now).as_secs_f32().ceil() as u32;
                self.note = Some((format!("Пипетка: наведите курсор… {left}"), now + Duration::from_secs(1)));
            }
        }

        let in_call = self.live.discord.load(Ordering::Relaxed);
        match (in_call, self.call_since) {
            (true, None) => {
                self.call_since = Some(now);
                // звонок, который уже шёл при запуске, не перебивает карточку «обновлён»
                if ctx.input(|i| i.time) > 12.0 {
                    self.show_toast("\u{E720}", [0x58, 0x65, 0xF2], "Звонок в Discord", "Микрофон используется", 4, false);
                }
            }
            (false, Some(since)) => {
                self.call_since = None;
                let secs = now.duration_since(since).as_secs();
                self.show_toast("\u{E720}", [0x58, 0x65, 0xF2], "Звонок завершён", &format!("Длился {:02}:{:02}", secs / 60, secs % 60), 4, false);
            }
            _ => {}
        }

        if self.cfg.lat.is_some() && quiet::allowed(quiet::Job::Weather, self.fs_now) && self.weather_at.map_or(true, |t| now.duration_since(t) > weather::retry_after(self.weather_fails)) {
            self.refresh_weather(ctx);
        }

        // полноэкранное приложение смотрим на мониторе, где стоит остров (его могли перетащить)
        let (ix, iy) = self.island_px(ctx.pixels_per_point());
        // с задержкой: системные окна на весь экран (переключение окон, блокировка) бывают активными
        // долю секунды, и без задержки остров на это мгновение пропадал — выглядело как мигание
        let raw = !test_mode() && sys::fullscreen_app_active_at(ix, iy);
        if raw != self.fs_raw {
            self.fs_raw = raw;
            self.fs_since = now;
        }
        if self.fs_now != raw && now.duration_since(self.fs_since) >= fs_settle(raw) {
            self.fs_now = raw;
        } else if self.fs_now != raw {
            ctx.request_repaint_after(fs_settle(raw).saturating_sub(now.duration_since(self.fs_since)));
        }
        self.hidden = !self.cfg.over_games && self.fs_now;
        quiet::set_in_game(self.fs_now);
        // новогоднее настроение на всю Windows: снег и гирлянда (рисует отдельное окно, winter.rs)
        {
            use chrono::Datelike;
            let d = chrono::Local::now();
            // проверка: OSTROVOK_WINTER=1 — включить вне сезона, =0 — выключить, =garland — без снега
            let test_ny = if test_mode() { std::env::var("OSTROVOK_WINTER").ok() } else { None };
            let forced = test_ny.is_some();
            winter::set(winter::Want {
                on: !self.cfg.ny_off && test_ny.as_deref() != Some("0") && (forced || winter::season(d.month(), d.day())),
                snow: !self.cfg.ny_no_snow && test_ny.as_deref() != Some("garland") && test_ny.as_deref() != Some("winsnow"),
                desk_only: self.cfg.ny_desk,
                win_snow: !self.cfg.ny_no_win_snow && test_ny.as_deref() != Some("garland"),
                garland: !self.cfg.ny_no_garland,
                at: (ix, iy),
            });
        }
        // виджеты рабочего стола (часы, мини-плеер, система)
        {
            let moved = widgets::take_moves();
            if !moved.is_empty() {
                for (k, pos) in moved {
                    match k {
                        widgets::Kind::Clock => self.cfg.w_clock_pos = Some(pos),
                        widgets::Kind::Music => self.cfg.w_music_pos = Some(pos),
                        widgets::Kind::Sys => self.cfg.w_sys_pos = Some(pos),
                    }
                }
                self.cfg.save();
            }
            let acc = accent();
            let (title, artist, playing, prog) = if let Some(m) = &self.media_now {
                let p = if m.dur > 0.0 {
                    let cur = if m.playing { m.pos + m.at.elapsed().as_secs_f64() } else { m.pos };
                    (cur / m.dur).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                (m.title.clone(), m.artist.clone(), m.playing, p)
            } else {
                (String::new(), String::new(), false, 0.0)
            };
            let bg = glass_rgb();
            let alpha = (0.58 + 0.34 * (1.0 - self.clearness() as f32 / 100.0)).clamp(0.50, 0.94);
            widgets::set(widgets::State {
                clock: self.cfg.w_clock,
                music: self.cfg.w_music,
                sys: self.cfg.w_sys,
                on_top: self.cfg.w_on_top,
                clock_pos: self.cfg.w_clock_pos.unwrap_or([36, 90]),
                music_pos: self.cfg.w_music_pos.unwrap_or([36, 212]),
                sys_pos: self.cfg.w_sys_pos.unwrap_or([36, 322]),
                accent: [acc.r(), acc.g(), acc.b()],
                bg,
                alpha,
                radius: self.panel_radius().min(22.0),
                track_title: title,
                track_artist: artist,
                track_playing: playing,
                track_progress: prog,
                cpu: self.stats.cpu,
                ram_used: self.stats.mem_used,
                ram_total: self.stats.mem_total,
                disk_free: self.stats.disk_free,
                disk_total: self.stats.disk_total,
            });
        }
        // пробуждаем островок из тонкой полоски при новом сообщении или смене трека
        if self.inbox_unread > self.unread_seen {
            self.last_active = now;
        }
        self.unread_seen = self.inbox_unread;
        let cur_track = self.media_now.as_ref().filter(|m| m.playing).map(|m| m.title.as_str()).unwrap_or("");
        if !cur_track.is_empty() && cur_track != self.track_seen {
            self.last_active = now;
        }
        if cur_track != self.track_seen {
            self.track_seen = cur_track.to_string();
        }
        let fg = sys::foreground_other();
        if fg != 0 {
            self.last_fg = fg;
        }
        self.tick_index(ctx, now);
        if now.duration_since(self.stats_at) >= Duration::from_millis(1500) {
            self.stats_at = now;
            if let Some((action, at, warned)) = self.power_timer {
                let left = at.saturating_duration_since(now).as_secs();
                let (fire, warn) = power_due(left, warned);
                if fire {
                    self.power_timer = None;
                    if !test_mode() {
                        sys::power(action);
                    }
                } else if warn {
                    self.power_timer = Some((action, at, true));
                    self.notify(if action == "sleep" { "Сон через минуту" } else { "Блокировка через минуту" });
                }
            }
            if quiet::allowed(quiet::Job::Stats, self.fs_now) {
                self.sample_stats(now);
            } else {
                // в игре монитор системы спит; скорость сети после игры считаем с нуля
                self.net_prev = None;
                self.net = (0.0, 0.0);
            }
        }

    }

    fn segments(&self) -> Vec<Seg> {
        let mut v = Vec::new();
        if let Some((t, _)) = &self.note {
            v.push(Seg::Text(t.clone(), accent()));
            return v;
        }
        // «матч найден» важнее всего: только он, крупно и красным, с отсчётом до конца принятия
        if let Some((title, _, at)) = &self.match_found {
            let left = MATCH_ACCEPT.saturating_sub(at.elapsed()).as_secs();
            v.push(Seg::Text(format!("\u{E7FC} {title} · матч найден · 0:{left:02}"), Color32::from_rgb(0xFF, 0x6B, 0x61)));
            return v;
        }
        // нет интернета дольше NET_ALARM — красным и со временем, это важнее трека
        if let Some(since) = self.net_down.filter(|s| s.elapsed() >= NET_ALARM) {
            v.push(Seg::Text(format!("\u{E701} нет сети · {}", fmt_gone(since.elapsed().as_secs())), Color32::from_rgb(0xFF, 0x6B, 0x61)));
            // только тревога и часы — рядом с треком пилюля переполнилась бы
            v.push(Seg::Text(chrono::Local::now().format("%H:%M").to_string(), fg()));
            return v;
        }
        // последняя минута года — только отсчёт; первые минуты нового — поздравление
        if !self.cfg.ny_off {
            use chrono::{Datelike, Timelike};
            let t = chrono::Local::now();
            if let Some(left) = winter::last_seconds(t.month(), t.day(), t.hour(), t.minute(), t.second()) {
                v.push(Seg::Text(format!("❄ до Нового года · {left}"), Color32::from_rgb(0xFF, 0xD2, 0x6B)));
                return v;
            }
            if winter::greeting_time(t.month(), t.day(), t.hour(), t.minute()) {
                v.push(Seg::Text("❄ С Новым годом!".into(), Color32::from_rgb(0xFF, 0xD2, 0x6B)));
            }
        }
        let playing = self.media_now.as_ref().is_some_and(|m| m.playing);
        if self.media_now.is_some() && self.thumb.is_some() {
            v.push(Seg::Thumb);
        }
        if let Some(m) = self.media_now.as_ref().filter(|m| m.playing || self.hover_was) {
            if m.playing && !self.hover_was && self.cfg.lyrics && !self.cfg.no_pill_lyrics {
                let at = m.pos + m.at.elapsed().as_secs_f64();
                if let Some((text, progress, fresh)) = current_lyric_line(&self.lyrics, at) {
                    v.push(Seg::Lyric { text, progress, fresh });
                } else {
                    v.push(Seg::Track(if m.artist.trim().is_empty() { m.title.clone() } else { format!("{} — {}", m.title, m.artist) }));
                }
            } else {
                v.push(Seg::Track(if m.artist.trim().is_empty() { m.title.clone() } else { format!("{} — {}", m.title, m.artist) }));
            }
        }
        v.push(Seg::Text(chrono::Local::now().format("%H:%M").to_string(), fg()));
        // итог последней игры — 10 минут после неё, если не играет музыка
        if let Some((text, c, _)) = self.last_game.as_ref().filter(|g| g.2.elapsed() < GAME_RECAP_PILL && !playing) {
            v.push(Seg::Text(format!("\u{E7FC} {text}"), mix(Color32::from_rgb(c[0], c[1], c[2]), fg(), 0.35)));
        }
        if self.inbox_unread > 0 {
            let c = self.inbox.first().map_or([0xE8, 0xEC, 0xF4], |i| i.color);
            v.push(Seg::Badge(self.inbox_unread, mix(Color32::from_rgb(c[0], c[1], c[2]), fg(), 0.25)));
        }
        if let (Some(since), true) = (self.call_since, self.fx.is_none()) {
            let secs = since.elapsed().as_secs();
            v.push(Seg::Text(format!("\u{E720} {:02}:{:02}", secs / 60, secs % 60), Color32::from_rgb(0x8E, 0x98, 0xFF)));
        }
        if let Some((pct, charging)) = battery_seg(self.stats.battery) {
            v.push(Seg::Battery(pct, charging));
        }
        if playing || self.sound_on() {
            v.push(Seg::Eq);
        } else if let Some(w) = &self.weather {
            // вот-вот дождь или снег — это важнее температуры
            let city_hour = {
                use chrono::Timelike;
                (chrono::Utc::now().naive_utc() + chrono::Duration::seconds(w.utc_offset as i64)).hour()
            };
            match rain_soon(&w.hours, city_hour) {
                Some((pct, snow)) => v.push(Seg::Text(format!("{} {pct}%", if snow { "❄" } else { "☂" }), Color32::from_rgb(0x8F, 0xCB, 0xFF))),
                None => {
                    let (icon, _) = weather::describe(w.code);
                    v.push(Seg::Text(format!("{icon} {}", weather::deg(w.temp)), dim()));
                }
            }
        }
        // крайней справа — точка «микрофон / камера заняты»
        // (звонок в Discord уже виден своей капсулой — его одного точкой не дублируем)
        let only_call = self.call_since.is_some() && self.fx.is_none() && self.in_use.0.iter().all(|a| a.to_lowercase().contains("discord"));
        if !self.in_use.1.is_empty() {
            v.push(Seg::InUse(true));
        } else if !self.in_use.0.is_empty() && !only_call {
            v.push(Seg::InUse(false));
        }
        v
    }

    fn pill_width(&self, ctx: &egui::Context, segs: &[Seg]) -> f32 {
        let mut w = 58.0;
        let mut has_lyric = false;
        for s in segs {
            w += match s {
                Seg::Thumb => 20.0,
                Seg::Eq => meter::EQ_W,
                Seg::Track(t) => ctx.fonts(|f| f.layout_no_wrap(t.clone(), semi(13.0), fg()).size().x).clamp(96.0, 170.0),
                Seg::Lyric { text, .. } => {
                    has_lyric = true;
                    ctx.fonts(|f| f.layout_no_wrap(text.clone(), semi(13.0), fg()).size().x).clamp(112.0, 296.0) + 20.0
                }
                Seg::Text(t, _) => ctx.fonts(|f| f.layout_no_wrap(t.clone(), semi(13.5), fg()).size().x),
                Seg::Badge(n, _) => badge_w(ctx, *n),
                Seg::InUse(_) => 8.0,
                Seg::Battery(pct, _) => 25.0 + ctx.fonts(|f| f.layout_no_wrap(format!("{pct}%"), semi(12.5), fg()).size().x),
            } + 10.0;
        }
        (w + 6.0).clamp(120.0, if has_lyric { 600.0 } else { 520.0 })
    }

    /// Персонаж в пилюле. Прорисовка глаз и персонажей перенесена из Atoll (Views/CharacterView.cs, MIT).
    fn draw_face(&self, p: &egui::Painter, o: Pos2, look: Vec2, now: Instant) {
        // все множители t в sin/cos должны быть кратны 0.1: фаза оборачивается по RIPPLE_PERIOD = 150π
        let t = self.ripple_phase / 7.5;
        let playing = self.media_now.as_ref().is_some_and(|m| m.playing);
        let emo = self.emotion;
        let music = playing && emo == Emotion::Normal;
        let look = vec2((look.x / 2.6).clamp(-1.0, 1.0), (look.y / 2.2).clamp(-1.0, 1.0));
        let blink = if now < self.blink_until { 1.0 } else { 0.0 };
        // общее движение тела: танец под музыку, дыхание, дрожь от злости, прыжки от радости
        let dance = if music { (t * 7.0).sin().abs() * 1.3 } else { 0.0 };
        let mut y = o.y + 9.0 - dance + (t * 2.2).sin() * 0.5;
        let mut cx = o.x + 18.0;
        match emo {
            Emotion::Angry => cx += (t * 55.0).sin() * 0.9,
            Emotion::Happy => y -= (t * 16.0).sin().abs() * 1.6,
            _ => {}
        }
        let white = Color32::WHITE;
        let ink = Color32::from_rgb(14, 14, 22);
        if self.flask_on() {
            // поплавок: свой персонаж острова — качается на поверхности жидкости и смотрит на курсор
            let rect = self.pill_rect;
            let x = rect.left() + 30.0;
            let (top, bottom, _) = self.surface_at(rect, rect.height() / 2.0, x);
            let (_, _, _) = (top, bottom, 0);
            let slope = self.surface_at(rect, rect.height() / 2.0, x + 5.0).0 - self.surface_at(rect, rect.height() / 2.0, x - 5.0).0;
            let hop = if emo == Emotion::Happy { (t * 16.0).sin().abs() * 3.0 } else { 0.0 };
            let y = (top - 2.0 - hop).clamp(rect.top() + 13.5, rect.bottom() - 8.0);
            let c = self.liquid_color();
            let lean = (slope * 0.35).clamp(-2.0, 2.0);
            // огонёк на макушке — в цвет жидкости
            p.line_segment([pos2(x + lean, y - 5.5), pos2(x + lean * 2.0, y - 8.6)], Stroke::new(1.2_f32, white));
            p.circle_filled(pos2(x + lean * 2.0, y - 9.4), 1.8, Color32::WHITE);
            p.circle_filled(pos2(x + lean * 2.0, y - 9.4), 1.1, Color32::from_rgb(c[0], c[1], c[2]));
            p.circle_filled(pos2(x, y), 6.8, white);
            p.add(egui::Shape::ellipse_filled(pos2(x - 2.6, y - 3.6), vec2(2.6, 1.3), rgba(255, 255, 255, 255)));
            // полоска по «ватерлинии»
            p.rect_filled(Rect::from_center_size(pos2(x, y + 3.4), vec2(11.8, 1.5)), Rounding::same(0.75), rgba(c[0], c[1], c[2], 230));
            let f = Face { p, emo, look, blink, mid: x };
            f.eye(x - 3.0, y - 0.6, 2.2, 2.7, ink, white, true);
            f.eye(x + 3.0, y - 0.6, 2.2, 2.7, ink, white, true);
            if emo == Emotion::Cool {
                for side in [-1.0, 1.0] {
                    p.rect(Rect::from_center_size(pos2(x + side * 3.2, y - 0.6), vec2(6.0, 5.0)), Rounding::same(2.0), Color32::from_rgb(18, 18, 26), Stroke::new(0.8_f32, ink));
                }
            }
            return;
        }
        draw_pet(p, cx, y, self.cfg.character, t, emo, look, blink, music);
        if emo == Emotion::Cool && self.cfg.character != 1 {
            // тёмные очки
            let (ex, ey) = if self.cfg.character == 0 { (6.4, y - 0.5) } else { (4.0, y - 0.5) };
            let size = if self.cfg.character == 0 { vec2(12.5, 9.0) } else { vec2(7.5, 6.0) };
            for side in [-1.0, 1.0] {
                p.rect(Rect::from_center_size(pos2(cx + side * ex, ey), size), Rounding::same(3.0), Color32::from_rgb(18, 18, 26), Stroke::new(1.0_f32, white));
            }
            p.line_segment([pos2(cx - ex + size.x / 2.0, ey - 1.5), pos2(cx + ex - size.x / 2.0, ey - 1.5)], Stroke::new(1.0_f32, white));
        }
        if emo == Emotion::Sleepy {
            p.text(pos2(o.x + 38.0, o.y + 2.0), Align2::CENTER_CENTER, "z", FontId::proportional(10.0), dim());
        }
    }

    /// Идёт ли за окном дождь (1) или снег (2) — по коду погоды. 0 — сухо или эффект выключен.
    fn precipitation(&self) -> u8 {
        if test_mode() {
            match std::env::var("OSTROVOK_WX").as_deref() {
                Ok("rain") => return 1,
                Ok("snow") => return 2,
                _ => {}
            }
        }
        if self.cfg.no_wx {
            return 0;
        }
        match self.weather.as_ref().map(|w| w.code) {
            Some(51..=67 | 80..=82 | 95..=99) => 1,
            Some(71..=77 | 85 | 86) => 2,
            _ => 0,
        }
    }

    fn draw_pill(&self, ui: &egui::Ui, rect: Rect, segs: &[Seg], time: f64) {
        let p = ui.painter().with_clip_rect(rect);
        let cy = rect.center().y;
        // живая погода: на видеокарте дождь и снег рисуются шейдером поверх стекла (fx.rs::paint_weather),
        // здесь остаётся запасной вариант для программного режима без шейдера
        let wet = self.precipitation();
        if wet > 0 && self.fx.is_none() {
            let (h, inset) = (rect.height(), rect.height() / 2.0);
            let span = (rect.width() - 2.0 * inset).max(1.0);
            let frac = |v: f32| v - v.floor();
            for i in 0..16 {
                let seed = i as f32 * 12.9898 + 4.1;
                let fx = frac(seed.sin() * 43758.547);
                let speed = if wet == 1 { 46.0 } else { 9.0 } * (0.7 + 0.6 * frac(seed * 1.7));
                let y = rect.top() - 5.0 + (anim_t(time) * speed + frac(seed * 3.1) * (h + 10.0)) % (h + 10.0);
                let fade = (1.0 - ((y - rect.center().y).abs() / (h / 2.0)).powi(4)).clamp(0.0, 1.0);
                if wet == 1 {
                    let x = rect.left() + inset + fx * span - (y - rect.top()) * 0.25;
                    p.line_segment([pos2(x, y), pos2(x - 1.4, y + 5.5)], Stroke::new(1.1_f32, rgba(150, 195, 255, (70.0 * fade) as u8)));
                } else {
                    let x = rect.left() + inset + fx * span + (anim_t(time) * 0.9 + seed).sin() * 3.0;
                    p.circle_filled(pos2(x, y), 1.0 + 0.6 * frac(seed * 5.3), rgba(255, 255, 255, (100.0 * fade) as u8));
                }
            }
        }
        let mut x = rect.left() + 58.0;
        for s in segs {
            match s {
                Seg::Thumb => {
                    if let Some(t) = &self.thumb {
                        rounded_image(&p, t, Rect::from_min_size(pos2(x, cy - 10.0), vec2(20.0, 20.0)), 5.0);
                    }
                    x += 30.0;
                }
                Seg::Eq => {
                    // живой эквалайзер: высоты — по пиковому уровню устройства вывода (meter.rs), цвет — акцент темы
                    let color = accent();
                    let measured = self.eq_demo || self.vu.is_some() || self.fs_now;
                    for i in 0..meter::N {
                        let h = if measured {
                            meter::height(self.eq[i])
                        } else {
                            // уровень недоступен (нет устройства) — спокойное покачивание, как раньше
                            4.0 + 9.0 * (0.5 + 0.5 * ((time * (5.0 + i as f64 * 1.7) + i as f64 * 1.3).sin() as f32))
                        };
                        let bx = x + meter::bar_x(i);
                        p.rect_filled(Rect::from_min_max(pos2(bx, cy + 8.0 - h), pos2(bx + meter::BAR_W, cy + 8.0)), Rounding::same(1.5), color);
                    }
                    x += meter::EQ_W + 10.0;
                }
                Seg::Track(t) => {
                    // название трека; под курсором на его месте — кнопки управления
                    let full = p.layout_no_wrap(t.clone(), semi(13.0), fg());
                    let w = full.size().x.clamp(96.0, 170.0);
                    let area = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
                    if self.hover_was {
                        let playing = self.media_now.as_ref().is_some_and(|m| m.playing);
                        for (k, glyph) in ["\u{E892}", if playing { "\u{E769}" } else { "\u{E768}" }, "\u{E893}"].into_iter().enumerate() {
                            let hit = Rect::from_center_size(pos2(area.center().x + (k as f32 - 1.0) * 30.0, cy), vec2(28.0, 26.0));
                            let resp = ui.interact(hit, Id::new(("pill-media", k)), Sense::click());
                            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                            if hov > 0.0 {
                                p.circle_filled(hit.center(), 12.0, rgba(255, 255, 255, (36.0 * hov) as u8));
                            }
                            p.text(hit.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(if k == 1 { 15.0 } else { 12.5 }), fg());
                            if resp.clicked() {
                                let _ = self.media_tx.send(match k {
                                    0 => media::Cmd::Prev,
                                    1 => media::Cmd::Toggle,
                                    _ => media::Cmd::Next,
                                });
                            }
                        }
                    } else {
                        // длинное название плавно ездит туда-обратно с паузами по краям
                        let over = full.size().x - w;
                        let shift = if over > 0.0 {
                            let travel = over / 22.0;
                            let period = travel + 3.0;
                            let ph = anim_t(time) % (2.0 * period);
                            let u = if ph < period { ph } else { 2.0 * period - ph };
                            (u - 1.5).clamp(0.0, travel) / travel * over
                        } else {
                            0.0
                        };
                        let h = full.size().y;
                        p.with_clip_rect(area.intersect(rect)).galley(pos2(x - shift, cy - h / 2.0), full, fg());
                    }
                    x += w + 10.0;
                }
                Seg::Lyric { text, progress, fresh } => {
                    let full_w = p.layout_no_wrap(text.clone(), semi(13.0), fg()).size().x;
                    let w = full_w.clamp(112.0, 296.0) + 20.0;
                    let area = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height())).shrink2(vec2(1.0, 0.0)).intersect(rect);
                    let ease = 1.0 - (1.0 - *fresh).powi(3);
                    let y_off = (1.0 - ease) * 7.0;
                    draw_karaoke_text(&p, area, text, semi(13.0), *progress, ease, y_off, Align2::LEFT_CENTER);
                    x += w + 10.0;
                }
                Seg::Text(t, c) => {
                    let r = p.text(pos2(x, cy), Align2::LEFT_CENTER, t, semi(13.5), *c);
                    x += r.width() + 10.0;
                }
                Seg::Badge(n, c) => {
                    let w = badge_w(ui.ctx(), *n);
                    let r = Rect::from_min_size(pos2(x, cy - 9.0), vec2(w, 18.0));
                    // неподвижное мягкое свечение: анимация заставляла бы остров перерисовываться без остановки
                    let glow = 0.6;
                    p.rect_filled(r.expand(2.0 + glow), Rounding::same(11.0 + glow), Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (26.0 + 30.0 * glow) as u8));
                    p.rect_filled(r, Rounding::same(9.0), mix(*c, Color32::WHITE, 0.08));
                    p.rect_filled(Rect::from_min_max(r.min + vec2(4.0, 1.5), pos2(r.right() - 4.0, r.top() + 6.5)), Rounding::same(4.0), rgba(255, 255, 255, 34));
                    p.text(r.center() + vec2(0.0, 0.5), Align2::CENTER_CENTER, badge_text(*n), semi(11.5), Color32::WHITE);
                    x += w + 10.0;
                }
                Seg::InUse(cam) => {
                    let col = if *cam { Color32::from_rgb(0x30, 0xD1, 0x58) } else { Color32::from_rgb(0xFF, 0x9F, 0x0A) };
                    let c = pos2(x + 4.0, cy);
                    p.circle_filled(c, 6.5, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 40));
                    p.circle_filled(c, 3.8, col);
                    let who = |v: &Vec<String>| v.join(", ");
                    let tip = match (self.in_use.0.is_empty(), self.in_use.1.is_empty()) {
                        (false, false) => format!("Камера: {}\nМикрофон: {}", who(&self.in_use.1), who(&self.in_use.0)),
                        (true, false) => format!("Камера: {}", who(&self.in_use.1)),
                        _ => format!("Микрофон: {}", who(&self.in_use.0)),
                    };
                    ui.interact(Rect::from_center_size(c, vec2(18.0, 22.0)), Id::new("pill-inuse"), Sense::hover()).on_hover_text(tip);
                    x += 8.0 + 10.0;
                }
                Seg::Battery(pct, charging) => {
                    // корпус, носик и заливка по заряду; при зарядке — молния поверх. Всё неподвижно
                    let [r0, g0, b0] = battery_rgb(*pct, *charging);
                    let col = Color32::from_rgb(r0, g0, b0);
                    let body = Rect::from_min_size(pos2(x, cy - 5.5), vec2(19.0, 11.0));
                    p.rect_stroke(body, Rounding::same(3.0), Stroke::new(1.3_f32, mix(col, Color32::WHITE, 0.35)));
                    p.rect_filled(Rect::from_min_size(pos2(body.right() + 1.0, cy - 2.0), vec2(2.0, 4.0)), Rounding::same(1.0), mix(col, Color32::WHITE, 0.35));
                    let inner = body.shrink(2.2);
                    let fill = (inner.width() * (*pct as f32 / 100.0)).max(2.0);
                    p.rect_filled(Rect::from_min_size(inner.min, vec2(fill, inner.height())), Rounding::same(1.5), col);
                    if *charging {
                        p.text(body.center(), Align2::CENTER_CENTER, "\u{E945}", FontId::proportional(10.0), Color32::WHITE);
                    }
                    let r = p.text(pos2(x + 25.0, cy), Align2::LEFT_CENTER, format!("{pct}%"), semi(12.5), col);
                    x += 25.0 + r.width() + 10.0;
                }
            }
        }
        // ход трека — тонкая линия по нижней кромке пилюли
        if let Some(m) = self.media_now.as_ref().filter(|m| m.playing && m.dur > 0.0) {
            let frac = media::track_frac(m.pos, m.at.elapsed().as_secs_f64(), m.dur, true);
            let color = self.album.map_or(accent(), |c| Color32::from_rgb(c[0], c[1], c[2]));
            let (l, r, y) = (rect.left() + 18.0, rect.right() - 18.0, rect.bottom() - 3.5);
            p.line_segment([pos2(l, y), pos2(r, y)], Stroke::new(1.5_f32, rgba(255, 255, 255, 26)));
            p.line_segment([pos2(l, y), pos2(l + (r - l) * frac, y)], Stroke::new(1.5_f32, color));
        }
    }

    fn ui_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let current = nav_group(self.tab);
        let current_root = NAV[current].2[0].0;
        let tabs_row = NAV[current].3;
        let mut go: Option<Tab> = None;
        let row = ui.available_rect_before_wrap();
        let mid = row.top() + 15.0;
        // ── компактный сегмент-бар слева: Сейчас · Звук · Игра · Система · Входящие (с точкой непрочитанных)
        let mut x = row.left() + 36.0;
        let pill_bar_h = 30.0;
        for (gi, (glyph, name, pages, _)) in NAV.iter().enumerate() {
            if gi == 4 {
                continue; // Settings вынесен отдельной кнопкой справа
            }
            let id = ui.id().with(("group", *name));
            let active = gi == current;
            let text_w = ui.painter().layout_no_wrap((*name).to_string(), semi(12.5), fg()).size().x;
            let has_badge = gi == 3 && self.inbox_unread > 0;
            let w = (if active { 28.0 + text_w + 10.0 } else { 32.0 }) + if has_badge && !active { 8.0 } else if has_badge { 16.0 } else { 0.0 };
            let r = Rect::from_min_size(pos2(x, row.top()), vec2(w, pill_bar_h));
            let resp = ui.interact(r, id, Sense::click()).on_hover_text(*name);
            let sel = ui.ctx().animate_bool_with_time(id.with("sel"), active, 0.14);
            let hov = ui.ctx().animate_bool_with_time(id.with("hov"), resp.hovered(), 0.10);
            if sel > 0.01 || hov > 0.01 {
                glass_chip(ui.painter(), r, R_CTRL, sel * 1.0 + hov * (1.0 - sel) * 0.45);
            }
            let fg_c = mix(dim(), fg(), sel.max(hov * 0.7));
            let icon_x = if active { r.left() + 16.0 } else { r.center().x - if has_badge { 3.0 } else { 0.0 } };
            ui.painter().text(pos2(icon_x, mid), Align2::CENTER_CENTER, *glyph, FontId::proportional(13.5), fg_c);
            if active {
                ui.painter().text(pos2(r.left() + 27.0, mid), Align2::LEFT_CENTER, *name, semi(12.5), fg());
            }
            if has_badge {
                let bx = r.right() - if active { 10.0 } else { 7.0 };
                let by = if active { mid } else { r.top() + 8.0 };
                ui.painter().circle_filled(pos2(bx, by), 3.0, accent());
            }
            if resp.clicked() && (gi != current || self.tab != pages[0].0) {
                go = Some(pages[0].0);
            }
            x += w + 4.0;
        }
        // подвкладки раздела (или хлебная крошка «‹ Назад · Погода»)
        let pages = NAV[current].2;
        if current != 4 && !tabs_row && self.tab != current_root {
            x += 4.0;
            ui.painter().line_segment([pos2(x, row.top() + 8.0), pos2(x, row.top() + 22.0)], Stroke::new(1.0_f32, rgba(255, 255, 255, 26)));
            x += 10.0;
            let back = Rect::from_min_size(pos2(x, row.top() + 3.0), vec2(24.0, 24.0));
            let bresp = ui.interact(back, ui.id().with("nav-back"), Sense::click()).on_hover_text(format!("Назад: {}", NAV[current].1));
            let bh = ui.ctx().animate_bool_with_time(bresp.id.with("hov"), bresp.hovered(), 0.10);
            glass_chip(ui.painter(), back, R_CTRL, 0.35 + 0.55 * bh);
            ui.painter().text(back.center(), Align2::CENTER_CENTER, "\u{E76B}", FontId::proportional(10.5), mix(dim(), fg(), 0.5 + 0.5 * bh));
            if bresp.clicked() {
                go = Some(current_root);
            }
            let page = pages.iter().find(|p| p.0 == self.tab).map_or_else(|| hidden_page_name(self.tab), |p| p.1);
            ui.painter().text(pos2(back.right() + 8.0, mid), Align2::LEFT_CENTER, page, semi(12.5), fg());
        } else if current != 4 && tabs_row {
            x += 4.0;
            ui.painter().line_segment([pos2(x, row.top() + 8.0), pos2(x, row.top() + 22.0)], Stroke::new(1.0_f32, rgba(255, 255, 255, 26)));
            x += 8.0;
            for (t, name) in pages {
                let id = ui.id().with(("page", *name));
                let width = ui.painter().layout_no_wrap(name.to_string(), semi(12.5), fg()).size().x + 16.0;
                let r = Rect::from_min_size(pos2(x, row.top() + 3.0), vec2(width, 24.0));
                let resp = ui.interact(r, id, Sense::click());
                let sel = ui.ctx().animate_bool_with_time(id.with("sel"), self.tab == *t, 0.14);
                let hov = ui.ctx().animate_bool_with_time(id.with("hov"), resp.hovered(), 0.10);
                if sel > 0.01 {
                    ui.painter().rect_filled(Rect::from_center_size(pos2(r.center().x, r.bottom() - 1.0), vec2(width - 14.0, 1.5)), Rounding::same(1.0), Color32::from_rgba_unmultiplied(accent().r(), accent().g(), accent().b(), (sel * 220.0) as u8));
                }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, *name, semi(12.0), mix(dim(), fg(), sel.max(hov * 0.65)));
                if resp.clicked() {
                    go = Some(*t);
                }
                x += width + 4.0;
            }
        } else if current == 4 {
            x += 4.0;
            ui.painter().line_segment([pos2(x, row.top() + 8.0), pos2(x, row.top() + 22.0)], Stroke::new(1.0_f32, rgba(255, 255, 255, 26)));
            x += 12.0;
            ui.painter().text(pos2(x, mid), Align2::LEFT_CENTER, "Настройки", semi(12.5), fg());
        }
        // справа: Буфер · Поиск · Настройки
        let mut rx = row.right() - 30.0;
        for (id_s, glyph, tip, is_active, action) in [
            ("top-set", "\u{E713}", "Настройки".to_string(), self.tab == Tab::Settings, 2u8),
            ("search", "\u{E721}", format!("Поиск · {}", self.hotkey_name), false, 1u8),
            ("top-clip", "\u{E77F}", "Буфер обмена".to_string(), self.tab == Tab::Clip, 0u8),
        ] {
            let r = Rect::from_min_size(pos2(rx, row.top()), vec2(30.0, pill_bar_h));
            let resp = ui.interact(r, ui.id().with(id_s), Sense::click()).on_hover_text(tip);
            let sel = ui.ctx().animate_bool_with_time(resp.id.with("sel"), is_active, 0.14);
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
            glass_chip(ui.painter(), r, R_CTRL, sel * 1.0 + hov * (1.0 - sel) * 0.55);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(13.5), mix(dim(), fg(), sel.max(hov * 0.85)));
            if resp.clicked() {
                match action {
                    0 => go = Some(if self.tab == Tab::Clip { Tab::Home } else { Tab::Clip }),
                    1 => self.toggle_palette(ctx),
                    _ => go = Some(if self.tab == Tab::Settings { Tab::Home } else { Tab::Settings }),
                }
            }
            rx -= 34.0;
        }
        ui.allocate_space(vec2(ui.available_width(), 30.0));
        if let Some(t) = go {
            self.tab = t;
        }
        ui.add_space(10.0);
        if self.tab != self.tab_seen {
            self.tab_dir = if nav_order(self.tab) > nav_order(self.tab_seen) { 1.0 } else { -1.0 };
            self.tab_seen = self.tab;
            self.tab_at = Instant::now();
        }
        let tab_t = ease(self.tab_at.elapsed().as_secs_f32() / 0.16);
        let area = ui.available_rect_before_wrap().translate(vec2((1.0 - tab_t) * 8.0 * self.tab_dir, 0.0));
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(area));
        content.multiply_opacity(tab_t);
        let ui = &mut content;
        match self.tab {
            Tab::Home => self.ui_home(ui, ctx),
            Tab::Control => self.ui_control(ui),
            Tab::Pult => self.ui_pult(ui),
            Tab::Music => self.ui_music(ui),
            Tab::System => self.ui_system(ui),
            Tab::Sound => self.ui_sound(ui),
            Tab::Game => self.ui_game(ui),
            Tab::Weather => self.ui_weather(ui),
            Tab::Clip => self.ui_clip(ui),
            Tab::Inbox => self.ui_inbox(ui),
            Tab::Shot => self.ui_shot(ui),
            Tab::Settings => self.ui_settings(ui, ctx),
        }
        {
            // Обновляем page_grow сразу (по целевому размеру area из layout), не дожидаясь окончания
            // пружины и перетекания вкладки — иначе панель сначала открывается короче и дёргается позже.
            let used = ui.min_rect().bottom() - area.top();
            let avail = area.height();
            let key = self.tab as u8;
            let grow = self.page_grow.get(&key).copied().unwrap_or(0.0);
            let want = page_grow_next(grow, used, avail);
            if (want - grow).abs() > 0.5 {
                self.page_grow.insert(key, want);
                ui.ctx().request_repaint();
            }
        }
    }

    /// Центральная карточка главной: реальные уведомления (до 3 строк + честный счётчик «ещё N»),
    /// итог последней игры или компактный быстрый запуск + бесплатные игры (Steam / Epic).
    fn home_feed(&mut self, ui: &mut egui::Ui, p: &egui::Painter, r: Rect) {
        let id = ui.id().with("home-feed");
        let clip = p.with_clip_rect(r.shrink2(vec2(12.0, 0.0)));
        let caption = |t: &str| clip.text(r.min + vec2(16.0, 11.0), Align2::LEFT_TOP, t, semi(10.5), dim());
        // 1) новые сообщения — честно показываем до 3 строк + «ещё N», чтобы счётчик не врал
        if self.inbox_unread > 0 && !self.inbox.is_empty() {
            let resp = ui.interact(r, id, Sense::click()).on_hover_text("Открыть все уведомления");
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            glass_chip(p, r, R_CARD, 0.8 + 0.3 * hov);
            let show_n = self.inbox.len().min(3).min(self.inbox_unread.max(1));
            caption(&format!("УВЕДОМЛЕНИЯ · {}", self.inbox_unread));
            if self.inbox_unread > show_n {
                clip.text(pos2(r.right() - 16.0, r.top() + 11.0), Align2::RIGHT_TOP, format!("ещё {} →", self.inbox_unread - show_n), FontId::proportional(10.5), mix(dim(), fg(), 0.35 + 0.4 * hov));
            }
            let now = chrono::Local::now();
            for (i, m) in self.inbox.iter().take(show_n).enumerate() {
                let y = r.top() + 38.0 + i as f32 * 24.0;
                let raw_c = Color32::from_rgb(m.color[0], m.color[1], m.color[2]);
                let dot_c = mix(raw_c, fg(), 0.35);
                clip.circle_filled(pos2(r.left() + 20.0, y), 3.0, dot_c);
                let ago = (now - m.at).num_minutes();
                let when = if ago < 1 { "сейчас".to_string() } else if ago < 60 { format!("{ago} мин") } else { format!("{} ч", ago / 60) };
                let wr = clip.text(pos2(r.right() - 16.0, y), Align2::RIGHT_CENTER, when, FontId::proportional(11.5), dim());
                let head = clip.text(pos2(r.left() + 31.0, y), Align2::LEFT_CENTER, short_label(&m.title, 20), semi(13.0), fg());
                let body = m.body.replace(['\n', '\r'], " ");
                let room = wr.left() - 12.0 - (head.right() + 10.0);
                if room > 30.0 {
                    clip.text(pos2(head.right() + 10.0, y), Align2::LEFT_CENTER, elide(p, &body, FontId::proportional(12.5), room), FontId::proportional(12.5), dim());
                }
            }
            if resp.clicked() {
                self.tab = Tab::Inbox;
            }
            return;
        }
        // 2) итог последней игры
        if let Some((text, c, _)) = self.last_game.clone().filter(|g| g.2.elapsed() < GAME_RECAP) {
            let resp = ui.interact(r, id, Sense::click()).on_hover_text("Открыть «Игру»");
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            glass_chip(p, r, R_CARD, 0.8 + 0.3 * hov);
            caption("ПОСЛЕДНЯЯ ИГРА");
            let tone = mix(Color32::from_rgb(c[0], c[1], c[2]), fg(), 0.35);
            clip.text(r.min + vec2(16.0, 34.0), Align2::LEFT_TOP, &text, semi(18.0), tone);
            clip.text(r.min + vec2(16.0, 64.0), Align2::LEFT_TOP, "Пинг, потери и нагрузка — во вкладке «Игра»", FontId::proportional(12.5), dim());
            if resp.clicked() {
                self.tab = Tab::Game;
            }
            return;
        }
        // 3) быстрый запуск + карточка бесплатной игры справа (если есть)
        glass_chip(p, r, R_CARD, 0.72);
        caption("БЫСТРЫЙ ЗАПУСК");
        static HAVE: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
        let (steam, discord) = *HAVE.get_or_init(|| (sys::protocol_installed("steam"), sys::protocol_installed("discord")));
        let mut items: Vec<(&str, &str, &str)> = vec![("YouTube", "\u{E714}", "https://www.youtube.com")];
        if steam {
            items.push(("Steam", "\u{E7FC}", "steam://open/main"));
        }
        if discord {
            items.push(("Discord", "\u{E8BD}", "discord://"));
        }
        let has_free = self.freebies.first().is_some();
        let w = if has_free { 126.0 } else { (r.width() - 28.0 - 8.0 * (items.len() - 1) as f32) / items.len() as f32 };
        let mut open: Option<&str> = None;
        for (i, (name, glyph, target)) in items.iter().enumerate() {
            let b = Rect::from_min_size(pos2(r.left() + 14.0 + i as f32 * (w + 8.0), r.top() + 34.0), vec2(w, 50.0));
            let resp = ui.interact(b, id.with(i), Sense::click()).on_hover_text(format!("Открыть {name}"));
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            glass_chip(p, b, R_ROW, 0.55 + 0.55 * hov);
            p.text(pos2(b.left() + 20.0, b.center().y), Align2::CENTER_CENTER, *glyph, FontId::proportional(15.5), mix(dim(), fg(), 0.55 + 0.45 * hov));
            p.text(pos2(b.left() + 38.0, b.center().y), Align2::LEFT_CENTER, *name, semi(13.5), fg());
            if resp.clicked() {
                open = Some(target);
            }
        }
        let mut open_free: Option<String> = None;
        let x0 = r.left() + 14.0 + items.len() as f32 * (w + 8.0);
        if let Some(g) = self.freebies.first().filter(|_| r.right() - 14.0 - x0 >= 165.0) {
            let b = Rect::from_min_max(pos2(x0, r.top() + 34.0), pos2(r.right() - 14.0, r.top() + 84.0));
            let others: Vec<String> = self.freebies.iter().skip(1).map(|o| format!("{} — {}", o.title, o.store_name())).collect();
            let tip = if others.is_empty() { format!("Забрать в {}: игра останется навсегда", g.store_name()) } else { format!("Забрать в {}. Ещё бесплатно: {}", g.store_name(), others.join(", ")) };
            let resp = ui.interact(b, id.with("free"), Sense::click()).on_hover_text(tip);
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            glass_chip(p, b, R_ROW, 0.72 + 0.45 * hov);
            let left = free::left_text(g.ends, chrono::Utc::now());
            let more = if self.freebies.len() > 1 { format!(" · +{}", self.freebies.len() - 1) } else { String::new() };
            let head = if left.is_empty() { format!("РАЗДАЧА · {}{more}", g.store_name()) } else { format!("РАЗДАЧА · {} · {left}{more}", g.store_name()) };
            let inner = b.width() - 24.0;
            p.text(pos2(b.left() + 12.0, b.top() + 15.0), Align2::LEFT_CENTER, elide(p, &head, semi(10.0), inner), semi(10.0), mix(dim(), accent(), 0.65));
            p.text(pos2(b.left() + 12.0, b.top() + 33.0), Align2::LEFT_CENTER, elide(p, &g.title, semi(13.5), inner), semi(13.5), fg());
            if resp.clicked() {
                open_free = Some(match (g.store.clone(), g.appid) {
                    (free::Store::Steam, Some(id)) if steam => format!("steam://store/{id}"),
                    _ => g.url.clone(),
                });
            }
        }
        if let Some(u) = open_free {
            sys::open(&u);
            self.mode = Mode::Pill;
        }
        if let Some(t) = open {
            sys::open(t);
            self.mode = Mode::Pill;
        }
    }

    /// «Сейчас»: чистая сводка дня за ПК — время, погода, плеер/уведомления, звук/ПК и быстрые действия.
    fn ui_home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use chrono::Datelike;
        if (self.vol.is_none() && self.mic.is_none()) || (self.ctl_at.elapsed() > Duration::from_millis(800) && !ui.input(|i| i.pointer.any_down())) {
            self.ctl_at = Instant::now();
            self.vol = sys::volume();
            self.mic = sys::mic_muted();
        }
        let p = ui.painter().clone();

        // ── шапка: чёткие часы Inter Medium и спокойная погода в тон темы
        let (hero, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::hover());
        {
            const DAYS: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
            const MONTHS: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
            let t = chrono::Local::now();
            p.text(hero.min + vec2(2.0, -4.0), Align2::LEFT_TOP, t.format("%H:%M").to_string(), light(48.0), fg());
            let date = format!("{}, {} {}", DAYS[t.weekday().num_days_from_monday() as usize], t.day(), MONTHS[t.month0() as usize]);
            let dr = p.text(hero.min + vec2(4.0, 54.0), Align2::LEFT_TOP, date, FontId::proportional(13.0), dim());
            if let Some(ny) = winter::countdown_line(t.date_naive()).filter(|_| !self.cfg.ny_off) {
                p.text(pos2(dr.right() + 10.0, dr.top()), Align2::LEFT_TOP, format!("·  {ny}"), FontId::proportional(13.0), mix(dim(), accent(), 0.45));
            }
            let wr = Rect::from_min_max(pos2(hero.right() - 240.0, hero.top()), hero.max);
            let wresp = ui.interact(wr, ui.id().with("home-weather"), Sense::click()).on_hover_text("Открыть прогноз");
            let whov = ui.ctx().animate_bool_with_time(wresp.id.with("hov"), wresp.hovered(), 0.12);
            match &self.weather {
                Some(w) => {
                    let (icon, text) = weather::describe(w.code);
                    p.text(pos2(hero.right() - 2.0, hero.top() + 4.0), Align2::RIGHT_TOP, format!("{icon}  {}", weather::deg(w.temp)), light(34.0), fg());
                    let city_hour = {
                        use chrono::Timelike;
                        (chrono::Utc::now().naive_utc() + chrono::Duration::seconds(w.utc_offset as i64)).hour()
                    };
                    let (line, col) = match rain_soon(&w.hours, city_hour) {
                        Some((pct, snow)) => (format!("{} ~{pct}% в ближ. час", if snow { "снег" } else { "дождь" }), mix(dim(), fg(), 0.35 + 0.45 * whov)),
                        None => (text.to_string(), mix(dim(), fg(), 0.25 + 0.5 * whov)),
                    };
                    p.text(pos2(hero.right() - 2.0, hero.top() + 54.0), Align2::RIGHT_TOP, line, FontId::proportional(13.0), col);
                }
                None => {
                    let city_set = self.cfg.lat.is_some();
                    let (head, _) = weather::empty_text(city_set, self.weather_err.as_deref());
                    p.text(pos2(hero.right() - 2.0, hero.top() + 14.0), Align2::RIGHT_TOP, "Погода", semi(15.0), fg());
                    p.text(pos2(hero.right() - 2.0, hero.top() + 38.0), Align2::RIGHT_TOP, if city_set { head } else { "укажите город" }, FontId::proportional(12.5), dim());
                }
            }
            if wresp.clicked() {
                self.tab = if self.weather.is_some() { Tab::Weather } else { Tab::Settings };
            }
        }
        ui.add_space(6.0);
        // ── центральная карточка: плеер или уведомления / быстрый запуск
        let feed_h = if self.media_now.is_none() && self.inbox_unread > 0 && !self.inbox.is_empty() { 108.0 } else { 98.0 };
        let (music_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), feed_h), Sense::hover());
        if self.media_now.is_none() {
            self.home_feed(ui, &p, music_r);
        } else {
            glass_chip(&p, music_r, R_CARD, 0.8);
            let art = Rect::from_min_size(music_r.min + vec2(12.0, 11.0), vec2(76.0, 76.0));
            match &self.thumb {
                Some(t) => rounded_image(&p, t, art, 12.0),
                None => match &self.media_now {
                    Some(m) => art_placeholder(&p, art, 12.0, &m.title, 26.0),
                    None => {
                        p.rect_filled(art, Rounding::same(12.0), tint(20));
                        p.text(art.center(), Align2::CENTER_CENTER, "\u{E8D6}", FontId::proportional(24.0), dim());
                    }
                },
            }
            if ui.interact(art, ui.id().with("home-art"), Sense::click()).on_hover_text("Открыть плеер").clicked() {
                self.tab = Tab::Music;
            }
            let x = art.right() + 14.0;
            if let Some(m) = self.media_now.clone() {
                let text = p.with_clip_rect(Rect::from_min_max(pos2(x, music_r.top()), pos2(music_r.right() - 12.0, music_r.bottom())));
                let at = if m.playing { m.pos + m.at.elapsed().as_secs_f64() } else { m.pos };
                let lyric = current_lyric_line(&self.lyrics, at);
                text.text(pos2(x, music_r.top() + 12.0), Align2::LEFT_TOP, elide(&text, &m.title, semi(16.0), music_r.right() - 26.0 - x), semi(16.0), fg());
                match lyric {
                    Some((line, prog, fresh)) => {
                        let ease = 1.0 - (1.0 - fresh).powi(3);
                        let lr = Rect::from_min_max(pos2(x, music_r.top() + 31.0), pos2(music_r.right() - 20.0, music_r.top() + 56.0));
                        draw_karaoke_text(&text, lr, &line, FontId::proportional(13.0), prog, ease, (1.0 - ease) * 4.0, Align2::LEFT_CENTER);
                    }
                    None => {
                        text.text(pos2(x, music_r.top() + 34.0), Align2::LEFT_TOP, elide(&text, &m.artist, FontId::proportional(13.0), music_r.right() - 26.0 - x), FontId::proportional(13.0), dim());
                    }
                };
                if m.dur > 0.0 {
                    let bar_c = self.album.map_or(accent(), |c| mix(Color32::from_rgb(c[0], c[1], c[2]), fg(), 0.25));
                    let track = Rect::from_min_max(pos2(x, music_r.top() + 59.0), pos2(music_r.right() - 16.0, music_r.top() + 62.0));
                    p.rect_filled(track, Rounding::same(2.0), rgba(255, 255, 255, 32));
                    let done = Rect::from_min_max(track.min, pos2(track.left() + track.width() * media::track_frac(at, 0.0, m.dur, false), track.bottom()));
                    p.rect_filled(done, Rounding::same(2.0), bar_c);
                }
                let mid = (x + music_r.right() - 14.0) / 2.0;
                for (k, (glyph, cmd)) in [("\u{E892}", 0), (if m.playing { "\u{E769}" } else { "\u{E768}" }, 1), ("\u{E893}", 2)].into_iter().enumerate() {
                    let hit = Rect::from_center_size(pos2(mid + (k as f32 - 1.0) * 42.0, music_r.bottom() - 19.0), vec2(30.0, 26.0));
                    let resp = ui.interact(hit, ui.id().with(("media", k)), Sense::click());
                    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
                    if hov > 0.0 {
                        p.circle_filled(hit.center(), 13.0, rgba(255, 255, 255, (26.0 * hov) as u8));
                    }
                    p.text(hit.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(if cmd == 1 { 15.0 } else { 12.5 }), fg());
                    if resp.clicked() {
                        let _ = self.media_tx.send(match cmd {
                            0 => media::Cmd::Prev,
                            1 => media::Cmd::Toggle,
                            _ => media::Cmd::Next,
                        });
                    }
                }
            }
        }
        ui.add_space(8.0);
        // ── телеметрия и звук: 4 ровные карточки в единой строгой палитре
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let cell = |k: f32| {
            let w = (row.width() - 24.0) / 4.0;
            Rect::from_min_size(pos2(row.left() + k * (w + 8.0), row.top()), vec2(w, row.height()))
        };
        let mem = if self.stats.mem_total > 0.0 { (self.stats.mem_used / self.stats.mem_total) as f32 } else { 0.0 };
        let gauges = [
            ("CPU", self.stats.cpu, format!("{:.0}%", self.stats.cpu * 100.0)),
            ("Память", mem, format!("{:.1} ГБ", self.stats.mem_used)),
        ];
        for (k, (name, frac, value)) in gauges.into_iter().enumerate() {
            let r = cell(k as f32);
            let resp = ui.interact(r, ui.id().with(("gauge", k)), Sense::click()).on_hover_text("Открыть монитор системы");
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            glass_chip(&p, r, R_CARD, 0.72 + 0.45 * hov);
            let c = pos2(r.left() + 26.0, r.center().y);
            let shown = ui.ctx().animate_value_with_time(resp.id.with("v"), frac.clamp(0.0, 1.0), 0.45);
            let color = if shown > 0.9 { Color32::from_rgb(0xE8, 0x6B, 0x6B) } else if k == 0 { data2() } else { accent() };
            ring(&p, c, 12.5, 3.0, shown, color);
            p.text(pos2(r.left() + 48.0, r.center().y - 8.0), Align2::LEFT_CENTER, name, semi(12.0), fg());
            p.text(pos2(r.left() + 48.0, r.center().y + 9.0), Align2::LEFT_CENTER, value, FontId::proportional(11.5), dim());
            if resp.clicked() {
                self.tab = Tab::System;
            }
        }
        {
            let r = cell(2.0);
            glass_chip(&p, r, R_CARD, 0.72);
            match self.vol {
                Some((level, muted)) => {
                    let icon = Rect::from_center_size(pos2(r.left() + 23.0, r.center().y), vec2(28.0, 28.0));
                    let resp = ui.interact(icon, ui.id().with("home-mute"), Sense::click()).on_hover_text(if muted { "Включить звук" } else { "Выключить звук" });
                    p.text(icon.center(), Align2::CENTER_CENTER, if muted { "\u{E74F}" } else { "\u{E767}" }, FontId::proportional(15.5), if muted { dim() } else { fg() });
                    if resp.clicked() {
                        sys::set_mute(!muted);
                        self.vol = Some((level, !muted));
                    }
                    p.text(pos2(r.left() + 44.0, r.center().y - 8.0), Align2::LEFT_CENTER, "Звук", semi(12.0), fg());
                    p.text(pos2(r.right() - 12.0, r.center().y - 8.0), Align2::RIGHT_CENTER, format!("{:.0}%", level * 100.0), FontId::proportional(11.0), dim());
                    let mut v = level;
                    let track = Rect::from_min_max(pos2(r.left() + 44.0, r.center().y + 4.0), pos2(r.right() - 12.0, r.center().y + 15.0));
                    if slim_slider(ui, ui.id().with("home-vol"), track, &mut v, accent(), muted) {
                        sys::set_volume(v);
                        self.vol = Some((v, muted));
                    }
                }
                None => {
                    p.text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, "Звука нет", semi(12.0), dim());
                }
            }
        }
        {
            let r = cell(3.0);
            let resp = ui.interact(r, ui.id().with("home-mic"), Sense::click()).on_hover_text("Включить / выключить микрофон");
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            glass_chip(&p, r, R_CARD, 0.72 + 0.45 * hov);
            let (state, dot) = match self.mic {
                Some(true) => ("выключен", Color32::from_rgb(0xE8, 0x6B, 0x6B)),
                Some(false) => ("включён", Color32::from_rgb(0x76, 0xCE, 0x9C)),
                None => ("не найден", dim()),
            };
            p.text(pos2(r.left() + 24.0, r.center().y), Align2::CENTER_CENTER, if self.mic == Some(true) { "\u{EC54}" } else { "\u{E720}" }, FontId::proportional(15.5), if self.mic == Some(true) { dim() } else { fg() });
            p.circle_filled(pos2(r.left() + 34.0, r.center().y - 9.0), 3.0, dot);
            p.text(pos2(r.left() + 46.0, r.center().y - 8.0), Align2::LEFT_CENTER, "Микрофон", semi(12.0), fg());
            p.text(pos2(r.left() + 46.0, r.center().y + 9.0), Align2::LEFT_CENTER, state, FontId::proportional(11.5), dim());
            if resp.clicked() {
                if let Some(m) = self.mic {
                    sys::set_mic_mute(!m);
                    self.mic = Some(!m);
                }
            }
        }
        ui.add_space(8.0);
        // ── единый ряд полезных ПК-действий: ровные плашки на всю ширину, без висячих кружков
        const ACTIONS: [(&str, &str, &str); 6] = [
            ("region", "\u{E7A8}", "Снимок"),
            ("ocr", "\u{E8C8}", "Скрин-текст"),
            ("mixer", "\u{E9E9}", "Микшер"),
            ("game", "\u{E7FC}", "Пинг"),
            ("clip", "\u{E77F}", "Буфер"),
            ("dnd", "\u{E708}", "Тишина"),
        ];
        let (act_row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let gap = 6.0;
        let aw = (act_row.width() - gap * (ACTIONS.len() - 1) as f32) / ACTIONS.len() as f32;
        let mut act = "";
        for (i, (id, glyph, label)) in ACTIONS.iter().enumerate() {
            let r = Rect::from_min_size(pos2(act_row.left() + i as f32 * (aw + gap), act_row.top()), vec2(aw, act_row.height()));
            let is_on = *id == "dnd" && self.cfg.dnd;
            let resp = ui.interact(r, ui.id().with(("act", *id)), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            glass_chip(&p, r, R_ROW, if is_on { 1.15 } else { 0.62 + 0.55 * hov });
            let tc = if is_on { accent() } else { mix(dim(), fg(), 0.55 + 0.45 * hov) };
            let tw = p.layout_no_wrap((*label).to_string(), semi(11.5), tc).size().x;
            let start_x = r.center().x - (tw + 16.0) * 0.5;
            p.text(pos2(start_x + 6.0, r.center().y), Align2::CENTER_CENTER, *glyph, FontId::proportional(12.5), tc);
            p.text(pos2(start_x + 17.0, r.center().y), Align2::LEFT_CENTER, *label, semi(11.5), if is_on { fg() } else { tc });
            if resp.clicked() {
                act = id;
            }
        }
        match act {
            "" => {}
            "mixer" => self.tab = Tab::Sound,
            "game" => self.tab = Tab::Game,
            "clip" => self.tab = Tab::Clip,
            "dnd" => {
                self.cfg.dnd = !self.cfg.dnd;
                self.cfg.save();
                self.notify(if self.cfg.dnd { "Режим «Не беспокоить» включён" } else { "Уведомления снова приходят" });
            }
            _ => self.run_action(act, ctx),
        }
        // компактная строка закреплённых приложений (только если пользователь сам их добавил)
        if !self.cfg.apps.is_empty() {
            ui.add_space(6.0);
            let (mut launch, mut remove) = (None, None);
            let pin_ctx = ui.ctx().clone();
            let pin_paths: Vec<String> = self.cfg.apps.iter().map(|a| a.path.clone()).collect();
            let pin_icons: Vec<_> = pin_paths.iter().map(|p| self.request_icon(&pin_ctx, p)).collect();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (i, app) in self.cfg.apps.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                    let resp = resp.on_hover_text(format!("{} · правый щелчок — убрать", app.name));
                    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
                    glass_chip(ui.painter(), r, R_ROW, 0.55 + 0.5 * hov);
                    match &pin_icons[i] {
                        Some(tex) => rounded_image(ui.painter(), tex, Rect::from_center_size(r.center(), vec2(20.0, 20.0)), 4.0),
                        None => {
                            let letter: String = app.name.chars().take(1).collect();
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, letter.to_uppercase(), semi(13.0), fg());
                        }
                    }
                    if resp.clicked() {
                        launch = Some(app.path.clone());
                    }
                    if resp.secondary_clicked() {
                        remove = Some(i);
                    }
                }
            });
            if let Some(path) = launch {
                sys::open(&path);
                self.mode = Mode::Pill;
            }
            if let Some(i) = remove {
                self.cfg.apps.remove(i);
                self.cfg.save();
            }
        }
    }

    /// Обзор → Музыка: большая обложка, управление и текст песни строчка за строчкой.
    fn ui_music(&mut self, ui: &mut egui::Ui) {
        let accent = self.album.map_or(accent(), |c| Color32::from_rgb(c[0], c[1], c[2]));
        let Some(m) = self.media_now.clone() else {
            if self.sound_on() {
                // кто звучит — спрашиваем у Windows не чаще раза в полторы секунды
                // тот же фоновый опрос, что у страницы «Звук»: окно не ждёт перебора программ
                self.mixer_probe.kick(Duration::from_millis(1500), ui.ctx(), sys::app_volumes);
                if let Some(list) = self.mixer_probe.take() {
                    let names: Vec<String> = list.iter().filter(|a| a.active && !a.muted).map(|a| a.name.clone()).take(3).collect();
                    self.sounding = (names.join(", "), Instant::now());
                    self.mixer = list;
                }
                ui.add_space(26.0);
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
                let p = ui.painter().clone();
                glass_chip(&p, area, R_CARD, 0.4);
                spectrum(&p.with_clip_rect(area), area.shrink2(vec2(18.0, 0.0)), &self.bars, accent, 0.85, 0.72);
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(if self.sounding.0.is_empty() { "Играет звук компьютера".to_string() } else { format!("Звучит: {}", self.sounding.0) }).font(semi(16.5)));
                    ui.label(RichText::new("Плеер не сообщил название трека, поэтому остров показывает сам звук.").color(dim()));
                });
                return;
            }
            ui.add_space(70.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("\u{E8D6}").size(34.0).color(dim()));
                ui.label(RichText::new("Ничего не играет").font(semi(16.5)));
                ui.label(RichText::new("Включите музыку в Spotify, браузере или любом плеере — она появится здесь.").color(dim()));
            });
            return;
        };
        let at = (if m.playing { m.pos + m.at.elapsed().as_secs_f64() } else { m.pos }).min(if m.dur > 0.0 { m.dur } else { f64::MAX });
        let clock = |v: f64| format!("{}:{:02}", v as u64 / 60, v as u64 % 60);

        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
        let p = ui.painter().clone();
        let art = Rect::from_min_size(row.min, vec2(104.0, 104.0));
        match &self.thumb {
            Some(t) => rounded_image(&p, t, art, 20.0),
            None => art_placeholder(&p, art, 20.0, &m.title, 36.0),
        }
        let x = art.right() + 18.0;
        let text = p.with_clip_rect(Rect::from_min_max(pos2(x, row.top()), row.max));
        let (title, artist) = (media::ellipsize_chars(&m.title, 40), media::ellipsize_chars(&m.artist, 48));
        let tr = text.text(pos2(x, row.top() + 4.0), Align2::LEFT_TOP, &title, semi(18.0), fg());
        let ar = text.text(pos2(x, row.top() + 30.0), Align2::LEFT_TOP, &artist, FontId::proportional(13.5), dim());
        if title != m.title || artist != m.artist || tr.right() > row.right() || ar.right() > row.right() {
            let full = format!("{} — {}", m.title, m.artist);
            ui.interact(tr.union(ar).intersect(row), ui.id().with("music-title"), Sense::hover()).on_hover_text(full);
        }
        // полоса прогресса со временем
        // щелчок или перетаскивание по полосе перематывают трек
        let bar = Rect::from_min_max(pos2(x, row.top() + 62.0), pos2(row.right(), row.top() + 67.0));
        let seek = ui.interact(bar.expand2(vec2(6.0, 8.0)), ui.id().with("music-seek"), if m.dur > 0.0 { Sense::click_and_drag() } else { Sense::hover() });
        let grab = ui.ctx().animate_bool_with_time(seek.id.with("hov"), m.dur > 0.0 && (seek.hovered() || seek.dragged()), 0.12);
        let track = bar.expand2(vec2(0.0, 1.5 * grab));
        p.rect_filled(track, Rounding::same(2.5 + 1.5 * grab), rgba(255, 255, 255, 0x33));
        let mut at = at;
        // при перетаскивании мышь может уйти с полосы — тогда берём её последнее положение
        let busy = seek.dragged() || seek.drag_stopped() || seek.clicked();
        let ptr = if busy { ui.ctx().pointer_latest_pos() } else { seek.hover_pos() };
        if let Some(ptr) = ptr.filter(|_| m.dur > 0.0) {
            let to = media::seek_secs(ptr.x, track.left(), track.width(), m.dur);
            if let Some(to) = to {
                // где окажемся — время над курсором
                let tip = pos2(ptr.x.clamp(track.left() + 16.0, track.right() - 16.0), track.top() - 12.0);
                let g = p.layout_no_wrap(clock(to), FontId::proportional(11.0), fg());
                let r = Rect::from_center_size(tip, g.size() + vec2(10.0, 4.0));
                p.rect_filled(r, Rounding::same(6.0), rgba(10, 10, 18, (210.0 * grab) as u8));
                p.galley(r.min + vec2(5.0, 2.0), g, fg());
                if seek.dragged() || seek.clicked() {
                    at = to; // ползунок едет за мышью сразу
                }
                if seek.drag_stopped() || seek.clicked() {
                    let _ = self.media_tx.send(media::Cmd::Seek(to));
                    // не ждём опроса плеера: позиция обновляется сразу
                    if let Some(info) = self.media.lock().unwrap().info.as_mut() {
                        info.pos = to;
                        info.at = Instant::now();
                    }
                }
            }
        }
        if m.dur > 0.0 {
            let done = Rect::from_min_max(track.min, pos2(track.left() + track.width() * media::track_frac(at, 0.0, m.dur, false), track.bottom()));
            p.rect_filled(done, Rounding::same(2.5 + 1.5 * grab), accent);
            p.circle_filled(pos2(done.right(), track.center().y), 5.0 + 2.0 * grab, fg());
            p.text(pos2(x, track.bottom() + 6.0), Align2::LEFT_TOP, clock(at), FontId::proportional(11.5), dim());
            p.text(pos2(row.right(), track.bottom() + 6.0), Align2::RIGHT_TOP, clock(m.dur), FontId::proportional(11.5), dim());
        }
        // управление
        let mid = pos2((x + row.right()) / 2.0, row.bottom() - 9.0);
        for (k, (glyph, cmd)) in [("\u{E892}", 0), (if m.playing { "\u{E769}" } else { "\u{E768}" }, 1), ("\u{E893}", 2)].into_iter().enumerate() {
            let hit = Rect::from_center_size(pos2(mid.x + (k as f32 - 1.0) * 54.0, mid.y), vec2(40.0, 34.0));
            let resp = ui.interact(hit, ui.id().with(("music", k)), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
            let down = ui.ctx().animate_bool_with_time(resp.id.with("down"), resp.is_pointer_button_down_on(), 0.06);
            if cmd == 1 {
                p.circle_filled(hit.center(), 17.0 + hov - 1.5 * down, fg());
                p.text(hit.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(15.0), BG);
            } else {
                if hov > 0.0 {
                    p.circle_filled(hit.center(), 16.0, rgba(255, 255, 255, (34.0 * hov) as u8));
                }
                p.text(hit.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(15.0), fg());
            }
            if resp.clicked() {
                let _ = self.media_tx.send(match cmd {
                    0 => media::Cmd::Prev,
                    1 => media::Cmd::Toggle,
                    _ => media::Cmd::Next,
                });
            }
        }

        // текст песни: текущая строка яркая, соседние гаснут
        ui.add_space(6.0);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 132.0), Sense::hover());
        glass_chip(&p, area, R_CARD, 0.45);
        let no_text = self.cfg.lyrics && self.lyrics.is_empty();
        if !no_text {
            spectrum(&p.with_clip_rect(area), area.shrink2(vec2(14.0, 0.0)), &self.bars, accent, 0.22, 0.46);
        }
        let lines = p.with_clip_rect(area.shrink(8.0));
        if !self.cfg.lyrics {
            lines.text(area.center() - vec2(0.0, 16.0), Align2::CENTER_CENTER, "Текст песни выключен", semi(14.0), fg());
            lines.text(area.center() + vec2(0.0, 4.0), Align2::CENTER_CENTER, "Для него исполнитель и название трека отправляются на lrclib.net", FontId::proportional(12.0), dim());
            let b = Rect::from_center_size(area.center() + vec2(0.0, 36.0), vec2(150.0, 30.0));
            let resp = ui.interact(b, ui.id().with("lyrics-on"), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            glass_chip(&p, b, R_ROW, 0.6 + 0.5 * hov);
            p.text(b.center(), Align2::CENTER_CENTER, "Включить текст", semi(13.0), fg());
            if resp.clicked() {
                self.cfg.lyrics = true;
                self.cfg.save();
                self.lyrics_key.clear();
            }
        } else if self.lyrics.is_empty() {
            // текста нет — вместо пустой рамки крупный зеркальный эквалайзер в цвет обложки
            let t = anim_t(ui.input(|i| i.time));
            spectrum_mirror(&p.with_clip_rect(area), area.shrink2(vec2(18.0, 26.0)).translate(vec2(0.0, 8.0)), &self.bars, accent, t, m.playing);
            lines.text(pos2(area.center().x, area.top() + 16.0), Align2::CENTER_CENTER, "Текста для этого трека не нашлось — только звук", FontId::proportional(11.5), dim());
        } else {
            let cur = self.lyrics.iter().rposition(|l| l.0 <= at);
            // плавная прокрутка: строка въезжает на место за время до следующей
            let slide = match cur {
                Some(i) => {
                    let start = self.lyrics[i].0;
                    (((at - start) / 0.35).clamp(0.0, 1.0) as f32 - 1.0) * -24.0
                }
                None => 0.0,
            };
            let base = cur.map_or(-1, |i| i as i32);
            for off in -2..=3 {
                let i = base + off;
                if i < 0 || i as usize >= self.lyrics.len() {
                    continue;
                }
                let y = area.center().y + off as f32 * 25.0 + slide - 10.0;
                let far = (off as f32).abs();
                let (font, color) = if off == 0 {
                    (semi(16.5), fg())
                } else {
                    (FontId::proportional(13.5), mix(dim(), BG, (far - 1.0) * 0.42 + 0.18))
                };
                lines.text(pos2(area.center().x, y), Align2::CENTER_CENTER, &self.lyrics[i as usize].1, font, color);
            }
        }
    }

    /// Высота страницы «Пульт» по тому, что на ней есть.
    fn pult_height(&self) -> f32 {
        let s = lock(&self.pult);
        let sliders = if s.brightness.is_some() { 2.0 } else { 1.0 };
        let slider_h = sliders * 36.0 + (sliders - 1.0) * 8.0;
        let devs = s.devices.len().clamp(1, 4) as f32;
        let bat = if s.battery.is_some() { 56.0 } else { 0.0 };
        let dev_card = 28.0 + devs * 33.0 + 8.0;
        // 70 chrome + 24 (saved в panel_height)
        94.0 + 86.0 + 10.0 + slider_h + bat + 10.0 + dev_card
    }

    /// Система → Пульт: быстрые переключатели и устройства, как центр управления в телефоне.
    fn ui_pult(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if self.ctl_at.elapsed() > Duration::from_millis(600) || self.vol.is_none() {
            self.ctl_at = Instant::now();
            self.vol = sys::volume();
        }
        let (bright, battery, devices) = {
            let s = lock(&self.pult);
            (s.brightness, s.battery.clone(), s.devices.clone())
        };
        let p = ui.painter().clone();
        let (level, muted) = self.vol.unwrap_or((0.0, false));
        let moon = Color32::from_rgb(0xB4, 0x9C, 0xFF);
        let sun = Color32::from_rgb(0xFF, 0xC8, 0x57);
        let ink_dark = Color32::from_rgb(16, 14, 28);

        // ── плитки: нажатие «вдавливает» плитку, включённые залиты своим цветом
        let tiles: [(&str, &str, &str, &str, bool, Color32); 4] = [
            ("mute", if muted { "\u{E74F}" } else { "\u{E767}" }, "Звук", if muted { "выключен" } else { "включён" }, !muted, accent()),
            ("dnd", "\u{E708}", "Не беспокоить", if self.cfg.dnd { "тихо" } else { "выключено" }, self.cfg.dnd, moon),
            ("night", "\u{E793}", "Ночной свет", "настройки", false, sun),
            ("awake", "\u{E7E8}", "Не засыпать", if self.awake { "включено" } else { "выключено" }, self.awake, Color32::from_rgb(0x7B, 0xE0, 0x9A)),
        ];
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 86.0), Sense::hover());
        let gap = 10.0;
        let w = (row.width() - gap * 3.0) / 4.0;
        let mut act = "";
        for (i, (id, glyph, title, state, on, tone)) in tiles.iter().enumerate() {
            let r = Rect::from_min_size(pos2(row.left() + (w + gap) * i as f32, row.top()), vec2(w, row.height()));
            let resp = ui.interact(r, ui.id().with(("pult", *id)), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            let down = ui.ctx().animate_bool_with_time(resp.id.with("down"), resp.is_pointer_button_down_on(), 0.06);
            let lit = ui.ctx().animate_bool_with_time(resp.id.with("on"), *on, 0.18);
            let r = r.shrink(3.0 * down);
            glass_chip(&p, r, R_CARD, 0.50 + 0.35 * hov);
            if lit > 0.0 {
                p.rect_filled(r.shrink(1.0), Rounding::same(15.0), Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), (lit * 215.0) as u8));
            }
            let ink = mix(fg(), ink_dark, lit);
            let c = pos2(r.left() + 24.0, r.top() + 26.0);
            p.circle_filled(c, 15.0, rgba(255, 255, 255, (26.0 + 30.0 * (1.0 - lit)) as u8));
            p.text(c, Align2::CENTER_CENTER, *glyph, FontId::proportional(15.0), ink);
            let clip = p.with_clip_rect(r.shrink2(vec2(6.0, 2.0)));
            let tw = (r.width() - 24.0).max(40.0);
            clip.text(pos2(r.left() + 12.0, r.bottom() - 30.0), Align2::LEFT_CENTER, fit_text(&p, title, semi(12.5), tw), semi(12.5), ink);
            clip.text(pos2(r.left() + 12.0, r.bottom() - 14.0), Align2::LEFT_CENTER, fit_text(&p, state, FontId::proportional(10.5), tw), FontId::proportional(10.5), mix(dim(), Color32::from_rgb(40, 34, 60), lit));
            if resp.clicked() {
                act = id;
            }
        }
        match act {
            "mute" => {
                sys::set_mute(!muted);
                self.vol = Some((level, !muted));
            }
            "dnd" => {
                self.cfg.dnd = !self.cfg.dnd;
                self.cfg.save();
                let (t, s) = if self.cfg.dnd { ("Не беспокоить", "уведомления копятся тихо") } else { ("Не беспокоить выключено", "уведомления снова всплывают") };
                self.show_toast("\u{E708}", [0xB4, 0x9C, 0xFF], t, s, 3, false);
            }
            "night" => sys::open("ms-settings:nightlight"),
            "awake" => {
                self.awake = !self.awake;
                sys::keep_awake(self.awake);
            }
            _ => {}
        }

        // ── ползунки-капсулы: громкость и яркость (если монитор отвечает по DDC/CI)
        ui.add_space(10.0);
        let slider = |ui: &mut egui::Ui, key: &str, glyph: &str, name: &str, val: f32, tone: Color32| -> Option<f32> {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click_and_drag());
            let hov = ui.ctx().animate_bool_with_time(resp.id.with(key), resp.hovered() || resp.dragged(), 0.12);
            glass_chip(&p, r, R_CARD, 0.48 + 0.35 * hov);
            let shown = ui.ctx().animate_value_with_time(resp.id.with((key, "v")), val, 0.15);
            let fill = Rect::from_min_max(r.min, pos2(r.left() + (r.width() * shown).max(36.0), r.bottom())).shrink(1.0);
            p.rect_filled(fill, Rounding::same(15.0), Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), 200));
            p.text(pos2(r.left() + 18.0, r.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), ink_dark);
            p.text(pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, name, semi(12.5), fg());
            p.text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, format!("{:.0}%", val * 100.0), semi(12.5), fg());
            if resp.dragged() || resp.clicked() {
                resp.interact_pointer_pos().map(|pos| ((pos.x - r.left()) / r.width()).clamp(0.0, 1.0))
            } else {
                None
            }
        };
        if let Some(v) = slider(ui, "vol", if muted { "\u{E74F}" } else { "\u{E767}" }, "Громкость", level, accent()) {
            sys::set_volume(v);
            if muted && v > 0.0 {
                sys::set_mute(false);
            }
            self.vol = Some((v, false));
            self.ctl_at = Instant::now();
        }
        if let Some(b) = bright {
            ui.add_space(8.0);
            if let Some(v) = slider(ui, "bri", "\u{E706}", "Яркость", b as f32 / 100.0, sun) {
                let v = (v * 100.0).round() as u8;
                let mut s = lock(&self.pult);
                s.brightness = Some(v);
                s.want_brightness = Some(v);
            }
        }

        // ── батарея ноутбука
        if let Some(b) = &battery {
            ui.add_space(10.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            glass_chip(&p, r, R_CARD, 0.48);
            let rgb = battery_rgb(b.pct, b.charging);
            let tone = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            p.text(pos2(r.left() + 22.0, r.center().y), Align2::CENTER_CENTER, pult::battery_glyph(b.pct, b.charging), FontId::proportional(20.0), tone);
            p.text(pos2(r.left() + 44.0, r.top() + 15.0), Align2::LEFT_CENTER, format!("Батарея · {}%", b.pct), semi(12.5), fg());
            p.text(pos2(r.left() + 44.0, r.top() + 31.0), Align2::LEFT_CENTER, fit_text(&p, &pult::battery_status(b), FontId::proportional(10.5), (r.width() - 174.0).max(40.0)), FontId::proportional(10.5), dim());
            let bar = Rect::from_min_size(pos2(r.right() - 120.0, r.center().y - 3.0), vec2(104.0, 6.0));
            p.rect_filled(bar, Rounding::same(3.0), rgba(255, 255, 255, 26));
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * b.pct as f32 / 100.0, 6.0)), Rounding::same(3.0), tone);
        }

        // ── Bluetooth-устройства с зарядом внутри единой карточки
        ui.add_space(10.0);
        let row_count = devices.len().clamp(1, 4) as f32;
        let card_h = 28.0 + row_count * 33.0 + 8.0;
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), card_h), Sense::hover());
        glass_chip(&p, card, R_CARD, 0.48);
        ui_card_head(&p, card.left() + 14.0, card.top() + 15.0, "Устройства Bluetooth");
        let link_r = Rect::from_min_max(pos2(card.right() - 148.0, card.top() + 6.0), pos2(card.right() - 10.0, card.top() + 24.0));
        let hresp = ui.interact(link_r, ui.id().with("pult-bt-link"), Sense::click());
        let hov = ui.ctx().animate_bool_with_time(hresp.id.with("hov"), hresp.hovered(), 0.10);
        p.text(pos2(link_r.right() - 4.0, link_r.center().y), Align2::RIGHT_CENTER, "Открыть настройки \u{E76C}", FontId::proportional(10.5), mix(dim(), accent(), hov));
        if hresp.clicked() {
            sys::open("ms-settings:bluetooth");
        }
        let mut y = card.top() + 28.0;
        if devices.is_empty() {
            p.text(pos2(card.left() + 14.0, y + 16.0), Align2::LEFT_CENTER, "Подключённых Bluetooth-устройств нет", FontId::proportional(12.0), dim());
        }
        for (idx, d) in devices.iter().take(4).enumerate() {
            if idx > 0 {
                p.line_segment([pos2(card.left() + 14.0, y), pos2(card.right() - 14.0, y)], Stroke::new(1.0_f32, rgba(255, 255, 255, 11)));
            }
            let r = Rect::from_min_size(pos2(card.left() + 4.0, y + 1.0), vec2(card.width() - 8.0, 32.0));
            p.text(pos2(r.left() + 20.0, r.center().y), Align2::CENTER_CENTER, pult::device_glyph(&d.name), FontId::proportional(14.0), accent());
            let name_w = (r.width() - 42.0 - if d.battery.is_some() { 108.0 } else { 14.0 }).max(40.0);
            let name = fit_text(&p, &d.name, FontId::proportional(12.5), name_w);
            p.text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.5), fg());
            if let Some(pct) = d.battery {
                let rgb = battery_rgb(pct, false);
                let tone = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                p.text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, format!("{pct}%"), semi(12.0), tone);
                let bar = Rect::from_min_size(pos2(r.right() - 94.0, r.center().y - 2.5), vec2(44.0, 5.0));
                p.rect_filled(bar, Rounding::same(2.5), rgba(255, 255, 255, 26));
                p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * pct as f32 / 100.0, 5.0)), Rounding::same(2.5), tone);
            }
            y += 33.0;
        }
    }

    /// Высота страницы «Игра»: та же раскладка, что в ui_game.
    fn game_height(&self) -> f32 {
        let s = lock(&self.game);
        let low = game::low_disk(self.stats.disk_free, self.stats.disk_total) as usize;
        let diag_n = if s.diag_ready { game::diag_culprits(&s.diag).len() } else { 0 };
        let proc_n = if s.scanned { s.culprits.len() } else { 0 };
        game::page_height(proc_n + diag_n + low, s.last.is_some() || s.session.is_some())
    }

    /// Система → Игра: пинг до роутера и интернета, диагностика системы, что мешает играть, сводка последней игры.
    /// Порядок allocate строго как в game::page_height: карточки, график, диагностика, (2), заголовок, строки, (2), игра.
    fn ui_game(&mut self, ui: &mut egui::Ui) {
        // всё нужное — копией под замком; дальше рисуем без него (notify берёт &mut self)
        let (gw_ip, inet_v, gw_v, target, icmp_failed, culprits, scanned, diag, diag_ready, last, session) = {
            let s = lock(&self.game);
            (
                s.gw,
                s.inet_ring.iter().copied().collect::<Vec<_>>(),
                s.gw_ring.iter().copied().collect::<Vec<_>>(),
                s.target.min(game::INET_TARGETS.len() - 1),
                s.icmp_failed,
                s.culprits.clone(),
                s.scanned,
                s.diag.clone(),
                s.diag_ready,
                s.last.clone(),
                s.session.as_ref().map(|l| (l.title.clone(), l.started.elapsed().as_secs())),
            )
        };
        let (disk_free, disk_total) = (self.stats.disk_free, self.stats.disk_total);
        let inet = game::stats(&inet_v);
        let gws = game::stats(&gw_v);
        let level = game::page_level(inet.as_ref());
        let place = match (&inet, level) {
            (Some(i), Some(_)) => game::place(gws.as_ref(), i),
            _ => game::Place::Unknown,
        };
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let id = ui.id();
        let red = Color32::from_rgb(0xFF, 0x6B, 0x6B);
        let blue = Color32::from_rgb(0x8F, 0xD3, 0xFF);
        let green = Color32::from_rgb(0x7B, 0xE0, 0x9A);
        let orange = Color32::from_rgb(0xFF, 0xB3, 0x40);
        // цвет уровня меняется плавно: каналы догоняют новый цвет за 0,4 с
        let tone = |key: &str, rgb: [u8; 3]| {
            let ch = |i: usize| ctx.animate_value_with_time(Id::new(("game-tone", key, i)), rgb[i] as f32, 0.4).round().clamp(0.0, 255.0) as u8;
            Color32::from_rgb(ch(0), ch(1), ch(2))
        };
        // последний пинг тоже не прыгает, а перетекает
        let shown_ms = |key: &str, v: Option<u32>| v.map(|ms| ctx.animate_value_with_time(Id::new(("game-ms", key)), ms as f32, 0.35).round().max(0.0) as u32);
        // отрезки подряд идущих ответов: (номер замера, пинг)
        let runs = |v: &[Option<u32>]| -> Vec<Vec<(usize, u32)>> {
            let mut out: Vec<Vec<(usize, u32)>> = Vec::new();
            let mut cur: Vec<(usize, u32)> = Vec::new();
            for (i, x) in v.iter().enumerate() {
                match x {
                    Some(ms) => cur.push((i, *ms)),
                    None if !cur.is_empty() => out.push(std::mem::take(&mut cur)),
                    None => {}
                }
            }
            if !cur.is_empty() {
                out.push(cur);
            }
            out
        };

        // ── три карточки: интернет, роутер, вердикт
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), game::HERO_H), Sense::hover());
        let w = (row.width() - 16.0) / 3.0;
        let card = |k: usize| Rect::from_min_size(pos2(row.left() + k as f32 * (w + 8.0), row.top()), vec2(w, row.height()));
        // карточка замера: название и адрес, крупно последний пинг, внизу джиттер и потери
        let probe = |r: Rect, key: &str, title: &str, addr: String, vals: &[Option<u32>], st: Option<&game::Stats>, lim: &game::Limits, empty: Option<&str>| {
            glass_chip(&p, r, R_CARD, 0.55);
            let clip = p.with_clip_rect(r.shrink(2.0));
            clip.text(pos2(r.left() + 14.0, r.top() + 17.0), Align2::LEFT_CENTER, title, semi(12.5), fg());
            clip.text(pos2(r.right() - 14.0, r.top() + 17.0), Align2::RIGHT_CENTER, addr, FontId::proportional(11.0), dim());
            let lvl = if empty.is_some() { None } else { st.filter(|s| s.sent >= 3).map(|s| game::level_of(s, lim)) };
            let c = tone(key, game::level_rgb(lvl));
            let last_ok = vals.iter().rev().flatten().next().copied();
            let big = if empty.is_some() { "—".to_string() } else { game::fmt_ms(shown_ms(key, last_ok)) };
            clip.circle_filled(pos2(r.left() + 19.0, r.top() + 48.0), 4.0, c);
            clip.text(pos2(r.left() + 30.0, r.top() + 48.0), Align2::LEFT_CENTER, big, semi(26.0), c);
            let foot = match (empty, st) {
                (Some(e), _) => e.to_string(),
                (None, Some(s)) if s.ok() > 0 => format!("джиттер {:.0} мс · потери {}", s.jitter, game::fmt_pct(s.loss_pct())),
                (None, Some(s)) if s.sent >= 3 => format!("нет ответа · потери {}", game::fmt_pct(s.loss_pct())),
                _ => "замер раз в секунду".to_string(),
            };
            clip.text(pos2(r.left() + 14.0, r.bottom() - 15.0), Align2::LEFT_CENTER, fit_text(&p, &foot, FontId::proportional(11.0), r.width() - 28.0), FontId::proportional(11.0), dim());
        };
        let target_ip = game::INET_TARGETS[target];
        probe(card(0), "inet", "\u{E774}  Интернет", target_ip.to_string(), &inet_v, inet.as_ref(), &game::INET, icmp_failed.then_some("пинг недоступен"));
        ui.interact(card(0), id.with("game-inet"), Sense::hover()).on_hover_text(format!("Пинг до {target_ip} раз в секунду — так быстро отвечает интернет. Для онлайн-игр хорошо до 60 мс.\nДжиттер — насколько пинг скачет от замера к замеру: больше 5 мс уже заметно в стрельбе"));
        let gw_empty = if icmp_failed {
            Some("пинг недоступен")
        } else if gw_ip.is_none() && !inet_v.is_empty() {
            Some("роутер не найден")
        } else if gws.is_some_and(|g| g.sent >= 3 && g.ok() == 0) {
            Some("не отвечает на пинг")
        } else {
            None
        };
        probe(card(1), "gw", "\u{E80F}  Роутер", gw_ip.map(|ip| ip.to_string()).unwrap_or_default(), &gw_v, gws.as_ref(), &game::GATEWAY, gw_empty);
        ui.interact(card(1), id.with("game-gw"), Sense::hover()).on_hover_text("Пинг до роутера: первый узел по пути к 1.1.1.1 (с VPN — сервер VPN). Дома должно быть до 10 мс");
        {
            let r = card(2);
            glass_chip(&p, r, R_CARD, 0.55);
            let shown = if icmp_failed { None } else { level };
            let c = tone("verdict", game::level_rgb(shown));
            // лёгкая заливка цветом уровня сверху вниз
            gradient_rrect(&p, r.shrink(1.0), 17.0, |q| rgba(c.r(), c.g(), c.b(), (34.0 * (1.0 - ((q.y - r.top()) / r.height()).clamp(0.0, 1.0))) as u8));
            let (word, l1, l2) = if icmp_failed {
                ("Пинг недоступен", "Windows не дала отправить".to_string(), "пакет проверки связи".to_string())
            } else if level.is_none() {
                (game::level_word(None), "меряю пинг раз в секунду".to_string(), "до роутера и до интернета".to_string())
            } else {
                let (a, b) = game::place_lines(place);
                // плохо за роутером, и видно, что что-то качает, — скорее всего, дело в нём
                // (одна запущенная служба обновлений или флаг Steam — не улика)
                let b = match game::suspect(&culprits) {
                    Some(k) if place == game::Place::Beyond => format!("похоже, мешает {}", game::kind_short(k)),
                    _ => b.to_string(),
                };
                (game::level_word(level), a.to_string(), b)
            };
            let clip = p.with_clip_rect(r.shrink(2.0));
            clip.text(pos2(r.left() + 16.0, r.top() + 23.0), Align2::LEFT_CENTER, word, semi(18.0), c);
            clip.text(pos2(r.left() + 16.0, r.top() + 50.0), Align2::LEFT_CENTER, fit_text(&p, &l1, FontId::proportional(12.0), r.width() - 30.0), FontId::proportional(12.0), fg());
            clip.text(pos2(r.left() + 16.0, r.top() + 68.0), Align2::LEFT_CENTER, fit_text(&p, &l2, FontId::proportional(11.0), r.width() - 30.0), FontId::proportional(11.0), dim());
            ui.interact(r, id.with("game-verdict"), Sense::hover()).on_hover_text("Сравниваю пинг до роутера и до интернета. Плохо уже до роутера — дело дома: Wi‑Fi или кабель. До роутера быстро, а дальше медленно — у провайдера или канал забит загрузками");
        }

        // ── пинг за минуту: интернет синим с заливкой, роутер — тонкой линией, потери — красными точками
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), game::GRAPH_H), Sense::hover());
        glass_chip(&p, r, R_CARD, 0.45);
        let hy = r.top() + 16.0;
        let head = p.text(pos2(r.left() + 14.0, hy), Align2::LEFT_CENTER, "Пинг за минуту", semi(12.5), fg());
        let small = FontId::proportional(11.0);
        let range = inet.filter(|s| s.ok() > 0).map(|s| format!("мин {} · сред {:.0} · макс {} мс", s.min, s.avg, s.max));
        let range_w = range.as_ref().map_or(0.0, |t| p.layout_no_wrap(t.clone(), small.clone(), dim()).size().x);
        let legend_w = p.layout_no_wrap("интернет".into(), small.clone(), dim()).size().x + p.layout_no_wrap("роутер".into(), small.clone(), dim()).size().x + 38.0;
        // легенда по центру, а если тесно — сразу за заголовком
        let lx = (r.center().x - legend_w / 2.0).min(r.right() - 14.0 - range_w - 16.0 - legend_w).max(head.right() + 16.0);
        p.circle_filled(pos2(lx + 4.0, hy), 3.5, blue);
        let t = p.text(pos2(lx + 12.0, hy), Align2::LEFT_CENTER, "интернет", small.clone(), dim());
        p.circle_filled(pos2(t.right() + 18.0, hy), 3.5, accent());
        p.text(pos2(t.right() + 26.0, hy), Align2::LEFT_CENTER, "роутер", small.clone(), dim());
        if let Some(t) = range {
            p.text(pos2(r.right() - 14.0, hy), Align2::RIGHT_CENTER, t, small.clone(), dim());
        }
        let plot = Rect::from_min_max(r.min + vec2(14.0, 30.0), r.max - vec2(14.0, 12.0));
        let top = inet_v.iter().chain(gw_v.iter()).flatten().max().copied().unwrap_or(0);
        // шкала растягивается плавно, когда приходит скачок
        let scale = ctx.animate_value_with_time(id.with("game-scale"), game::graph_scale(top) as f32, 0.4).max(1.0);
        let y_of = |ms: u32| plot.bottom() - plot.height() * (ms as f32).min(scale) / scale;
        // прижато вправо по полной минуте: новое появляется справа
        let x_of = |i: usize, n: usize| plot.right() - plot.width() * n.saturating_sub(1 + i) as f32 / (game::RING - 1) as f32;
        p.line_segment([plot.left_bottom(), plot.right_bottom()], Stroke::new(1.0_f32, rgba(255, 255, 255, 18)));
        for g in [60u32, 100] {
            if (g as f32) < scale {
                let y = y_of(g);
                p.line_segment([pos2(plot.left(), y), pos2(plot.right() - 18.0, y)], Stroke::new(1.0_f32, rgba(255, 255, 255, 14)));
                p.text(pos2(plot.right(), y), Align2::RIGHT_CENTER, g.to_string(), FontId::proportional(9.5), dim());
            }
        }
        let (n, m) = (inet_v.len(), gw_v.len());
        if n >= 2 || m >= 2 {
            let gp = p.with_clip_rect(plot.expand2(vec2(3.0, 4.0)));
            for run in runs(&gw_v) {
                let pts: Vec<Pos2> = run.iter().map(|&(i, ms)| pos2(x_of(i, m), y_of(ms))).collect();
                if pts.len() >= 2 {
                    gp.add(egui::Shape::line(pts, Stroke::new(1.4_f32, accent())));
                } else {
                    gp.circle_filled(pts[0], 1.4, accent());
                }
            }
            for run in runs(&inet_v) {
                let pts: Vec<Pos2> = run.iter().map(|&(i, ms)| pos2(x_of(i, n), y_of(ms))).collect();
                if pts.len() >= 2 {
                    let mut mesh = egui::Mesh::default();
                    for (k, pt) in pts.iter().enumerate() {
                        mesh.colored_vertex(*pt, Color32::from_rgba_unmultiplied(blue.r(), blue.g(), blue.b(), 40));
                        mesh.colored_vertex(pos2(pt.x, plot.bottom()), Color32::from_rgba_unmultiplied(blue.r(), blue.g(), blue.b(), 0));
                        if k > 0 {
                            let i = (k * 2) as u32;
                            mesh.add_triangle(i - 2, i - 1, i);
                            mesh.add_triangle(i - 1, i, i + 1);
                        }
                    }
                    gp.add(egui::Shape::mesh(mesh));
                    gp.add(egui::Shape::line(pts, Stroke::new(1.8_f32, blue)));
                } else {
                    gp.circle_filled(pts[0], 1.8, blue);
                }
            }
            for (i, x) in inet_v.iter().enumerate() {
                if x.is_none() {
                    gp.circle_filled(pos2(x_of(i, n), plot.bottom() - 2.0), 2.5, red);
                }
            }
        } else {
            p.text(plot.center(), Align2::CENTER_CENTER, if icmp_failed { "Пинг недоступен" } else { "Собираю данные…" }, FontId::proportional(12.0), dim());
        }

        // ── диагностическая полоска (реальные замеры Windows: экран, драйвер GPU, питание, ОЗУ, звук)
        {
            let (sr, _) = ui.allocate_exact_size(vec2(ui.available_width(), game::SYS_BAR_H), Sense::hover());
            let gap = 6.0;
            let cw = (sr.width() - gap * 4.0) / 5.0;
            let cell = |k: usize| Rect::from_min_size(pos2(sr.left() + k as f32 * (cw + gap), sr.top()), vec2(cw, sr.height()));
            let draw_stat = |k: usize, label: &str, val: String, warn: bool, tip: String| {
                let r = cell(k);
                glass_chip(&p, r, R_ROW, if warn { 0.62 } else { 0.42 });
                if warn {
                    p.rect_stroke(r, Rounding::same(R_ROW), Stroke::new(1.0_f32, rgba(orange.r(), orange.g(), orange.b(), 120)));
                }
                p.text(pos2(r.left() + 9.0, r.top() + 11.0), Align2::LEFT_CENTER, label, FontId::proportional(9.5), dim());
                let vc = if warn { orange } else { fg() };
                p.text(pos2(r.left() + 9.0, r.top() + 26.0), Align2::LEFT_CENTER, fit_text(&p, &val, semi(11.5), r.width() - 16.0), semi(11.5), vc);
                if !tip.is_empty() {
                    ui.interact(r, id.with(("game-diag", k)), Sense::hover()).on_hover_text(tip);
                }
            };
            let hz_warn = diag.cur_hz > 0 && diag.max_hz >= diag.cur_hz.saturating_add(15);
            let hz_val = if diag.cur_hz == 0 {
                "—".into()
            } else if hz_warn {
                format!("{}/{} Гц", diag.cur_hz, diag.max_hz)
            } else {
                format!("{} Гц", diag.cur_hz)
            };
            let hz_tip = if diag.mon_w > 0 && diag.mon_h > 0 {
                format!("{}×{} · текущая {} Гц, макс. {} Гц", diag.mon_w, diag.mon_h, diag.cur_hz, diag.max_hz)
            } else {
                String::new()
            };
            draw_stat(0, "ЭКРАН", hz_val, hz_warn, hz_tip);

            let drv_warn = !diag.driver_updates.is_empty();
            let drv_val = if !diag.drivers_checked {
                "проверяю…".into()
            } else if !diag.driver_updates.is_empty() {
                game::driver_count_label(diag.driver_updates.len())
            } else if diag.drivers_check_failed {
                "не проверено".into()
            } else {
                "Актуальны".into()
            };
            let mut drv_lines: Vec<String> = Vec::new();
            if !diag.driver_updates.is_empty() {
                drv_lines.push("Доступны обновления:".into());
                for u in &diag.driver_updates {
                    drv_lines.push(format!("• {}: {} ({})", u.category, u.title, u.detail));
                }
            } else if diag.drivers_checked && !diag.drivers_check_failed {
                drv_lines.push("Обновлений не найдено (NVIDIA API + Windows Update)".into());
            } else if diag.drivers_check_failed {
                drv_lines.push("Не удалось проверить обновления онлайн".into());
            } else {
                drv_lines.push("Проверяю GPU, сеть, звук, чипсет…".into());
            }
            if !diag.installed_drivers.is_empty() {
                drv_lines.push(String::new());
                for d in diag.installed_drivers.iter().take(6) {
                    drv_lines.push(format!("{}: {} ({})", d.category, d.name, d.version));
                }
            }
            draw_stat(1, "ДРАЙВЕРЫ", drv_val, drv_warn, drv_lines.join("\n"));

            let pwr_warn = diag.power_saver || diag.on_battery;
            let pwr_val = diag.power_label.clone().unwrap_or_else(|| "—".into());
            let pwr_name = diag.power_full.as_deref().unwrap_or(&pwr_val);
            let pwr_tip = if diag.power_saver {
                format!("{pwr_name}\nЭкономия энергии ограничивает частоты CPU")
            } else if diag.on_battery {
                format!("{pwr_name}\nРабота от батареи — лимиты CPU/GPU снижены")
            } else {
                format!("Схема питания: {pwr_name}")
            };
            draw_stat(2, "ПИТАНИЕ", pwr_val, pwr_warn, pwr_tip);

            let ram_warn = diag.ram_pct >= game::HIGH_RAM_PCT;
            let ram_val = if diag.ram_total_gb > 0.0 { format!("{}%", diag.ram_pct) } else { "—".into() };
            let ram_tip = if diag.ram_total_gb > 0.0 {
                format!("Занято {:.1} из {:.0} ГБ", diag.ram_used_gb, diag.ram_total_gb)
            } else {
                String::new()
            };
            draw_stat(3, "ОЗУ", ram_val, ram_warn, ram_tip);

            let aud_warn = diag.audio_bt_hfp || diag.audio_hz >= 192_000;
            let aud_val = if diag.audio_bt_hfp {
                "HFP 16k".into()
            } else if diag.audio_hz > 0 {
                format!("{} кГц", diag.audio_hz / 1000)
            } else {
                "—".into()
            };
            let aud_tip = match (&diag.audio_dev_name, diag.audio_hz) {
                (Some(n), hz) if hz > 0 => format!("{n}\nФормат микшера: {hz} Гц"),
                (Some(n), _) => n.clone(),
                _ => String::new(),
            };
            draw_stat(4, "ЗВУК", aud_val, aud_warn, aud_tip);
        }

        // ── что может мешать игре
        ui.add_space(2.0);
        let mut all_culprits = if scanned { culprits.clone() } else { Vec::new() };
        if diag_ready {
            all_culprits.extend(game::diag_culprits(&diag));
            all_culprits.sort_by_key(|c| c.kind);
        }
        let rows = if scanned || diag_ready { game::rows(&all_culprits, disk_free, disk_total) } else { Vec::new() };
        let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), game::LIST_HEAD_H), Sense::hover());
        let head_g = p.text(pos2(h.left() + 4.0, h.center().y), Align2::LEFT_CENTER, "ЧТО МОЖЕТ МЕШАТЬ ИГРЕ", semi(10.0), rgba(244, 246, 250, 124));
        let mut right_x = h.right() - 4.0;
        if disk_total > 0.0 {
            let low = game::low_disk(disk_free, disk_total);
            let txt = fit_text(&p, &format!("Диск C: свободно {disk_free:.0} ГБ"), small.clone(), (right_x - head_g.right() - 16.0).max(60.0));
            let t = p.text(pos2(right_x, h.center().y), Align2::RIGHT_CENTER, txt, small.clone(), if low { orange } else { dim() });
            right_x = t.left() - 14.0;
        }
        if rows.len() > game::MAX_ROWS {
            let more: Vec<String> = rows[game::MAX_ROWS..].iter().map(|r| r.title.clone()).collect();
            let t = p.text(pos2(right_x, h.center().y), Align2::RIGHT_CENTER, format!("и ещё {}", more.len()), semi(11.0), accent());
            ui.interact(t.expand(3.0), id.with("game-more"), Sense::hover()).on_hover_text(more.join("\n"));
        }
        let mut go: Option<game::Open> = None;
        if rows.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), game::EMPTY_ROW_H), Sense::hover());
            if scanned {
                let g = p.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, "\u{E73E}", FontId::proportional(13.0), green);
                p.text(pos2(g.right() + 8.0, r.center().y), Align2::LEFT_CENTER, "Ничего подозрительного не запущено", FontId::proportional(12.0), fg());
            } else {
                p.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, "Проверяю, что запущено…", FontId::proportional(12.0), dim());
            }
        }
        for (k, row) in rows.iter().take(game::MAX_ROWS).enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), game::ROW_H), Sense::hover());
            glass_chip(&p, r, R_ROW, 0.35);
            p.text(pos2(r.left() + 18.0, r.center().y), Align2::CENTER_CENTER, row.glyph, FontId::proportional(15.0), if row.network { orange } else { accent() });
            let text_right = if row.open.is_some() { r.right() - 120.0 } else { r.right() - 14.0 };
            let x0 = r.left() + 38.0;
            let clip = p.with_clip_rect(Rect::from_min_max(pos2(r.left() + 30.0, r.top()), pos2(text_right, r.bottom())));
            let title = fit_text(&p, &row.title, semi(12.5), text_right - x0);
            let mut clipped = title != row.title;
            let t = clip.text(pos2(x0, r.top() + 12.5), Align2::LEFT_CENTER, title, semi(12.5), fg());
            if t.right() + 8.0 < text_right - 20.0 {
                let d_fit = fit_text(&p, &row.detail, FontId::proportional(11.0), text_right - t.right() - 8.0);
                clipped |= d_fit != row.detail;
                clip.text(pos2(t.right() + 8.0, r.top() + 13.0), Align2::LEFT_CENTER, d_fit, FontId::proportional(11.0), dim());
            } else {
                clipped = true;
            }
            let h_fit = fit_text(&p, row.hint, FontId::proportional(10.5), text_right - x0);
            clipped |= h_fit != row.hint;
            clip.text(pos2(x0, r.top() + 27.5), Align2::LEFT_CENTER, h_fit, FontId::proportional(10.5), dim());
            // полный текст показываем в подсказке только если строка реально обрезалась
            if clipped {
                ui.interact(Rect::from_min_max(r.min, pos2(text_right, r.bottom())), id.with(("game-row", k)), Sense::hover()).on_hover_text(format!("{} — {}\n{}", row.title, row.detail, row.hint));
            }
            if let Some(o) = &row.open {
                let b = Rect::from_min_size(pos2(r.right() - 8.0 - 104.0, r.center().y - 12.0), vec2(104.0, 24.0));
                let resp = ui.interact(b, id.with(("game-open", k)), Sense::click()).on_hover_text(game::open_tip(o)).on_hover_cursor(egui::CursorIcon::PointingHand);
                let hov = ctx.animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
                glass_chip(&p, b, R_ROW, 0.45 + 0.4 * hov);
                p.text(b.center(), Align2::CENTER_CENTER, format!("{} \u{E8A7}", game::open_label(o)), semi(11.5), mix(dim(), fg(), 0.55 + 0.45 * hov));
                if resp.clicked() {
                    go = Some(o.clone());
                }
            }
        }

        // ── последняя игра (или идущая)
        ui.add_space(2.0);
        let has_game = last.is_some() || session.is_some();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), if has_game { game::LAST_H } else { game::LAST_EMPTY_H }), Sense::hover());
        // спарклайн пинга: линия цветом уровня, лёгкая заливка, потери точками
        let spark = |rect: Rect, v: &[Option<u32>], c: Color32| {
            let n = v.len();
            if n < 2 {
                return;
            }
            let scale = game::graph_scale(v.iter().flatten().max().copied().unwrap_or(0)) as f32;
            p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0_f32, rgba(255, 255, 255, 16)));
            let at = |i: usize, ms: u32| pos2(rect.left() + rect.width() * i as f32 / (n - 1) as f32, rect.bottom() - rect.height() * (ms as f32).min(scale) / scale);
            for run in runs(v) {
                let pts: Vec<Pos2> = run.iter().map(|&(i, ms)| at(i, ms)).collect();
                if pts.len() < 2 {
                    p.circle_filled(pts[0], 1.4, c);
                    continue;
                }
                let mut mesh = egui::Mesh::default();
                for (k, pt) in pts.iter().enumerate() {
                    mesh.colored_vertex(*pt, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 34));
                    mesh.colored_vertex(pos2(pt.x, rect.bottom()), Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 0));
                    if k > 0 {
                        let i = (k * 2) as u32;
                        mesh.add_triangle(i - 2, i - 1, i);
                        mesh.add_triangle(i - 1, i, i + 1);
                    }
                }
                p.add(egui::Shape::mesh(mesh));
                p.add(egui::Shape::line(pts, Stroke::new(1.6_f32, c)));
            }
            for (i, x) in v.iter().enumerate() {
                if x.is_none() {
                    p.circle_filled(pos2(at(i, 0).x, rect.bottom() - 1.5), 1.8, red);
                }
            }
        };
        let sp = Rect::from_min_size(pos2(r.right() - 14.0 - 150.0, r.center().y - 14.0), vec2(150.0, 28.0));
        let x0 = r.left() + 58.0;
        let right = sp.left() - 16.0;
        if let Some((title, secs)) = &session {
            glass_chip(&p, r, R_CARD, 0.45);
            let c = tone("session", game::level_rgb(level));
            // мягко пульсирующая точка: замер идёт
            let pulse = 0.5 + 0.5 * (anim_t(ctx.input(|i| i.time)) * 2.6).sin();
            let dot = pos2(r.left() + 30.0, r.center().y);
            p.circle_filled(dot, 9.0 + 4.0 * pulse, rgba(c.r(), c.g(), c.b(), (26.0 + 30.0 * (1.0 - pulse)) as u8));
            p.circle_filled(dot, 5.0, c);
            let line = format!("Идёт игра: {title} · {}", pult::fmt_duration((*secs).min(u32::MAX as u64) as u32));
            p.text(pos2(x0, r.top() + 21.0), Align2::LEFT_CENTER, fit_text(&p, &line, semi(12.5), right - x0), semi(12.5), fg());
            p.text(pos2(x0, r.top() + 40.0), Align2::LEFT_CENTER, fit_text(&p, "замер идёт в фоне — сводка появится после игры", small.clone(), right - x0), small.clone(), dim());
            spark(sp, &inet_v, c);
        } else if let Some(s) = &last {
            glass_chip(&p, r, R_CARD, 0.45);
            let rgb = game::level_rgb(s.level);
            let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            icon_disc(&p, pos2(r.left() + 30.0, r.center().y), 16.0, rgb, [rgb[0] / 3 * 2, rgb[1] / 3 * 2, rgb[2] / 3 * 2], "\u{E7FC}", 14.0);
            let nums = match s.inet.filter(|i| i.ok() > 0) {
                Some(i) => format!("пинг {} · джиттер {:.0} · потери {}", i.median, i.jitter, game::fmt_pct(i.loss_pct())),
                None => "пинг не измерен".to_string(),
            };
            let nums_r = p.text(pos2(right, r.top() + 21.0), Align2::RIGHT_CENTER, &nums, semi(12.0), fg());
            let head = fit_text(&p, &format!("Последняя игра · {}", s.title), semi(12.5), (nums_r.left() - 16.0 - x0).max(40.0));
            p.text(pos2(x0, r.top() + 21.0), Align2::LEFT_CENTER, head, semi(12.5), fg());
            let when = p.text(pos2(x0, r.top() + 40.0), Align2::LEFT_CENTER, format!("в {} · {}", s.ended_at, pult::fmt_duration(s.secs.min(u32::MAX as u64) as u32)), small.clone(), dim());
            p.circle_filled(pos2(when.right() + 8.0, r.top() + 40.0), 1.5, dim());
            let line = fit_text(&p, &game::summary_line(s), small.clone(), (right - when.right() - 16.0).max(20.0));
            p.text(pos2(when.right() + 16.0, r.top() + 40.0), Align2::LEFT_CENTER, line, small.clone(), c);
            spark(sp, &s.hist, c);
            let gw_line = s.gw.filter(|g| g.ok() > 0).map(|g| format!("\nдо роутера: пинг {} мс, потери {}", g.median, game::fmt_pct(g.loss_pct()))).unwrap_or_default();
            ui.interact(r, id.with("game-last"), Sense::hover()).on_hover_text(format!("{}{gw_line}\nскачков пинга: {}", game::summary_line(s), s.spikes));
        } else {
            glass_chip(&p, r, R_CARD, 0.25);
            p.text(r.center(), Align2::CENTER_CENTER, "\u{E7FC}  Сыграйте — после игры здесь будет сводка: пинг, скачки и что мешало", FontId::proportional(12.0), dim());
        }

        // кнопки открывают только постоянные адреса (диспетчер задач — полным путём) или проверенный путь найденной программы
        match go {
            Some(game::Open::Uri(u)) => {
                if let Some(t) = game::launch_target(u) {
                    sys::open(&t);
                }
            }
            Some(game::Open::Exe(path)) => {
                if game::safe_exe(&path) && std::path::Path::new(&path).is_file() {
                    sys::open(&path);
                } else {
                    self.notify("Программа уже закрыта");
                }
            }
            _ => {}
        }
    }

    /// Обзор → Управление: сгруппированные карточки (переключатели, папки, сеть, питание, сворачиваемый таймер).
    fn ui_control(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if self.ctl_at.elapsed() > Duration::from_millis(600) || self.vol.is_none() {
            self.ctl_at = Instant::now();
            self.vol = sys::volume();
            self.mic = sys::mic_muted();
            self.light_theme = sys::light_theme();
        }
        // корзина — в фоне и раз в 10 с: опрос обходит корзины всех дисков и будит уснувшие
        self.bin_probe.kick(Duration::from_secs(10), ui.ctx(), sys::recycle_bin);
        if let Some(b) = self.bin_probe.take() {
            self.bin = b;
        }
        let armed = self.confirm.filter(|c| c.1 > Instant::now()).map(|c| c.0);
        let mut act = "";
        let p = ui.painter().clone();
        let red = Color32::from_rgb(0xFF, 0x6B, 0x6B);
        let total_w = ui.available_width();

        // ── 1) Карточка «ПЕРЕКЛЮЧАТЕЛИ»: 5 реальных состояний с широким шагом (~126 px каждое — подписи не слипаются)
        let pinned = self.last_fg != 0 && sys::is_topmost(self.last_fg);
        let win_title: String = if self.last_fg == 0 {
            "нет окна".into()
        } else {
            sys::window_title(self.last_fg).chars().take(16).collect()
        };
        let bin_armed = armed == Some("bin");
        let bin_state = if self.bin.0 == 0 {
            "пусто".to_string()
        } else if bin_armed {
            "ещё раз".to_string()
        } else {
            format!("{} · {:.0} МБ", self.bin.0, self.bin.1 as f64 / 1048576.0)
        };
        let toggles: [(&str, &str, &str, String, bool); 5] = [
            ("theme", "\u{E706}", "Светлая тема", if self.light_theme == Some(true) { "включена" } else { "выключена" }.into(), self.light_theme == Some(true)),
            ("awake", "\u{E7E8}", "Не засыпать", if self.awake { "включено" } else { "выключено" }.into(), self.awake),
            (
                "mic",
                "\u{E720}",
                "Микрофон",
                match self.mic {
                    Some(true) => "выключен",
                    Some(false) => "включён",
                    None => "не найден",
                }
                .into(),
                self.mic == Some(false),
            ),
            ("pin", "\u{E718}", "Поверх всех", win_title, pinned),
            ("bin", "\u{E74D}", "Корзина", bin_state, bin_armed),
        ];
        let (card1, _) = ui.allocate_exact_size(vec2(total_w, 102.0), Sense::hover());
        glass_chip(&p, card1, R_CARD, 0.52);
        ui_card_head(&p, card1.left() + 14.0, card1.top() + 13.0, "Переключатели");
        let inner1 = Rect::from_min_max(pos2(card1.left() + 12.0, card1.top() + 24.0), pos2(card1.right() - 12.0, card1.bottom() - 6.0));
        let step = inner1.width() / toggles.len() as f32;
        for (i, (id, glyph, title, state, on)) in toggles.iter().enumerate() {
            let r = Rect::from_min_size(pos2(inner1.left() + step * i as f32, inner1.top()), vec2(step, inner1.height()));
            let resp = ui.interact(r, ui.id().with(("ctl", *id)), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            let down = ui.ctx().animate_bool_with_time(resp.id.with("down"), resp.is_pointer_button_down_on(), 0.06);
            let lit = ui.ctx().animate_bool_with_time(resp.id.with("on"), *on, 0.16);
            let c = pos2(r.center().x, r.top() + 22.0 - 1.5 * hov + 1.5 * down);
            let rad = 19.5 + 1.5 * hov - 1.5 * down;
            let tone = if *id == "bin" { red } else { accent() };
            let ink_on = if lum(tone) > 0.62 { Color32::from_rgb(16, 17, 22) } else { Color32::WHITE };
            p.circle_filled(c, rad, rgba(255, 255, 255, (18.0 + 22.0 * hov) as u8));
            if lit > 0.0 {
                p.circle_filled(c, rad, Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), (lit * 230.0) as u8));
            }
            p.circle_stroke(c, rad, Stroke::new(1.0_f32, rgba(255, 255, 255, (28.0 + 18.0 * hov) as u8)));
            p.text(c, Align2::CENTER_CENTER, *glyph, FontId::proportional(15.5), mix(fg(), ink_on, lit));
            let max_tw = (step - 10.0).max(40.0);
            p.text(pos2(r.center().x, r.top() + 52.0), Align2::CENTER_CENTER, fit_text(&p, title, semi(11.5), max_tw), semi(11.5), fg());
            p.text(pos2(r.center().x, r.top() + 66.0), Align2::CENTER_CENTER, fit_text(&p, state, FontId::proportional(10.5), max_tw), FontId::proportional(10.5), mix(dim(), tone, lit));
            if resp.clicked() {
                act = id;
            }
        }

        // ── 2) Две карточки рядом: «ПАПКИ» слева и «СЕТЬ» (ссылки на параметры Windows) справа — строго разделены
        ui.add_space(10.0);
        let (row2, _) = ui.allocate_exact_size(vec2(total_w, 70.0), Sense::hover());
        let card_gap = 10.0;
        let net_w = 252.0;
        let folders_w = (total_w - net_w - card_gap).max(260.0);
        let folders_card = Rect::from_min_size(row2.min, vec2(folders_w, row2.height()));
        let net_card = Rect::from_min_size(pos2(folders_card.right() + card_gap, row2.top()), vec2(net_w, row2.height()));
        glass_chip(&p, folders_card, R_CARD, 0.50);
        glass_chip(&p, net_card, R_CARD, 0.50);
        ui_card_head(&p, folders_card.left() + 14.0, folders_card.top() + 13.0, "Папки");
        ui_card_head(&p, net_card.left() + 14.0, net_card.top() + 13.0, "Настройки сети");

        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let folder_items: [(&str, &str); 4] = [
            ("Загрузки", "Downloads"),
            ("Документы", "Documents"),
            ("Рабочий стол", "Desktop"),
            ("Изображения", "Pictures"),
        ];
        let f_inner = Rect::from_min_max(pos2(folders_card.left() + 12.0, folders_card.top() + 27.0), pos2(folders_card.right() - 12.0, folders_card.bottom() - 11.0));
        let f_gap = 6.0;
        let f_raw: Vec<f32> = folder_items
            .iter()
            .map(|(n, _)| p.layout_no_wrap((*n).to_string(), semi(11.5), fg()).size().x + 18.0)
            .collect();
        let f_sum: f32 = f_raw.iter().sum();
        let f_avail = (f_inner.width() - f_gap * (folder_items.len() - 1) as f32).max(1.0);
        let mut fx = f_inner.left();
        for (idx, (name, dir)) in folder_items.iter().enumerate() {
            let bw = (f_raw[idx] / f_sum * f_avail).max(40.0);
            let br = Rect::from_min_size(pos2(fx, f_inner.top()), vec2(bw, f_inner.height()));
            let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(br));
            if ui_action_btn(&mut bui, ui.id().with(("fld", idx)), name, bw, br.height(), true, false).clicked() {
                sys::open(&format!("{home}\\{dir}"));
                self.mode = Mode::Pill;
            }
            fx += bw + f_gap;
        }

        let net_items: [(&str, &str, &str); 3] = [
            ("wifi", "\u{E701}", "Wi-Fi"),
            ("bt", "\u{E702}", "Bluetooth"),
            ("vpn", "\u{E705}", "VPN"),
        ];
        let n_inner = Rect::from_min_max(pos2(net_card.left() + 12.0, net_card.top() + 27.0), pos2(net_card.right() - 12.0, net_card.bottom() - 11.0));
        let n_gap = 6.0;
        let n_raw: Vec<f32> = net_items
            .iter()
            .map(|(_, _, lbl)| p.layout_no_wrap((*lbl).to_string(), semi(11.5), fg()).size().x + 26.0)
            .collect();
        let n_sum: f32 = n_raw.iter().sum();
        let n_avail = (n_inner.width() - n_gap * (net_items.len() - 1) as f32).max(1.0);
        let mut nx = n_inner.left();
        for (id, glyph, label) in net_items {
            let bw = (n_raw[match id { "wifi" => 0, "bt" => 1, _ => 2 }] / n_sum * n_avail).max(40.0);
            let br = Rect::from_min_size(pos2(nx, n_inner.top()), vec2(bw, n_inner.height()));
            let resp = ui.interact(br, ui.id().with(("ctl-net", id)), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
            p.rect_filled(br, Rounding::same(8.0), rgba(255, 255, 255, (11.0 + 11.0 * hov) as u8));
            p.rect_stroke(br, Rounding::same(8.0), Stroke::new(1.0_f32, rgba(255, 255, 255, (18.0 + 18.0 * hov) as u8)));
            let tc = mix(dim(), fg(), 0.72 + 0.28 * hov);
            let tw = p.layout_no_wrap(label.to_string(), semi(11.5), tc).size().x;
            let sx = br.center().x - (tw + 15.0) * 0.5;
            p.text(pos2(sx + 5.0, br.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(11.5), tc);
            p.text(pos2(sx + 15.0, br.center().y), Align2::LEFT_CENTER, label, semi(11.5), tc);
            if resp.clicked() {
                act = id;
            }
            nx += bw + n_gap;
        }

        // ── 3) Карточка «ПИТАНИЕ»: 4 понятные кнопки с подписями и danger-подтверждением
        ui.add_space(10.0);
        let (pw_card, _) = ui.allocate_exact_size(vec2(total_w, 68.0), Sense::hover());
        glass_chip(&p, pw_card, R_CARD, 0.50);
        ui_card_head(&p, pw_card.left() + 14.0, pw_card.top() + 13.0, "Питание");
        let pw_inner = Rect::from_min_max(pos2(pw_card.left() + 12.0, pw_card.top() + 26.0), pos2(pw_card.right() - 12.0, pw_card.bottom() - 10.0));
        let pw_gap = 8.0;
        let pw_w = (pw_inner.width() - pw_gap * 3.0) / 4.0;
        for (k, (id, glyph, name, danger)) in [
            ("lock", "\u{E72E}", "Блокировка", false),
            ("sleep", "\u{E708}", "Сон", false),
            ("restart", "\u{E777}", "Перезагрузка", true),
            ("off", "\u{E7E8}", "Выключение", true),
        ]
        .into_iter()
        .enumerate()
        {
            let br = Rect::from_min_size(pos2(pw_inner.left() + k as f32 * (pw_w + pw_gap), pw_inner.top()), vec2(pw_w, pw_inner.height()));
            let hot = armed == Some(id);
            let shown = if hot { "Ещё раз?" } else { name };
            let tip = if hot {
                format!("{name}: нажмите ещё раз")
            } else if id == "lock" {
                name.to_string()
            } else {
                format!("{name} — два нажатия")
            };
            let resp = ui.interact(br, ui.id().with(("pw", id)), Sense::click()).on_hover_text(tip);
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
            let (fill, border, tc) = if hot {
                (rgba(red.r(), red.g(), red.b(), 215), Stroke::new(1.0_f32, rgba(255, 160, 160, 180)), Color32::WHITE)
            } else if danger {
                (
                    mix_a(rgba(255, 255, 255, 10), rgba(235, 87, 87, 44), hov),
                    Stroke::new(1.0_f32, mix_a(rgba(255, 255, 255, 18), rgba(255, 120, 120, 96), hov)),
                    mix(dim(), Color32::from_rgb(0xFF, 0xA8, 0xA8), 0.25 + 0.75 * hov),
                )
            } else {
                (
                    rgba(255, 255, 255, (11.0 + 11.0 * hov) as u8),
                    Stroke::new(1.0_f32, rgba(255, 255, 255, (18.0 + 18.0 * hov) as u8)),
                    mix(dim(), fg(), 0.74 + 0.26 * hov),
                )
            };
            p.rect_filled(br, Rounding::same(8.0), fill);
            p.rect_stroke(br, Rounding::same(8.0), border);
            let tw = p.layout_no_wrap(shown.to_string(), semi(11.5), tc).size().x;
            let sx = br.center().x - (tw + 17.0) * 0.5;
            p.text(pos2(sx + 6.0, br.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(12.5), tc);
            p.text(pos2(sx + 17.0, br.center().y), Align2::LEFT_CENTER, shown, semi(11.5), tc);
            if resp.clicked() {
                act = id;
            }
        }

        // ── 4) Сворачиваемый блок «Таймер питания»: по умолчанию свёрнут, при активном таймере показывает отсчёт
        ui.add_space(10.0);
        let moon = Color32::from_rgb(0xB4, 0x9C, 0xFF);
        let sub = match self.power_timer {
            Some((action, at, _)) => {
                let left = at.saturating_duration_since(Instant::now()).as_secs();
                ui.ctx().request_repaint_after(Duration::from_millis(500));
                power_timer_label(action, left)
            }
            None => "блокировка или сон через 15–90 мин".to_string(),
        };
        let has_timer = self.power_timer.is_some();
        let mut cancel_timer = false;
        let mut start_timer: Option<u64> = None;
        let mut pick_action: Option<&'static str> = None;
        ui_accordion(ui, "ctl-power-timer", "Таймер питания", &sub, has_timer, &mut |ui| {
            ui.add_space(8.0);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let rp = ui.painter();
            match self.power_timer {
                Some((action, at, _)) => {
                    let left = at.saturating_duration_since(Instant::now()).as_secs();
                    let info_r = Rect::from_min_max(row.min, pos2(row.right() - 102.0, row.bottom()));
                    rp.rect_filled(info_r, Rounding::same(8.0), Color32::from_rgba_unmultiplied(moon.r(), moon.g(), moon.b(), 36));
                    rp.rect_stroke(info_r, Rounding::same(8.0), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(moon.r(), moon.g(), moon.b(), 80)));
                    rp.text(pos2(info_r.left() + 14.0, info_r.center().y), Align2::LEFT_CENTER, power_timer_label(action, left), semi(12.0), fg());
                    let cr = Rect::from_min_max(pos2(row.right() - 94.0, row.top()), row.max);
                    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(cr));
                    if ui_action_btn(&mut cui, ui.id().with("pt-cancel"), "Отменить", cr.width(), cr.height(), true, true).clicked() {
                        cancel_timer = true;
                    }
                }
                None => {
                    let mut x = row.left();
                    // Primary segmented toggle: какой режим отложить
                    for (key, label, w) in [("lock", "Блокировка", 96.0), ("sleep", "Сон", 58.0)] {
                        let br = Rect::from_min_size(pos2(x, row.top()), vec2(w, row.height()));
                        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(br));
                        let clicked = if self.power_pick == key {
                            ui_primary_btn(&mut bui, ui.id().with(("pt-act", key)), label, w, br.height()).clicked()
                        } else {
                            ui_action_btn(&mut bui, ui.id().with(("pt-act", key)), label, w, br.height(), true, false).clicked()
                        };
                        if clicked {
                            pick_action = Some(key);
                        }
                        x += w + 6.0;
                    }
                    x += 12.0;
                    let step = (row.right() - x + 6.0) / 4.0;
                    for (k, m) in [15u64, 30, 60, 90].into_iter().enumerate() {
                        let br = Rect::from_min_size(pos2(x + step * k as f32, row.top()), vec2(step - 6.0, row.height()));
                        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(br));
                        if ui_action_btn(&mut bui, ui.id().with(("pt-m", m)), &format!("{m} мин"), br.width(), br.height(), true, false).clicked() {
                            start_timer = Some(m);
                        }
                    }
                }
            }
            ui.add_space(4.0);
        });
        if cancel_timer {
            self.power_timer = None;
            self.notify("Отложенное действие отменено");
        }
        if let Some(key) = pick_action {
            self.power_pick = if key == "lock" { "lock" } else { "sleep" };
        }
        if let Some(m) = start_timer {
            self.power_timer = Some((self.power_pick, Instant::now() + Duration::from_secs(m * 60), false));
            self.notify(&format!("{} через {m} мин", if self.power_pick == "sleep" { "Сон" } else { "Блокировка" }));
        }

        let arm = |me: &mut Self, id: &'static str| me.confirm = Some((id, Instant::now() + Duration::from_secs(4)));
        match act {
            "wifi" => sys::open("ms-settings:network-wifi"),
            "bt" => sys::open("ms-settings:bluetooth"),
            "vpn" => sys::open("ms-settings:network-vpn"),
            "theme" => {
                let light = !self.light_theme.unwrap_or(false);
                sys::set_light_theme(light);
                self.light_theme = Some(light);
            }
            "awake" => {
                self.awake = !self.awake;
                sys::keep_awake(self.awake);
                self.notify(if self.awake { "Компьютер не уснёт, пока включено" } else { "Обычный режим сна" });
            }
            "mic" => {
                if let Some(m) = self.mic {
                    sys::set_mic_mute(!m);
                    self.mic = Some(!m);
                }
            }
            "pin" => {
                if self.last_fg != 0 {
                    sys::set_topmost(self.last_fg, !pinned);
                    self.notify(if pinned { "Окно больше не закреплено" } else { "Окно закреплено поверх остальных" });
                }
            }
            "bin" => {
                if self.bin.0 > 0 {
                    if armed == Some("bin") {
                        self.confirm = None;
                        sys::empty_recycle_bin();
                        self.bin = (0, 0);
                        self.bin_probe.reset();
                        self.notify("Корзина очищена");
                    } else {
                        arm(self, "bin");
                    }
                }
            }
            "lock" => sys::power("lock"),
            "sleep" | "restart" | "off" => {
                if armed == Some(act) {
                    self.confirm = None;
                    sys::power(act);
                } else {
                    arm(self, match act {
                        "sleep" => "sleep",
                        "restart" => "restart",
                        _ => "off",
                    });
                }
            }
            _ => {}
        }
    }

    /// Система → Звук: слева ручка общей громкости и микрофон, справа — программы со своими ползунками.
    fn ui_sound(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        if self.mixer_at.elapsed() > Duration::from_millis(900) && !ui.input(|i| i.pointer.any_down()) {
            self.mixer_at = now;
            self.vol = sys::volume();
            self.mic = sys::mic_muted();
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.mixer_probe.kick(Duration::from_millis(900), ui.ctx(), sys::app_volumes);
            if let Some(m) = self.mixer_probe.take() {
                self.mixer = m;
            }
            self.audio_outs_probe.kick(Duration::from_secs(2), ui.ctx(), sys::audio_outputs);
            if let Some(list) = self.audio_outs_probe.take() {
                self.audio_outs = list;
                let binds = &self.cfg.audio_binds;
                self.audio_outs.sort_by(|a, b| {
                    let ab = binds.iter().any(|x| x.id == a.id);
                    let bb = binds.iter().any(|x| x.id == b.id);
                    b.active.cmp(&a.active).then_with(|| bb.cmp(&ab)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
                self.audio_outs_at = now;
            }
        }
        // Захват горячей клавиши для выбранного устройства вывода
        if let Some(target_id) = self.audio_bind_target.clone() {
            let mut done_bind: Option<Result<Option<(u32, u32)>, &'static str>> = None;
            ui.ctx().input_mut(|inp| {
                let mods = (if inp.modifiers.ctrl || inp.modifiers.command { 2u32 } else { 0 })
                    | (if inp.modifiers.alt { 1u32 } else { 0 })
                    | (if inp.modifiers.shift { 4u32 } else { 0 });
                if inp.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                    done_bind = Some(Ok(None)); // отмена без изменений
                    self.audio_bind_target = None;
                    self.audio_bind_hint = None;
                    return;
                }
                let pressed: Vec<egui::Key> = inp
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, repeat: false, .. } => Some(*key),
                        _ => None,
                    })
                    .collect();
                for k in pressed {
                    if matches!(k, egui::Key::Backspace | egui::Key::Delete) {
                        done_bind = Some(Err("clear"));
                        return;
                    }
                    let Some(vk) = sys::egui_key_to_vk(k) else { continue };
                    if (mods == 1 && vk == 0x20) || (mods == 3 && vk == 0x20) {
                        done_bind = Some(Err("Alt + Space занят поиском"));
                        return;
                    }
                    if mods == 0 && !sys::is_fn_vk(vk) {
                        done_bind = Some(Err("добавьте Ctrl, Alt или Shift (либо F1–F12)"));
                        return;
                    }
                    done_bind = Some(Ok(Some((mods, vk))));
                    return;
                }
            });
            match done_bind {
                Some(Ok(Some((mods, vk)))) => {
                    let name = self.audio_outs.iter().find(|d| d.id == target_id).map(|d| sys::short_audio_name(&d.name)).unwrap_or_default();
                    self.cfg.audio_binds.retain(|b| b.id != target_id && !(b.mods == mods && b.vk == vk));
                    self.cfg.audio_binds.push(store::AudioBind { id: target_id, name, mods, vk });
                    self.cfg.save();
                    self.reload_audio_hotkeys();
                    self.audio_bind_target = None;
                    self.audio_bind_hint = None;
                }
                Some(Ok(None)) => {}
                Some(Err("clear")) => {
                    self.cfg.audio_binds.retain(|b| b.id != target_id);
                    self.cfg.save();
                    self.reload_audio_hotkeys();
                    self.audio_bind_target = None;
                    self.audio_bind_hint = None;
                }
                Some(Err(msg)) => {
                    self.audio_bind_hint = Some(msg.to_string());
                }
                None => {}
            }
        }

        let p = ui.painter().clone();
        let red = Color32::from_rgb(0xFF, 0x6B, 0x6B);
        let green = Color32::from_rgb(0x30, 0xD1, 0x58);
        let orange = Color32::from_rgb(0xFF, 0x9F, 0x0A);
        let total_w = ui.available_width();
        let gap = 10.0;
        let left_w = 248.0;
        let right_w = (total_w - left_w - gap).max(200.0);
        let top_h = 186.0;

        // ── верхний ряд: две ровные карточки («Громкость» и «Вывод звука»)
        let (top_row, _) = ui.allocate_exact_size(vec2(total_w, top_h), Sense::hover());
        let vol_card = Rect::from_min_size(top_row.min, vec2(left_w, top_h));
        let out_card = Rect::from_min_size(pos2(vol_card.right() + gap, top_row.top()), vec2(right_w, top_h));
        glass_chip(&p, vol_card, R_CARD, 0.55);
        glass_chip(&p, out_card, R_CARD, 0.55);

        // ── левая карточка: компактное кольцо громкости + пресеты + микрофон
        p.text(pos2(vol_card.left() + 14.0, vol_card.top() + 16.0), Align2::LEFT_CENTER, "ГРОМКОСТЬ", semi(10.5), dim());
        let c = pos2(vol_card.center().x, vol_card.top() + 70.0);
        match self.vol {
            Some((level, muted)) => {
                let resp = ui
                    .interact(Rect::from_center_size(c, vec2(104.0, 104.0)), ui.id().with("knob"), Sense::click_and_drag())
                    .on_hover_text(if muted { "Щелчок — включить звук" } else { "Тяните по кругу или колесо; щелчок — без звука" });
                let mut v = level;
                if resp.dragged() {
                    if let Some(pt) = resp.interact_pointer_pos() {
                        let d = pt - c;
                        if d.length() > 10.0 {
                            let mut f = d.x.atan2(-d.y) / std::f32::consts::TAU;
                            if f < 0.0 {
                                f += 1.0;
                            }
                            v = if (f - level).abs() < 0.5 { f } else if level > 0.5 { 1.0 } else { 0.0 };
                        }
                    }
                } else if resp.clicked() {
                    sys::set_mute(!muted);
                    self.vol = Some((level, !muted));
                } else if resp.hovered() {
                    let wheel = ui.input(|i| i.raw_scroll_delta.y);
                    if wheel != 0.0 {
                        v = (level + wheel.signum() * 0.02).clamp(0.0, 1.0);
                    }
                }
                if (v - level).abs() > 0.002 {
                    sys::set_volume(v);
                    self.vol = Some((v, muted));
                    self.quiet_prev = None;
                }
                let hot = ui.ctx().animate_bool_with_time(resp.id.with("hot"), resp.hovered() || resp.dragged(), 0.12);
                let tone = if muted { Color32::from_rgb(120, 120, 134) } else { accent() };
                ring(&p, c, 40.0, 6.0 + 1.5 * hot, v, tone);
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * v;
                p.circle_filled(c + vec2(a.cos(), a.sin()) * 40.0, 4.5 + 1.2 * hot, Color32::WHITE);
                p.text(c - vec2(0.0, 4.0), Align2::CENTER_CENTER, format!("{:.0}", v * 100.0), light(23.0), if muted { dim() } else { fg() });
                p.text(c + vec2(0.0, 16.0), Align2::CENTER_CENTER, if muted { "без звука" } else { "%" }, FontId::proportional(10.5), if muted { red } else { dim() });
            }
            None => {
                ring(&p, c, 40.0, 6.0, 0.0, dim());
                p.text(c, Align2::CENTER_CENTER, "—", FontId::proportional(16.0), dim());
            }
        }
        // пресеты громкости в один аккуратный ряд
        {
            let pr = Rect::from_min_size(pos2(vol_card.left() + 10.0, vol_card.top() + 120.0), vec2(vol_card.width() - 20.0, 24.0));
            let level = self.vol.map(|v| v.0);
            let on = level.is_some();
            let current = level.and_then(preset_index);
            let count = (VOL_PRESETS.len() + 1) as f32;
            let cg = 4.0;
            let cw = (pr.width() - cg * (count - 1.0)) / count;
            let mut pick: Option<f32> = None;
            let mut toggle = false;
            for k in 0..=VOL_PRESETS.len() {
                let r = Rect::from_min_size(pos2(pr.left() + k as f32 * (cw + cg), pr.top()), vec2(cw, pr.height()));
                let resp = ui.interact(r, ui.id().with(("vol-chip", k)), if on { Sense::click() } else { Sense::hover() });
                let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered() && on, 0.12);
                let lit = if k == 0 { self.quiet_prev.is_some() } else { current == Some(k - 1) && self.quiet_prev.is_none() };
                let glow = ui.ctx().animate_bool_with_time(resp.id.with("lit"), lit, 0.18);
                p.rect_filled(r, Rounding::same(8.0), rgba(255, 255, 255, (10.0 + 16.0 * hov + 24.0 * glow) as u8));
                let lbl = if k == 0 {
                    if self.quiet_prev.is_some() { "Назад".to_string() } else { "Тихо".to_string() }
                } else {
                    format!("{:.0}", VOL_PRESETS[k - 1] * 100.0)
                };
                p.text(r.center(), Align2::CENTER_CENTER, lbl, semi(10.5), if !on { dim() } else { mix(dim(), fg(), hov.max(glow)) });
                if resp.clicked() {
                    if k == 0 { toggle = true } else { pick = Some(VOL_PRESETS[k - 1]) }
                }
            }
            if let Some((lv, muted)) = self.vol {
                let target = if toggle {
                    let (v, saved) = quiet_toggle(lv, self.quiet_prev);
                    self.quiet_prev = saved;
                    Some(v)
                } else if let Some(v) = pick {
                    self.quiet_prev = None;
                    Some(v)
                } else {
                    None
                };
                if let Some(v) = target {
                    sys::set_volume(v);
                    if muted {
                        sys::set_mute(false);
                    }
                    self.vol = Some((v, false));
                }
            }
        }
        // переключатель микрофона
        {
            let r = Rect::from_min_size(pos2(vol_card.left() + 10.0, vol_card.bottom() - 34.0), vec2(vol_card.width() - 20.0, 26.0));
            let resp = ui.interact(r, ui.id().with("mic"), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
            let (state, color) = match self.mic {
                Some(true) => ("Микрофон выключен", red),
                Some(false) => ("Микрофон включён", orange),
                None => ("Микрофон не найден", dim()),
            };
            p.rect_filled(r, Rounding::same(9.0), rgba(255, 255, 255, (10.0 + 18.0 * hov) as u8));
            if self.mic.is_some() {
                p.circle_filled(pos2(r.left() + 12.0, r.center().y), 3.2, color);
            }
            p.text(pos2(r.left() + 22.0, r.center().y), Align2::LEFT_CENTER, state, semi(11.5), mix(dim(), fg(), 0.65 + 0.35 * hov));
            if resp.clicked() {
                if let Some(m) = self.mic {
                    sys::set_mic_mute(!m);
                    self.mic = Some(!m);
                }
            }
        }

        // ── правая карточка: реальные устройства вывода звука + точные бинды
        let out_head = p.text(pos2(out_card.left() + 14.0, out_card.top() + 16.0), Align2::LEFT_CENTER, "ВЫВОД ЗВУКА", semi(10.5), dim());
        let hint_max_w = (out_card.right() - 14.0 - out_head.right() - 12.0).max(40.0);
        if let Some(hint) = &self.audio_bind_hint {
            p.text(pos2(out_card.right() - 14.0, out_card.top() + 16.0), Align2::RIGHT_CENTER, fit_text(&p, hint, FontId::proportional(10.5), hint_max_w), FontId::proportional(10.5), orange);
        } else if self.audio_bind_target.is_some() {
            p.text(pos2(out_card.right() - 14.0, out_card.top() + 16.0), Align2::RIGHT_CENTER, "Esc / Del", FontId::proportional(10.5), accent());
        }
        let failed = self.audio_hk.failed();
        let dev_list = Rect::from_min_max(pos2(out_card.left() + 8.0, out_card.top() + 30.0), pos2(out_card.right() - 8.0, out_card.bottom() - 8.0));
        if self.audio_outs.is_empty() {
            p.text(dev_list.center(), Align2::CENTER_CENTER, "Устройства вывода загружаются…", FontId::proportional(12.0), dim());
        } else {
            let mut switch_to: Option<String> = None;
            let mut start_bind: Option<String> = None;
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(dev_list));
            egui::ScrollArea::vertical().id_salt("audio-outs").auto_shrink([false, false]).show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (idx, dev) in self.audio_outs.iter().enumerate() {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, 34.0), Sense::hover());
                    let p = ui.painter();
                    let capturing = self.audio_bind_target.as_deref() == Some(dev.id.as_str());
                    let bind = self.cfg.audio_binds.iter().find(|b| b.id == dev.id);
                    let conflict = failed.iter().any(|id| id == &dev.id);
                    let bind_label = if capturing {
                        "Клавиша…".to_string()
                    } else if let Some(b) = bind {
                        sys::format_hotkey(b.mods, b.vk)
                    } else {
                        "Бинд".to_string()
                    };
                    let bw = p.layout_no_wrap(bind_label.clone(), semi(10.5), fg()).size().x.max(40.0) + 16.0;
                    let bind_r = Rect::from_min_size(pos2(row.right() - bw - 2.0, row.center().y - 11.0), vec2(bw, 22.0));
                    let dev_r = Rect::from_min_max(row.min, pos2(bind_r.left() - 6.0, row.bottom()));

                    let d_resp = ui.interact(dev_r, ui.id().with(("out-dev", idx)), Sense::click()).on_hover_text(&dev.name);
                    let d_hov = ui.ctx().animate_bool_with_time(d_resp.id.with("hov"), d_resp.hovered(), 0.10);
                    p.rect_filled(row, Rounding::same(9.0), rgba(255, 255, 255, if dev.active { 18 } else { (6.0 + 12.0 * d_hov) as u8 }));
                    if dev.active {
                        p.circle_filled(pos2(row.left() + 12.0, row.center().y), 3.4, green);
                    } else {
                        p.circle_stroke(pos2(row.left() + 12.0, row.center().y), 3.0, Stroke::new(1.0_f32, rgba(255, 255, 255, 65)));
                    }
                    let short = sys::short_audio_name(&dev.name);
                    let max_nw = (dev_r.width() - 28.0).max(40.0);
                    let ink = if dev.active { fg() } else { mix(dim(), fg(), 0.55 + 0.45 * d_hov) };
                    p.text(pos2(row.left() + 23.0, row.center().y), Align2::LEFT_CENTER, fit_text(p, &short, semi(12.0), max_nw), semi(12.0), ink);
                    if d_resp.clicked() {
                        if dev.active {
                            sys::play_audio_output_chime(&dev.id);
                        } else {
                            switch_to = Some(dev.id.clone());
                        }
                    }

                    let tip = if conflict {
                        "Клавиша занята другой программой — нажмите, чтобы переназначить"
                    } else if bind.is_some() {
                        "Нажмите, чтобы сменить клавишу (Del — убрать)"
                    } else {
                        "Назначить глобальный бинд для этого устройства"
                    };
                    let b_resp = ui.interact(bind_r, ui.id().with(("out-bind", idx)), Sense::click()).on_hover_text(tip);
                    let b_hov = ui.ctx().animate_bool_with_time(b_resp.id.with("hov"), b_resp.hovered(), 0.10);
                    let a = accent();
                    let (bfill, bstroke, bcol) = if capturing {
                        (rgba(a.r(), a.g(), a.b(), 44), Stroke::new(1.0_f32, rgba(a.r(), a.g(), a.b(), 200)), fg())
                    } else if conflict {
                        (rgba(red.r(), red.g(), red.b(), 36), Stroke::new(1.0_f32, rgba(red.r(), red.g(), red.b(), 170)), red)
                    } else if bind.is_some() {
                        (rgba(255, 255, 255, (18.0 + 18.0 * b_hov) as u8), Stroke::new(1.0_f32, rgba(a.r(), a.g(), a.b(), 110)), fg())
                    } else {
                        (rgba(255, 255, 255, (8.0 + 16.0 * b_hov) as u8), Stroke::NONE, mix(dim(), fg(), b_hov))
                    };
                    p.rect_filled(bind_r, Rounding::same(7.0), bfill);
                    if bstroke != Stroke::NONE {
                        p.rect_stroke(bind_r, Rounding::same(7.0), bstroke);
                    }
                    p.text(bind_r.center(), Align2::CENTER_CENTER, bind_label, semi(10.5), bcol);
                    if b_resp.clicked() {
                        start_bind = Some(if capturing { String::new() } else { dev.id.clone() });
                    }
                }
            });
            if let Some(id) = switch_to {
                self.switch_audio_output(&id);
            }
            if let Some(id) = start_bind {
                self.audio_bind_hint = None;
                self.audio_bind_target = if id.is_empty() { None } else { Some(id) };
            }
        }

        // ── нижняя карточка: компактный микшер программ (круглые роллеры с иконками)
        ui.add_space(gap);
        let list = ui.available_rect_before_wrap();
        let list_bot = list.bottom().max(list.top() + 80.0);
        let list = Rect::from_min_max(list.min, pos2(list.right(), list_bot));
        glass_chip(&p, list, R_CARD, 0.55);
        p.text(pos2(list.left() + 14.0, list.top() + 16.0), Align2::LEFT_CENTER, "МИКШЕР ПРОГРАММ", semi(10.5), dim());
        let inner = Rect::from_min_max(pos2(list.left() + 10.0, list.top() + 28.0), pos2(list.right() - 10.0, list.bottom() - 8.0));
        if self.mixer.is_empty() {
            empty_at(&p, inner.center(), "\u{E767}", "Тишина", "Сейчас ни одна программа не выводит звук");
            return;
        }
        let (mut set, mut mute): (Option<(usize, f32)>, Option<usize>) = (None, None);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        egui::ScrollArea::vertical().id_salt("audio-mixer").auto_shrink([false, false]).show(&mut child, |ui| {
            let mix_ctx = ui.ctx().clone();
            let mix_paths: Vec<String> = self.mixer.iter().map(|a| a.path.clone()).collect();
            let mix_icons: Vec<_> = mix_paths.iter().map(|p| self.request_icon(&mix_ctx, p)).collect();
            let tile_w = 64.0_f32;
            let tile_h = (inner.height() - 2.0).clamp(66.0, 76.0);
            let tile_gap = 6.0_f32;
            let avail_w = (ui.available_width() - 2.0).max(tile_w);
            let cols = ((avail_w + tile_gap) / (tile_w + tile_gap)).floor().max(1.0) as usize;
            let cell_w = (avail_w - tile_gap * (cols as f32 - 1.0)) / cols as f32;
            let rows = (self.mixer.len() + cols - 1) / cols;
            ui.spacing_mut().item_spacing.y = 4.0;
            for r_idx in 0..rows {
                let (row_r, _) = ui.allocate_exact_size(vec2(avail_w, tile_h), Sense::hover());
                let p = ui.painter();
                for c_idx in 0..cols {
                    let i = r_idx * cols + c_idx;
                    if i >= self.mixer.len() {
                        break;
                    }
                    let app = &self.mixer[i];
                    let tile = Rect::from_min_size(pos2(row_r.left() + c_idx as f32 * (cell_w + tile_gap), row_r.top()), vec2(cell_w, tile_h));
                    let resp = ui
                        .interact(tile, ui.id().with(("mix-dial", &mix_paths[i])), Sense::click_and_drag())
                        .on_hover_text(if app.muted {
                            format!("{} · мут", app.name)
                        } else {
                            format!("{} · {:.0}%", app.name, app.level * 100.0)
                        });
                    let mut v = app.level;
                    if resp.dragged() {
                        let dy = ui.input(|inp| inp.pointer.delta().y);
                        if dy != 0.0 {
                            v = (app.level - dy / 92.0).clamp(0.0, 1.0);
                        }
                    } else if resp.clicked() {
                        mute = Some(i);
                    } else if resp.hovered() {
                        let (wheel, shift) = ui.input(|inp| (inp.raw_scroll_delta.y, inp.modifiers.shift));
                        if wheel != 0.0 {
                            let step = if shift { 0.01 } else { 0.05 };
                            v = (app.level + wheel.signum() * step).clamp(0.0, 1.0);
                        }
                    }
                    if (v - app.level).abs() > 0.002 {
                        set = Some((i, v));
                    }
                    let hot = ui.ctx().animate_bool_with_time(resp.id.with("hot"), resp.hovered() || resp.dragged(), 0.12);

                    let radius = 17.5_f32;
                    let center = pos2(tile.center().x, tile.top() + 23.0);
                    if hot > 0.01 {
                        p.circle_filled(center, radius + 5.0 * hot, rgba(255, 255, 255, (12.0 * hot) as u8));
                    }
                    let tone = if app.muted {
                        Color32::from_rgb(120, 120, 134)
                    } else if app.active {
                        accent()
                    } else {
                        mix(Color32::from_rgb(165, 170, 184), Color32::WHITE, 0.35 * hot)
                    };
                    ring(p, center, radius, 2.0 + 0.55 * hot, v, tone);

                    let icon_r = Rect::from_center_size(center, vec2(22.0, 22.0));
                    match &mix_icons[i] {
                        Some(tex) => rounded_image(p, tex, icon_r, 5.0),
                        None => {
                            let letter: String = app.name.chars().take(1).collect();
                            p.text(center, Align2::CENTER_CENTER, letter, semi(12.0), if app.muted { dim() } else { fg() });
                        }
                    }
                    if app.muted {
                        p.circle_filled(center, radius - 2.0, rgba(16, 18, 24, 145));
                        p.line_segment([icon_r.left_bottom().lerp(icon_r.center(), 0.15), icon_r.right_top().lerp(icon_r.center(), 0.15)], Stroke::new(1.8_f32, red));
                    }

                    let name_col = if app.muted { dim() } else if app.active { fg() } else { mix(dim(), fg(), 0.65 + 0.35 * hot) };
                    let pct_text = if app.muted { "мут".to_string() } else { format!("{:.0}%", v * 100.0) };
                    let pct_col = if app.muted { red } else { mix(dim(), fg(), 0.55 * hot) };
                    p.text(pos2(tile.center().x, tile.top() + 51.0), Align2::CENTER_CENTER, fit_text(p, &app.name, semi(10.0), cell_w - 4.0), semi(10.0), name_col);
                    p.text(pos2(tile.center().x, tile.top() + 63.0), Align2::CENTER_CENTER, pct_text, FontId::proportional(9.5), pct_col);
                }
            }
        });
        if let Some((i, v)) = set {
            self.mixer[i].level = v;
            self.mixer_probe.reset();
            let path = self.mixer[i].path.clone();
            if let Some((old, ov)) = self.mix_push.1.take() {
                if old != path {
                    sys::set_app_volume(&old, ov);
                }
            }
            self.mix_push.1 = Some((path, v));
        }
        if let Some(i) = mute {
            let on = !self.mixer[i].muted;
            sys::set_app_mute(&self.mixer[i].path, on);
            self.mixer[i].muted = on;
            self.mixer_probe.reset();
        }
    }

    fn ui_weather(&mut self, ui: &mut egui::Ui) {
        let Some(w) = self.weather.clone() else {
            ui.add_space(30.0);
            let city_set = self.cfg.lat.is_some();
            let (head, sub) = weather::empty_text(city_set, self.weather_err.as_deref());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(head).font(semi(16.5)));
                if !sub.is_empty() {
                    ui.label(RichText::new(sub).color(dim()));
                }
                if !city_set {
                    ui.add_space(6.0);
                    if jelly(ui, "Открыть настройки").clicked() {
                        self.tab = Tab::Settings;
                    }
                }
            });
            return;
        };
        let (icon, text) = weather::describe(w.code);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{icon} {}", weather::deg(w.temp))).font(light(46.0)));
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new(format!("{text} · {}", w.city)).font(semi(15.0)));
                // колонка восхода справа узкая (стрелки вместо слов) — раньше длинная строка наезжала на «Закат»
                let line = format!("Ощущается {} · влажность {:.0}% · ветер {:.1} м/с", weather::deg(w.feels), w.humidity, w.wind).replace('.', ",");
                let room = ui.available_width() - if w.sunrise.is_empty() { 0.0 } else { 70.0 };
                let line = elide(ui.painter(), &line, egui::TextStyle::Body.resolve(ui.style()), room);
                ui.label(RichText::new(line).color(dim()));
            });
            if !w.sunrise.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.add_space(10.0);
                        ui.label(RichText::new(format!("↑ {}", w.sunrise)).color(dim()).size(12.5)).on_hover_text("Восход");
                        ui.label(RichText::new(format!("↓ {}", w.sunset)).color(dim()).size(12.5)).on_hover_text("Закат");
                    });
                });
            }
        });
        ui.add_space(6.0);

        // что надеть и взять: до двух подсказок по ближайшим 12 часам
        let tips = weather::advice_tips(w.feels, w.wind, &w.hours);
        if !tips.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (kind, tip) in &tips {
                    // значок и цвет по виду подсказки (Segoe MDL2 Assets)
                    let (glyph, tint) = match kind {
                        // те же знаки, что на плитках дней (weather::describe), — они точно есть в шрифте
                        weather::Tip::Rain => ("☂", Color32::from_rgb(0x8F, 0xCB, 0xFF)),
                        weather::Tip::Snow => ("❄", Color32::from_rgb(0xA8, 0xD8, 0xFF)),
                        weather::Tip::Cold => ("❄", Color32::from_rgb(0xA8, 0xD8, 0xFF)),
                        weather::Tip::Hot => ("☀", Color32::from_rgb(0xFF, 0xB3, 0x6B)),
                        weather::Tip::Wind => ("≋", Color32::from_rgb(0xC8, 0xD4, 0xE0)),
                    };
                    let font = FontId::proportional(12.5);
                    let tw = ui.painter().layout_no_wrap(tip.clone(), font.clone(), fg()).size().x;
                    let (r, _) = ui.allocate_exact_size(vec2(tw + 38.0, 26.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(r, Rounding::same(13.0), tint.gamma_multiply(0.16));
                    p.rect_stroke(r, Rounding::same(13.0), Stroke::new(1.0_f32, tint.gamma_multiply(0.45)));
                    p.text(pos2(r.left() + 16.0, r.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(13.0), tint);
                    p.text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, tip, font, fg());
                }
            });
            ui.add_space(6.0);
        }

        // ближайшие сутки: плавная кривая температуры, под ней — вероятность осадков
        if w.hours.len() >= 4 {
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 132.0), Sense::hover());
            let p = ui.painter().with_clip_rect(area);
            glass_chip(&p, area, R_CARD, 0.4);
            let n = w.hours.len();
            let (lo, hi) = w.hours.iter().fold((f64::MAX, f64::MIN), |(lo, hi), h| (lo.min(h.temp), hi.max(h.temp)));
            let span = (hi - lo).max(2.0);
            let wet = w.hours.iter().map(|h| h.rain).fold(0.0, f64::max);
            // подпись «осадки до …» стоит сверху: кривую опускаем, чтобы метки температуры её не задевали
            let (top, bottom) = (area.top() + if wet >= 15.0 { 48.0 } else { 34.0 }, area.bottom() - 40.0);
            let px = |i: f32| area.left() + 26.0 + (area.width() - 52.0) * i / (n - 1) as f32;
            let py = |t: f64| bottom - (bottom - top) * ((t - lo) / span) as f32;
            // сглаживание: между соседними часами — плавный переход
            let temp_at = |x: f32| -> f64 {
                let i = (x.floor() as usize).min(n - 2);
                let f = (x - i as f32) as f64;
                let k = f * f * (3.0 - 2.0 * f);
                w.hours[i].temp * (1.0 - k) + w.hours[i + 1].temp * k
            };
            let steps = (n - 1) * 8;
            let line: Vec<Pos2> = (0..=steps).map(|s| { let x = s as f32 / 8.0; pos2(px(x), py(temp_at(x))) }).collect();
            let c = accent();
            let mut mesh = egui::Mesh::default();
            for (k, pt) in line.iter().enumerate() {
                mesh.colored_vertex(*pt, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 80));
                mesh.colored_vertex(pos2(pt.x, area.bottom() - 26.0), Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 0));
                if k > 0 {
                    let i = (k * 2) as u32;
                    mesh.add_triangle(i - 2, i - 1, i);
                    mesh.add_triangle(i - 1, i, i + 1);
                }
            }
            p.add(egui::Shape::mesh(mesh));
            p.add(egui::Shape::line(line, Stroke::new(2.2_f32, c)));
            for (i, h) in w.hours.iter().enumerate() {
                let x = px(i as f32);
                // осадки: столбик тем выше и ярче, чем вероятнее
                if h.rain >= 15.0 {
                    let bh = 3.0 + 13.0 * (h.rain / 100.0) as f32;
                    let r = Rect::from_min_max(pos2(x - 4.0, area.bottom() - 24.0 - bh), pos2(x + 4.0, area.bottom() - 24.0));
                    p.rect_filled(r, Rounding::same(2.0), Color32::from_rgba_unmultiplied(0x6E, 0xB8, 0xFF, (70.0 + 150.0 * (h.rain / 100.0)) as u8));
                }
                // подписи — каждые три часа, чтобы не слипались
                if i % 3 == 0 {
                    let now = i == 0;
                    p.circle_filled(pos2(x, py(h.temp)), if now { 4.5 } else { 3.0 }, if now { fg() } else { c });
                    p.text(pos2(x, py(h.temp) - 9.0), Align2::CENTER_BOTTOM, weather::deg(h.temp), semi(12.5), fg());
                    p.text(pos2(x, area.bottom() - 6.0), Align2::CENTER_BOTTOM, if now { "сейчас".to_string() } else { format!("{:02}:00", h.hour) }, FontId::proportional(11.0), if now { fg() } else { dim() });
                }
            }
            if wet >= 15.0 {
                p.text(area.left_top() + vec2(12.0, 8.0), Align2::LEFT_TOP, format!("осадки до {wet:.0}%"), FontId::proportional(11.0), Color32::from_rgb(0x8F, 0xCB, 0xFF));
            }
            ui.add_space(6.0);
        }

        if !w.days.is_empty() {
            // полоски диапазона считаются от самой холодной ночи до самого тёплого дня всей недели
            let lo = w.days.iter().map(|d| d.min).fold(f64::MAX, f64::min);
            let hi = w.days.iter().map(|d| d.max).fold(f64::MIN, f64::max).max(lo + 1.0);
            let now_t = w.temp;
            ui.columns(w.days.len(), |c| {
                for (i, d) in w.days.iter().enumerate() {
                    let (r, _) = c[i].allocate_exact_size(vec2(c[i].available_width(), 74.0), Sense::hover());
                    let p = c[i].painter();
                    glass_chip(p, r, R_ROW, if i == 0 { 0.75 } else { 0.4 });
                    p.text(r.left_top() + vec2(12.0, 9.0), Align2::LEFT_TOP, if i == 0 { "Сегодня" } else { d.label.as_str() }, semi(12.0), if i == 0 { fg() } else { dim() });
                    let tc = weather::tint(d.code);
                    let icon_c = Color32::from_rgb(tc[0], tc[1], tc[2]);
                    let ic = r.right_top() + vec2(-20.0, 17.0);
                    p.circle_filled(ic, 13.0, Color32::from_rgba_unmultiplied(tc[0], tc[1], tc[2], 12));
                    p.text(ic, Align2::CENTER_CENTER, weather::describe(d.code).0, FontId::proportional(16.0), icon_c);
                    // ряд «мин ─── макс»
                    let y = r.bottom() - 17.0;
                    let lo_g = p.text(pos2(r.left() + 12.0, y), Align2::LEFT_CENTER, weather::deg(d.min), FontId::proportional(12.0), dim());
                    let hi_g = p.text(pos2(r.right() - 12.0, y), Align2::RIGHT_CENTER, weather::deg(d.max), semi(12.5), fg());
                    let track = Rect::from_min_max(pos2(lo_g.right() + 7.0, y - 2.0), pos2(hi_g.left() - 7.0, y + 2.0));
                    if track.width() > 8.0 {
                        p.rect_filled(track, Rounding::same(2.0), rgba(255, 255, 255, 20));
                        let fx = |t: f64| track.left() + track.width() * ((t - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
                        let (a, b) = (fx(d.min), fx(d.max).max(fx(d.min) + 4.0));
                        // градиент холод→тепло мелкими шагами
                        let steps = 10;
                        for s in 0..steps {
                            let x0 = a + (b - a) * s as f32 / steps as f32;
                            let x1 = a + (b - a) * (s + 1) as f32 / steps as f32;
                            let t = d.min + (d.max - d.min) * (s as f64 + 0.5) / steps as f64;
                            let c = weather::temp_rgb(t);
                            let round = if s == 0 || s == steps - 1 { 2.0 } else { 0.0 };
                            p.rect_filled(Rect::from_min_max(pos2(x0, track.top()), pos2(x1 + 0.5, track.bottom())), Rounding::same(round), soften(Color32::from_rgb(c[0], c[1], c[2])));
                        }
                        if i == 0 {
                            // сейчас: белая точка с тёмной обводкой
                            let x = fx(now_t);
                            p.circle_filled(pos2(x, y), 4.5, BG);
                            p.circle_filled(pos2(x, y), 3.2, Color32::WHITE);
                        }
                    }
                }
            });
        }
        self.ui_sky_card(ui, &w);
    }

    /// Под погодой: фаза Луны и дуга солнца от восхода к закату — считается на месте, без сети.
    fn ui_sky_card(&self, ui: &mut egui::Ui, w: &weather::Now) {
        use chrono::Timelike;
        ui.add_space(8.0);
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
        let p = ui.painter().clone();
        glass_chip(&p, card, R_CARD, 0.45);
        // время города (восход и закат даны в его поясе)
        let city = chrono::Utc::now().naive_utc() + chrono::Duration::seconds(w.utc_offset as i64);
        let date = if test_mode() {
            std::env::var("OSTROVOK_MOON_DATE").ok().and_then(|s| chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok()).unwrap_or(city.date())
        } else {
            city.date()
        };
        // ── Луна
        let (illum, name, waxing, to_full) = moon_phase(moon_age(date));
        let mc = pos2(card.left() + 36.0, card.center().y);
        moon_disc(&p, mc, 19.0, illum, waxing);
        p.text(pos2(card.left() + 68.0, card.top() + 15.0), Align2::LEFT_TOP, name, semi(13.0), fg());
        let sub = match to_full {
            0 => format!("освещена {:.0}% · сегодня полнолуние", illum * 100.0),
            // фаза уже называется «Полнолуние» — не повторяем слово: «следующее через 29 дней»
            n => format!(
                "освещена {:.0}% · {} через {}",
                illum * 100.0,
                if name.to_lowercase().contains("полнолуние") { "следующее" } else { "полнолуние" },
                count_ru(n as usize, ["день", "дня", "дней"])
            ),
        };
        p.text(pos2(card.left() + 68.0, card.top() + 35.0), Align2::LEFT_TOP, fit_text(&p, &sub, FontId::proportional(11.5), (card.width() * 0.5 - 76.0).max(60.0)), FontId::proportional(11.5), dim());
        // ── солнце: дуга от восхода к закату и точка «сейчас»
        let hm = |s: &str| s.split_once(':').and_then(|(h, m)| Some(h.trim().parse::<f32>().ok()? + m.trim().parse::<f32>().ok()? / 60.0));
        let (Some(rise), Some(set)) = (hm(&w.sunrise), hm(&w.sunset)) else {
            // полярный день или ночь: времени восхода/заката нет
            p.text(pos2(card.right() - 18.0, card.center().y), Align2::RIGHT_CENTER, fit_text(&p, "полярный день / ночь", FontId::proportional(11.5), card.width() * 0.44), FontId::proportional(11.5), dim());
            return;
        };
        let arc = Rect::from_min_max(pos2(card.center().x + 40.0, card.top() + 12.0), pos2(card.right() - 20.0, card.bottom() - 18.0));
        let base = arc.bottom();
        let pt = |f: f32| pos2(arc.left() + arc.width() * f, base - arc.height() * (std::f32::consts::PI * f).sin());
        let mut line = Vec::new();
        for i in 0..=40 {
            line.push(pt(i as f32 / 40.0));
        }
        p.line_segment([pos2(arc.left() - 8.0, base), pos2(arc.right() + 8.0, base)], Stroke::new(1.0_f32, rgba(255, 255, 255, 30)));
        p.add(egui::Shape::dashed_line(&line, Stroke::new(1.2_f32, rgba(255, 210, 120, 110)), 4.0, 3.0));
        let now_h = city.hour() as f32 + city.minute() as f32 / 60.0;
        let f = (now_h - rise) / (set - rise).max(0.1);
        if (0.0..=1.0).contains(&f) {
            let sun = pt(f);
            p.circle_filled(sun, 9.0, rgba(255, 200, 90, 50));
            p.circle_filled(sun, 5.0, Color32::from_rgb(255, 204, 92));
        }
        p.text(pos2(arc.left(), base + 9.0), Align2::CENTER_CENTER, &w.sunrise, FontId::proportional(10.5), dim());
        p.text(pos2(arc.right(), base + 9.0), Align2::CENTER_CENTER, &w.sunset, FontId::proportional(10.5), dim());
        let len = day_length(rise, set);
        p.text(pos2(arc.center().x, base + 9.0), Align2::CENTER_CENTER, format!("день {} ч {} мин", len / 60, len % 60), FontId::proportional(11.0), fg());
    }

    /// Записи → Буфер: история скопированного; для ссылок, цветов, примеров и путей — готовое действие.
    fn ui_clip(&mut self, ui: &mut egui::Ui) {
        if self.clips.is_empty() && self.cfg.pins.is_empty() && self.clip_imgs.is_empty() {
            empty_state(ui, "\u{E77F}", "Буфер пуст", "Скопируйте текст или снимок — он появится здесь, а остров подскажет, что с ним сделать");
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let clear_w = 84.0;
            let w = (ui.available_width() - clear_w - 8.0).max(120.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.clip_query)
                    .margin(egui::Margin::symmetric(10.0, 7.0))
                    .hint_text(RichText::new("Поиск по буферу").color(dim()))
                    .desired_width(w),
            );
            if ui_action_btn(ui, ui.id().with("clip-clear"), "Очистить", clear_w, 30.0, true, true)
                .on_hover_text("Убрать историю и снимки. Закреплённые записи останутся")
                .clicked()
            {
                self.clips.clear();
                self.clip_imgs.clear();
            }
        });
        // ── быстрые преобразования последней текстовой записи: результат сразу в буфер
        // считаются каждый кадр, поэтому для огромных записей полосу не показываем
        if let Some(last) = self.clips.first().or(self.cfg.pins.first()).filter(|t| t.len() <= 20_000).cloned() {
            ui.add_space(6.0);
            let mut done = None;
            egui::Frame::none()
                .fill(rgba(255, 255, 255, 7))
                .stroke(Stroke::new(1.0_f32, rgba(255, 255, 255, 16)))
                .rounding(Rounding::same(12.0))
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.label(RichText::new("\u{E8AC}").size(11.5).color(accent()));
                        ui.label(RichText::new("ПОСЛЕДНЕЕ").font(semi(9.5)).color(rgba(244, 246, 250, 120)));
                        for (k, (tx, name, tip)) in ClipTx::ALL.into_iter().enumerate() {
                            let out = clip_transform(tx, &last);
                            let same = out == last;
                            let sample: String = out.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
                            let bw = ui.painter().layout_no_wrap(name.to_string(), semi(11.0), fg()).size().x + 18.0;
                            let resp = ui_action_btn(ui, ui.id().with(("clip-tx", k)), name, bw, 22.0, !same, false);
                            if resp.on_hover_text(format!("{tip}\n→ {sample}")).on_disabled_hover_text("Текст от этого не изменится").clicked() {
                                done = Some((out, name));
                            }
                        }
                    });
                });
            if let Some((out, name)) = done {
                self.set_clipboard(&out);
                self.notify(&format!("«{name}» — готово, скопировано"));
            }
        }
        // ── снимки: полоса миниатюр. Щелчок — снова в буфер, правый щелчок — текст с картинки
        if !self.clip_imgs.is_empty() {
            ui.add_space(6.0);
            let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
            let (mut put, mut ocr, mut drop) = (None, None, None);
            let mut x = strip.left();
            for (i, im) in self.clip_imgs.iter().enumerate() {
                let sz = thumb_size(im.w, im.h, 54.0);
                if x + sz.x > strip.right() {
                    break;
                }
                let r = Rect::from_min_size(pos2(x, strip.top() + 2.0), sz);
                let resp = ui.interact(r, ui.id().with(("clip-img", im.hash)), Sense::click()).on_hover_text("Щелчок — снова в буфер · правый щелчок — текст с картинки");
                let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
                let p = ui.painter();
                rounded_image(p, &im.tex, r, 9.0);
                p.rect_stroke(r.expand(1.5 * hov), Rounding::same(10.0), Stroke::new(1.0 + 1.0 * hov, mix(rgba(255, 255, 255, 40), accent(), hov)));
                if hov > 0.0 {
                    // размер снимка и крестик
                    let label = format!("{}×{}", im.w, im.h);
                    let lr = Rect::from_min_size(pos2(r.left() + 4.0, r.bottom() - 17.0), vec2(r.width() - 8.0, 14.0));
                    p.rect_filled(lr, Rounding::same(5.0), rgba(10, 10, 18, (170.0 * hov) as u8));
                    p.text(lr.center(), Align2::CENTER_CENTER, label, FontId::proportional(10.0), fg().gamma_multiply(hov));
                    let xr = Rect::from_center_size(pos2(r.right() - 9.0, r.top() + 9.0), vec2(16.0, 16.0));
                    let xb = ui.interact(xr, ui.id().with(("clip-img-x", im.hash)), Sense::click());
                    p.circle_filled(xr.center(), 8.0, rgba(10, 10, 18, (200.0 * hov) as u8));
                    p.text(xr.center(), Align2::CENTER_CENTER, "\u{E711}", FontId::proportional(8.0), fg().gamma_multiply(hov));
                    if xb.clicked() {
                        drop = Some(i);
                    }
                }
                if drop != Some(i) {
                    if resp.clicked() {
                        put = Some(i);
                    } else if resp.secondary_clicked() {
                        ocr = Some(i);
                    }
                }
                x += sz.x + 8.0;
            }
            if let Some(i) = drop {
                self.clip_imgs.remove(i);
            } else if let Some(i) = put {
                let im = &self.clip_imgs[i];
                let data = arboard::ImageData { width: im.w, height: im.h, bytes: std::borrow::Cow::Owned(im.px.clone()) };
                // свою запись в буфер не принимаем за новый снимок
                self.clip_skip = true;
                let ok = self.clipboard.as_mut().is_some_and(|cb| cb.set_image(data).is_ok());
                self.notify(if ok { "Снимок снова в буфере" } else { "Не удалось положить снимок в буфер" });
            } else if let Some(i) = ocr {
                // в своём потоке, как в карточке снимка: распознавание идёт секунды, и остров замирал
                let (w, h, px) = { let im = &self.clip_imgs[i]; (im.w, im.h, im.px.clone()) };
                self.notify("Распознаю текст…");
                let (tx, ctx) = (self.tx.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let res = sys::ocr(w, h, &px).and_then(|text| {
                        if text.trim().is_empty() {
                            return Err("Текст на картинке не найден".to_string());
                        }
                        let n = text.chars().count();
                        arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text)).map_err(|e| e.to_string())?;
                        Ok(n)
                    });
                    let _ = tx.send(Msg::Note(match res {
                        Ok(n) => format!("Текст с картинки скопирован: {n} симв."),
                        Err(e) => e,
                    }));
                    ctx.request_repaint();
                });
            }
        }
        let q = self.clip_query.trim().to_lowercase();
        // сначала закреплённые, потом история без повторов
        let rows: Vec<(bool, String)> = self
            .cfg
            .pins
            .iter()
            .map(|c| (true, c.clone()))
            .chain(self.clips.iter().filter(|c| !self.cfg.pins.contains(c)).map(|c| (false, c.clone())))
            .filter(|(_, c)| q.is_empty() || c.to_lowercase().contains(&q))
            .collect();
        let (mut pick, mut act, mut pin) = (None, None, None);
        ui.add_space(6.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if rows.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| ui.label(RichText::new("Ничего не найдено").color(dim())));
            }
            for (i, (pinned, c)) in rows.iter().enumerate() {
                // из кэша: smart_hint проверяет пути на диске, а путь на отключённый сетевой диск
                // подвешивал страницу на каждой перерисовке
                let hint = cached_hint(&mut self.hint_cache, c);
                let preview: String = c.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(110).collect();
                let (r, resp) = ui.allocate_exact_size(vec2((ui.available_width() - 6.0).max(100.0), 34.0), Sense::click());
                let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                glass_chip(ui.painter(), r, R_CTRL, 0.4 + 0.5 * hov);
                let (glyph, color) = match &hint {
                    Some(h) => (h.glyph, Color32::from_rgb(h.color[0], h.color[1], h.color[2])),
                    None => ("\u{E8C8}", dim()),
                };
                ui.painter().text(pos2(r.left() + 20.0, r.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), color);
                // справа: булавка и, если остров узнал содержимое, действие
                let pr = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(28.0, 26.0));
                let pb = ui.interact(pr, ui.id().with(("clip-pin", i)), Sense::click()).on_hover_text(if *pinned { "Открепить" } else { "Закрепить: запись останется после перезапуска" });
                let ph = ui.ctx().animate_bool_with_time(pb.id.with("hov"), pb.hovered(), 0.10);
                if *pinned || ph > 0.0 {
                    glass_chip(ui.painter(), pr, R_CTRL, 0.5 + 0.6 * ph);
                }
                ui.painter().text(pr.center(), Align2::CENTER_CENTER, if *pinned { "\u{E840}" } else { "\u{E718}" }, FontId::proportional(12.5), if *pinned { accent() } else if hov > 0.0 || ph > 0.0 { fg() } else { mix(dim(), BG, 0.45) });
                let act_w = if hint.is_some() { 158.0 } else { 0.0 };
                let text_right = r.right() - 40.0 - if hint.is_some() { act_w + 6.0 } else { 0.0 };
                ui.painter()
                    .with_clip_rect(Rect::from_min_max(pos2(r.left() + 38.0, r.top()), pos2(text_right, r.bottom())))
                    .text(pos2(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, preview, FontId::proportional(13.0), fg());
                let mut used = false;
                if pb.clicked() {
                    pin = Some((c.clone(), !*pinned));
                    used = true;
                }
                if let Some(h) = hint {
                    let br = Rect::from_min_max(pos2(r.right() - 40.0 - act_w, r.top() + 4.0), pos2(r.right() - 40.0, r.bottom() - 4.0));
                    let b = ui.interact(br, ui.id().with(("clip-act", i)), Sense::click());
                    let bh = ui.ctx().animate_bool_with_time(b.id.with("hov"), b.hovered(), 0.10);
                    glass_chip(ui.painter(), br, R_CTRL, 0.6 + 0.6 * bh);
                    ui.painter().with_clip_rect(br).text(br.center(), Align2::CENTER_CENTER, &h.label, semi(12.0), accent());
                    if b.clicked() {
                        act = Some(h.act);
                        used = true;
                    }
                }
                if !used && resp.clicked() {
                    pick = Some(c.clone());
                }
            }
        });
        if let Some((text, on)) = pin {
            self.cfg.pins.retain(|p| p != &text);
            if on {
                self.cfg.pins.insert(0, text);
                self.cfg.pins.truncate(20);
            } else if !self.clips.contains(&text) {
                // открепили — запись возвращается в обычную историю
                self.clips.insert(0, text);
            }
            self.cfg.save();
        } else if let Some(a) = act {
            self.do_hint(a);
        } else if let Some(text) = pick {
            self.set_clipboard(&text);
            self.notify("Скопировано в буфер");
        }
    }

    /// Кладёт картинку в историю буфера: повтор переезжает в начало, храним не больше восьми.
    fn push_clip_img(&mut self, ctx: &egui::Context, w: usize, h: usize, px: Vec<u8>) {
        let hash = img_hash(&px);
        if let Some(i) = self.clip_imgs.iter().position(|c| c.hash == hash) {
            let it = self.clip_imgs.remove(i);
            self.clip_imgs.insert(0, it);
            return;
        }
        let Some((tw, th_h)) = clip_thumb_size(w, h) else { return };
        let Some(full) = image::RgbaImage::from_raw(w as u32, h as u32, px.clone()) else { return };
        let th = image::imageops::thumbnail(&full, tw, th_h);
        let tex = ctx.load_texture(format!("clip{hash:x}"), egui::ColorImage::from_rgba_unmultiplied([th.width() as usize, th.height() as usize], th.as_raw()), egui::TextureOptions::LINEAR);
        self.clip_imgs.insert(0, ClipImg { w, h, px, hash, tex });
        self.clip_imgs.truncate(8);
    }

    fn push_inbox(&mut self, n: live::Notice, color: [u8; 3]) {
        self.inbox.insert(0, InboxItem { app: n.app, title: n.title, body: n.body, color, at: chrono::Local::now() });
        self.inbox.truncate(50);
        self.inbox_unread = (self.inbox_unread + 1).min(self.inbox.len());
    }

    /// Записи → Уведомления: что пришло в мессенджеры, пока вы были заняты.
    fn ui_inbox(&mut self, ui: &mut egui::Ui) {
        self.inbox_unread = 0;
        if self.inbox.is_empty() {
            let hint = if self.cfg.mirror {
                "Здесь соберутся сообщения из Telegram, Discord и других мессенджеров"
            } else {
                "Включите «Уведомления мессенджеров» в настройках, и они будут собираться здесь"
            };
            empty_state(ui, "\u{EA8F}", "Новых сообщений нет", hint);
            return;
        }
        // сводка: сколько и откуда; фишки мессенджеров — фильтр
        let by_app = inbox_apps(&self.inbox);
        if self.inbox_filter.as_ref().is_some_and(|f| !by_app.iter().any(|a| &a.0 == f)) {
            self.inbox_filter = None; // сообщений этого мессенджера не осталось
        }
        let visible = inbox_visible(&self.inbox, self.inbox_filter.as_deref());
        let (mut clear, mut toggle) = (false, None);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add_space(2.0);
            let clear_w = 84.0;
            let count_lbl = count_ru(visible.len(), ["сообщение", "сообщения", "сообщений"]);
            let count_w = ui.painter().layout_no_wrap(count_lbl.clone(), semi(14.0), fg()).size().x;
            ui.label(RichText::new(count_lbl).font(semi(14.0)));
            let mut used = count_w + 18.0;
            let max_chips_w = (ui.available_width() - clear_w - 18.0).max(0.0);
            for (k, (app, n, c)) in by_app.iter().take(4).enumerate() {
                let color = Color32::from_rgb(c[0], c[1], c[2]);
                let on = self.inbox_filter.as_deref() == Some(app.as_str());
                let label = format!("{app} {n}");
                let tw = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(12.0), fg()).size().x;
                let cw = tw + 28.0;
                if used + cw > max_chips_w && k > 0 {
                    break;
                }
                used += cw + 6.0;
                let (r, resp) = ui.allocate_exact_size(vec2(cw.min(max_chips_w.max(60.0)), 24.0), Sense::click());
                let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                let t = ui.ctx().animate_bool_with_time(ui.id().with(("inbox-chip", k, app.as_str())), on, 0.15);
                let p = ui.painter();
                // активная фишка заливается цветом мессенджера
                p.rect_filled(r, Rounding::same(12.0), mix(rgba(255, 255, 255, (10.0 + 14.0 * hov) as u8), color.gamma_multiply(0.35), t));
                p.rect_stroke(r, Rounding::same(12.0), Stroke::new(1.0_f32, mix(rgba(255, 255, 255, 22), color, t)));
                p.circle_filled(pos2(r.left() + 12.0, r.center().y), 3.5, color);
                p.with_clip_rect(r.shrink2(vec2(4.0, 0.0))).text(pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(12.0), mix(dim(), fg(), t.max(hov)));
                let tip = if on { "Показать все сообщения".to_string() } else { format!("Только {app}") };
                if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    toggle = Some(if on { None } else { Some(app.clone()) });
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let tip = if self.inbox_filter.is_some() { "Убрать показанные сообщения этого мессенджера" } else { "Убрать все сообщения из списка" };
                if ui_action_btn(ui, ui.id().with("inbox-clear"), "Очистить", clear_w, 26.0, true, true).on_hover_text(tip).clicked() {
                    clear = true;
                }
            });
        });
        if let Some(f) = toggle {
            self.inbox_filter = f;
        }
        ui.add_space(4.0);
        let now = chrono::Local::now();
        let mut pick: Option<usize> = None;
        let mut drop: Option<usize> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for &i in &visible {
                let it = &self.inbox[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, 50.0), Sense::click());
                let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                let p = ui.painter();
                glass_chip(p, r, R_ROW, 0.4 + 0.5 * hov);
                // цветная полоска слева — по мессенджеру
                let c = Color32::from_rgb(it.color[0], it.color[1], it.color[2]);
                let letter: String = it.title.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "·".into());
                let top = [it.color[0].saturating_add(40), it.color[1].saturating_add(40), it.color[2].saturating_add(40)];
                icon_disc(p, pos2(r.left() + 27.0, r.center().y), 16.0, top, it.color, &letter, 14.0);
                let x = r.left() + 54.0;
                let when = ago_ru((now - it.at).num_minutes(), &it.at.format("%H:%M").to_string());
                let when_w = p.layout_no_wrap(when.clone(), FontId::proportional(11.5), dim()).size().x;
                let close = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(26.0, 26.0));
                let right = r.right() - 14.0 - if hov > 0.0 { 30.0 } else { 0.0 };
                let clip = p.with_clip_rect(Rect::from_min_max(pos2(x, r.top()), pos2(right - when_w - 10.0, r.bottom())));
                let head = clip.text(pos2(x, r.top() + 9.0), Align2::LEFT_TOP, &it.title, semi(13.0), fg());
                clip.text(pos2(head.right() + 8.0, r.top() + 10.5), Align2::LEFT_TOP, &it.app, FontId::proportional(11.0), mix(c, dim(), 0.35));
                let body: String = it.body.split_whitespace().collect::<Vec<_>>().join(" ");
                let body = if body.is_empty() { "без текста".to_string() } else { body };
                p.with_clip_rect(Rect::from_min_max(pos2(x, r.top()), pos2(right, r.bottom())))
                    .text(pos2(x, r.top() + 28.0), Align2::LEFT_TOP, body, FontId::proportional(12.5), dim());
                p.text(pos2(right, r.top() + 10.0), Align2::RIGHT_TOP, when, FontId::proportional(11.5), mix(dim(), BG, 0.25));
                let mut used = false;
                if hov > 0.0 {
                    let b = ui.interact(close, ui.id().with(("inbox-x", i)), Sense::click()).on_hover_text("Убрать");
                    let bh = ui.ctx().animate_bool_with_time(b.id.with("hov"), b.hovered(), 0.10);
                    glass_chip(ui.painter(), close, R_CTRL, (0.3 + 0.7 * bh) * hov);
                    ui.painter().text(close.center(), Align2::CENTER_CENTER, "\u{E711}", FontId::proportional(10.5), mix(dim(), fg(), bh).gamma_multiply(hov));
                    if b.clicked() {
                        drop = Some(i);
                        used = true;
                    }
                }
                if !used && resp.on_hover_text("Щелчок копирует текст сообщения").clicked() {
                    pick = Some(i);
                }
            }
        });
        if clear {
            // при фильтре убираем только показанные; фильтр сам сбросится в следующем кадре
            match self.inbox_filter.take() {
                Some(f) => self.inbox.retain(|it| it.app != f),
                None => self.inbox.clear(),
            }
        } else if let Some(i) = drop {
            self.inbox.remove(i);
        } else if let Some(i) = pick {
            let text = if self.inbox[i].body.is_empty() { self.inbox[i].title.clone() } else { self.inbox[i].body.clone() };
            self.set_clipboard(&text);
            self.notify("Текст сообщения скопирован");
        }
    }

    /// Пишет снимок в PNG в фоновом потоке; карточка покажется, когда файл готов (Msg::ShotSaved).
    fn save_shot_bg(&mut self, ctx: &egui::Context, w: usize, h: usize, px: Vec<u8>) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = sys::save_png(w, h, &px);
            let _ = tx.send(Msg::ShotSaved(w, h, px, res));
            ctx.request_repaint();
        });
    }

    /// Показывает карточку снимка: миниатюра и что с ним можно сделать.
    fn show_shot(&mut self, ctx: &egui::Context, w: usize, h: usize, px: Vec<u8>, path: String) {
        // пустой снимок 0×N: миниатюра из него не строится, а деление на 0 даёт бесконечность
        if w == 0 || h == 0 {
            return;
        }
        // миниатюра — не больше 640 точек по длинной стороне
        let k = (640.0 / w.max(h) as f32).min(1.0);
        let (tw, th) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, px.clone()) else { return };
        let small = image::imageops::thumbnail(&img, tw, th);
        let tex = ctx.load_texture("shot-card", egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], small.as_raw()), Default::default());
        self.shot_card = Some(ShotCard { path, tex, size: (w, h), rgba: Arc::new(px), until: Instant::now() + Duration::from_secs(8), earlier: Vec::new() });
        self.shot_marks.clear();
        self.shot_drag = None;
        self.mode = Mode::Panel;
        self.tab = Tab::Shot;
        self.sticky = true;
    }

    /// Карточка снимка экрана.
    fn ui_shot(&mut self, ui: &mut egui::Ui) {
        let Some(card) = &self.shot_card else {
            empty_state(ui, "\u{E722}", "Снимков пока нет", "Сделайте снимок экрана — здесь появятся действия с ним");
            return;
        };
        let (path, size, tex, rgba) = (card.path.clone(), card.size, card.tex.clone(), card.rgba.clone());
        let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 196.0), Sense::hover());
        // слева миниатюра: вписана в рамку с сохранением пропорций
        let frame = Rect::from_min_size(row.min, vec2(330.0, row.height()));
        let p = ui.painter().clone();
        glass_chip(&p, frame, R_CARD, 0.4);
        let inner = frame.shrink(8.0);
        let k = (inner.width() / size.0 as f32).min(inner.height() / size.1 as f32);
        let img = Rect::from_center_size(inner.center(), vec2(size.0 as f32 * k, size.1 as f32 * k));
        rounded_image(&p, &tex, img, 9.0);

        // разметка: протянуть мышью по миниатюре — красная рамка вокруг важного
        const MARK: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x4D);
        let draw = ui.interact(img, ui.id().with("shot-mark"), Sense::drag()).on_hover_cursor(egui::CursorIcon::Crosshair);
        if draw.drag_started() {
            self.shot_drag = draw.interact_pointer_pos();
        }
        let to_view = |m: &[u32; 4]| {
            let (sx, sy) = (img.width() / size.0 as f32, img.height() / size.1 as f32);
            Rect::from_min_max(pos2(img.left() + m[0] as f32 * sx, img.top() + m[1] as f32 * sy), pos2(img.left() + m[2] as f32 * sx, img.top() + m[3] as f32 * sy))
        };
        let clip = p.with_clip_rect(img);
        for m in &self.shot_marks {
            clip.rect_stroke(to_view(m), Rounding::same(2.0), Stroke::new(2.0_f32, MARK));
        }
        if let (Some(a), Some(b)) = (self.shot_drag, ui.ctx().pointer_latest_pos()) {
            if let Some(m) = view_to_image(a, b, img, size) {
                let r = to_view(&m);
                clip.rect_filled(r, Rounding::same(2.0), MARK.gamma_multiply(0.12));
                clip.rect_stroke(r, Rounding::same(2.0), Stroke::new(2.0_f32, MARK));
            }
            if draw.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                if let Some(m) = view_to_image(a, b, img, size) {
                    self.shot_marks.push(m);
                }
                self.shot_drag = None;
            }
        }
        if self.shot_marks.is_empty() && draw.hovered() && self.shot_drag.is_none() {
            let tip = Rect::from_center_size(pos2(img.center().x, img.bottom() - 14.0), vec2(176.0, 20.0));
            p.rect_filled(tip, Rounding::same(10.0), Color32::from_rgba_unmultiplied(10, 10, 18, 190));
            p.text(tip.center(), Align2::CENTER_CENTER, "Протяните, чтобы обвести", FontId::proportional(11.5), fg());
        }

        let x = frame.right() + 18.0;
        p.text(pos2(x, row.top() + 4.0), Align2::LEFT_TOP, "Снимок сохранён", semi(17.0), fg());
        p.with_clip_rect(Rect::from_min_max(pos2(x, row.top()), row.max))
            .text(pos2(x, row.top() + 30.0), Align2::LEFT_TOP, format!("{} × {} · уже в буфере обмена", size.0, size.1), FontId::proportional(12.5), dim());
        p.with_clip_rect(Rect::from_min_max(pos2(x, row.top()), row.max))
            .text(pos2(x, row.top() + 48.0), Align2::LEFT_TOP, &name, FontId::proportional(12.0), mix(dim(), BG, 0.25));
        let mut act = None;
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(x, row.top() + 74.0), row.max)));
        let marked = !self.shot_marks.is_empty();
        side.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if marked {
                let n = self.shot_marks.len();
                let lbl = format!("Применить ({n})");
                let bw = ui.painter().layout_no_wrap(lbl.clone(), semi(11.5), fg()).size().x + 24.0;
                if ui_primary_btn(ui, ui.id().with("shot-apply"), &lbl, bw, 30.0)
                    .on_hover_text("Нарисовать рамки на снимке, сохранить файл и снова положить в буфер")
                    .clicked()
                {
                    act = Some("apply");
                }
                if ui_action_btn(ui, ui.id().with("shot-undo"), "Отменить", 84.0, 30.0, true, false)
                    .on_hover_text("Убрать последнюю рамку")
                    .clicked()
                {
                    act = Some("undo");
                }
            }
            for (id, label, tip, primary, danger) in [
                ("text", "Скопировать текст", "Распознать текст на снимке и положить его в буфер обмена", !marked, false),
                ("open", "Открыть", "Открыть снимок в программе просмотра", false, false),
                ("folder", "Показать в папке", "Открыть папку со снимком", false, false),
                ("delete", "Удалить", "Удалить файл снимка", false, true),
            ] {
                let bw = ui.painter().layout_no_wrap(label.to_string(), semi(11.5), fg()).size().x + 24.0;
                let resp = if primary {
                    ui_primary_btn(ui, ui.id().with(("shot-b", id)), label, bw, 30.0)
                } else {
                    ui_action_btn(ui, ui.id().with(("shot-b", id)), label, bw, 30.0, true, danger)
                };
                if resp.on_hover_text(tip).clicked() {
                    act = Some(id);
                }
            }
        });
        // пока курсор над карточкой, она не сворачивается
        if ui.rect_contains_pointer(ui.max_rect()) {
            if let Some(c) = &mut self.shot_card {
                c.until = Instant::now() + Duration::from_secs(8);
            }
        }
        match act {
            Some("undo") => {
                self.shot_marks.pop();
            }
            Some("apply") => {
                // толщина рамки — от размера снимка, чтобы на 4K она не терялась
                let t = (size.0.max(size.1) / 400).max(3);
                let mut px = (*rgba).clone();
                for m in &self.shot_marks {
                    draw_frame_rgba(&mut px, size.0, size.1, *m, t, [MARK.r(), MARK.g(), MARK.b()]);
                }
                // исходник не трогаем: размеченное — отдельным файлом рядом. Проверочный запуск ничего не пишет на диск
                let out = marked_path(&path, |p| p.exists());
                let saved = !test_mode() && save_png_atomic(&out, &px, size.0, size.1).is_ok();
                self.clip_skip = true;
                let data = arboard::ImageData { width: size.0, height: size.1, bytes: std::borrow::Cow::Borrowed(&px) };
                let copied = self.clipboard.as_mut().is_some_and(|cb| cb.set_image(data).is_ok());
                // карточка дальше работает с новым файлом; не сохранился — остаётся прежний путь
                let shown = if saved { out.to_string_lossy().to_string() } else { path.clone() };
                // исходник помним: «Удалить» на новой карточке должен стереть оба файла
                let mut earlier = self.shot_card.as_ref().map(|c| c.earlier.clone()).unwrap_or_default();
                if saved {
                    earlier.push(path);
                }
                self.show_shot(ui.ctx(), size.0, size.1, px, shown);
                if let Some(c) = self.shot_card.as_mut() {
                    c.earlier = earlier;
                }
                self.notify(match (saved, copied) {
                    (true, true) => "Разметка сохранена и в буфере",
                    (true, false) => "Разметка сохранена, в буфер не вышло",
                    (false, true) => "Разметка в буфере, файл сохранить не вышло",
                    (false, false) => "Не удалось сохранить разметку",
                });
            }
            Some("text") => {
                self.notify("Распознаю текст…");
                let (tx, ctx) = (self.tx.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let res = sys::ocr(size.0, size.1, &rgba).and_then(|text| {
                        if text.trim().is_empty() {
                            return Err("На снимке текста не найдено".to_string());
                        }
                        let n = text.chars().count();
                        arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text)).map_err(|e| e.to_string())?;
                        Ok(n)
                    });
                    let _ = tx.send(Msg::Note(match res {
                        Ok(n) => format!("Текст скопирован: {n} симв."),
                        Err(e) => e,
                    }));
                    ctx.request_repaint();
                });
            }
            Some("open") => {
                sys::open(&path);
                self.mode = Mode::Pill;
            }
            Some("folder") => {
                let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{path}")).spawn();
                self.mode = Mode::Pill;
            }
            Some("delete") => {
                let mut files = self.shot_card.as_ref().map(|c| c.earlier.clone()).unwrap_or_default();
                files.push(path);
                let gone: Vec<String> = files.iter().filter(|f| test_mode() || std::fs::remove_file(f).is_ok()).cloned().collect();
                self.shot_card = None;
                self.mode = Mode::Pill;
                self.notify(if gone.is_empty() {
                    "Снимок не удалось удалить — файл занят"
                } else if gone.len() < files.len() {
                    "Удалено не всё: часть файлов занята"
                } else if files.len() > 1 {
                    "Снимок и размеченные копии удалены"
                } else {
                    "Снимок удалён"
                });
            }
            _ => {}
        }
    }

    /// Выполняет подсказанное действие: открыть ссылку или папку, либо положить результат в буфер.
    fn do_hint(&mut self, act: HintAct) {
        match act {
            HintAct::Open(target) => {
                sys::open(&target);
                self.mode = Mode::Pill;
            }
            HintAct::Copy(text) => {
                self.set_clipboard(&text);
                self.notify("Скопировано в буфер");
            }
        }
        self.hint_until = Instant::now();
    }

    /// Настройки: сбалансированная двухколоночная сетка из сгруппированных карточек с единым подвалом.
    fn ui_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut check_update = false;
        let head = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(2.0);
            ui.label(RichText::new(text.to_uppercase()).font(semi(10.0)).color(rgba(244, 246, 250, 118)));
            ui.add_space(5.0);
        };
        let group = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Frame::none()
                .fill(rgba(255, 255, 255, 8))
                .stroke(Stroke::new(1.0_f32, rgba(255, 255, 255, 18)))
                .rounding(Rounding::same(14.0))
                .inner_margin(egui::Margin::symmetric(14.0, 4.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    add(ui);
                });
        };
        let accordion = ui_accordion;
        let div = ui_divider;
        let action_btn = ui_action_btn;
        let primary_btn = ui_primary_btn;
        let in_season = {
            use chrono::Datelike;
            let d = chrono::Local::now();
            winter::season(d.month(), d.day()) || (test_mode() && std::env::var_os("OSTROVOK_WINTER").is_some())
        };
        let state = self.upd.lock().unwrap().clone();
        let total_w = ui.available_width();
        let gap = 12.0;
        let col_w = ((total_w - gap) * 0.5).floor();
        let col_top = ui.cursor().min;

        // ── ЛЕВАЯ КОЛОНКА: Внешний вид, Зима, Установка
        let left_y;
        {
            let rect = Rect::from_min_size(pos2(col_top.x, col_top.y), vec2(col_w, 1160.0));
            let mut l = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            let ui = &mut l;
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            head(ui, "Внешний вид");
            group(ui, &mut |ui| {
                // Тема: заголовок и спокойная подпись справа (без лишней капсулы), 9 чистых свотчей снизу
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
                let cur = THEME.load(Ordering::Relaxed);
                let mut hovered: Option<usize> = std::env::var("OSTROVOK_THEMEHOVER").ok().filter(|_| test_mode()).and_then(|v| v.parse().ok());
                ui.painter().text(pos2(r.left(), r.top() + 14.0), Align2::LEFT_CENTER, "Тема", semi(12.5), fg());
                let row_y = r.bottom() - 16.0;
                let count = THEMES.len() as f32;
                let span_w = (r.width() - 24.0).max(160.0);
                let step = span_w / (count - 1.0).max(1.0);
                let start_x = r.left() + 12.0;
                for (i, t) in THEMES.iter().enumerate() {
                    let cx = start_x + i as f32 * step;
                    let dr = Rect::from_center_size(pos2(cx, row_y), vec2(22.0, 24.0));
                    let resp = ui.interact(dr, ui.id().with(("th", i)), Sense::click()).on_hover_text(t.name);
                    if resp.hovered() {
                        hovered = Some(i);
                    }
                    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                    let sel = ui.ctx().animate_bool_with_time(resp.id.with("sel"), i == cur, 0.14);
                    let col = Color32::from_rgb(t.accent[0], t.accent[1], t.accent[2]);
                    let [gr, gg, gb] = glass_shade(t.glass);
                    ui.painter().circle_filled(dr.center(), 8.0 + 0.9 * hov, Color32::from_rgb(gr, gg, gb));
                    ui.painter().circle_filled(dr.center(), 5.4 + 0.7 * hov, col);
                    if sel > 0.01 {
                        ui.painter().circle_stroke(dr.center(), 10.0, Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), (sel * 235.0) as u8)));
                    }
                    if resp.clicked() {
                        THEME.store(i, Ordering::Relaxed);
                        self.cfg.theme = i as u8;
                        self.cfg.save();
                    }
                }
                let idx = theme_preview_idx(hovered, cur);
                let t = &THEMES[idx];
                ui.painter().text(pos2(r.right(), r.top() + 14.0), Align2::RIGHT_CENTER, t.name, semi(11.0), dim());

                div(ui);

                // Питомец: живая сетка 2×4 с настоящими персонажами вместо текста
                let names = ["Глазки", "Робот", "Кот", "Призрак", "Слайм", "Лисёнок", "Панда", "Совушка"];
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
                ui.painter().text(pos2(r.left(), r.top() + 14.0), Align2::LEFT_CENTER, "Питомец", semi(12.5), fg());
                let sel_name = names.get(self.cfg.character as usize).copied().unwrap_or("Глазки");
                ui.painter().text(pos2(r.right(), r.top() + 14.0), Align2::RIGHT_CENTER, sel_name, semi(11.0), dim());
                let grid = Rect::from_min_max(pos2(r.left(), r.top() + 26.0), pos2(r.right(), r.bottom() - 6.0));
                let cols = 4usize;
                let rows = 2usize;
                let g_gap = 6.0;
                let cw = (grid.width() - g_gap * (cols as f32 - 1.0)) / cols as f32;
                let ch = (grid.height() - g_gap * (rows as f32 - 1.0)) / rows as f32;
                let pet_t = ui.input(|i| i.time) as f32;
                for (i, name) in names.into_iter().enumerate() {
                    let row = i / cols;
                    let col = i % cols;
                    let br = Rect::from_min_size(pos2(grid.left() + col as f32 * (cw + g_gap), grid.top() + row as f32 * (ch + g_gap)), vec2(cw, ch));
                    let on = self.cfg.character == i as u8;
                    let resp = ui.interact(br, ui.id().with(("char", i)), Sense::click()).on_hover_text(name);
                    let sel = ui.ctx().animate_bool_with_time(resp.id.with("sel"), on, 0.14);
                    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                    let a = accent();
                    let p = ui.painter();
                    p.rect_filled(br, Rounding::same(9.0), rgba(255, 255, 255, (7.0 + 9.0 * hov + 14.0 * sel) as u8));
                    if sel > 0.01 {
                        p.rect_stroke(br, Rounding::same(9.0), Stroke::new(1.2_f32, rgba(a.r(), a.g(), a.b(), (180.0 * sel) as u8)));
                    } else if hov > 0.01 {
                        p.rect_stroke(br, Rounding::same(9.0), Stroke::new(1.0_f32, rgba(255, 255, 255, (30.0 * hov) as u8)));
                    }
                    let emo = if on { Emotion::Happy } else { Emotion::Normal };
                    draw_pet(p, br.center().x, br.center().y + 1.0, i as u8, pet_t + i as f32 * 0.6, emo, Vec2::ZERO, 0.0, false);
                    if resp.clicked() {
                        self.cfg.character = i as u8;
                        self.cfg.save();
                    }
                }

                div(ui);

                // Плотность стекла: компактная строка со значением и тонким ползунком
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                ui.painter().text(pos2(r.left(), r.top() + 14.0), Align2::LEFT_CENTER, "Прозрачность стекла", semi(12.5), fg());
                ui.painter().text(pos2(r.right(), r.top() + 14.0), Align2::RIGHT_CENTER, format!("{}%", self.clearness()), semi(11.5), dim());
                let sr = Rect::from_min_max(pos2(r.left() + 2.0, r.bottom() - 16.0), pos2(r.right() - 2.0, r.bottom() - 4.0));
                let mut v = self.clearness() as f32 / 100.0;
                if slim_slider(ui, ui.id().with("clear"), sr, &mut v, accent(), false) {
                    self.cfg.clear = ((v * 100.0).round() as u8).clamp(1, 100);
                }
                if ui.input(|i| i.pointer.any_released()) && self.cfg.clear != self.clear_saved {
                    self.clear_saved = self.cfg.clear;
                    self.cfg.save();
                }
            });

            ui.add_space(12.0);
            accordion(ui, "fine-style", "Тонкая настройка", "скругление, обводка, цвета", false, &mut |ui| {
                // Скругление углов панели
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                let cur_rad = self.panel_radius().round() as u8;
                ui.painter().text(pos2(r.left(), r.top() + 14.0), Align2::LEFT_CENTER, "Скругление панели", semi(12.5), fg());
                ui.painter().text(pos2(r.right(), r.top() + 14.0), Align2::RIGHT_CENTER, format!("{cur_rad} px"), semi(11.5), dim());
                let sr = Rect::from_min_max(pos2(r.left() + 2.0, r.bottom() - 16.0), pos2(r.right() - 2.0, r.bottom() - 4.0));
                let mut rv = ((cur_rad as f32 - 10.0) / 28.0).clamp(0.0, 1.0);
                if slim_slider(ui, ui.id().with("panel-rad"), sr, &mut rv, accent(), false) {
                    self.cfg.panel_radius = (10.0 + rv * 28.0).round() as u8;
                }
                if ui.input(|i| i.pointer.any_released()) && self.cfg.panel_radius != 0 {
                    self.cfg.save();
                }

                div(ui);

                // Яркость обводки/канта островка
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                let cur_rim = self.rim_pct();
                ui.painter().text(pos2(r.left(), r.top() + 14.0), Align2::LEFT_CENTER, "Обводка стекла", semi(12.5), fg());
                ui.painter().text(pos2(r.right(), r.top() + 14.0), Align2::RIGHT_CENTER, format!("{cur_rim}%"), semi(11.5), dim());
                let sr = Rect::from_min_max(pos2(r.left() + 2.0, r.bottom() - 16.0), pos2(r.right() - 2.0, r.bottom() - 4.0));
                let mut rm = (cur_rim as f32 / 200.0).clamp(0.0, 1.0);
                if slim_slider(ui, ui.id().with("rim-pct"), sr, &mut rm, accent(), false) {
                    self.cfg.rim_pct = Some((rm * 200.0).round() as u8);
                }
                if ui.input(|i| i.pointer.any_released()) && self.cfg.rim_pct.is_some() {
                    self.cfg.save();
                }

                div(ui);

                // Свой цвет акцента (палитра + быстрые цвета + сброс)
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Акцент", semi(12.5), fg());
                let mut acc_rgb = unpack_rgb(CUSTOM_ACCENT.load(Ordering::Relaxed)).unwrap_or_else(|| theme().accent);
                let mut acc_changed = false;
                let acc_reset_r = Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), vec2(48.0, 22.0));
                if self.cfg.custom_accent.is_some() {
                    let mut rui = ui.new_child(egui::UiBuilder::new().max_rect(acc_reset_r));
                    if action_btn(&mut rui, ui.id().with("acc-rst"), "Сброс", 48.0, 22.0, true, false).clicked() {
                        self.cfg.custom_accent = None;
                        CUSTOM_ACCENT.store(0, Ordering::Relaxed);
                        self.cfg.save();
                    }
                }
                let picker_w = 34.0;
                let picker_right = if self.cfg.custom_accent.is_some() { acc_reset_r.left() - 6.0 } else { r.right() };
                let picker_r = Rect::from_min_max(pos2(picker_right - picker_w, r.center().y - 10.0), pos2(picker_right, r.center().y + 10.0));
                let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(picker_r));
                pui.spacing_mut().interact_size = vec2(picker_w, 20.0);
                if pui.color_edit_button_srgb(&mut acc_rgb).changed() {
                    acc_changed = true;
                }
                let acc_presets: [[u8; 3]; 5] = [[96, 165, 250], [167, 139, 250], [52, 211, 153], [251, 146, 60], [244, 114, 182]];
                let mut px = picker_r.left() - 16.0;
                for (pi, pc) in acc_presets.into_iter().enumerate().rev() {
                    let pr = Rect::from_center_size(pos2(px, r.center().y), vec2(16.0, 20.0));
                    px -= 21.0;
                    let resp = ui.interact(pr, ui.id().with(("acc-pre", pi)), Sense::click());
                    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                    let col = Color32::from_rgb(pc[0], pc[1], pc[2]);
                    ui.painter().circle_filled(pr.center(), 5.5 + 0.8 * hov, col);
                    if self.cfg.custom_accent == Some(pc) {
                        ui.painter().circle_stroke(pr.center(), 7.6, Stroke::new(1.2_f32, fg()));
                    }
                    if resp.clicked() {
                        acc_rgb = pc;
                        acc_changed = true;
                    }
                }
                if acc_changed {
                    self.cfg.custom_accent = Some(acc_rgb);
                    CUSTOM_ACCENT.store(pack_rgb(Some(acc_rgb)), Ordering::Relaxed);
                    self.cfg.save();
                }

                div(ui);

                // Свой цвет фона стекла (палитра + тёмные пресеты + сброс)
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Фон стекла", semi(12.5), fg());
                let mut bg_rgb = glass_rgb();
                let mut bg_changed = false;
                let bg_reset_r = Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), vec2(48.0, 22.0));
                if self.cfg.custom_bg.is_some() {
                    let mut rui = ui.new_child(egui::UiBuilder::new().max_rect(bg_reset_r));
                    if action_btn(&mut rui, ui.id().with("bg-rst"), "Сброс", 48.0, 22.0, true, false).clicked() {
                        self.cfg.custom_bg = None;
                        CUSTOM_BG.store(0, Ordering::Relaxed);
                        self.cfg.save();
                    }
                }
                let bg_picker_right = if self.cfg.custom_bg.is_some() { bg_reset_r.left() - 6.0 } else { r.right() };
                let bg_picker_r = Rect::from_min_max(pos2(bg_picker_right - picker_w, r.center().y - 10.0), pos2(bg_picker_right, r.center().y + 10.0));
                let mut bpi = ui.new_child(egui::UiBuilder::new().max_rect(bg_picker_r));
                bpi.spacing_mut().interact_size = vec2(picker_w, 20.0);
                if bpi.color_edit_button_srgb(&mut bg_rgb).changed() {
                    bg_changed = true;
                }
                let bg_presets: [[u8; 3]; 5] = [[5, 5, 7], [14, 15, 18], [14, 16, 26], [11, 20, 18], [24, 15, 18]];
                let mut bpx = bg_picker_r.left() - 16.0;
                for (pi, pc) in bg_presets.into_iter().enumerate().rev() {
                    let pr = Rect::from_center_size(pos2(bpx, r.center().y), vec2(16.0, 20.0));
                    bpx -= 21.0;
                    let resp = ui.interact(pr, ui.id().with(("bg-pre", pi)), Sense::click());
                    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                    let col = Color32::from_rgb(pc[0] * 2 + 8, pc[1] * 2 + 8, pc[2] * 2 + 8);
                    ui.painter().circle_filled(pr.center(), 5.5 + 0.8 * hov, col);
                    ui.painter().circle_stroke(pr.center(), 5.8 + 0.8 * hov, Stroke::new(1.0_f32, rgba(255, 255, 255, 50)));
                    if self.cfg.custom_bg == Some(pc) {
                        ui.painter().circle_stroke(pr.center(), 7.8, Stroke::new(1.2_f32, accent()));
                    }
                    if resp.clicked() {
                        bg_rgb = pc;
                        bg_changed = true;
                    }
                }
                if bg_changed {
                    self.cfg.custom_bg = Some(bg_rgb);
                    CUSTOM_BG.store(pack_rgb(Some(bg_rgb)), Ordering::Relaxed);
                    self.cfg.save();
                }
            });

            if in_season {
                ui.add_space(12.0);
                accordion(ui, "winter", "Зима", "снег, сугробы и гирлянда", false, &mut |ui| {
                    let mut ny = !self.cfg.ny_off;
                    if switch_row(ui, &mut ny, "Новогоднее настроение", "включить сезонные эффекты") {
                        self.cfg.ny_off = !ny;
                        self.cfg.save();
                    }
                    if ny {
                        div(ui);
                        let mut snow = !self.cfg.ny_no_snow;
                        let snow_sub = if snow && self.cfg.ny_desk {
                            "сейчас только на рабочем столе"
                        } else {
                            "в играх выключается сам"
                        };
                        if switch_row(ui, &mut snow, "Снег на экране", snow_sub) {
                            self.cfg.ny_no_snow = !snow;
                            self.cfg.save();
                        }
                        if snow {
                            div(ui);
                            if switch_row(ui, &mut self.cfg.ny_desk, "Только на рабочем столе", "поверх окон снег не идёт") {
                                self.cfg.save();
                            }
                        }
                        div(ui);
                        let mut win_snow = !self.cfg.ny_no_win_snow;
                        if switch_row(ui, &mut win_snow, "Снег на окнах", "сугробы по верхнему краю окон") {
                            self.cfg.ny_no_win_snow = !win_snow;
                            self.cfg.save();
                        }
                        div(ui);
                        let mut garland = !self.cfg.ny_no_garland;
                        if switch_row(ui, &mut garland, "Гирлянда внизу", "тонкая нить над панелью задач") {
                            self.cfg.ny_no_garland = !garland;
                            self.cfg.save();
                        }
                    }
                });
            }

            ui.add_space(12.0);
            accordion(ui, "widgets", "Виджеты рабочего стола", "часы, мини-плеер, система", false, &mut |ui| {
                if switch_row(ui, &mut self.cfg.w_clock, "Часы и дата", "крупная типографика") {
                    self.cfg.save();
                }
                div(ui);
                if switch_row(ui, &mut self.cfg.w_music, "Мини-плеер", "трек и прогресс") {
                    self.cfg.save();
                }
                div(ui);
                if switch_row(ui, &mut self.cfg.w_sys, "Система", "CPU, RAM и диск") {
                    self.cfg.save();
                }
                if self.cfg.w_clock || self.cfg.w_music || self.cfg.w_sys {
                    div(ui);
                    if switch_row(ui, &mut self.cfg.w_on_top, "Поверх окон", "иначе на рабочем столе") {
                        self.cfg.save();
                    }
                }
            });

            // Город для погоды перенесён в «Данные и погода» (IA)
            ui.add_space(12.0);
            head(ui, "Погода");
            group(ui, &mut |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
                ui.painter().text(pos2(r.left(), r.top() + 13.0), Align2::LEFT_CENTER, "Город для прогноза", semi(12.5), fg());
                let field_r = Rect::from_min_max(pos2(r.left(), r.bottom() - 31.0), pos2(r.right() - 88.0, r.bottom() - 5.0));
                let btn_r = Rect::from_min_max(pos2(r.right() - 82.0, r.bottom() - 31.0), pos2(r.right(), r.bottom() - 5.0));
                let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(field_r));
                let ed = edit_ui.add_sized(
                    field_r.size(),
                    egui::TextEdit::singleline(&mut self.city_edit)
                        .font(FontId::proportional(12.0))
                        .margin(egui::Margin::symmetric(9.0, 5.0))
                        .hint_text(RichText::new("Например, Казань").color(dim())),
                );
                let enter = ed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let mut btn_ui = ui.new_child(egui::UiBuilder::new().max_rect(btn_r));
                if primary_btn(&mut btn_ui, ui.id().with("city-save"), "Сохранить", btn_r.width(), btn_r.height()).clicked() || enter {
                    self.save_city(ctx);
                }
            });

            if !self.is_installed {
                ui.add_space(10.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(r, Rounding::same(13.0), rgba(255, 255, 255, 8));
                p.rect_stroke(r, Rounding::same(13.0), Stroke::new(1.0_f32, rgba(255, 255, 255, 18)));
                p.circle_filled(pos2(r.left() + 24.0, r.center().y), 14.0, rgba(255, 255, 255, 18));
                p.text(pos2(r.left() + 24.0, r.center().y), Align2::CENTER_CENTER, "\u{E896}", FontId::proportional(13.0), fg());
                p.text(pos2(r.left() + 46.0, r.top() + 17.0), Align2::LEFT_CENTER, "Установить Островок", semi(12.0), fg());
                p.text(pos2(r.left() + 46.0, r.top() + 33.0), Align2::LEFT_CENTER, "ярлык в меню «Пуск»", FontId::proportional(10.5), dim());
                let b = Rect::from_min_max(pos2(r.right() - 92.0, r.center().y - 13.0), pos2(r.right() - 12.0, r.center().y + 13.0));
                let resp = ui
                    .interact(b, ui.id().with("install"), Sense::click())
                    .on_hover_text("Перенесёт в %LOCALAPPDATA%\\Programs\\Ostrovok и добавит в меню «Пуск»");
                let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                let a = accent();
                let ink = if lum(a) > 0.62 { Color32::from_rgb(18, 19, 24) } else { Color32::WHITE };
                ui.painter().rect_filled(b, Rounding::same(8.0), mix(a, Color32::WHITE, 0.10 * hov));
                ui.painter().text(b.center(), Align2::CENTER_CENTER, "Установить", semi(11.5), ink);
                if resp.clicked() {
                    match if test_mode() { Err("В проверочном запуске установка отключена".to_string()) } else { install::install() } {
                        Ok(new) => match std::process::Command::new(&new).arg("--updated").spawn() {
                            Ok(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(e) => self.notify(&format!("Скопировал, но не запустил: {e}")),
                        },
                        Err(e) => self.notify(&e),
                    }
                }
            }
            left_y = ui.min_rect().bottom();
        }

        // ── ПРАВАЯ КОЛОНКА: Поведение и Система
        let right_y;
        {
            let rect = Rect::from_min_size(pos2(col_top.x + col_w + gap, col_top.y), vec2(col_w, 800.0));
            let mut rcol = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            let ui = &mut rcol;
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            head(ui, "Поведение");
            group(ui, &mut |ui| {
                let mut slim = !self.cfg.no_slim;
                if switch_row(ui, &mut slim, "Полоска в покое", "сворачивается вверху через 15 с") {
                    self.cfg.no_slim = !slim;
                    self.cfg.save();
                }
                div(ui);
                let mut wx = !self.cfg.no_wx;
                if switch_row(ui, &mut wx, "Живая погода в пилюле", "") {
                    self.cfg.no_wx = !wx;
                    self.cfg.save();
                }
                div(ui);
                let mut hud = !self.cfg.no_hud;
                if switch_row(ui, &mut hud, "Громкость и раскладка", "короткие подсказки в пилюле") {
                    self.cfg.no_hud = !hud;
                    self.cfg.save();
                }
                div(ui);
                if switch_row(ui, &mut self.cfg.lyrics, "Текст песен", "название трека уходит на lrclib.net") {
                    self.cfg.save();
                    self.lyrics_key.clear();
                    self.lyrics.clear();
                }
                if self.cfg.lyrics {
                    div(ui);
                    let mut pill_ly = !self.cfg.no_pill_lyrics;
                    if switch_row(ui, &mut pill_ly, "Караоке в пилюле", "слова трека бегут и подсвечиваются") {
                        self.cfg.no_pill_lyrics = !pill_ly;
                        self.cfg.save();
                    }
                }
                div(ui);
                let mirror_hint = if !self.cfg.mirror {
                    "Windows спросит разрешение"
                } else {
                    match self.live.access.load(Ordering::Relaxed) {
                        1 => "доступ к уведомлениям есть",
                        2 => "Windows не дала доступ",
                        3 => "на этой системе недоступно",
                        _ => "жду ответа Windows…",
                    }
                };
                if switch_row(ui, &mut self.cfg.mirror, "Уведомления мессенджеров", mirror_hint) {
                    self.cfg.save();
                    self.live.mirror.store(self.cfg.mirror, Ordering::Relaxed);
                }
                div(ui);
                if switch_row(ui, &mut self.cfg.over_games, "Поверх полноэкранных игр", "работает в окне без рамки") {
                    self.cfg.save();
                }
                div(ui);
                if switch_row(ui, &mut self.cfg.capture_visible, "Виден на записи экрана", "без размытия; в Discord виден и так") {
                    self.cfg.save();
                }
                div(ui);
                let mut compat = self.compat_win;
                let hint = if self.cfg.compat_win.is_none() { "авто на видеокартах AMD и Intel" } else { "выбрано вручную" };
                if switch_row(ui, &mut compat, "Совместимость графики", hint) {
                    self.cfg.compat_win = Some(compat);
                    self.cfg.save();
                }
            });

            ui.add_space(10.0);
            head(ui, "Система");
            group(ui, &mut |ui| {
                if switch_row(ui, &mut self.autostart, "Запуск вместе с Windows", "") {
                    store::set_autostart(self.autostart);
                    self.cfg.no_autostart = !self.autostart;
                    self.cfg.save();
                    self.autostart = store::autostart_enabled();
                }
                div(ui);
                let note = match &state {
                    update::State::Checking => "проверяю…".to_string(),
                    update::State::Fresh => "установлена последняя версия".to_string(),
                    update::State::Ready(v, _) => format!("версия {v} готова к установке"),
                    update::State::Failed(e) => e.clone(),
                    update::State::Idle => "с GitHub, раз в минуту".to_string(),
                };
                let mut auto = !self.cfg.no_update;
                if switch_row(ui, &mut auto, "Обновляться автоматически", &note) {
                    self.cfg.no_update = !auto;
                    self.cfg.save();
                }
                div(ui);
                // Позиция острова: нормальная строка с настоящей кнопкой «В центр»
                let moved = self.spot.is_some();
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                let p = ui.painter();
                p.text(pos2(r.left(), r.top() + 12.0), Align2::LEFT_CENTER, "Позиция острова", semi(12.5), fg());
                let hint = if moved { "сдвинут · двойной клик по ручке — в центр" } else { "по центру · Shift отключает магнит" };
                p.text(pos2(r.left(), r.top() + 27.0), Align2::LEFT_CENTER, fit_text(p, hint, FontId::proportional(10.5), (r.width() - 82.0).max(60.0)), FontId::proportional(10.5), dim());
                let br = Rect::from_min_max(pos2(r.right() - 70.0, r.center().y - 11.5), pos2(r.right(), r.center().y + 11.5));
                let mut b_ui = ui.new_child(egui::UiBuilder::new().max_rect(br));
                if action_btn(&mut b_ui, ui.id().with("reset-spot"), "В центр", br.width(), br.height(), moved, false).clicked() {
                    self.spot_reset();
                }
            });
            right_y = ui.min_rect().bottom();
        }

        // ── ЕДИНЫЙ ПОДВАЛ НА ВСЮ ШИРИНУ
        let body_bottom = left_y.max(right_y);
        ui.allocate_space(vec2(total_w, (body_bottom - col_top.y).max(0.0) + 12.0));
        let (sep, _) = ui.allocate_exact_size(vec2(total_w, 1.0), Sense::hover());
        ui.painter().line_segment([pos2(sep.left(), sep.center().y), pos2(sep.right(), sep.center().y)], Stroke::new(1.0_f32, rgba(255, 255, 255, 11)));
        ui.add_space(10.0);
        let (foot, _) = ui.allocate_exact_size(vec2(total_w, 28.0), Sense::hover());
        ui.painter().text(
            pos2(foot.left() + 2.0, foot.center().y),
            Align2::LEFT_CENTER,
            format!("v{}  ·  поиск: {}", env!("CARGO_PKG_VERSION"), self.hotkey_name),
            FontId::proportional(11.0),
            rgba(244, 246, 250, 110),
        );
        let mut bx = foot.right();
        let quit_w = 78.0;
        let qr = Rect::from_min_max(pos2(bx - quit_w, foot.top()), pos2(bx, foot.bottom()));
        let mut qui = ui.new_child(egui::UiBuilder::new().max_rect(qr));
        if action_btn(&mut qui, ui.id().with("set-quit"), "Закрыть", quit_w, 28.0, true, true).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        bx -= quit_w + 6.0;
        let upd_w = 152.0;
        let ur = Rect::from_min_max(pos2(bx - upd_w, foot.top()), pos2(bx, foot.bottom()));
        let mut uui = ui.new_child(egui::UiBuilder::new().max_rect(ur));
        let upd_label = if matches!(state, update::State::Checking) { "Проверяю…" } else { "Проверить обновления" };
        if action_btn(&mut uui, ui.id().with("set-upd"), upd_label, upd_w, 28.0, !matches!(state, update::State::Checking), false).clicked() {
            check_update = true;
        }
        if check_update {
            *self.upd.lock().unwrap() = update::State::Idle;
            let c = ui.ctx().clone();
            update::spawn(self.upd.clone(), move || c.request_repaint());
        }
    }

    /// Прозрачность стекла в процентах (в настройках 0 значит «не трогали»).
    fn clearness(&self) -> u8 {
        if test_mode() {
            if let Some(v) = std::env::var("OSTROVOK_CLEAR").ok().and_then(|v| v.parse::<u8>().ok()) {
                return v;
            }
        }
        if self.cfg.clear == 0 { 60 } else { self.cfg.clear }
    }

    /// Скругление углов открытой панели (0 — стандарт 26 px).
    fn panel_radius(&self) -> f32 {
        if self.cfg.panel_radius == 0 {
            PANEL_R
        } else {
            self.cfg.panel_radius.clamp(10, 38) as f32
        }
    }

    /// Яркость обводки/канта островка в % (None — стандарт 100%).
    fn rim_pct(&self) -> u8 {
        self.cfg.rim_pct.unwrap_or(100).min(200)
    }

    /// Система → Монитор: четыре кольца — процессор, память, диск и батарея (или время работы).
    fn ui_system(&mut self, ui: &mut egui::Ui) {
        let s = self.stats.clone();
        let blue = data2();
        let green = Color32::from_rgb(0x7B, 0xE0, 0x9A);
        let (d, h, m) = (s.uptime / 86400, s.uptime % 86400 / 3600, s.uptime % 3600 / 60);
        // название, доля, крупное значение, пояснение, цвет, краснеть ли при переполнении
        let mut items: Vec<(&str, f32, String, String, Color32, bool)> = vec![("Процессор", s.cpu, format!("{:.0}%", self.cpu_smooth * 100.0), "загрузка сейчас".into(), blue, true)];
        if s.mem_total > 0.0 {
            let f = (s.mem_used / s.mem_total) as f32;
            items.push(("Память", f, format!("{:.0}%", f * 100.0), format!("{:.1} из {:.0} ГБ", s.mem_used, s.mem_total), accent(), true));
        }
        if let Some(f) = sys::disk_frac(s.disk_free, s.disk_total) {
            items.push(("Диск C:", f, format!("{:.0}%", f * 100.0), format!("свободно {:.0} ГБ", s.disk_free), Color32::from_rgb(0xFF, 0xB3, 0x40), true));
        }
        match s.battery {
            Some((pct, plugged)) => items.push(("Батарея", pct as f32 / 100.0, format!("{pct}%"), if plugged { "от сети".into() } else { "от батареи".into() }, green, false)),
            None => items.push(("Без перезагрузки", (s.uptime as f32 / 604800.0).min(1.0), if d > 0 { format!("{d} д") } else { format!("{h} ч") }, format!("{d} д {h} ч {m} мин"), green, false)),
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 132.0), Sense::hover());
        let n = items.len() as f32;
        let w = (row.width() - 8.0 * (n - 1.0)) / n;
        for (k, (name, frac, value, detail, color, alarm)) in items.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(row.left() + k as f32 * (w + 8.0), row.top()), vec2(w, row.height()));
            // карточки открывают нужное окно Windows: диск — «Память устройства», память и процессор — диспетчер задач
            let target = match name {
                "Диск C:" => Some(("ms-settings:storagesense", "Открыть «Память устройства» — там видно, чем занят диск, и можно освободить место")),
                "Процессор" | "Память" => Some(("taskmgr", "Открыть диспетчер задач")),
                _ => None,
            };
            let resp = ui.interact(r, ui.id().with(("sys-card", k)), if target.is_some() { Sense::click() } else { Sense::hover() });
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered() && target.is_some(), 0.12);
            glass_chip(ui.painter(), r, R_CARD, 0.55 + 0.4 * hov);
            let shown = ui.ctx().animate_value_with_time(ui.id().with(("sys", k)), frac.clamp(0.0, 1.0), 0.5);
            let c = pos2(r.center().x, r.top() + 46.0);
            let hot = alarm && shown > 0.9;
            ring(ui.painter(), c, 30.0, 6.0, shown, if hot { Color32::from_rgb(0xFF, 0x6B, 0x6B) } else { color });
            let clip = ui.painter().with_clip_rect(r.shrink2(vec2(6.0, 0.0)));
            let max_tw = (w - 14.0).max(40.0);
            clip.text(c, Align2::CENTER_CENTER, value, light(20.0), fg());
            clip.text(pos2(c.x, r.top() + 96.0), Align2::CENTER_CENTER, fit_text(&clip, name, semi(13.0), max_tw), semi(13.0), fg());
            // диск почти полон — короткая подсказка, которая не вылезает за карточку
            let (detail, dc) = if hot && name == "Диск C:" {
                (format!("{:.0} ГБ · очистить", s.disk_free), Color32::from_rgb(0xFF, 0x9A, 0x8A))
            } else {
                (detail, dim())
            };
            clip.text(pos2(c.x, r.top() + 114.0), Align2::CENTER_CENTER, fit_text(&clip, &detail, FontId::proportional(11.5), max_tw), FontId::proportional(11.5), dc);
            if let Some((cmd, tip)) = target {
                if resp.on_hover_text(tip).clicked() {
                    // диспетчер задач — полным путём из системной папки, а не по имени (по имени ищется сначала в текущей папке)
                    if let Some(t) = game::launch_target(cmd) {
                        sys::open(&t);
                    }
                }
            }
        }
        if s.battery.is_some() {
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Компьютер работает {d} д {h} ч {m} мин без перезагрузки")).size(11.5).color(dim()));
            ui.add_space(2.0);
        }
        ui.add_space(6.0);

        // список программ обновляется раз в три секунды в отдельном потоке, чтобы панель не подтормаживала
        if self.procs_at.elapsed() > Duration::from_secs(3) {
            self.procs_at = Instant::now();
            let (procs, ctx) = (self.procs.clone(), ui.ctx().clone());
            let (procs_cpu, snap) = (self.procs_cpu.clone(), self.cpu_snap.clone());
            std::thread::spawn(move || {
                let list = sys::top_memory(5);
                *procs.lock().unwrap() = list;
                // процессор: разница времени процессов с прошлым снимком
                let (cur, at) = (sys::proc_times(), Instant::now());
                let prev = snap.lock().unwrap().replace((cur.clone(), at));
                if let Some((prev, was)) = prev {
                    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
                    let el = at.duration_since(was).as_nanos() as u64 / 100;
                    *procs_cpu.lock().unwrap() = sys::cpu_top(&prev, &cur, el, cores, 5);
                }
                ctx.request_repaint();
            });
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 146.0), Sense::hover());
        let p = ui.painter().clone();
        let left = Rect::from_min_max(row.min, pos2(row.center().x - 4.0, row.bottom()));
        let right = Rect::from_min_max(pos2(row.center().x + 4.0, row.top()), row.max);

        // ----- нагрузка во времени
        glass_chip(&p, left, R_CARD, 0.45);
        p.text(left.min + vec2(14.0, 10.0), Align2::LEFT_TOP, "Нагрузка", semi(12.5), fg());
        let secs = self.load_hist.len() as f32 * 1.5;
        let span = if secs >= 90.0 { format!("за {:.0} мин", secs / 60.0) } else { format!("за {secs:.0} с") };
        p.text(left.right_top() + vec2(-14.0, 11.0), Align2::RIGHT_TOP, span, FontId::proportional(11.0), dim());
        let plot = Rect::from_min_max(left.min + vec2(14.0, 34.0), left.max - vec2(14.0, 26.0));
        for k in 0..=2 {
            let y = plot.bottom() - plot.height() * k as f32 / 2.0;
            p.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0_f32, rgba(255, 255, 255, 14)));
        }
        let n = self.load_hist.len();
        if n >= 2 {
            for (which, color) in [(1usize, accent()), (0, blue)] {
                // график всегда прижат к правому краю: новое появляется справа
                let pts: Vec<Pos2> = self
                    .load_hist
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let val = if which == 0 { v.0 } else { v.1 };
                        // пока замеров мало, график растянут шире: первые точки не жмутся к правому краю
                        let span = (n.max(30) - 1) as f32;
                        pos2(plot.right() - plot.width() * (n - 1 - i) as f32 / span.min(119.0), plot.bottom() - plot.height() * val.clamp(0.0, 1.0))
                    })
                    .collect();
                let mut mesh = egui::Mesh::default();
                for (k, pt) in pts.iter().enumerate() {
                    mesh.colored_vertex(*pt, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 46));
                    mesh.colored_vertex(pos2(pt.x, plot.bottom()), Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0));
                    if k > 0 {
                        let i = (k * 2) as u32;
                        mesh.add_triangle(i - 2, i - 1, i);
                        mesh.add_triangle(i - 1, i, i + 1);
                    }
                }
                p.add(egui::Shape::mesh(mesh));
                p.add(egui::Shape::line(pts, Stroke::new(1.8_f32, color)));
            }
        } else {
            p.text(plot.center(), Align2::CENTER_CENTER, "Собираю данные…", FontId::proportional(12.0), dim());
        }
        let legend = pos2(left.left() + 14.0, left.bottom() - 13.0);
        p.circle_filled(legend + vec2(4.0, 0.0), 3.5, blue);
        let cpu_r = p.text(legend + vec2(12.0, 0.0), Align2::LEFT_CENTER, "CPU", FontId::proportional(10.5), dim());
        p.circle_filled(pos2(cpu_r.right() + 14.0, legend.y), 3.5, accent());
        p.text(pos2(cpu_r.right() + 22.0, legend.y), Align2::LEFT_CENTER, "RAM", FontId::proportional(10.5), dim());

        // ----- кто занимает память
        glass_chip(&p, right, R_CARD, 0.45);
        p.text(right.min + vec2(14.0, 10.0), Align2::LEFT_TOP, "Больше всего", semi(12.5), fg());
        // переключатель «память · процессор»: пилюля с ползущей подсветкой
        let seg = Rect::from_min_size(pos2(right.right() - 14.0 - 150.0, right.top() + 8.0), vec2(150.0, 20.0));
        p.rect_filled(seg, Rounding::same(10.0), rgba(255, 255, 255, 14));
        let k = ui.ctx().animate_bool_with_time(ui.id().with("procs-seg"), self.procs_by_cpu, 0.18);
        let half = seg.width() / 2.0;
        p.rect_filled(Rect::from_min_size(seg.min + vec2(half * k, 0.0), vec2(half, seg.height())), Rounding::same(10.0), rgba(255, 255, 255, 34));
        for (j, (label, by_cpu)) in [("памяти", false), ("процессора", true)].into_iter().enumerate() {
            let r = Rect::from_min_size(seg.min + vec2(half * j as f32, 0.0), vec2(half, seg.height()));
            let resp = ui.interact(r, ui.id().with(("procs-seg", j)), Sense::click());
            let on = self.procs_by_cpu == by_cpu;
            p.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.0), if on { fg() } else if resp.hovered() { fg().gamma_multiply(0.8) } else { dim() });
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                self.procs_by_cpu = by_cpu;
                self.kill_arm = None;
            }
        }
        // строки: имя, доля полоски, подпись справа, красная ли
        let total = (s.mem_total * 1024.0 * 1024.0 * 1024.0).max(1.0);
        let list: Vec<(String, f32, String, bool)> = if self.procs_by_cpu {
            let l = self.procs_cpu.lock().unwrap().clone();
            let top = l.first().map_or(1.0, |x| x.1).max(1e-6);
            l.into_iter().map(|(name, f)| (name, f / top, if f >= 0.095 { format!("{:.0}%", f * 100.0) } else { format!("{:.1}%", f * 100.0).replace('.', ",") }, f > 0.5)).collect()
        } else {
            let l = self.procs.lock().unwrap().clone();
            let top = l.first().map_or(1, |x| x.1).max(1) as f32;
            l.into_iter()
                .map(|(name, bytes)| {
                    let size = if bytes >= 1 << 30 { format!("{:.1} ГБ", bytes as f64 / (1u64 << 30) as f64).replace('.', ",") } else { format!("{} МБ", bytes >> 20) };
                    (name, bytes as f32 / top, size, bytes as f64 / total > 0.25)
                })
                .collect()
        };
        let mut kill: Option<String> = None;
        for (i, (name, frac, size, heavy)) in list.iter().enumerate() {
            let (frac, size, heavy) = (*frac, size.clone(), *heavy);
            let y = right.top() + 40.0 + i as f32 * 20.5;
            // строку можно нажать: первый щелчок взводит, второй закрывает программу
            let row_r = Rect::from_min_max(pos2(right.left() + 8.0, y - 10.0), pos2(right.right() - 8.0, y + 10.0));
            let resp = ui.interact(row_r, ui.id().with(("proc", i)), Sense::click());
            let safe = sys::can_kill(name);
            let armed = self.kill_arm.as_ref().is_some_and(|a| a.0 == *name && a.1 > Instant::now());
            let hot = safe && (resp.hovered() || armed);
            if hot {
                p.rect_filled(row_r, Rounding::same(7.0), if armed { rgba(255, 107, 107, 40) } else { rgba(255, 255, 255, 16) });
            }
            if resp.clicked() && safe {
                if armed {
                    kill = Some(name.clone());
                } else {
                    self.kill_arm = Some((name.clone(), Instant::now() + Duration::from_secs(4)));
                }
            }
            p.with_clip_rect(Rect::from_min_max(pos2(right.left() + 14.0, y - 10.0), pos2(right.left() + 124.0, y + 10.0)))
                .text(pos2(right.left() + 14.0, y), Align2::LEFT_CENTER, name, FontId::proportional(12.5), fg());
            let track = Rect::from_min_max(pos2(right.left() + 130.0, y - 2.5), pos2(right.right() - 74.0, y + 2.5));
            p.rect_filled(track, Rounding::same(2.5), rgba(255, 255, 255, 20));
            // красным — больше четверти всей памяти или больше половины процессора
            let fill = Rect::from_min_max(track.min, pos2(track.left() + track.width() * frac.clamp(0.03, 1.0), track.bottom()));
            p.rect_filled(fill, Rounding::same(2.5), if heavy { Color32::from_rgb(0xFF, 0x6B, 0x6B) } else { accent() });
            let red = Color32::from_rgb(0xFF, 0x8A, 0x80);
            let (label, color) = if armed { ("ещё раз".to_string(), red) } else if hot { ("закрыть".to_string(), fg()) } else { (size, if heavy { red } else { dim() }) };
            p.text(pos2(right.right() - 14.0, y), Align2::RIGHT_CENTER, label, semi(12.0), color);
        }
        if let Some(name) = kill {
            self.kill_arm = None;
            let n = sys::kill_by_name(&name);
            self.notify(&if n > 0 { format!("{name} закрыта") } else { format!("{name}: закрыть не удалось") });
            self.procs_at = Instant::now().checked_sub(Duration::from_secs(2)).unwrap_or_else(Instant::now);
        }
        // скорость сети — в правом нижнем углу графика нагрузки
        let speed = |v: f32| if v >= 1048576.0 { format!("{:.1} МБ/с", v / 1048576.0).replace('.', ",") } else { format!("{:.0} КБ/с", v / 1024.0) };
        let net_at = pos2(left.right() - 14.0, left.bottom() - 13.0);
        let up = p.text(net_at, Align2::RIGHT_CENTER, format!("\u{E898} {}", speed(self.net.1)), FontId::proportional(11.0), dim());
        p.text(pos2(up.left() - 10.0, net_at.y), Align2::RIGHT_CENTER, format!("\u{E896} {}", speed(self.net.0)), FontId::proportional(11.0), fg());
        if list.is_empty() {
            let msg = if self.procs_by_cpu && self.cpu_snap.lock().unwrap().is_some() { "Процессор свободен" } else { "Считаю…" };
            p.text(right.center(), Align2::CENTER_CENTER, msg, FontId::proportional(12.0), dim());
        }
    }

    fn ui_palette(&mut self, ui: &mut egui::Ui) {
        let te = ui
            .allocate_ui_with_layout(vec2(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(2.0);
                ui.label(RichText::new("\u{E721}").size(15.0).color(accent()));
                ui.add_space(2.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(RichText::new("Программа, сайт, пример или команда").color(dim()))
                        .desired_width(f32::INFINITY)
                        .frame(false)
                        .font(FontId::proportional(17.0)),
                )
            })
            .inner;
        if self.focus_query {
            te.request_focus();
            self.focus_query = false;
        }
        if te.changed() {
            self.build_results();
            self.sel = 0;
        }
        let (down, up, enter, esc) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if esc {
            self.mode = Mode::Pill;
            return;
        }
        let n = self.results.len();
        if n > 0 {
            if down {
                self.sel = (self.sel + 1) % n;
            }
            if up {
                self.sel = (self.sel + n - 1) % n;
            }
        }
        let mut run = None;
        if enter && n > 0 {
            run = Some(self.sel.min(n - 1));
        }
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        if self.query.trim().is_empty() {
            // недавнее: последние запросы, по которым что-то запускали; щелчок подставляет
            let mut pick_recent: Option<String> = None;
            let mut forget = false;
            if !self.cfg.recent.is_empty() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new("\u{E81C}").size(12.0).color(dim()));
                    ui.label(RichText::new("Недавнее").size(11.5).color(dim()));
                    let room = ui.available_width() - 30.0;
                    let mut used = 0.0;
                    for q in &self.cfg.recent {
                        let w = ui.painter().layout_no_wrap(q.clone(), FontId::proportional(12.5), fg()).size().x + 22.0;
                        if used + w > room {
                            break; // не помещается — остальные не показываем, чтобы ряд не переносился
                        }
                        used += w + 6.0;
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
                        let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                        let p = ui.painter();
                        p.rect_filled(r, Rounding::same(13.0), mix(rgba(255, 255, 255, 10), accent().gamma_multiply(0.25), hov));
                        p.rect_stroke(r, Rounding::same(13.0), Stroke::new(1.0_f32, mix(rgba(255, 255, 255, 26), accent(), hov)));
                        p.text(r.center(), Align2::CENTER_CENTER, q, FontId::proportional(12.5), mix(dim(), fg(), 0.6 + 0.4 * hov));
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            pick_recent = Some(q.clone());
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                        let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                        if hov > 0.0 {
                            ui.painter().circle_filled(r.center(), 11.0, rgba(255, 255, 255, (30.0 * hov) as u8));
                        }
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, "\u{E711}", FontId::proportional(9.5), mix(dim(), fg(), hov));
                        if resp.on_hover_text("Забыть недавнее").clicked() {
                            forget = true;
                        }
                    });
                });
            }
            if forget {
                self.cfg.recent.clear();
                self.cfg.save();
            }
            if let Some(q) = pick_recent {
                self.query = q;
                self.build_results();
                self.sel = 0;
                self.focus_query = true;
            }
            // примеры: щелчок подставляет запрос
            let mut pick: Option<&str> = None;
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (glyph, text) in [("\u{E916}", "таймер 5"), ("\u{E823}", "напомни через 15 мин чай"), ("\u{E73E}", "дело купить хлеб"), ("\u{E787}", "до нового года")] {
                    let label = format!("{glyph}  {}", text.trim());
                    let w = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(12.5), fg()).size().x + 20.0;
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
                    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
                    glass_chip(ui.painter(), r, R_ROW, 0.4 + 0.5 * hov);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.5), mix(dim(), fg(), hov));
                    if resp.clicked() {
                        pick = Some(text);
                    }
                }
            });
            if let Some(t) = pick {
                self.query = t.to_string();
                self.build_results();
                self.sel = 0;
                self.focus_query = true;
            }
        }
        let pal_ctx = ui.ctx().clone();
        let pal_paths: Vec<Option<String>> = self.results.iter().map(|r| if let Action::Launch(p) = &r.action { Some(p.clone()) } else { None }).collect();
        let pal_icons: Vec<Option<egui::TextureHandle>> = pal_paths.iter().map(|p| p.as_deref().and_then(|p| self.request_icon(&pal_ctx, p))).collect();
        for (i, it) in self.results.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H - 2.0), Sense::click());
            if resp.hovered() || i == self.sel {
                let a = if i == self.sel { 34 } else { 16 };
                ui.painter().rect_filled(r, Rounding::same(9.0), tint(a));
                if i == self.sel {
                    // выбранная строка — тонкая полоска акцента слева
                    let bar = Rect::from_min_max(pos2(r.left() + 3.0, r.top() + 8.0), pos2(r.left() + 5.5, r.bottom() - 8.0));
                    ui.painter().rect_filled(bar, Rounding::same(1.5), accent());
                }
            }
            // значок по типу результата; у программ — их собственный значок
            let ic = Rect::from_center_size(pos2(r.left() + 24.0, r.center().y), vec2(20.0, 20.0));
            let (glyph, color) = match &it.action {
                Action::Launch(_) => ("\u{E8FC}", Color32::from_rgb(0xC6, 0xCB, 0xDD)),
                Action::Url(_) if it.sub == "Google" => ("\u{E721}", Color32::from_rgb(0x8F, 0xCB, 0xFF)),
                Action::Url(_) => ("\u{E774}", Color32::from_rgb(0x7F, 0xC8, 0xFF)),
                Action::Copy(_) => ("\u{E8EF}", mix(accent(), fg(), 0.3)),
            };
            // значок грузится в фоне: ярлык на отключённый сетевой диск не должен подвешивать поиск
            let tex = pal_icons[i].clone();
            match tex {
                Some(t) => rounded_image(ui.painter(), &t, ic, 0.0),
                None => {
                    ui.painter().circle_filled(ic.center(), 12.0, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26));
                    ui.painter().text(ic.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(12.5), color);
                }
            }
            let p = ui.painter().with_clip_rect(r);
            p.text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, &it.sub, FontId::proportional(11.5), dim());
            p.text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, &it.title, FontId::proportional(14.0), fg());
            if resp.clicked() {
                run = Some(i);
            }
        }
        if let Some(i) = run {
            let action = self.results[i].action.clone();
            // cfg.save сам ничего не пишет в проверочном запуске
            // вставленное из буфера (там бывают пароли и личное) на диск не попадает
            let pasted = self.clipboard.as_mut().and_then(|cb| cb.get_text().ok()).is_some_and(|t| t.trim() == self.query.trim());
            if recent_worthy(&action) && !pasted {
                let q = self.query.clone();
                push_recent(&mut self.cfg.recent, &q);
                self.cfg.save();
            }
            self.run(action);
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // штатное закрытие — не падение: откат при следующем запуске не нужен
        if !test_mode() {
            update::trial_passed();
        }
        self.cfg.save();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let now = Instant::now();
        // общий предел кадров (вертикальная синхронизация выключена): egui и потоки просят перерисовку
        // «сразу», и без предела анимация наведения крутила бы тысячи кадров в секунду
        let since = now.duration_since(self.frame_at);
        // egui на каждый запрос перерисовки рисует ещё один «досчитывающий» кадр, и украшения,
        // заказанные 30 раз в секунду, шли 60 раз (панель — до 100): вдвое больше работы процессора.
        // Кадр без ввода (мышь, клавиши, файлы) ждёт срока, который назначил прошлый кадр (self.pace);
        // с вводом — только общий предел, отклик не страдает.
        let quiet_frame = ctx.input(|i| i.events.is_empty() && i.raw.dropped_files.is_empty() && i.raw.hovered_files.is_empty());
        let gap = if quiet_frame { self.pace.max(MIN_FRAME_GAP) } else { MIN_FRAME_GAP };
        if since < gap {
            std::thread::sleep(gap - since);
        }
        let now = Instant::now();
        // шаг времени — по настоящим часам: при редких кадрах (украшения, 30 Гц) egui подставляет
        // предсказанные 1/60 с, и капли, рябь и плеск шли бы вдвое медленнее
        let dt = frame_dt(now.duration_since(self.frame_at).as_secs_f32());
        self.frame_at = now;
        let time = ctx.input(|i| i.time);
        // замер для оптимизации: OSTROVOK_PROF=файл — тестовая копия раз в секунду пишет число кадров
        if test_mode() {
            prof_frame(now);
        }
        // предупреждение о повреждённых настройках — один раз при старте
        let warn = store::LOAD_WARN.lock().ok().and_then(|mut w| w.take());
        if let Some(w) = warn {
            self.notify(&w);
        }
        self.pump(ctx, now);
        let palette_open = self.mode == Mode::Palette;
        if self.palette_was_open && !palette_open {
            self.prune_icons();
        }
        self.palette_was_open = palette_open;
        // ── обновление как представление: шкала в пилюле → остров сжимается в каплю и втягивается за верхний
        // край экрана → новая версия падает оттуда же и разворачивается обратно
        self.upd_shape = None;
        let mut drop = 0.0f32;
        if let Some((at, version, path)) = self.upd_anim.clone() {
            let t = now.duration_since(at).as_secs_f32();
            ctx.request_repaint();
            if t < 1.9 {
                let a = accent();
                self.toast = Some(Toast {
                    glyph: "\u{E896}",
                    color: [a.r(), a.g(), a.b()],
                    title: format!("Обновление {version}"),
                    text: String::new(),
                    until: now + Duration::from_secs(1),
                    cover: false,
                    level: Some(ease((t / 1.7).min(1.0))),
                    compact: true,
                });
            } else {
                self.toast = None;
                self.upd_shape = Some(vec2(54.0, 30.0));
                // сначала капля чуть приседает, потом резко уходит вверх
                let k = ((t - 2.15) / 0.40).clamp(0.0, 1.0);
                let dip = (((t - 1.9) / 0.25).clamp(0.0, 1.0) * std::f32::consts::PI).sin() * 5.0;
                drop = dip - 90.0 * k * k * k;
            }
            if t >= 2.6 {
                self.upd_anim = None;
                if path.as_os_str().is_empty() {
                    // проверочный прогон без установки: сразу показываем возвращение
                    self.arrive_at = Some(now);
                } else {
                    match update::apply(&path) {
                        Ok(()) => {
                            std::process::exit(0);
                        }
                        Err(e) => {
                            *self.upd.lock().unwrap() = update::State::Failed(e);
                            self.upd_at = now + Duration::from_secs(600);
                            self.arrive_at = Some(now);
                        }
                    }
                }
            }
        }
        if let Some(at) = self.arrive_at {
            let t = now.duration_since(at).as_secs_f32();
            ctx.request_repaint();
            if t < 1.0 {
                // падение из-за верхнего края и один мягкий отскок
                let k = (t / 0.42).min(1.0);
                let fall = -90.0 * (1.0 - k) * (1.0 - k);
                let bounce = if t > 0.42 { -7.0 * ((t - 0.42) / 0.30).min(1.0).mul_add(std::f32::consts::PI, 0.0).sin() * (1.0 - ((t - 0.42) / 0.58).min(1.0)) } else { 0.0 };
                drop = fall + bounce;
                if t < 0.40 {
                    self.upd_shape = Some(vec2(54.0, 30.0));
                } else if !self.arrive_done {
                    // капля приземлилась — расплёскивается в пилюлю
                    self.arrive_done = true;
                    self.ripple = 6.0;
                    self.jelly.vel += 1.6;
                    self.sheen_at = now;
                }
            } else {
                self.arrive_at = None;
                self.arrive_done = false;
            }
        }
        self.drop_y = drop;

        // снимок всего экрана: пару кадров остров не рисуется, чтобы не попасть в кадр
        if let Some(n) = self.shot {
            ctx.request_repaint();
            if n > 0 {
                self.shot = Some(n - 1);
            } else {
                self.shot = None;
                // снимаем сразу (пока остров спрятан), а файл пишется в фоне
                match sys::capture_screen() {
                    Ok((w, h, px)) => {
                        if let Some(cb) = &mut self.clipboard {
                            let _ = cb.set_image(arboard::ImageData { width: w, height: h, bytes: std::borrow::Cow::Borrowed(&px) });
                        }
                        self.save_shot_bg(ctx, w, h, px);
                    }
                    Err(e) => self.notify(&format!("Ошибка: {e}")),
                }
            }
        }

        // Остров живёт в координатах «поля» шириной WIN_W вверху основного экрана,
        // а настоящее окно подгоняется под его размер: системное размытие ложится только под остров.
        let ppp = ctx.pixels_per_point();
        // щелчок, который egui увидит чуть позже отпускания, тоже гасим
        self.drag_eat = self.drag_eat_until.is_some_and(|t| Instant::now() < t);
        if self.win_ppp != ppp {
            // сменился масштаб (другой монитор): winit сам менял окно, ставим заново
            self.win_ppp = ppp;
            self.win_last = None;
        }
        self.drag_step(ppp);
        // отпускание замечено в этом же кадре — щелчок тоже не считается
        self.drag_eat |= self.drag_eat_until.is_some_and(|t| Instant::now() < t);
        let base = match self.spot {
            Some(s) => {
                // сдвинутый остров разворачивается от своего места, но за край монитора не вылезает
                let part = match self.mode {
                    Mode::Pill => Rect::from_center_size(pos2(WIN_W / 2.0, TOP + PILL_H / 2.0), vec2(PILL_H * 4.0, PILL_H)),
                    Mode::Panel => Rect::from_min_size(pos2(WIN_W / 2.0 - PANEL_W / 2.0, TOP), vec2(PANEL_W, self.panel_height())),
                    Mode::Palette => Rect::from_min_size(pos2(WIN_W / 2.0 - PANEL_W / 2.0, TOP), vec2(PANEL_W, 360.0)),
                };
                let mon = sys::monitor_at((s[0] + WIN_W / 2.0 * ppp) as i32, (s[1] + TOP * ppp) as i32);
                let s = if self.drag.is_some_and(|d| d.2) { s } else { place::clamp_into(s, part, ppp, mon) };
                pos2(s[0] / ppp, s[1] / ppp)
            }
            None => pos2(base_x(ppp), 0.0),
        };
        let cursor: Option<Pos2> = sys::cursor().map(|(x, y)| pos2(x as f32 / ppp - base.x, y as f32 / ppp - base.y));
        let home = pos2(WIN_W / 2.0, TOP + PILL_H / 2.0);
        let d = cursor.map(|c| c - home).unwrap_or(vec2(9999.0, 9999.0));
        let dist = d.length();

        // проверка раскрытия без мыши: OSTROVOK_OPEN_AT=2.5 — тестовая копия сама раскроется через 2,5 с
        if test_mode() && self.mode == Mode::Pill {
            if let Some(at) = std::env::var("OSTROVOK_OPEN_AT").ok().and_then(|v| v.parse::<f64>().ok()) {
                let t = ctx.input(|i| i.time);
                if t > at && t < at + 0.5 {
                    self.mode = Mode::Panel;
                    self.sticky = true;
                }
            }
        }
        if self.mode != self.mode_seen {
            // раскрытие — строго по центру: наклон к курсору (до 4 точек) раньше доезжал пружиной уже
            // у открытой панели, и она «прыгала» вбок; капли справа (звонок, таймер…) не втягиваются
            // в панель кривым бугром, а исчезают сразу
            if self.mode != Mode::Pill {
                for s in [&mut self.lean_s, &mut self.reach, &mut self.bub_timer, &mut self.bub_call, &mut self.bub_clip, &mut self.bub_dl] {
                    s.v = 0.0;
                    s.vel = 0.0;
                    s.target = 0.0;
                }
            }
            self.mode_seen = self.mode;
            self.mode_at = now;
            self.ripple = (self.ripple + 3.0).min(7.0);
            self.jelly.vel += 0.8;
            self.splash(0.5, 70.0);
            self.tab_at = now;
            self.sheen_at = now;
        }
        let mode_t = ease(now.duration_since(self.mode_at).as_secs_f32() / 0.20);
        // в покое островок плавно сворачивается в тонкую полоску вверху (как на Apple)
        let wake_rect = Rect::from_center_size(pos2(WIN_W / 2.0, TOP + 16.0), vec2(260.0, 56.0));
        let cursor_wake = cursor.is_some_and(|c| wake_rect.contains(c));
        let busy_event = self.match_found.is_some()
            || self.net_down.is_some()
            || self.upd_anim.is_some()
            || self.arrive_at.is_some()
            || self.call_since.is_some()
            || self.drag.is_some()
            || self.intro.is_some();
        if self.mode != Mode::Pill || cursor_wake || self.toast.is_some() || busy_event {
            self.last_active = now;
        }
        let slim = self.slim_demo
            || idle_slim_eligible(
                self.cfg.no_slim,
                self.mode == Mode::Pill,
                self.toast.is_some(),
                self.hidden,
                busy_event,
                now.duration_since(self.last_active).as_secs_f32(),
            );
        let slim_t = if slim { 1.0 } else { 0.0 };
        self.slim_k += (slim_t - self.slim_k) * (1.0 - (-dt * 12.0).exp());
        if (self.slim_k - slim_t).abs() < 0.01 {
            self.slim_k = slim_t;
        }
        let segs = self.segments();
        let target = match self.mode {
            Mode::Pill => match &self.toast {
                Some(t) => {
                    let w = |text: &str, font: FontId| ctx.fonts(|f| f.layout_no_wrap(text.to_string(), font, fg()).size().x);
                    if t.compact {
                        vec2(if t.level.is_some() { 236.0 + if t.title.is_empty() { 0.0 } else { w(&t.title, semi(13.0)) + 10.0 } } else { (62.0 + w(&t.title, semi(13.5))).max(120.0) }, 40.0)
                    } else {
                        vec2((66.0 + w(&t.title, semi(13.5)).max(w(&t.text, FontId::proportional(12.0))) + 24.0).clamp(220.0, 470.0), 54.0)
                    }
                }
                None if slim => vec2(96.0, 5.0),
                None => vec2(self.pill_width(ctx, &segs), PILL_H),
            },
            Mode::Panel => vec2(PANEL_W, self.panel_height()),
            Mode::Palette => {
                let n = self.results.len() as f32;
                // пустой запрос — под полем ряд примеров
                // и, если есть, ряд «Недавнее» над ним (26 px + отступы)
                let recent = if self.cfg.recent.is_empty() { 0.0 } else { 34.0 };
                let hints = if self.query.trim().is_empty() { 40.0 + recent } else { 0.0 };
                vec2(PANEL_W, 50.0 + n * ROW_H + if n > 0.0 { 10.0 } else { 0.0 } + hints)
            }
        };
        // цель — в целых точках: ширина текста не сдвигает окно на доли пикселя
        let target = self.upd_shape.unwrap_or(target).round();
        // пружина: остров слегка «переливается» за цель и возвращается, как капля, а у цели замирает
        let (size, vel, settled) = place::spring(self.size, self.vel, target, dt);
        self.size = size.max(vec2(40.0, 4.0));
        self.vel = vel;
        let animating = !settled || (self.slim_k - slim_t).abs() > 0.01;
        self.size_settled = settled;

        let docked_top = self.spot.is_none_or(|s| {
            let mon = sys::monitor_at((s[0] + WIN_W / 2.0 * ppp) as i32, (s[1] + 20.0 * ppp) as i32);
            (s[1] - mon[1] as f32).abs() <= 2.0
        }) && self.drag.is_none_or(|d| !d.2 || self.drag_snap.is_some_and(|sr| sr.y == Some(place::SnapY::Top)));
        let top_y = if docked_top { self.drop_y } else { TOP + self.drop_y - 2.0 * self.slim_k };
        let rect_v = Rect::from_min_size(pos2(WIN_W / 2.0 - self.size.x / 2.0, top_y), self.size);
        let layout_v = Rect::from_min_size(pos2(WIN_W / 2.0 - target.x / 2.0, top_y), target);

        // «жидкая» физика (по образцу Atoll): пилюля тянется к курсору, пружинит и идёт рябью
        let (mut bump, mut lean_t) = (0.0f32, 0.0f32);
        if self.mode == Mode::Pill && !slim && !self.hidden && self.fx.is_none() {
            if let Some(c) = cursor {
                let dx = if c.x < rect_v.left() { c.x - rect_v.left() } else if c.x > rect_v.right() { c.x - rect_v.right() } else { 0.0 };
                let dy = if c.y > rect_v.bottom() { c.y - rect_v.bottom() } else if c.y < rect_v.top() { c.y - rect_v.top() } else { 0.0 };
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > 0.0 && dist < 170.0 {
                    let k = 1.0 - dist / 170.0;
                    let k = k * k * (3.0 - 2.0 * k);
                    bump = k;
                    if dx != 0.0 {
                        lean_t = dx.signum() * 4.0 * k;
                    }
                    self.reach_cursor += (c - self.reach_cursor) * (1.0 - (-dt * 26.0).exp()); // ≈0,35 за кадр при 60 Гц, но не зависит от частоты кадров
                }
            }
        }
        self.reach.target = bump;
        self.lean_s.target = lean_t;
        self.reach.step(dt);
        self.lean_s.step(dt);
        self.jelly.step(dt);
        let side = self.fx.is_some() && self.mode == Mode::Pill && !slim && self.toast.is_none() && !self.hidden && self.upd_anim.is_none() && self.arrive_at.is_none() && !self.game_quiet;
        self.bub_timer.target = 0.0;
        self.bub_call.target = if side && self.call_since.is_some() { 1.0 } else { 0.0 };
        self.bub_timer.step(dt);
        self.bub_call.step(dt);
        self.bub_clip.target = if side && self.hint.is_some() && now < self.hint_until { 1.0 } else { 0.0 };
        self.bub_clip.step(dt);
        let dl_now = *self.dl.lock().unwrap();
        self.bub_dl.target = if side && dl_now.is_some() { 1.0 } else { 0.0 };
        self.bub_dl.step(dt);
        self.ripple *= (-dt * 2.3).exp();
        if self.ripple < 0.03 {
            self.ripple = 0.0;
        }
        self.ripple_phase = wrap_phase(self.ripple_phase + dt * 7.5, RIPPLE_PERIOD);
        self.drip_phase = wrap_phase(self.drip_phase + dt * 2.6, DRIP_PERIOD);
        // остров-колба: жидкость внутри пилюли. Уровень что-то значит, поверхность живая.
        let flask = self.flask_on();
        let mut sloshing = false;
        if flask && !self.liq_h.is_empty() && self.liq_v.len() == self.liq_h.len() {
            let n = self.liq_h.len();
            if let Some(c) = cursor {
                // курсор рядом баламутит поверхность, как палец у воды
                let vx = c.x - self.last_cx;
                self.last_cx = c.x;
                let dy = (c.y - rect_v.center().y).abs();
                if c.x > rect_v.left() && c.x < rect_v.right() && dy < 70.0 && vx.abs() > 0.5 {
                    let i = (((c.x - rect_v.left()) / rect_v.width()) * (n as f32 - 1.0)) as usize;
                    self.liq_v[i.min(n - 1)] -= (vx.abs() * 0.9).min(14.0) * (1.0 - dy / 70.0) * 9.0;
                }
            }
            if self.media_now.as_ref().is_some_and(|m| m.playing) {
                // музыка: мелкие толчки в разных местах, как от баса
                let beat = (self.drip_phase * 2.6).sin();
                if beat > 0.985 {
                    let i = ((self.drip_phase * 37.0).sin() * 0.5 + 0.5) * (n as f32 - 1.0);
                    self.liq_v[i as usize] -= 26.0;
                }
            }
            let steps = (dt / 0.008).ceil().max(1.0) as usize;
            let hs = dt / steps as f32;
            for _ in 0..steps {
                for i in 0..n {
                    let left = self.liq_h[i.saturating_sub(1)];
                    let right = self.liq_h[(i + 1).min(n - 1)];
                    let acc = -30.0 * self.liq_h[i] - 3.2 * self.liq_v[i] + 900.0 * (left + right - 2.0 * self.liq_h[i]);
                    self.liq_v[i] += acc * hs;
                }
                for i in 0..n {
                    self.liq_h[i] = (self.liq_h[i] + self.liq_v[i] * hs).clamp(-9.0, 9.0);
                }
            }
            sloshing = self.liq_h.iter().any(|h| h.abs() > 0.06) || self.liq_v.iter().any(|v| v.abs() > 0.5);
            // уровень: трек наполняет колбу, в покое — занятая память
            let fill = if let Some(m) = self.media_now.as_ref().filter(|m| m.dur > 0.0) {
                ((if m.playing { m.pos + m.at.elapsed().as_secs_f64() } else { m.pos }) / m.dur) as f32
            } else if self.stats.mem_total > 0.0 {
                (self.stats.mem_used / self.stats.mem_total) as f32
            } else {
                0.35
            };
            let target = 0.10 + 0.80 * fill.clamp(0.0, 1.0);
            if (target - self.level).abs() > 0.003 {
                self.level += (target - self.level) * (1.0 - (-dt * 3.0).exp());
                sloshing = true;
            }
        }
        let dripping = !flask && self.mode == Mode::Pill && self.media_now.as_ref().is_some_and(|m| m.playing);
        let glowing_music = self.album.is_some() && self.media_now.as_ref().is_some_and(|m| m.playing);
        let glowing = self.glow.is_some_and(|g| g.1.elapsed().as_secs_f32() < 1.3);
        let moving = !self.hidden && (!self.reach.settled() || self.reach.v > 0.01 || !self.lean_s.settled() || !self.jelly.settled() || self.ripple > 0.0 || dripping || glowing || glowing_music || self.sound_on() || sloshing || !self.bub_timer.settled() || !self.bub_call.settled() || !self.bub_clip.settled() || !self.bub_dl.settled() || self.sheen_at.elapsed().as_secs_f32() < 0.75);
        let shape_anim = animating;
        let animating = animating || moving || self.drag.is_some();
        let scaled = rect_v.size() * self.jelly.v;
        let rect_v = Rect::from_min_size(pos2(WIN_W / 2.0 - scaled.x / 2.0 + self.lean_s.v, top_y), scaled);
        // для снимков страницы проекта: тестовая копия пишет, где сейчас корпус острова (в пикселях экрана)
        if test_mode() {
            if let Some(path) = std::env::var_os("OSTROVOK_RECT_LOG") {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                    let _ = writeln!(f, "{ms} {:.1} {:.1} {:.1} {:.1}", (base.x + rect_v.left()) * ppp, (base.y + rect_v.top()) * ppp, rect_v.width() * ppp, rect_v.height() * ppp);
                }
            }
        }

        // капли справа от пилюли: выезжают из неё и втягиваются обратно, по пути срастаясь «шейкой»
        let mut bubbles_v: Vec<(Rect, f32, u8, String)> = Vec::new();
        {
            let clock = |secs: u64| format!("{:02}:{:02}", secs / 60, secs % 60);
            let timer_text = String::new();
            let call_text = clock(self.call_since.map_or(0, |s| s.elapsed().as_secs()));
            let mut edge = rect_v.right();
            let hint_text = self.hint.as_ref().map(|h| h.label.clone()).unwrap_or_default();
            let dl_text = match dl_now {
                Some((bytes, speed)) => {
                    let size = if bytes >= 1 << 30 { format!("{:.1} ГБ", bytes as f64 / (1u64 << 30) as f64) } else { format!("{} МБ", (bytes >> 20).max(1)) };
                    let rate = if speed >= 1048576.0 { format!("{:.1} МБ/с", speed / 1048576.0) } else { format!("{:.0} КБ/с", speed / 1024.0) };
                    format!("{size} · {rate}").replace('.', ",")
                }
                None => std::mem::take(&mut self.dl_text),
            };
            if dl_now.is_some() {
                self.dl_text = dl_text.clone();
            }
            for (kind, sv, text) in [(0u8, self.bub_timer.v, timer_text), (1u8, self.bub_call.v, call_text), (2u8, self.bub_clip.v, hint_text), (3u8, self.bub_dl.v, dl_text)] {
                if sv > 0.02 {
                    let w = 44.0 + ctx.fonts(|f| f.layout_no_wrap(text.clone(), semi(13.0), fg()).size().x);
                    let r = Rect::from_min_size(pos2(edge - w + (w + 9.0) * sv.min(1.15), rect_v.center().y - 15.0), vec2(w, 30.0));
                    edge = r.right();
                    bubbles_v.push((r, sv, kind, text));
                }
            }
        }

        // с запасом: вошли в 8 точках от края, выходим только дальше 16 — иначе у края (где пилюля ещё и
        // тянется к курсору) «над островом» переключалось почти каждый кадр
        let reach_out = if self.passthrough == Some(false) { 16.0 } else { 8.0 };
        let hit_rect = if slim { rect_v.expand2(vec2(32.0, 22.0)) } else { rect_v.expand(reach_out) };
        let over = cursor.is_some_and(|c| hit_rect.contains(c) || bubbles_v.iter().any(|b| b.0.expand(reach_out - 8.0).contains(c)));
        let invisible = self.hidden || self.shot.is_some();

        // стекло: фон под окном размывает сама Windows (экран программа не снимает)
        if self.acrylic.is_none() && time > 0.15 {
            // OSTROVOK_BLUR выбирает способ размытия: acrylic, blur или off
            let tint = Some((18, 20, 28, 1));
            self.acrylic = Some(match std::env::var("OSTROVOK_BLUR").as_deref().unwrap_or(DEFAULT_BLUR) {
                "acrylic" => window_vibrancy::apply_acrylic(&*frame, tint).is_ok(),
                "blur" => window_vibrancy::apply_blur(&*frame, tint).is_ok(),
                _ => false,
            });
        }

        // настоящее окно: по размеру острова; на время анимации — по большему из двух размеров
        // Меняется сама форма (раскрытие, перетаскивание, выезжают капли) — окно только растёт и ужимается
        // одним шагом через WIN_SHRINK_AFTER покоя. «Дыхание» под музыку, рябь и наклон укладываются
        // в запас 46 точек, поэтому окно от них не меняется вовсе. Раньше размер менялся каждый кадр,
        // а при музыке — постоянно: прозрачное OpenGL-окно на смене размера показывает растянутый
        // или пустой кадр, и остров мигал.
        let bubbles_moving = !self.bub_timer.settled() || !self.bub_call.settled() || !self.bub_clip.settled() || !self.bub_dl.settled();
        let shape_busy = shape_anim || self.drag.is_some_and(|d| d.2) || bubbles_moving;
        let mut span = if shape_busy { rect_v.union(layout_v) } else { layout_v };
        for b in &bubbles_v {
            span = span.union(b.0);
        }
        if shape_busy {
            self.win_busy_at = now;
        }
        if let Some(prev) = self.win_span {
            if now.duration_since(self.win_busy_at) < WIN_SHRINK_AFTER {
                span = span.union(prev);
            } else if span != prev {
                ctx.request_repaint();
            }
        }
        if !invisible {
            self.win_span = Some(span);
        }
        if now.duration_since(self.win_busy_at) < WIN_SHRINK_AFTER {
            ctx.request_repaint_after(WIN_SHRINK_AFTER);
        }
        // Левый, правый и верхний края окна стоят на месте: окно во всю ширину поля острова (780),
        // сверху — постоянный запас; меняется только низ. Раньше окно было по ширине острова и при
        // нажатии/раскрытии/ужатии сдвигало левый край под неподвижным курсором — egui видел это как
        // движение мыши больше 6 точек, щелчок не засчитывался (пилюля только сжималась), а подсветка
        // и рисунок на кадр расходились с курсором (дрожание). Прозрачные края пропускают мышь.
        let grown = span.expand(46.0);
        // По ширине окно не меняется НИКОГДА: раньше пружина раскрытия и «желе» на миг делали панель с
        // тенью шире поля, окно расширялось влево (586 → 579 px у пользователя) и через полсекунды
        // возвращалось — прозрачное окно на каждом сдвиге показывало кадр не на месте, остров дёргался вбок
        // при раскрытии и каждой смене вкладки. Запас 24 точки покрывает обычный перелёт; если тень
        // на пике пружины шире — её край на пару кадров обрезается, это незаметно, а рывок был заметен.
        const SIDE: f32 = 24.0;
        // единственное исключение — капли справа от длинной пилюли: окно растёт только вправо, левый край
        // (от него рисуется всё) стоит на месте
        // (из придержанного span: растёт одним шагом и ужимается через WIN_SHRINK_AFTER, а не каждый кадр)
        let right = if self.mode == Mode::Pill { grown.max.x.max(WIN_W + SIDE) } else { WIN_W + SIDE };
        let win_v = Rect::from_min_max(pos2(-SIDE, grown.min.y.min(TOP - 46.0)).floor(), pos2(right, grown.max.y).ceil());
        // позиция и размер — одним SetWindowPos в целых пикселях экрана и только когда изменились:
        // раньше размер и место уходили двумя командами с дробными точками, и окно прыгало между ними
        let mut want = place::phys_rect([base.x * ppp, base.y * ppp], win_v, ppp);
        if invisible {
            want[0] = -9000;
            want[1] = 0;
        }
        let hwnd = hwnd_of(frame);
        // для проверки «окно не ездит»: тестовая копия пишет каждое перемещение окна
        if test_mode() && self.win_last != Some(want) {
            if let Some(path) = std::env::var_os("OSTROVOK_WIN_LOG") {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(f, "{} {} {} {} {}", self.mode == Mode::Panel, want[0], want[1], want[2], want[3]);
                }
            }
        }
        if self.win_last != Some(want) {
            match hwnd {
                Some(hwnd) => {
                    sys::place_window(hwnd, want);
                    self.win_by_hwnd = true;
                }
                None => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(win_v.size()));
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(want[0] as f32 / ppp, want[1] as f32 / ppp)));
                    self.win_by_hwnd = false;
                }
            }
            self.win_last = Some(want);
        }
        let pass = !over || invisible;
        // режим совместимости: без LAYERED, мышь пропускает обрезка окна по форме (ниже, после origin)
        let compat = compat_window(self.cfg.compat_win, &self.gpu);
        if compat != self.compat_win {
            self.compat_win = compat;
            if let Some(hwnd) = hwnd {
                if compat {
                    sys::clear_click_through(hwnd);
                } else {
                    sys::set_window_shape(hwnd, &[]);
                    self.shape_last.clear();
                }
            }
            self.passthrough = None;
        }
        if compat {
            // стиль не трогаем (мышь пропускает обрезка), но состояние помним — от него зависит запас
            // «над островом» (reach_out), иначе у края наведение дрожало бы
            self.passthrough = Some(pass);
        } else if self.passthrough != Some(pass) {
            match hwnd {
                Some(hwnd) => sys::set_click_through(hwnd, pass),
                None => ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(pass)),
            }
            self.passthrough = Some(pass);
        }
        // при завершении сеанса Windows несохранённое пишется прямо из оконной процедуры
        if let Some(hwnd) = hwnd_of(frame) {
            sys::watch_end_session(hwnd);
            sys::watch_flash(hwnd, ctx);
        }
        // жидкое стекло: раз в ~0,7 с (и сразу при смене размера) берём снимок экрана под островом
        // Стекло видит фон, только пока остров скрыт от захвата экрана. Если остров должен быть виден
        // на демонстрации (галочка в настройках или идёт звонок в Discord), стекло сменяется плотным корпусом.
        if time > 0.2 {
            let off = std::env::var_os("OSTROVOK_GLASS").is_some_and(|v| v == "off");
            let hide = !off && !self.cfg.capture_visible && self.call_since.is_none();
            if self.capture_req != Some(hide) {
                if let Some(hwnd) = hwnd_of(frame) {
                    self.capture_req = Some(hide);
                    self.excluded = Some(sys::set_capture_hidden(hwnd, hide) && hide);
                    if !hide {
                        self.lens_cap = None;
                        self.lens_busy = false;
                    }
                }
            }
        }
        while let Ok(f) = self.lens_rx.try_recv() {
            self.lens_busy = false;
            let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
            match &mut self.lens_tex {
                Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                None => self.lens_tex = Some(ctx.load_texture("lens", img, egui::TextureOptions::LINEAR)),
            }
            self.lens_cap = Some(Rect::from_min_max(pos2(f.cap[0], f.cap[1]), pos2(f.cap[2], f.cap[3])));
        }
        if self.excluded == Some(true) && !invisible && quiet::allowed(quiet::Job::Lens, self.fs_now) {
            const MARGIN: f32 = 28.0;
            let top = (layout_v.top() - MARGIN).max(0.0);
            let cap = Rect::from_min_max(pos2(layout_v.left() - MARGIN, top), layout_v.max + vec2(MARGIN, MARGIN));
            let px = |v: f32| (v * ppp).round() as i32;
        let panel_r = self.panel_radius();
        let radius = if self.mode == Mode::Pill { PILL_H / 2.0 } else { panel_r }.min(layout_v.height() / 2.0);
            let key = [px(base.x + cap.left()), px(base.y + cap.top()), px(cap.width()), px(cap.height()), px(radius)];
            let due = key != self.lens_key || now.duration_since(self.lens_at) >= Duration::from_millis(700);
            // поток стекла молча пропускает неудачный снимок экрана — без таймаута стекло замерзало навсегда
            let stuck = self.lens_busy && now.duration_since(self.lens_at) >= Duration::from_secs(3);
            if due && (!self.lens_busy || stuck) {
                self.lens_key = key;
                self.lens_at = now;
                self.lens_busy = true;
                let _ = self.lens_tx.send(glass::Req {
                    x: key[0],
                    y: key[1],
                    w: key[2],
                    h: key[3],
                    ix: ((layout_v.left() - cap.left()) * ppp) as f64,
                    iy: ((layout_v.top() - cap.top()) * ppp) as f64,
                    iw: (layout_v.width() * ppp) as f64,
                    ih: (layout_v.height() * ppp) as f64,
                    rr: (radius * ppp) as f64,
                    cap: [cap.left(), cap.top(), cap.right(), cap.bottom()],
                    soft: if self.mode == Mode::Pill { 3 } else { (13.0 * ppp) as usize },
                });
            }
        }

        // рисуем относительно того места, где окно находится на самом деле в этом кадре
        // Если окно ставили сами через SetWindowPos, оно уже стоит в запрошенном месте, а inner_rect
        // от winit узнает об этом только в следующем кадре — рисование от него давало сдвиг на кадр.
        // Начало — из тех целых пикселей, куда окно поставлено на самом деле (want), иначе при масштабе
        // 125–150 % остров съезжал на полпикселя и дрожал на 1 px при каждой смене размера.
        let origin = match ctx.input(|i| i.viewport().inner_rect) {
            _ if self.win_by_hwnd && !invisible => pos2(want[0] as f32 / ppp - base.x, want[1] as f32 / ppp - base.y),
            Some(actual) if !invisible => actual.min - base.to_vec2(),
            _ => win_v.min,
        };
        let rect = rect_v.translate(-origin.to_vec2());
        let layout = layout_v.translate(-origin.to_vec2());
        self.pill_rect = rect;
        self.bubbles = bubbles_v.into_iter().map(|(r, sv, kind, text)| (r.translate(-origin.to_vec2()), sv, kind, text)).collect();
        let ear = notch_ear(docked_top, slim, self.mode == Mode::Pill, rect.height());
        // Передаём окну зимы (winter.rs) HWND и реальный прямоугольник островка в пикселях экрана,
        // чтобы снег всегда оставался ПОД островком, а сугробы на окнах обрезались за ним.
        let island_rect = if invisible || self.hidden {
            None
        } else {
            Some([
                want[0] + (rect.left() * ppp).round() as i32,
                want[1] + (rect.top() * ppp).round() as i32,
                want[0] + (rect.right() * ppp).round() as i32,
                want[1] + (rect.bottom() * ppp).round() as i32,
            ])
        };
        winter::set_island(hwnd.unwrap_or(0), island_rect);
        let snap_guide = self.drag_snap.filter(|_| self.drag.is_some_and(|d| d.2));
        // режим совместимости: окно обрезано по корпусу острова, вогнутым «ушкам» чёлки, каплям и
        // подсказкам магнита (в пикселях окна). Пока идёт смена формы (shape_busy — НЕ фоновая музыка),
        // регион только растёт; точная форма ставится после WIN_SHRINK_AFTER покоя.
        if self.compat_win && !invisible {
            if let Some(hwnd) = hwnd {
                let px = |v: f32| (v * ppp).round() as i32;
                let radius = if self.mode == Mode::Pill { rect.height() / 2.0 } else { self.panel_radius().min(rect.height() / 2.0) };
                let ear_px = if ear > 0.5 { px(ear) } else { 0 };
                let mut shape = vec![sys::ShapePart {
                    l: px(rect.left()),
                    t: px(rect.top()),
                    r: px(rect.right()),
                    b: px(rect.bottom()),
                    rad: px(radius),
                    ear: ear_px,
                }];
                for (r, ..) in &self.bubbles {
                    shape.push(sys::ShapePart {
                        l: px(r.left() - 1.0),
                        t: px(r.top() - 1.0),
                        r: px(r.right() + 1.0),
                        b: px(r.bottom() + 1.0),
                        rad: px(r.height() / 2.0 + 1.0),
                        ear: 0,
                    });
                }
                if let Some(sr) = snap_guide {
                    if sr.x == Some(place::SnapX::Center) {
                        let cx = rect.center().x;
                        shape.push(sys::ShapePart { l: px(cx - 2.0), t: px(rect.top() - 8.0), r: px(cx + 2.0), b: px(rect.top() - 1.0), rad: 1, ear: 0 });
                        shape.push(sys::ShapePart { l: px(cx - 2.0), t: px(rect.bottom() + 1.0), r: px(cx + 2.0), b: px(rect.bottom() + 8.0), rad: 1, ear: 0 });
                    }
                    if let Some(lbl) = sr.label() {
                        let tw = ctx.fonts(|f| f.layout_no_wrap(lbl.to_string(), semi(10.5), fg()).size().x);
                        let badge = Rect::from_center_size(pos2(rect.center().x, rect.bottom() + 16.0), vec2(tw + 14.0, 18.0));
                        shape.push(sys::ShapePart {
                            l: px(badge.left() - 1.0),
                            t: px(badge.top() - 1.0),
                            r: px(badge.right() + 1.0),
                            b: px(badge.bottom() + 1.0),
                            rad: px(10.0),
                            ear: 0,
                        });
                    }
                }
                // Точный регион без удержания старого (расширенного) силуэта: иначе при сжатии
                // пилюли или закрытии панели на AMD/Intel остаются чёрные «крылья»/прямоугольник.
                // SetWindowRgn вызывается с bRedraw=false и только когда форма реально изменилась.
                if shape != self.shape_last {
                    sys::set_window_shape(hwnd, &shape);
                    self.shape_last = shape;
                }
            }
        }
        let cursor_win = cursor.map(|c| c - origin.to_vec2());
        let playing_now = self.media_now.as_ref().is_some_and(|m| m.playing);
        // в режиме совместимости корпус не тянется к курсору, не идёт рябью и не капает: эти изгибы
        // выходят за обрезку окна и срезались бы рваным краем
        let flat = self.compat_win;
        self.warp = Warp {
            reach: if flat { 0.0 } else { self.reach.v },
            cursor: self.reach_cursor - origin.to_vec2(),
            ripple: if flat || self.mode != Mode::Pill { 0.0 } else { self.ripple },
            phase: self.ripple_phase,
            drip: if dripping && !flat { 1.6 } else { 0.0 },
            drip_phase: self.drip_phase,
        };
        self.lens_draw = match (self.excluded, self.lens_cap) {
            (Some(true), Some(cap)) if self.lens_tex.is_some() => Some(cap.translate(-origin.to_vec2())),
            _ => None,
        };

        // карточка снимка висит несколько секунд и уходит сама, если к ней не подошли
        if self.mode == Mode::Panel && self.tab == Tab::Shot && self.sticky && self.shot_card.as_ref().is_none_or(|c| now > c.until) && std::env::var_os("OSTROVOK_DEMO").is_none() {
            self.mode = Mode::Pill;
            self.sticky = false;
        }
        // панель сворачивается, когда курсор ушёл
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        match self.mode {
            Mode::Panel => {
                let fg = sys::we_are_foreground();
                if self.was_foreground && !fg && !over && !self.sticky && std::env::var_os("OSTROVOK_DEMO").is_none() {
                    self.mode = Mode::Pill;
                }
                self.was_foreground = fg;
                if over {
                    self.outside_since = None;
                    self.sticky = false;
                } else if !self.sticky {
                    let since = *self.outside_since.get_or_insert(now);
                    let typing = ctx.memory(|m| m.focused().is_some()) && focused;
                    if now.duration_since(since) > Duration::from_millis(900) && !typing && std::env::var_os("OSTROVOK_DEMO").is_none() {
                        self.mode = Mode::Pill;
                    }
                }
            }
            Mode::Palette => {
                if !focused && now.duration_since(self.palette_at) > Duration::from_millis(700) {
                    self.mode = Mode::Pill;
                }
            }
            Mode::Pill => {
                self.outside_since = None;
                self.was_foreground = false;
            }
        }

        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
            if invisible {
                return;
            }
            let radius = if self.mode == Mode::Pill { PILL_H / 2.0 } else { self.panel_radius() }.min(rect.height() / 2.0);
            let to_cursor = d - (rect_v.center() - home);
            let light = if dist < 700.0 && to_cursor.length() > 1.0 { to_cursor.normalized() } else { vec2(-0.5, -0.86) };
            let body_dim = 255;
            let mut rain_pass: Option<(Arc<fx::Fx>, fx::Params, f32, u8)> = None;
            match self.fx.clone() {
                Some(fx) => {
                    // форма: пилюля и капли рядом с ней; видеокарта сама срастит их
                    let mut blobs = [[0.0f32; 4]; fx::MAX_BLOBS];
                    let mut radii = [0.0f32; fx::MAX_BLOBS];
                    // на ходу корпус чуть сплющивается, как тянущаяся резина
                    let squash = (self.vel.x.abs() / 420.0).min(3.2).min(rect.height() * 0.12);
                    blobs[0] = [rect.center().x, rect.center().y, rect.width() / 2.0, rect.height() / 2.0 - squash];
                    radii[0] = radius;
                    let mut count = 1;
                    for (r, _, _, _) in self.bubbles.iter().take(fx::MAX_BLOBS - 1) {
                        blobs[count] = [r.center().x, r.center().y, r.width() / 2.0, r.height() / 2.0];
                        radii[count] = 15.0;
                        count += 1;
                    }
                    let unit = |c: [u8; 3], a: f32| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, a];
                    let glow = match (self.glow, self.album.filter(|_| playing_now)) {
                        (Some((c, at)), _) if at.elapsed().as_secs_f32() < 1.3 => unit([c.r(), c.g(), c.b()], 0.9 * (1.0 - at.elapsed().as_secs_f32() / 1.3).powi(3)),
                        (_, Some(c)) => unit(c, 0.16 + 0.05 * (self.drip_phase * 0.7).sin() + 0.14 * self.beat),
                        _ => [0.0; 4],
                    };
                    let light_at = cursor_win.unwrap_or(rect.center() + vec2(-200.0, -300.0));
                    let params = fx::Params {
                        blobs,
                        radius: radii,
                        count: count as i32,
                        merge: 0.0,
                        time: anim_t(time),
                        ripple: if self.mode != Mode::Pill { 0.0 } else { self.ripple },
                        light: [light_at.x, light_at.y],
                        cap: self.lens_draw.map_or([0.0; 4], |c| [c.left(), c.top(), c.right(), c.bottom()]),
                        has_tex: self.lens_draw.is_some(),
                        // у открытой панели стекло светлее самого тёмного фона: на чёрном окне она остаётся видна
                        tint: {
                            let lift = self.mode != Mode::Pill && self.lens_draw.is_some();
                            glass_rgb().map(|c| if lift { c as f32 / 255.0 * 2.3 + 0.04 } else { c as f32 / 255.0 })
                        },
                        // со снимком фона — доля затемнения; без него (остров виден на записи) — плотность корпуса:
                        // сквозь него просвечивает сам экран
                        dim: {
                            // t — прозрачность из настроек, 0…1
                            let t = self.clearness() as f32 / 100.0;
                            match (self.lens_draw.is_some(), self.mode == Mode::Pill) {
                                (true, true) => 0.48 - 0.34 * t,
                                // открытая панель: плотное матовое стекло, чтобы текст с фона не мешал читать
                                (true, false) => (0.94 - 0.14 * t).clamp(0.80, 0.94),
                                // без снимка фона на светлых обоях пилюля серела — держим плотный тёмный корпус
                                (false, true) => if theme().flat { 0.94 } else { 0.96 - 0.14 * t },
                                // без снимка фона размытия нет, поэтому плотный обсидиановый корпус без чужого текста
                                (false, false) => 0.965,
                            }
                        },
                        glow,
                        thick: if slim {
                            1.5
                        } else if self.mode == Mode::Pill {
                            7.0
                        } else {
                            10.0
                        },
                        sheen: self.sheen_at.elapsed().as_secs_f32() / 0.7,
                        rim: {
                            let base = if slim { 0.20 } else if self.mode == Mode::Pill { 0.12 } else { 0.14 };
                            base * (self.rim_pct() as f32 / 100.0)
                        },
                        ear,
                        compat: self.compat_win,
                    };
                    let tex_id = self.lens_tex.as_ref().map(|t| t.id());
                    let _ = (light, body_dim);
                    let wet = self.precipitation();
                    // Живая погода рисуется только в сложенной пилюле — в поиске и открытых вкладках
                    // капли, полосы и иней не должны перекрывать текст и кнопки.
                    if wet > 0 && !slim && self.mode == Mode::Pill {
                        rain_pass = Some((fx.clone(), params, 1.0, wet));
                    }
                    ui.painter().add(egui::PaintCallback {
                        rect: ui.max_rect(),
                        callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
                            let vp = info.viewport_in_pixels();
                            let tex = tex_id.and_then(|id| painter.texture(id));
                            fx.paint(painter.gl(), tex, vp.left_px as f32, (vp.from_bottom_px + vp.height_px) as f32, info.pixels_per_point, &params);
                        })),
                    });
                }
                None => self.draw_glass(ui.painter(), rect, radius, light, body_dim),
            }

            let look = vec2((d.x / 45.0).clamp(-2.6, 2.6), (d.y / 45.0).clamp(-2.2, 2.2));
            let face_at = rect.min + if self.mode == Mode::Pill { vec2(12.0, 9.0) } else { vec2(22.0, 17.0) };

            match self.mode {
                Mode::Pill => {
                    let island = ui.interact(rect, Id::new("island"), Sense::click());
                    let face = ui.interact(Rect::from_min_size(face_at, vec2(38.0, 18.0)).expand(4.0), Id::new("face"), Sense::click());
                    // «под курсором» считается по самой пилюле, а не по виджету: кнопки плеера лежат поверх
                    // и иначе перехватывали бы наведение — пилюля мигала бы между названием и кнопками
                    let reach = if self.hover_was { 7.0 } else { 0.0 };
                    // по настоящему курсору (в тех же координатах, что и рисунок), а не по событиям окна:
                    // пока окно пропускает мышь, событий нет, и egui помнит устаревшее положение
                    let hot = cursor_win.is_some_and(|c| rect.expand(reach).contains(c));
                    self.jelly.target = if island.is_pointer_button_down_on() || face.is_pointer_button_down_on() { 0.94 } else if hot { 1.045 } else { 1.0 };
                    if hot && !self.hover_was {
                        self.sheen_at = now;
                    }
                    self.hover_was = hot;
                    // колесо мыши над островом меняет общую громкость
                    let wheel = if hot { ui.input(|i| i.raw_scroll_delta.y) } else { 0.0 };
                    if wheel != 0.0 {
                        if let Some((level, _)) = sys::volume() {
                            let v = (level + wheel.signum() * 0.02).clamp(0.0, 1.0);
                            sys::set_volume(v);
                        }
                    }
                    if island.is_pointer_button_down_on() && !face.is_pointer_button_down_on() {
                        self.drag_begin(ppp);
                    }
                    if self.drag_eat || self.drag.is_some_and(|d| d.2) {
                        // перетаскивали — это не щелчок
                    } else if face.clicked() {
                        self.next_emotion(now);
                        self.splash(0.12, 90.0);
                        self.jelly.vel += 1.4;
                        self.ripple = (self.ripple + 2.5).min(7.0);
                    } else if island.clicked() {
                        self.open_panel_from_pill();
                    }
                    match &self.toast {
                        Some(t) if t.compact => {
                            let p = ui.painter().with_clip_rect(rect);
                            let cy = rect.center().y;
                            let tone = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
                            p.text(pos2(rect.left() + 24.0, cy), Align2::CENTER_CENTER, t.glyph, FontId::proportional(16.0), tone);
                            match t.level {
                                Some(level) => {
                                    let mut x0 = rect.left() + 46.0;
                                    if !t.title.is_empty() {
                                        x0 = p.text(pos2(x0 - 2.0, cy), Align2::LEFT_CENTER, &t.title, semi(13.0), fg()).right() + 12.0;
                                    }
                                    let track = Rect::from_min_max(pos2(x0, cy - 3.0), pos2(rect.right() - 54.0, cy + 3.0));
                                    p.rect_filled(track, Rounding::same(3.0), rgba(255, 255, 255, 34));
                                    let shown = ui.ctx().animate_value_with_time(Id::new("hud-level"), level.clamp(0.0, 1.0), 0.10);
                                    if shown > 0.005 {
                                        p.rect_filled(Rect::from_min_max(track.min, pos2(track.left() + (track.width() * shown).max(6.0), track.bottom())), Rounding::same(3.0), tone);
                                    }
                                    p.text(pos2(rect.right() - 18.0, cy), Align2::RIGHT_CENTER, format!("{:.0}", level * 100.0), semi(13.5), fg());
                                }
                                None => {
                                    p.text(pos2(rect.left() + 44.0, cy), Align2::LEFT_CENTER, &t.title, semi(13.5), fg());
                                }
                            }
                        }
                        Some(t) => {
                            let p = ui.painter().with_clip_rect(rect);
                            let at = pos2(rect.left() + 29.0, rect.center().y);
                            match (&self.thumb, t.cover) {
                                (Some(tex), true) => rounded_image(&p, tex, Rect::from_center_size(at, vec2(36.0, 36.0)), 10.0),
                                _ => {
                                    let dark = [t.color[0] / 3 * 2, t.color[1] / 3 * 2, t.color[2] / 3 * 2];
                                    icon_disc(&p, at, 18.0, t.color, dark, t.glyph, 16.0);
                                }
                            }
                            let lone = t.text.is_empty();
                            p.text(pos2(rect.left() + 58.0, rect.center().y - if lone { 0.0 } else { 9.0 }), Align2::LEFT_CENTER, &t.title, semi(13.5), fg());
                            if !lone {
                                p.text(pos2(rect.left() + 58.0, rect.center().y + 10.0), Align2::LEFT_CENTER, &t.text, FontId::proportional(12.0), dim());
                            }
                        }
                        None if rect.height() < 22.0 => {
                            // свёрнутая тонкая полоска: тонкая стеклянная капсула + мини-точка статуса при событии
                            let p = ui.painter();
                            let hr = rect.height() * 0.5;
                            p.rect_filled(rect, Rounding::same(hr), rgba(20, 21, 26, 175));
                            p.rect_stroke(rect, Rounding::same(hr), Stroke::new(1.0_f32, rgba(255, 255, 255, 42)));
                            let dot = if !self.in_use.1.is_empty() {
                                Some(Color32::from_rgb(0x30, 0xD1, 0x58))
                            } else if !self.in_use.0.is_empty() {
                                Some(Color32::from_rgb(0xFF, 0x9F, 0x0A))
                            } else if self.inbox_unread > 0 {
                                Some(accent())
                            } else if playing_now {
                                Some(rgba(255, 255, 255, 165))
                            } else {
                                None
                            };
                            if let Some(c) = dot {
                                p.circle_filled(rect.center(), (hr - 0.6).clamp(1.2, 2.2), c);
                            }
                        }
                        None => {
                            self.draw_pill(ui, rect, &segs, time);
                            self.draw_face(ui.painter(), face_at, look, now);
                        }
                    }
                    // содержимое капель проявляется, когда капля уже отделилась
                    let (mut open_timer, mut run_hint, mut open_dl) = (false, false, false);
                    for (i, (r, sv, kind, text)) in self.bubbles.iter().enumerate() {
                        let a = ((sv - 0.55) / 0.45).clamp(0.0, 1.0);
                        if a <= 0.0 {
                            continue;
                        }
                        let (glyph, color) = match (*kind, &self.hint) {
                            (0, _) => ("\u{E916}", Color32::from_rgb(0xFF, 0xB3, 0x40)),
                            (2, Some(h)) => (h.glyph, Color32::from_rgb(h.color[0], h.color[1], h.color[2])),
                            (3, _) => ("\u{E896}", Color32::from_rgb(0x5A, 0xAB, 0xFF)),
                            _ => ("\u{E720}", Color32::from_rgb(0x9A, 0xA3, 0xFF)),
                        };
                        let fade = |c: Color32| rgba(c.r(), c.g(), c.b(), (a * 255.0) as u8);
                        ui.painter().text(pos2(r.left() + 18.0, r.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), fade(color));
                        ui.painter().text(pos2(r.left() + 31.0, r.center().y), Align2::LEFT_CENTER, text, semi(13.0), fade(fg()));
                        if *kind != 1 && ui.interact(*r, Id::new(("bubble", i)), Sense::click()).clicked() {
                            if *kind == 0 {
                                open_timer = true;
                            } else {
                                if *kind == 3 {
                                    open_dl = true;
                                } else {
                                    run_hint = true;
                                }
                            }
                        }
                    }
                    if open_dl {
                        sys::open(&format!("{}\\Downloads", std::env::var("USERPROFILE").unwrap_or_default()));
                    }
                    if run_hint {
                        if let Some(h) = self.hint.clone() {
                            self.do_hint(h.act);
                        }
                    }
                    if open_timer {
                        self.mode = Mode::Panel;
                        self.tab = Tab::Home;
                    }
                }
                Mode::Panel => {
                    let inner = Rect::from_min_max(layout.min + vec2(22.0, 12.0), layout.max - vec2(22.0, 18.0));
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                    child.set_clip_rect(rect.shrink(2.0));
                    child.set_opacity(mode_t);
                    self.ui_panel(&mut child, ctx);
                    // ручка сверху по центру: тянуть — двигать остров, двойной щелчок — на место
                    let grip = Rect::from_center_size(pos2(rect.center().x, rect.top() + 6.0), vec2(56.0, 12.0));
                    let g = ui.interact(grip, Id::new("grip"), Sense::click());
                    let col = if let Some(sr) = self.drag_snap.filter(|_| self.drag.is_some_and(|d| d.2)) {
                        if sr.x == Some(place::SnapX::Center) || sr.y == Some(place::SnapY::Top) { accent() } else { Color32::from_white_alpha(150) }
                    } else if g.hovered() || self.drag.is_some() {
                        Color32::from_white_alpha(120)
                    } else {
                        Color32::from_white_alpha(46)
                    };
                    ui.painter().rect_filled(Rect::from_center_size(grip.center(), vec2(36.0, 4.0)), 2.0, col);
                    if self.drag_eat {
                    } else if g.double_clicked() {
                        self.spot_reset();
                    } else if g.is_pointer_button_down_on() {
                        self.drag_begin(ppp);
                    }
                    let face = ui.interact(Rect::from_min_size(face_at, vec2(38.0, 18.0)).expand(4.0), Id::new("face"), Sense::click());
                    if face.clicked() {
                        self.next_emotion(now);
                    }
                    self.draw_face(&ui.painter().with_clip_rect(rect), face_at, look, now);
                }
                Mode::Palette => {
                    let inner = Rect::from_min_max(layout.min + vec2(16.0, 12.0), layout.max - vec2(12.0, 8.0));
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                    child.set_clip_rect(rect.shrink(2.0));
                    child.set_opacity(mode_t);
                    self.ui_palette(&mut child);
                }
            }
            // визуальная подсветка активного магнита (верх/низ/центр/лево/право) при перетаскивании
            if let Some(sr) = self.drag_snap.filter(|_| self.drag.is_some_and(|d| d.2)) {
                let p = ui.painter();
                let a = accent();
                let stroke = Stroke::new(2.0_f32, rgba(a.r(), a.g(), a.b(), 230));
                let pad = radius.min(rect.width() * 0.28).min(rect.height() * 0.4);
                if sr.y == Some(place::SnapY::Top) {
                    p.line_segment([pos2(rect.left() + pad, rect.top() + 0.5), pos2(rect.right() - pad, rect.top() + 0.5)], stroke);
                }
                if sr.y == Some(place::SnapY::Bottom) {
                    p.line_segment([pos2(rect.left() + pad, rect.bottom() - 0.5), pos2(rect.right() - pad, rect.bottom() - 0.5)], stroke);
                }
                if sr.x == Some(place::SnapX::Left) {
                    p.line_segment([pos2(rect.left() + 0.5, rect.top() + pad), pos2(rect.left() + 0.5, rect.bottom() - pad)], stroke);
                }
                if sr.x == Some(place::SnapX::Right) {
                    p.line_segment([pos2(rect.right() - 0.5, rect.top() + pad), pos2(rect.right() - 0.5, rect.bottom() - pad)], stroke);
                }
                if sr.x == Some(place::SnapX::Center) {
                    let cx = rect.center().x;
                    p.line_segment([pos2(cx, rect.top() - 7.0), pos2(cx, rect.top() - 1.5)], Stroke::new(2.0_f32, rgba(a.r(), a.g(), a.b(), 220)));
                    p.line_segment([pos2(cx, rect.bottom() + 1.5), pos2(cx, rect.bottom() + 7.0)], Stroke::new(2.0_f32, rgba(a.r(), a.g(), a.b(), 220)));
                }
                if let Some(lbl) = sr.label() {
                    let tw = p.layout_no_wrap(lbl.to_string(), semi(10.5), fg()).size().x;
                    let badge = Rect::from_center_size(pos2(rect.center().x, rect.bottom() + 16.0), vec2(tw + 14.0, 18.0));
                    p.rect_filled(badge, Rounding::same(9.0), rgba(14, 15, 18, 225));
                    p.rect_stroke(badge, Rounding::same(9.0), Stroke::new(1.0_f32, rgba(a.r(), a.g(), a.b(), 150)));
                    p.text(badge.center(), Align2::CENTER_CENTER, lbl, semi(10.5), fg());
                }
            }
            // Живая погода поверх островка (дождь с преломлением или снег с инеем строго внутри формы)
            if let Some((rfx, rparams, strength, wet_kind)) = rain_pass {
                ui.painter().add(egui::PaintCallback {
                    rect: ui.max_rect(),
                    callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
                        let vp = info.viewport_in_pixels();
                        rfx.paint_weather(painter.gl(), [vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px], info.pixels_per_point, &rparams, strength, wet_kind);
                    })),
                });
            }
        });

        if self.mode != Mode::Panel || self.tab != Tab::Sound {
            self.audio_bind_target = None;
            self.audio_bind_hint = None;
        }
        // частота перерисовки: быстро только когда есть на что смотреть
        let playing = self.media_now.as_ref().is_some_and(|m| m.playing);
        let karaoke_live = self.mode == Mode::Pill && playing && !self.hover_was && self.cfg.lyrics && !self.cfg.no_pill_lyrics && !self.lyrics.is_empty();
        let transition = shape_anim || !self.reach.settled() || !self.lean_s.settled() || !self.jelly.settled() || self.toast.is_some() || mode_t < 1.0
            || !self.bub_timer.settled() || !self.bub_call.settled() || !self.bub_clip.settled() || !self.bub_dl.settled();
        // только фоновые украшения: пилюля «дышит» под звук, эквалайзер, капли, отблеск — никто её не трогает
        // и форма не меняется. Им хватает 30 кадров: раньше они шли с частотой монитора (144+ на игровом),
        // и пилюля под голос в Discord ела ~22 % ядра и 10 % видеокарты
        let ambient = ambient_frames(animating, transition, self.drag.is_some(), self.shot.is_some());
        // двигался ли курсор с прошлого кадра (больше полпикселя)
        let cursor_moved = match (cursor, self.cursor_seen) {
            (Some(a), Some(b)) => (a - b).length() > 0.5,
            (a, b) => a.is_some() != b.is_some(),
        };
        self.cursor_seen = cursor;
        // «двигался недавно» — с удержанием 250 мс: медленное движение даёт за кадр меньше полпикселя,
        // и без удержания частота прыгала бы между 16 и 50 мс, а блик дёргался
        if cursor_moved {
            self.cursor_moved_at = Some(now);
        }
        let cursor_recent = self.cursor_moved_at.is_some_and(|t| now.duration_since(t) < Duration::from_millis(250));
        let want = if self.hidden && self.shot.is_none() && !animating {
            // остров спрятан (полноэкранная игра): кадры не нужны, только изредка проверяем, не пора ли показаться
            quiet::GAME_FRAME
        } else if ambient {
            AMBIENT_FRAME
        } else if animating || self.shot.is_some() {
            // переходы — до ~120 кадров (без вертикальной синхронизации ZERO означало бы «без предела»)
            FAST_FRAME
        } else if karaoke_live {
            // плавный бегущий край караоке в пилюле (~50 кадров)
            Duration::from_millis(20)
        } else if self.mode != Mode::Pill || playing {
            // открытая панель без анимаций: наведение и щелчки egui перерисует сам по событиям мыши,
            // а живому содержимому (ход трека, часы, графики) хватает 30 кадров
            AMBIENT_FRAME
        } else if dist < 420.0 && cursor_recent {
            // курсор рядом и двигается — блик на стекле и тяга к курсору идут плавно
            Duration::from_millis(16)
        } else if dist < 420.0 {
            // курсор рядом, но стоит — рисовать нечего, только ловим начало движения
            Duration::from_millis(50)
        } else if self.precipitation() == 1 {
            // плавный ход дождевых капель по стеклу (~50 кадров)
            Duration::from_millis(20)
        } else if self.precipitation() > 0 {
            // плавный снегопад с вращением снежинок (~40 кадров)
            Duration::from_millis(25)
        } else {
            Duration::from_millis(90)
        };
        // в игре — не чаще раза в 2 с, пока остров не трогают и он не меняет форму (выход из игры будит поток наблюдения);
        // постоянные украшения (капли, свечение под музыку) остаются под ограничением
        let interacting = !self.hidden && (over || transition || self.mode != Mode::Pill || self.drag.is_some() || self.shot.is_some());
        let mut after = quiet::repaint_after(self.fs_now, interacting, want);
        // срок для следующего кадра без ввода: переходы (FAST_FRAME) — без ожидания, остальное — по want,
        // но не дольше 50 мс (сообщения потоков — новая песня, загрузка — не ждут дольше)
        // кадр сразу после ввода тоже без ожидания: щелчок мог начать переход (раскрытие, смена
        // вкладки), а want посчитан ещё до интерфейса и об этом не знает
        self.pace = if want <= FAST_FRAME || !quiet_frame { MIN_FRAME_GAP } else { want.min(Duration::from_millis(50)) };
        if test_mode() {
            let why = format!(
                "want={}ms anim={animating} shape={shape_anim} moving={moving} reach={} lean={} jelly={} toast={} mode_t={mode_t:.2} bub={}",
                want.as_millis(),
                !self.reach.settled() || self.reach.v > 0.01,
                !self.lean_s.settled(),
                !self.jelly.settled(),
                self.toast.is_some(),
                !(self.bub_timer.settled() && self.bub_call.settled() && self.bub_clip.settled() && self.bub_dl.settled())
            );
            let causes: Vec<String> = ctx.repaint_causes().iter().map(|c| c.to_string()).collect();
            if let Ok(mut w) = PROF_WHY.lock() {
                if !causes.is_empty() {
                    *w = format!("{why} | causes: {}", causes.join(", "));
                } else if !w.contains("causes") {
                    *w = why;
                }
            }
        }
        if self.fs_now && !self.hidden && cursor.is_some_and(|c| (c - rect_v.center()).length() < 200.0) {
            // остров виден поверх игры и курсор рядом: замечаем наведение до клика (иначе клик уйдёт в игру)
            after = after.min(Duration::from_millis(100));
        }
        ctx.request_repaint_after(after);
    }
}

impl App {
    /// Корпус острова: толстое матовое стекло. Фон под ним размывает сама Windows; здесь рисуется
    /// объём — светлая кромка, радужный отблеск по ободку, мягкое свечение толщины и тень в глубине.
    fn draw_glass(&self, p: &egui::Painter, rect: Rect, r: f32, light: Vec2, _body: u8) {
        use egui::epaint::{Vertex, WHITE_UV};
        const N: usize = 14;
        fn strip(mesh: &mut egui::Mesh, rings: &[Vec<(Pos2, Color32)>]) {
            let base = mesh.vertices.len() as u32;
            let m = rings[0].len() as u32;
            for ring in rings {
                for (pos, color) in ring {
                    mesh.vertices.push(Vertex { pos: *pos, uv: WHITE_UV, color: *color });
                }
            }
            for li in 0..rings.len() as u32 - 1 {
                for i in 0..m {
                    let (a, b) = (base + li * m + i, base + li * m + (i + 1) % m);
                    mesh.indices.extend_from_slice(&[a, b, a + m, b, b + m, a + m]);
                }
            }
        }
        // тень под островом и цветная вспышка при событиях
        let round = Rounding::same(r);
        // Две тени, как у окон системы: узкая у самого края и широкая еле заметная. Раньше была одна
        // плотная (120) и широкая — на светлом фоне вокруг острова стояла серая муть с видимой границей.
        // Тень сжата внутрь (spread < 0), чтобы под полупрозрачным корпусом не темнело.
        let contact = egui::epaint::Shadow { offset: vec2(0.0, 2.0), blur: 8.0, spread: -1.0, color: rgba(0, 0, 0, 60) };
        let ambient = egui::epaint::Shadow { offset: vec2(0.0, 8.0), blur: 28.0, spread: -6.0, color: rgba(0, 0, 0, 34) };
        p.add(ambient.as_shape(rect, round));
        p.add(contact.as_shape(rect, round));
        if let (Some(c), true) = (self.album, self.media_now.as_ref().is_some_and(|m| m.playing)) {
            // цветное свечение под музыку: лёгкое, без «пятна» вокруг всего острова
            let breathe = 0.5 + 0.5 * (self.drip_phase * 0.7).sin();
            let aura = egui::epaint::Shadow { offset: vec2(0.0, 2.0), blur: 18.0 + 4.0 * breathe + 8.0 * self.beat, spread: -4.0, color: rgba(c[0], c[1], c[2], (28.0 + 18.0 * breathe + 40.0 * self.beat).min(255.0) as u8) };
            p.add(aura.as_shape(rect, round));
        }
        if let Some((color, at)) = self.glow {
            let t = at.elapsed().as_secs_f32() / 1.3;
            if t < 1.0 {
                let k = (1.0 - t).powi(3);
                let flash = egui::epaint::Shadow { offset: Vec2::ZERO, blur: 26.0 + 16.0 * k, spread: 2.0 * k, color: rgba(color.r(), color.g(), color.b(), (210.0 * k) as u8) };
                p.add(flash.as_shape(rect, round));
            }
        }

        // контур острова с «жидкой» деформацией: течение к курсору, рябь, капли под музыку
        let wp = self.warp;
        let pts_of = |inset: f32| -> Vec<(Pos2, Vec2)> {
            let c = contour(rect, r, inset.min(r - 0.5), N);
            let len = c.len() as f32;
            c.into_iter().enumerate().map(|(i, (pos, n))| (wp.apply(rect, pos, n, i as f32 / len), n)).collect()
        };
        let ring = |inset: f32, color: &dyn Fn(Pos2, Vec2) -> Color32| -> Vec<(Pos2, Color32)> { pts_of(inset).into_iter().map(|(pos, n)| (pos, color(pos, n))).collect() };
        let white = |a: f32| rgba(255, 255, 255, (a.clamp(0.0, 1.0) * 255.0) as u8);
        let black = |a: f32| rgba(0, 0, 0, (a.clamp(0.0, 1.0) * 255.0) as u8);
        let lens = self.lens_tex.as_ref().zip(self.lens_draw);
        let glass = self.acrylic == Some(true) || lens.is_some();
        if let Some((tex, cap)) = lens {
            let mut back = egui::Mesh::with_texture(tex.id());
            let uv = |q: Pos2| pos2(((q.x - cap.left()) / cap.width()).clamp(0.0, 1.0), ((q.y - cap.top()) / cap.height()).clamp(0.0, 1.0));
            let pts = pts_of(0.0);
            let count = pts.len() as u32;
            for (pos, _) in &pts {
                back.vertices.push(Vertex { pos: *pos, uv: uv(*pos), color: Color32::WHITE });
            }
            back.vertices.push(Vertex { pos: rect.center(), uv: uv(rect.center()), color: Color32::WHITE });
            for i in 0..count {
                back.indices.extend_from_slice(&[i, (i + 1) % count, count]);
            }
            p.add(egui::Shape::mesh(back));
        }

        // тело: глубокий дымчатый графит (без синевы и коричневой мути), чуть светлее сверху
        let gt = glass_rgb();
        let body_at = |pos: Pos2| {
            let k = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
            let lift = 10.0 * (1.0 - k);
            let r = (gt[0] as f32 + lift).min(255.0) as u8;
            let g = (gt[1] as f32 + lift).min(255.0) as u8;
            let b = (gt[2] as f32 + lift).min(255.0) as u8;
            if glass {
                let a = if lens.is_some() { (148.0 + 36.0 * k) as u8 } else { 164 };
                rgba(r, g, b, a)
            } else {
                Color32::from_rgb(r, g, b)
            }
        };
        let mut mesh = egui::Mesh::default();
        strip(&mut mesh, &[ring(-1.0, &|_, _| Color32::TRANSPARENT), ring(0.0, &|pos, _| body_at(pos))]);
        let base = mesh.vertices.len() as u32;
        let edge = pts_of(0.0);
        let m = edge.len() as u32;
        for (pos, _) in &edge {
            mesh.vertices.push(Vertex { pos: *pos, uv: WHITE_UV, color: body_at(*pos) });
        }
        mesh.vertices.push(Vertex { pos: rect.center(), uv: WHITE_UV, color: body_at(rect.center()) });
        for i in 0..m {
            mesh.indices.extend_from_slice(&[base + i, base + (i + 1) % m, base + m]);
        }

        if self.flask_on() {
            // жидкость: столбцы от поверхности до дна, обрезанные по форме капсулы
            let c = self.liquid_color();
            let (x0, x1) = (rect.left() + 2.5, rect.right() - 2.5);
            let cols = ((x1 - x0) / 3.0).ceil().max(2.0) as usize;
            let base = mesh.vertices.len() as u32;
            let mut surface = Vec::with_capacity(cols + 1);
            for k in 0..=cols {
                let x = x0 + (x1 - x0) * k as f32 / cols as f32;
                let (top, bottom, free) = self.surface_at(rect, r, x);
                let depth = ((bottom - top) / rect.height()).clamp(0.0, 1.0);
                mesh.vertices.push(Vertex { pos: pos2(x, top), uv: WHITE_UV, color: rgba(c[0], c[1], c[2], 150) });
                mesh.vertices.push(Vertex { pos: pos2(x, bottom), uv: WHITE_UV, color: rgba((c[0] as f32 * 0.55) as u8, (c[1] as f32 * 0.55) as u8, (c[2] as f32 * 0.6) as u8, (150.0 + 70.0 * depth) as u8) });
                if free {
                    surface.push(pos2(x, top));
                }
            }
            for k in 0..cols as u32 {
                let a = base + k * 2;
                mesh.indices.extend_from_slice(&[a, a + 2, a + 1, a + 2, a + 3, a + 1]);
            }
            // светлая линия по поверхности
            for w in surface.windows(2) {
                let (a, b) = (w[0], w[1]);
                let i = mesh.vertices.len() as u32;
                for (pos, alpha) in [(a - vec2(0.0, 0.6), 150u8), (b - vec2(0.0, 0.6), 150), (b + vec2(0.0, 1.1), 0), (a + vec2(0.0, 1.1), 0)] {
                    mesh.vertices.push(Vertex { pos, uv: WHITE_UV, color: rgba(255, 255, 255, alpha) });
                }
                mesh.indices.extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
            }
        }

        // тень в глубине: стекло темнеет к нижней кромке и с теневой стороны
        let dark = |n: Vec2| 0.20 * n.y.max(0.0) + 0.16 * n.dot(-light).max(0.0);
        strip(&mut mesh, &[ring(1.5, &|_, n| black(dark(n))), ring(7.0, &|_, n| black(dark(n) * 0.45)), ring(18.0, &|_, _| Color32::TRANSPARENT)]);

        // толщина: мягкое светлое свечение от кромки внутрь
        strip(
            &mut mesh,
            &[ring(0.0, &|_, n| white(0.16 + 0.10 * (-n.y).max(0.0))), ring(5.0, &|_, n| white(0.05 + 0.05 * (-n.y).max(0.0))), ring(14.0, &|_, _| Color32::TRANSPARENT)],
        );

        // радужный отблеск по ободку: виден там, куда «светит» курсор, и напротив
        let iris = |pos: Pos2, n: Vec2, k: f32| {
            let amount = n.dot(light).max(0.0).powi(2) + 0.55 * n.dot(-light).max(0.0).powi(3);
            let angle = (pos - rect.center()).angle() / std::f32::consts::TAU;
            hue(angle * 2.0 + light.angle() / std::f32::consts::TAU, amount * k)
        };
        strip(
            &mut mesh,
            &[
                ring(0.4, &|p, n| iris(p, n, 0.0)),
                ring(1.6, &|p, n| iris(p, n, if lens.is_some() { 0.0 } else { 0.78 })),
                ring(3.4, &|p, n| iris(p, n, if lens.is_some() { 0.0 } else { 0.44 })),
                ring(6.0, &|_, _| Color32::TRANSPARENT),
            ],
        );

        // кромка: тонкая яркая линия, сверху и со стороны света заметнее
        let lit = |n: Vec2| 0.30 + 0.42 * (-n.y).max(0.0) + 0.45 * n.dot(light).max(0.0).powi(2) + 0.14 * n.y.max(0.0).powi(3);
        strip(&mut mesh, &[ring(0.0, &|_, n| white(lit(n))), ring(1.2, &|_, n| white(lit(n) * 0.75)), ring(2.4, &|_, _| Color32::TRANSPARENT)]);
        p.add(egui::Shape::mesh(mesh));
    }

    /// Жидкость рисуется только в сложенной пилюле и если её не выключили в настройках.
    fn flask_on(&self) -> bool {
        false
    }

    /// Капля упала в жидкость: at — место по ширине (0…1), amp — сила.
    fn splash(&mut self, at: f32, amp: f32) {
        let n = self.liq_v.len();
        let i = ((at.clamp(0.0, 1.0)) * (n as f32 - 1.0)) as usize;
        self.liq_v[i] -= amp;
        if i + 1 < n {
            self.liq_v[i + 1] -= amp * 0.5;
        }
        if i > 0 {
            self.liq_v[i - 1] -= amp * 0.5;
        }
    }

    /// Цвет жидкости говорит о состоянии: звонок, таймер, музыка, перегруженный процессор.
    fn liquid_color(&self) -> [u8; 3] {
        if self.call_since.is_some() {
            [0x6E, 0x7B, 0xFF]
        } else if let (Some(c), true) = (self.album, self.media_now.as_ref().is_some_and(|m| m.playing)) {
            c
        } else if self.stats.cpu > 0.85 {
            [0xFF, 0x5C, 0x5C]
        } else {
            [185, 164, 255]
        }
    }

    /// Для точки x внутри капсулы: верх жидкости, дно и признак «это свободная поверхность, а не стенка».
    fn surface_at(&self, rect: Rect, r: f32, x: f32) -> (f32, f32, bool) {
        let rin = (r - 2.5).max(1.0);
        let cy = rect.center().y;
        let (lc, rc) = (rect.left() + r, rect.right() - r);
        let dxc = if x < lc { lc - x } else if x > rc { x - rc } else { 0.0 };
        let half = (rin * rin - dxc * dxc).max(0.0).sqrt();
        let (top_b, bot_b) = (cy - half, cy + half);
        let n = self.liq_h.len();
        let wave = if n == 0 {
            0.0
        } else {
            let f = ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) * (n as f32 - 1.0);
            let i = f as usize;
            self.liq_h[i] + (self.liq_h[(i + 1).min(n - 1)] - self.liq_h[i]) * (f - i as f32)
        };
        let ys = cy + rin - self.level * 2.0 * rin + wave;
        (ys.clamp(top_b, bot_b), bot_b, ys > top_b + 0.3 && ys < bot_b - 0.3)
    }

    fn weather_tips_h(&self) -> f32 {
        let has = self.weather.as_ref().is_some_and(|w| !weather::advice(w.feels, w.wind, &w.hours).is_empty());
        // строка фишек 26 px + отступ 6 px + запас, чтобы карточка Луны не упиралась в край
        if has { 44.0 } else { 0.0 }
    }

    fn panel_height(&self) -> f32 {
        let saved = if self.tab == Tab::Settings { 0.0 } else { 24.0 };
        let grow = self.page_grow.get(&(self.tab as u8)).copied().unwrap_or(0.0);
        grow - saved + match self.tab {
            Tab::Home => {
                let feed_extra = if self.media_now.is_none() && self.inbox_unread > 0 && !self.inbox.is_empty() { 10.0 } else { 0.0 };
                let pins_extra = if self.cfg.apps.is_empty() { 0.0 } else { 42.0 };
                422.0 + feed_extra + pins_extra
            }
            Tab::Control => 410.0,
            Tab::Pult => self.pult_height(),
            Tab::Sound => 428.0,
            Tab::Music => 396.0,
            Tab::Weather if self.weather.as_ref().is_some_and(|w| w.hours.len() >= 4) => 408.0 + 74.0 + self.weather_tips_h(),
            Tab::Weather if self.weather.is_some() => 302.0 + 74.0 + self.weather_tips_h(),
            Tab::Weather => 260.0,
            Tab::Shot => 320.0,
            Tab::Clip => 352.0 + if self.clip_imgs.is_empty() { 0.0 } else { 72.0 },
            Tab::Inbox => 380.0,
            Tab::System => if self.stats.battery.is_some() { 424.0 } else { 402.0 },
            Tab::Game => self.game_height() + 10.0,
            Tab::Settings => 470.0,
        }
    }

    fn next_emotion(&mut self, now: Instant) {
        self.emotion = match self.emotion {
            Emotion::Normal => Emotion::Happy,
            Emotion::Happy => Emotion::Love,
            Emotion::Love => Emotion::Angry,
            Emotion::Angry => Emotion::Surprised,
            Emotion::Surprised => Emotion::Cool,
            Emotion::Cool => Emotion::Sleepy,
            Emotion::Sleepy => Emotion::Happy,
        };
        self.emotion_until = now + Duration::from_millis(2800);
    }
}

/// Экранная координата X начала «поля» острова, в точках.
fn base_x(ppp: f32) -> f32 {
    if let Some(x) = std::env::var("OSTROVOK_TEST_X").ok().and_then(|v| v.parse::<f32>().ok()) {
        x
    } else if test_mode() {
        -6000.0
    } else {
        ((sys::screen_width() as f32 / ppp - WIN_W) / 2.0).max(0.0)
    }
}

/// Сохранённое место острова: первое, чей монитор и сейчас на месте.
fn restore_spot(spots: &[store::Spot]) -> Option<[f32; 2]> {
    // монитор ищем по середине его же сохранённого прямоугольника; мусорные числа пропускаем
    spots
        .iter()
        .filter(|s| s.x.is_finite() && s.y.is_finite() && s.x.abs() < 1e6 && s.y.abs() < 1e6)
        .find(|s| {
            let r: Vec<i32> = s.mon.split(',').filter_map(|v| v.parse().ok()).collect();
            r.len() == 4 && place::mon_key(sys::monitor_at(((r[0] as i64 + r[2] as i64) / 2) as i32, ((r[1] as i64 + r[3] as i64) / 2) as i32)) == s.mon
        })
        .map(|s| [s.x, s.y])
}

impl App {
    /// Нажали на пустое место острова или на ручку: запоминаем, откуда пошли.
    fn drag_begin(&mut self, ppp: f32) {
        // спрятанный остров (полноэкранная игра) и снимок экрана не тянутся: клики уходят игре
        if self.drag.is_some() || test_mode() || self.hidden || self.shot.is_some() || self.fs_now {
            return;
        }
        let Some((x, y)) = sys::cursor() else { return };
        let from = self.spot.unwrap_or([base_x(ppp) * ppp, 0.0]);
        self.drag = Some(([x as f32, y as f32], from, false));
    }

    /// Эквалайзер пилюли: опрос уровня не чаще 30 раз/с и только когда пилюля видна и звук идёт;
    /// поверх полноэкранного приложения не опрашиваем совсем и отпускаем устройство.
    fn pump_eq(&mut self, ctx: &egui::Context, now: Instant) {
        let dt = now.duration_since(self.eq_last).as_secs_f32();
        self.eq_last = now;
        if self.fs_now || self.hidden {
            // полноэкранная игра или остров спрятан: ни опроса, ни устройства, ни перерисовки
            self.eq = [0.0; meter::N];
            self.eq_target = self.eq;
            self.vu = None;
            self.vu_level = 0.0;
            self.vu_heard = None;
            return;
        }
        let media = self.media_now.as_ref().is_some_and(|m| m.playing);
        let playing = media || self.sound_on();
        // те же условия, при которых segments() кладёт в пилюлю эквалайзер
        let visible = self.mode == Mode::Pill && self.toast.is_none() && self.note.is_none() && self.shot.is_none();
        // свечение под музыку (аура при обложке) нужно и в панели, когда захват звука выключен
        let glow = media && self.album.is_some() && !self.sound.active();
        let since = now.duration_since(self.meter_at);
        // звук идёт — 30 раз/с; тихо — раз в полсекунды проверяем, не заиграло ли (захват звука выключен)
        let due = if playing && (visible || glow) { meter::should_poll(true, true, self.fs_now, since) } else { visible && since >= meter::PROBE };
        if !visible {
            self.eq_target = [0.0; meter::N];
        }
        if !visible && !glow {
            self.vu_level = 0.0;
        } else if due {
            self.meter_at = now;
            // время по кругу в час: синусы покачивания не теряют точность за сутки работы
            let t = (now.duration_since(self.eq_epoch).as_secs_f64() % 3600.0) as f32;
            let muted = self.watch.lock().map(|w| w.ok && w.muted).unwrap_or(false);
            let peaks = if self.eq_demo {
                Some(meter::demo_peak(t))
            } else if muted {
                Some((0.0, [0.0, 0.0]))
            } else {
                if self.vu.as_ref().is_none_or(|m| m.stale()) && now >= self.vu_retry {
                    self.vu = sys::Meter::open();
                    if self.vu.is_none() {
                        self.vu_retry = now + Duration::from_secs(3);
                    }
                }
                let p = self.vu.as_ref().and_then(|m| m.peaks());
                if p.is_none() && self.vu.take().is_some() {
                    self.vu_retry = now + Duration::from_secs(3);
                }
                p
            };
            if let Some((pk, _)) = peaks {
                self.vu_level = meter::level(pk);
                if meter::heard(pk) {
                    self.vu_heard = Some(now);
                }
            }
            self.eq_target = match peaks {
                Some((pk, [l, r])) if visible && (media || self.sound_on()) => meter::spread(meter::level(pk), [meter::level(l), meter::level(r)], t),
                _ => [0.0; meter::N],
            };
        }
        for (v, t) in self.eq.iter_mut().zip(self.eq_target) {
            *v = meter::smooth(*v, t, dt);
        }
        if self.eq.iter().zip(self.eq_target).any(|(v, t)| *v > 0.0 || t > 0.0) {
            ctx.request_repaint_after(meter::POLL);
        }
    }

    /// Монитор системы: процессор, память, батарея, сеть (раз в 1,5 с, в игре не вызывается).
    fn sample_stats(&mut self, now: Instant) {
        self.stats = self.meter.sample();
        self.cpu_smooth = sys::ema(self.cpu_smooth, self.stats.cpu, 0.4);
        // для снимков батарейки в пилюле: OSTROVOK_BATTERY=8 (разряжается) или 15c (заряжается)
        if let Some(v) = std::env::var("OSTROVOK_BATTERY").ok().filter(|_| test_mode()) {
            let charging = v.ends_with('c');
            if let Ok(pct) = v.trim_end_matches('c').parse::<u8>() {
                self.stats.battery = Some((pct.min(100), charging));
            }
        }
        if let Some((rx, tx)) = sys::net_bytes() {
            let prev = self.net_prev.map(|(a, b, _)| (a, b));
            let dt = self.net_prev.map_or(0.0, |(_, _, at)| now.duration_since(at).as_secs_f32());
            if let Some((d, u)) = sys::net_rate(prev, (rx, tx), dt) {
                self.net = (sys::ema(self.net.0, d, 0.4), sys::ema(self.net.1, u, 0.4));
            }
            // короткий тик — ждём накопления; иначе (в т. ч. сброс/скачок) перебазируемся
            if prev.is_none() || dt >= 0.2 {
                self.net_prev = Some((rx, tx, now));
            }
        }
        let mem = if self.stats.mem_total > 0.0 { (self.stats.mem_used / self.stats.mem_total) as f32 } else { 0.0 };
        self.load_hist.push_back((self.stats.cpu, mem));
        // память забита несколько замеров подряд — предупреждаем, но не чаще раза в четверть часа
        self.mem_hot = if mem > 0.92 { self.mem_hot.saturating_add(1) } else { 0 };
        if self.mem_hot == 4 && self.mem_alert_at.map_or(true, |t| now.duration_since(t) > Duration::from_secs(900)) {
            self.mem_alert_at = Some(now);
            self.show_toast("\u{E7BA}", [0xFF, 0x6B, 0x6B], "Память почти заполнена", &format!("занято {:.0}% — загляните в «Монитор»", mem * 100.0), 7, false);
        }
        while self.load_hist.len() > 120 {
            self.load_hist.pop_front();
        }
    }

    /// Слышен ли звук: по захвату (когда он включён) или по пикам устройства за последние 1,2 с.
    fn sound_on(&self) -> bool {
        self.sound.active() || self.vu_heard.is_some_and(|t| t.elapsed() < Duration::from_millis(1200))
    }

    /// Точка острова на экране (пиксели): середина поля чуть ниже верха.
    fn island_px(&self, ppp: f32) -> (i32, i32) {
        let s = self.spot.unwrap_or([base_x(ppp) * ppp, 0.0]);
        ((s[0] + WIN_W / 2.0 * ppp) as i32, (s[1] + (TOP + PILL_H / 2.0) * ppp) as i32)
    }

    /// Каждый кадр: тянем за курсором с живым магнитом к центру и краям экрана (Shift отключает привязку).
    fn drag_step(&mut self, ppp: f32) {
        let Some((press, from, mut moved)) = self.drag else {
            self.drag_snap = None;
            return;
        };
        if self.hidden {
            // остров спрятался посреди нажатия — бросаем, ничего не сохраняя
            self.drag = None;
            self.drag_snap = None;
            return;
        }
        let (Some((x, y)), true) = (sys::cursor(), sys::left_button_down() || self.drag.is_some_and(|d| d.2)) else {
            // курсор недоступен или кнопку отпустили, не сдвинув, — просто бросаем
            self.drag = None;
            self.drag_snap = None;
            return;
        };
        let cur = [x as f32, y as f32];
        if !moved && place::drag_started(press, cur, ppp) {
            moved = true;
        }
        let raw = [(from[0] + cur[0] - press[0]).round(), (from[1] + cur[1] - press[1]).round()];
        let part = match self.mode {
            Mode::Pill => Rect::from_min_size(pos2(WIN_W / 2.0 - self.size.x / 2.0, TOP), vec2(self.size.x.max(96.0), self.size.y.max(20.0))),
            Mode::Panel => Rect::from_min_size(pos2(WIN_W / 2.0 - PANEL_W / 2.0, TOP), vec2(PANEL_W, self.panel_height())),
            Mode::Palette => Rect::from_min_size(pos2(WIN_W / 2.0 - PANEL_W / 2.0, TOP), vec2(PANEL_W, 360.0)),
        };
        let mon = sys::monitor_at(x, y);
        let work = sys::work_area_at(x, y);
        let free = sys::shift_down();
        let snapped = if free {
            place::SnapResult { pos: raw, x: None, y: None }
        } else {
            place::snap_live(raw, part, WIN_W, ppp, mon, work)
        };
        let at = place::clamp_into(snapped.pos, part, ppp, mon);
        if !sys::left_button_down() {
            self.drag = None;
            self.drag_snap = None;
            if moved {
                self.drag_eat_until = Some(Instant::now() + Duration::from_millis(250));
                if at == place::home(WIN_W, ppp, mon) && mon == sys::monitor_at(0, 0) {
                    self.spot_reset();
                } else {
                    self.spot = Some(at);
                    let key = place::mon_key(mon);
                    self.cfg.spots.retain(|s| s.mon != key);
                    self.cfg.spots.insert(0, store::Spot { mon: key, x: at[0], y: at[1] });
                    self.cfg.spots.truncate(8);
                    self.cfg.save();
                }
            }
            return;
        }
        self.drag = Some((press, from, moved));
        if moved {
            self.spot = Some(at);
            self.drag_snap = (snapped.x.is_some() || snapped.y.is_some()).then_some(snapped);
        }
    }

    fn reload_audio_hotkeys(&self) {
        let binds = self.cfg.audio_binds.iter().map(|b| (b.id.clone(), b.mods, b.vk)).collect();
        self.audio_hk.reload(binds);
    }

    fn switch_audio_output(&mut self, device_id: &str) {
        let fallback_name = self.audio_outs.iter().find(|d| d.id == device_id).map(|d| sys::short_audio_name(&d.name))
            .or_else(|| self.cfg.audio_binds.iter().find(|b| b.id == device_id).map(|b| b.name.clone()))
            .unwrap_or_else(|| "Устройство вывода".into());
        match sys::set_default_audio_output(device_id) {
            Ok(()) => {
                self.vu = None; // эквалайзер сразу переподключится к новому выводу
                self.vol = sys::volume();
                self.mic = sys::mic_muted();
                for d in &mut self.audio_outs {
                    d.active = d.id == device_id;
                }
                self.audio_outs_probe.reset();
                sys::play_audio_output_chime(device_id);
                self.show_toast("\u{E767}", [0x30, 0xD1, 0x58], &format!("Вывод: {fallback_name}"), "", 2, true);
            }
            Err(err) => {
                self.show_toast("\u{E783}", [0xFF, 0x6B, 0x6B], &fallback_name, &err, 3, false);
            }
        }
    }

    /// Остров — обратно по центру сверху основного экрана.
    fn spot_reset(&mut self) {
        self.spot = None;
        self.drag = None;
        self.drag_snap = None;
        if !self.cfg.spots.is_empty() {
            self.cfg.spots.clear();
            self.cfg.save();
        }
    }
}

/// Системный идентификатор окна Островка.
fn hwnd_of(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Чистый цвет радуги: h от 0 до 1, a — непрозрачность.
/// Время суток: 0 — рассвет, 1 — день, 2 — закат, 3 — ночь. Рассвет и закат длятся по часу в обе стороны.
fn day_phase(h: f32, rise: f32, set: f32) -> u8 {
    if (h - rise).abs() < 1.0 {
        0
    } else if (h - set).abs() < 1.0 {
        2
    } else if h > rise && h < set {
        1
    } else {
        3
    }
}

/// Цвета неба (верх, низ) для фаза суток — полупрозрачные, чтобы цифры поверх читались.
fn sky_colors(phase: u8) -> (Color32, Color32) {
    let c = |r: u8, g: u8, b: u8, a: u8| Color32::from_rgba_unmultiplied(r, g, b, a);
    match phase {
        0 => (c(120, 110, 220, 40), c(255, 160, 120, 46)),
        1 => (c(90, 165, 255, 46), c(120, 200, 255, 8)),
        2 => (c(150, 90, 200, 40), c(255, 120, 110, 50)),
        _ => (c(70, 70, 170, 56), c(20, 20, 60, 10)),
    }
}

/// Скруглённый прямоугольник, залитый градиентом: цвет каждой точки контура задаёт функция.
fn gradient_rrect(p: &egui::Painter, rect: Rect, r: f32, col: impl Fn(Pos2) -> Color32) {
    let pts = contour(rect, r.min(rect.width() / 2.0).min(rect.height() / 2.0), 0.0, 8);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), col(rect.center()));
    for (q, _) in &pts {
        mesh.colored_vertex(*q, col(*q));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Синодический месяц, дни.
const LUNAR: f64 = 29.530_588_9;

/// Возраст Луны в днях от новолуния (опорное новолуние — 6 января 2000, 18:14 UTC). Точность ±1 день.
fn moon_age(date: chrono::NaiveDate) -> f64 {
    let base = chrono::NaiveDate::from_ymd_opt(2000, 1, 6).unwrap().and_hms_opt(18, 14, 0).unwrap();
    let days = (date.and_hms_opt(12, 0, 0).unwrap() - base).num_minutes() as f64 / 1440.0;
    days.rem_euclid(LUNAR)
}

/// Освещённость 0..1, название фазы, растёт ли, дней до полнолуния.
fn moon_phase(age: f64) -> (f32, &'static str, bool, u32) {
    let illum = ((1.0 - (std::f64::consts::TAU * age / LUNAR).cos()) / 2.0) as f32;
    let name = match age {
        a if a < 1.0 || a >= LUNAR - 1.0 => "Новолуние",
        a if a < 6.4 => "Растущий серп",
        a if a < 8.4 => "Первая четверть",
        a if a < 13.8 => "Растущая луна",
        a if a < 15.8 => "Полнолуние",
        a if a < 21.1 => "Убывающая луна",
        a if a < 23.1 => "Последняя четверть",
        _ => "Убывающий серп",
    };
    let full = LUNAR / 2.0;
    // в пределах полусуток от полнолуния — «сегодня», а не «через 29 дней»
    let to_full = if (age - full).abs() < 0.5 {
        0.0
    } else if age <= full {
        full - age
    } else {
        LUNAR - age + full
    };
    (illum, name, age < full, to_full.round() as u32)
}

/// Долгота дня в минутах по восходу и закату в часах (7.5 = 07:30).
fn day_length(rise: f32, set: f32) -> u32 {
    ((set - rise).max(0.0) * 60.0).round() as u32
}

/// Луна: тёмный диск и освещённая часть — полукруг плюс терминатор-эллипс.
fn moon_disc(p: &egui::Painter, c: Pos2, r: f32, illum: f32, waxing: bool) {
    p.circle_filled(c, r + 6.0, rgba(230, 230, 255, 14));
    p.circle_filled(c, r, Color32::from_rgb(38, 38, 58));
    let light = Color32::from_rgb(240, 236, 214);
    if illum < 0.01 {
        p.circle_stroke(c, r, Stroke::new(1.0_f32, rgba(255, 255, 255, 40)));
        return;
    }
    // освещённый край: справа у растущей (северное полушарие), слева у убывающей
    let side = if waxing { 1.0 } else { -1.0 };
    let k = 1.0 - 2.0 * illum; // полуось терминатора: 1 — тонкий серп, -1 — полный диск
    let n = 40;
    let mut pts = Vec::with_capacity(2 * n + 2);
    for i in 0..=n {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / n as f32;
        pts.push(c + vec2(side * a.cos() * r, a.sin() * r));
    }
    for i in 0..=n {
        let a = std::f32::consts::FRAC_PI_2 - std::f32::consts::PI * i as f32 / n as f32;
        pts.push(c + vec2(side * k * a.cos() * r, a.sin() * r));
    }
    // фигура может быть невыпуклой (серп) — рисуем веером из центра терминатора треугольниками
    let mut mesh = egui::Mesh::default();
    for q in &pts {
        mesh.colored_vertex(*q, light);
    }
    for i in 0..=n as u32 {
        let (a, b) = (i, 2 * n as u32 + 1 - i);
        if i < n as u32 {
            mesh.add_triangle(a, a + 1, b);
            mesh.add_triangle(a + 1, b - 1, b);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Принять найденный геокодером город: название, координаты, отметка проверки.
fn apply_city(cfg: &mut store::Settings, query: &str, lat: f64, lon: f64, name: &str) {
    cfg.city = query.to_string();
    cfg.lat = Some(lat);
    cfg.lon = Some(lon);
    cfg.city_name = name.to_string();
    cfg.city_checked = true;
}


const QUIET_LEVEL: f32 = 0.2;
const VOL_PRESETS: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

/// Тихий режим: (новая громкость, что запомнить). Есть запомненное — возвращаем его.
fn quiet_toggle(level: f32, saved: Option<f32>) -> (f32, Option<f32>) {
    match saved {
        Some(prev) => (prev, None),
        None => (level.min(QUIET_LEVEL), Some(level)),
    }
}

/// Какой из пресетов громкости сейчас стоит (с допуском в 1%).
fn preset_index(level: f32) -> Option<usize> {
    VOL_PRESETS.iter().position(|p| (p - level).abs() < 0.01)
}

const BATT_GREEN: [u8; 3] = [0x5E, 0xE0, 0x8A];
const BATT_ORANGE: [u8; 3] = [0xFF, 0xB3, 0x40];
const BATT_RED: [u8; 3] = [0xFF, 0x5C, 0x5C];

/// Батарейка в пилюле: только когда заряда осталось 20% и меньше.
fn battery_seg(b: Option<(u8, bool)>) -> Option<(u8, bool)> {
    b.filter(|(pct, _)| *pct <= 20)
}

fn battery_rgb(pct: u8, charging: bool) -> [u8; 3] {
    if charging { BATT_GREEN } else if pct <= 10 { BATT_RED } else { BATT_ORANGE }
}


/// Мьютекс без паники: отравленный (поток упал под замком) всё равно читаем.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Предел числа значков в памяти.
const ICON_LIMIT: usize = 512;
/// через сколько повторить загрузку значка, который не удалось получить
const ICON_RETRY: Duration = Duration::from_secs(60);
/// сколько ждать значок локального файла, прежде чем счесть воркер зависшим
const ICON_STALL_LOCAL: Duration = Duration::from_secs(5);
/// сетевому пути даём больше времени
const ICON_STALL_REMOTE: Duration = Duration::from_secs(15);

/// Сколько ждать значок одного пути.
fn icon_limit(remote: bool) -> Duration {
    if remote {
        ICON_STALL_REMOTE
    } else {
        ICON_STALL_LOCAL
    }
}

/// Инструменты «для ботаников» — дела, заметки, напоминания, утренняя сводка, ключ ИИ. Остров для тех,
/// кто включил комп поиграть и посмотреть ютуб, поэтому всё это спрятано; код живой, вернуть — `true`.
const SHOW_DAY: bool = false;

/// Почему выбрана такая частота кадров (последний кадр) — для замеров тестовой копией.
static PROF_WHY: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Счётчик кадров для замеров (только тестовая копия с OSTROVOK_PROF): раз в секунду дописывает
/// в файл «кадров за секунду».
fn prof_frame(now: Instant) {
    static PATH: std::sync::OnceLock<Option<std::ffi::OsString>> = std::sync::OnceLock::new();
    static STATE: std::sync::Mutex<Option<(Instant, u32)>> = std::sync::Mutex::new(None);
    let Some(path) = PATH.get_or_init(|| std::env::var_os("OSTROVOK_PROF")) else { return };
    let Ok(mut st) = STATE.lock() else { return };
    let (since, n) = st.get_or_insert((now, 0));
    *n += 1;
    if now.duration_since(*since) >= Duration::from_secs(1) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let why = PROF_WHY.lock().map(|w| w.clone()).unwrap_or_default();
            let _ = writeln!(f, "{n} {why}");
        }
        *st = Some((now, 0));
    }
}

/// Размер вогнутых верхних «ушек» чёлки (общий для шейдера и SetWindowRgn в режиме совместимости).
fn notch_ear(docked_top: bool, slim: bool, pill: bool, height: f32) -> f32 {
    if !docked_top {
        0.0
    } else if slim {
        6.0_f32.min(height.max(1.0))
    } else if pill {
        12.0_f32.min(height.max(1.0))
    } else {
        18.0_f32.min(height.max(1.0))
    }
}

/// Включать ли режим совместимости окна. Выбор в настройках важнее; без выбора — по видеокарте:
/// на NVIDIA прозрачное окно со стилем LAYERED работает, на AMD/Intel и программной отрисовке
/// вместо прозрачности чёрный фон. OSTROVOK_COMPAT=1/0 — для проверки.
fn compat_window(choice: Option<bool>, gpu: &str) -> bool {
    static ENV: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    let env = *ENV.get_or_init(|| std::env::var("OSTROVOK_COMPAT").ok().map(|v| v == "1"));
    env.or(choice).unwrap_or_else(|| !gpu.to_lowercase().contains("nvidia"))
}

#[cfg(test)]
mod compat_tests {
    #[test]
    fn by_gpu_unless_chosen() {
        use super::compat_window as c;
        assert!(!c(None, "NVIDIA Corporation"));
        assert!(c(None, "ATI Technologies Inc."));
        assert!(c(None, "Intel"));
        assert!(c(None, ""));
        assert!(!c(Some(false), "ATI Technologies Inc."));
        assert!(c(Some(true), "NVIDIA Corporation"));
    }
}

fn hidden_page_name(_t: Tab) -> &'static str {
    ""
}

#[allow(clippy::type_complexity)]
const NAV: [(&str, &str, &[(Tab, &str)], bool); 5] = [
    ("\u{E80F}", "Сейчас", &[(Tab::Home, "Сейчас"), (Tab::Weather, "Погода"), (Tab::Shot, "Снимок"), (Tab::Clip, "Буфер")], false),
    ("\u{E767}", "Звук", &[(Tab::Sound, "Микшер"), (Tab::Music, "Плеер")], true),
    ("\u{E7FC}", "Игра", &[(Tab::Game, "Сеть"), (Tab::System, "Монитор"), (Tab::Pult, "Пульт"), (Tab::Control, "Управление")], true),
    ("\u{E8BD}", "Входящие", &[(Tab::Inbox, "Уведомления")], false),
    ("\u{E713}", "Настройки", &[(Tab::Settings, "Настройки")], false),
];

fn nav_group(t: Tab) -> usize {
    match t {
        Tab::Home | Tab::Weather | Tab::Shot | Tab::Clip => 0,
        Tab::Sound | Tab::Music => 1,
        Tab::Game | Tab::System | Tab::Pult | Tab::Control => 2,
        Tab::Inbox => 3,
        Tab::Settings => 4,
    }
}

/// Порядок страницы в панели: раздел, потом место в разделе (для направления анимации).
fn nav_order(t: Tab) -> (usize, usize) {
    let g = nav_group(t);
    (g, NAV[g].2.iter().position(|p| p.0 == t).unwrap_or(0))
}

#[cfg(test)]
mod nav_tests {
    use super::*;
    #[test]
    fn every_page_sits_in_its_group() {
        // nav_group и NAV не должны расходиться: каждая страница из NAV лежит в своём разделе
        for (gi, g) in NAV.iter().enumerate() {
            for (t, _) in g.2 {
                assert_eq!(nav_group(*t), gi, "страница «{}» не в своём разделе", g.1);
            }
        }
    }
}

#[cfg(test)]
mod fmt_gone_tests {
    #[test]
    fn readable_durations() {
        use super::fmt_gone as f;
        assert_eq!(f(42), "42 с");
        assert_eq!(f(185), "3:05");
        assert_eq!(f(3900), "1 ч 05 м");
    }
}

/// Сколько показывать «матч найден»: в CS2 на принятие матча 20 секунд.
const MATCH_ACCEPT: Duration = Duration::from_secs(20);

/// Сколько итог последней игры висит в пилюле и «Сейчас».
const GAME_RECAP: Duration = Duration::from_secs(10 * 60);
/// В пилюле итог висит короче — 3 минуты: дальше он только мешает.
const GAME_RECAP_PILL: Duration = Duration::from_secs(3 * 60);

/// Текущая строка синхронизированного текста (текст, доля пропетого 0…1, появление строки 0…1).
fn current_lyric_line(lyrics: &[(f64, String)], at: f64) -> Option<(String, f32, f32)> {
    let idx = lyrics.iter().rposition(|l| l.0 <= at)?;
    let (start, ref raw) = lyrics[idx];
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let next_start = lyrics.get(idx + 1).map_or(start + 6.0, |n| n.0);
    // Слишком длинный проигрыш между строками ограничиваем естественным темпом пения,
    // чтобы подсветка слов не растягивалась на паузу между куплетами.
    let gap = (next_start - start).clamp(0.6, 12.0);
    let chars = text.chars().filter(|c| c.is_alphanumeric()).count() as f64;
    let words = text.split_whitespace().count().max(1) as f64;
    let natural_dur = (words * 0.32 + chars * 0.055 + 0.4).clamp(1.2, 10.0);
    let dur = gap.min(natural_dur);
    let progress = ((at - start) / dur).clamp(0.0, 1.0) as f32;
    let fresh = ((at - start) / 0.28).clamp(0.0, 1.0) as f32;
    Some((text.to_string(), progress, fresh))
}

/// Раскладывает строку на слова и их доли длительности [start, end] в 0…1
/// (длинные слова и слова перед знаками препинания держатся дольше, короткие пролетают быстрее).
fn lyric_word_spans(text: &str) -> Vec<(&str, f32, f32)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let weights: Vec<f32> = words
        .iter()
        .map(|w| {
            let chars = w.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f32;
            let pause = if w.ends_with(['.', '!', '?', '…', ',', ';', ':']) || *w == "—" { 1.35 } else { 0.0 };
            (chars.powf(0.72) + 0.8 + pause).max(1.2)
        })
        .collect();
    let total: f32 = weights.iter().sum();
    let mut acc = 0.0f32;
    words
        .into_iter()
        .zip(weights)
        .map(|(w, wt)| {
            let s = acc / total;
            acc += wt;
            let e = acc / total;
            (w, s, e)
        })
        .collect()
}

/// Рисует динамичное караоке по словам: выделяется текущее слово целиком
/// (ярче, мягкая подложка, лёгкий подъём и масштаб), спетые чуть приглушены, будущие — в тени.
fn draw_karaoke_text(p: &egui::Painter, area: Rect, text: &str, font: FontId, progress: f32, alpha: f32, y_off: f32, _align: Align2) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.01 {
        return;
    }
    let spans = lyric_word_spans(text);
    if spans.is_empty() {
        return;
    }
    let prog = progress.clamp(0.0, 1.0);
    let space_w = p.layout_no_wrap(" ".to_string(), font.clone(), fg()).size().x.max(3.5) + 2.5;

    let mut xs = Vec::with_capacity(spans.len());
    let mut ws = Vec::with_capacity(spans.len());
    let mut cur = 0.0f32;
    for (_, &(w, _, _)) in spans.iter().enumerate() {
        let ww = p.layout_no_wrap(w.to_string(), font.clone(), fg()).size().x;
        xs.push(cur);
        ws.push(ww);
        cur += ww + space_w;
    }
    let full_w = (cur - space_w).max(0.0);

    // Запас по краям внутри clip: при увеличении первого/последнего слова оно не срезается границей.
    let pad_x = 4.0;
    let inner_w = (area.width() - pad_x * 2.0).max(1.0);

    // Определяем активное слово и его центр для плавной автопрокрутки длинных строк
    let active_idx = spans
        .iter()
        .position(|&(_, s, e)| prog >= s && prog < e)
        .unwrap_or_else(|| spans.len() - 1);
    let (a_word_s, a_word_e) = (spans[active_idx].1, spans[active_idx].2);
    let a_span = (a_word_e - a_word_s).max(0.001);
    let a_u = ((prog - a_word_s) / a_span).clamp(0.0, 1.0);
    let focus_x = xs[active_idx] + ws[active_idx] * (0.35 + 0.30 * a_u);
    let over = (full_w - inner_w).max(0.0);
    let shift = if over > 0.0 {
        (focus_x - inner_w * 0.44).clamp(0.0, over)
    } else {
        0.0
    };

    let clip = p.with_clip_rect(area);
    let base_x = area.left() + pad_x - shift;
    let base_cy = area.center().y + y_off;
    let fc = fg();
    let ac = accent();

    for (i, &(word, ws0, we0)) in spans.iter().enumerate() {
        let wx = base_x + xs[i];
        let ww = ws[i];
        if wx + ww < area.left() - 6.0 || wx > area.right() + 6.0 {
            continue;
        }
        let span = (we0 - ws0).max(0.001);
        // Плавная энергия «активности» слова: мягкий вдох при входе, живое удержание и плавный спад после.
        let active_k = if i == active_idx {
            let enter = ((prog - ws0) / (span * 0.22).max(0.015)).clamp(0.0, 1.0);
            let exit = ((we0 - prog) / (span * 0.22).max(0.015)).clamp(0.0, 1.0);
            let curve = (enter * (2.0 - enter)).min(exit * (2.0 - exit));
            0.58 + 0.42 * curve
        } else if prog >= we0 {
            let tail = ((prog - we0) / (span * 0.55).max(0.04)).clamp(0.0, 1.0);
            (1.0 - tail) * 0.34
        } else {
            0.0
        };

        let is_past = prog >= we0;
        let col_alpha = if i == active_idx {
            255.0
        } else if is_past {
            168.0 + 70.0 * active_k
        } else {
            92.0
        } * a;
        let col = if i == active_idx {
            let c = mix(fc, ac, 0.22 * active_k);
            rgba(c.r(), c.g(), c.b(), col_alpha.round().clamp(0.0, 255.0) as u8)
        } else {
            rgba(fc.r(), fc.g(), fc.b(), col_alpha.round().clamp(0.0, 255.0) as u8)
        };

        let w_font = if active_k > 0.05 {
            FontId::new(font.size + 0.9 * active_k, font.family.clone())
        } else {
            font.clone()
        };
        let g = p.layout_no_wrap(word.to_string(), w_font, col);
        let dx = (ww - g.size().x) * 0.5;
        let draw_x = if i == 0 && shift <= 0.01 { (wx + dx).max(area.left() + 0.5) } else { wx + dx };
        let lift = -1.2 * active_k;
        clip.galley(pos2(draw_x, base_cy - g.size().y * 0.5 + lift), g, col);
    }
}

#[cfg(test)]
mod karaoke_tests {
    use super::{current_lyric_line, lyric_word_spans};

    #[test]
    fn picks_line_and_computes_progress() {
        let lrc = vec![
            (2.0, "Первая строка".into()),
            (6.0, "Вторая строка".into()),
            (30.0, "   ".into()),
            (34.0, "Финал".into()),
        ];
        assert!(current_lyric_line(&lrc, 1.0).is_none());
        let (t, p, f) = current_lyric_line(&lrc, 2.85).unwrap();
        assert_eq!(t, "Первая строка");
        assert!(p > 0.35 && p < 0.7, "unexpected progress: {p}");
        assert_eq!(f, 1.0);
        // Длинный проигрыш между 6.0 и 30.0 не растягивает короткую строку — к 12.0 она уже допета
        let (_, p2, _) = current_lyric_line(&lrc, 12.0).unwrap();
        assert_eq!(p2, 1.0);
        // Пустая строка-пауза не показывается
        assert!(current_lyric_line(&lrc, 31.0).is_none());
    }

    #[test]
    fn word_spans_cover_line_and_weight_long_words() {
        let spans = lyric_word_spans("и воспоминания, ночь");
        assert_eq!(spans.len(), 3);
        assert!((spans[0].1 - 0.0).abs() < 1e-4);
        assert!((spans[2].2 - 1.0).abs() < 1e-4);
        assert!((spans[0].2 - spans[1].1).abs() < 1e-4);
        assert!((spans[1].2 - spans[2].1).abs() < 1e-4);
        let d_short = spans[0].2 - spans[0].1;
        let d_long = spans[1].2 - spans[1].1;
        assert!(d_long > d_short * 2.0, "длинное слово должно держаться дольше предлога");
        assert!(lyric_word_spans("   ").is_empty());
    }
}

/// Короткий итог игры для пилюли: «CS2 окончена · 9 мин · потери 8% · до 890 мс» (без сети — без хвоста).
fn game_pill_text(title: &str, secs: u64, net_note: Option<&str>) -> String {
    let (h, m) = (secs / 3600, secs % 3600 / 60);
    let dur = if h > 0 { format!("{h} ч {m} мин") } else { format!("{} мин", m.max(1)) };
    let name = short_label(if title.trim().is_empty() { "Игра" } else { title.trim() }, 14);
    match net_note {
        Some(note) if !note.is_empty() => format!("{name} окончена · {dur} · {note}"),
        _ => format!("{name} окончена · {dur}"),
    }
}

#[cfg(test)]
mod game_pill_tests {
    #[test]
    fn short_recap() {
        use super::game_pill_text as g;
        assert_eq!(g("CS2", 2 * 3600 + 14 * 60 + 5, Some("пинг 28 мс")), "CS2 окончена · 2 ч 14 мин · пинг 28 мс");
        assert_eq!(g("CS2", 540, Some("потери 8% · до 890 мс")), "CS2 окончена · 9 мин · потери 8% · до 890 мс");
        assert_eq!(g("Counter-Strike 2", 40 * 60, None), "Counter-Strike… окончена · 40 мин");
        assert_eq!(g("", 10, Some("пинг 5")), "Игра окончена · 1 мин · пинг 5");
    }
}

/// Три скругления на весь интерфейс (было двенадцать разных — от 8 до 20):
/// карточки и плитки, ряды и строки списков, мелкие кнопки и чипы.
const R_CARD: f32 = 16.0;
const R_ROW: f32 = 12.0;
const R_CTRL: f32 = 10.0;

/// Кадр для переходов (раскрытие, наведение, перетаскивание): ≈120 в секунду.
const FAST_FRAME: Duration = Duration::from_millis(8);

/// Самый короткий промежуток между кадрами (≈140 в секунду) — предел для «сразу».
const MIN_FRAME_GAP: Duration = Duration::from_millis(7);

/// Кадр для фоновых украшений пилюли (≈30 в секунду).
const AMBIENT_FRAME: Duration = Duration::from_millis(33);

/// Идут ли только фоновые украшения (звук, музыка, капли, отблеск): что-то анимируется, но форма
/// не меняется, остров не тянут и это не снимок экрана. Хватает AMBIENT_FRAME — и в пилюле, и в панели
/// (наведение и щелчки в панели egui перерисовывает сам по событиям мыши).
fn ambient_frames(animating: bool, transition: bool, dragging: bool, shot: bool) -> bool {
    animating && !transition && !dragging && !shot
}

#[cfg(test)]
mod ambient_tests {
    #[test]
    fn only_decorations_are_capped() {
        use super::ambient_frames as a;
        // украшения (звук, музыка, капли) — 30 кадров и в пилюле, и в открытой панели
        assert!(a(true, false, false, false));
        // переход формы, перетаскивание, снимок — полная частота
        assert!(!a(true, true, false, false));
        assert!(!a(true, false, true, false));
        assert!(!a(true, false, false, true));
        // ничего не анимируется — это не про украшения
        assert!(!a(false, false, false, false));
    }
}

/// Время из поля напоминания: «18:30» или «18.30» (с точкой — только две цифры минут,
/// иначе «1.5» — это полторы минуты, а не 01:05).
fn clock_spec(s: &str) -> Option<chrono::NaiveTime> {
    let s = s.trim();
    if let Some((_, m)) = s.split_once('.') {
        if m.len() != 2 {
            return None;
        }
    }
    chrono::NaiveTime::parse_from_str(&s.replace('.', ":"), "%H:%M").ok()
}

#[cfg(test)]
mod clock_spec_tests {
    #[test]
    fn dot_needs_two_minute_digits() {
        use super::clock_spec as c;
        let t = |h, m| chrono::NaiveTime::from_hms_opt(h, m, 0);
        assert_eq!(c("18:30"), t(18, 30));
        assert_eq!(c("9.30"), t(9, 30));
        assert_eq!(c("1.5"), None);
        assert_eq!(c("+15"), None);
        assert_eq!(c("15"), None);
    }
}

/// Начало текста для пилюли: не больше `n` букв, обрезка по слову, если можно, и многоточие.
fn short_label(text: &str, n: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= n {
        return flat;
    }
    let chars: Vec<char> = flat.chars().take(n).collect();
    // последний пробел — в буквах, а не в байтах (кириллица — по два байта)
    let end = match chars.iter().rposition(|c| *c == ' ') {
        Some(i) if i >= n / 2 => i,
        _ => chars.len(),
    };
    format!("{}…", chars[..end].iter().collect::<String>().trim_end())
}

#[cfg(test)]
mod short_label_tests {
    #[test]
    fn cuts_by_word() {
        use super::short_label as s;
        assert_eq!(s("созвон", 14), "созвон");
        assert_eq!(s("созвон с командой разработки", 14), "созвон с…");
        assert_eq!(s("Длинноесловобезпробелов", 6), "Длинно…");
        assert_eq!(s("  много   пробелов  ", 20), "много пробелов");
    }
}

/// Сколько удалённую заметку можно вернуть.
const NOTE_UNDO: Duration = Duration::from_secs(8);

const TODOS_FULL: &str = "В списке 60 несделанных дел — закройте или удалите какое-нибудь";

#[cfg(test)]
mod rain_tests {
    use super::*;
    fn h(hour: u32, rain: f64, code: i64) -> weather::Hour {
        weather::Hour { hour, temp: 0.0, rain, code }
    }
    #[test]
    fn only_current_and_next_hour() {
        assert_eq!(rain_soon(&[h(15, 20.0, 3), h(16, 70.0, 61)], 15), Some((70, false)));
        assert_eq!(rain_soon(&[h(15, 80.0, 73)], 15), Some((80, true)));
        assert_eq!(rain_soon(&[h(15, 40.0, 61)], 15), None);
        // прогноз устарел: часы не совпадают
        assert_eq!(rain_soon(&[h(9, 90.0, 61), h(10, 90.0, 61)], 15), None);
        // через полночь
        assert_eq!(rain_soon(&[h(23, 0.0, 0), h(0, 60.0, 61)], 23), Some((60, false)));
    }
}

/// Слово с числом: 1 заметка, 3 заметки, 5 заметок.
fn count_word(n: usize, one: &str, few: &str, many: &str) -> String {
    let w = match (n % 10, n % 100) {
        (1, x) if x != 11 => one,
        (2..=4, x) if !(12..=14).contains(&x) => few,
        _ => many,
    };
    format!("{n} {w}")
}

/// Сколько добавить к заданной высоте страницы: содержимое заняло `used`, а места было `avail`
/// (вместе с уже добавленным `grow`). Запас снизу — 8 точек. Не больше 360, чтобы ошибка в странице
/// не растянула панель на весь экран.
/// Страница, которая занимает всё доступное место (прокрутка), даёт used == avail — её не трогаем,
/// иначе панель росла бы на каждом кадре.
fn page_grow_next(grow: f32, used: f32, avail: f32) -> f32 {
    const PAD: f32 = 8.0;
    let next = if used > avail + 0.5 {
        grow + (used - avail) + PAD
    } else if used + PAD < avail - 0.5 {
        grow - (avail - used - PAD)
    } else {
        grow
    };
    next.clamp(0.0, 360.0).round()
}

#[cfg(test)]
mod page_grow_tests {
    #[test]
    fn grows_to_content_and_back() {
        use super::page_grow_next as g;
        // влезло с запасом — ничего не добавляем
        assert_eq!(g(0.0, 300.0, 400.0), 0.0);
        // не влезло на 40 — добавляем 40 + запас
        assert_eq!(g(0.0, 440.0, 400.0), 48.0);
        // уже добавили 48, содержимое то же — стоим на месте
        assert_eq!(g(48.0, 440.0, 448.0), 48.0);
        // прокрутка заняла всё место — не растём
        assert_eq!(g(0.0, 400.0, 400.0), 0.0);
        assert_eq!(g(20.0, 420.0, 420.0), 20.0);
        // содержимое уменьшилось — добавка уходит
        assert_eq!(g(48.0, 300.0, 448.0), 0.0);
        // не больше 360
        assert_eq!(g(0.0, 5000.0, 400.0), 360.0);
    }
}

/// Время для анимаций в f32. Секунды с запуска переводить в f32 напрямую нельзя: через сутки-двое
/// работы точности уже не хватает, и волны, дождь и «дыхание» пилюли начинают дёргаться.
/// Раз в час фаза перескакивает — это незаметно, в отличие от постоянной дрожи.
fn anim_t(time: f64) -> f32 {
    (time % 3600.0) as f32
}

/// Сколько «полноэкранное приложение» должно держаться, прежде чем остров спрячется (или вернётся).
fn fs_settle(raw: bool) -> Duration {
    Duration::from_millis(if raw { 400 } else { 250 })
}

/// Через сколько после конца анимации окно ужимается до размера острова. Пока анимация идёт,
/// окно только растёт: смена размера прозрачного OpenGL-окна на каждом кадре давала мигание.
const WIN_SHRINK_AFTER: Duration = Duration::from_millis(350);

/// Дополнительная пауза перед повтором записи заметок после `fails` неудач подряд (сверх 1,5 с), не больше 30 с в сумме.
/// Через сколько снова проверить занятый буфер: первые 2 с — каждые 100 мс, дальше — раз в секунду.
fn clip_busy_retry(busy_for: Duration) -> Duration {
    if busy_for < Duration::from_secs(2) { Duration::from_millis(100) } else { Duration::from_secs(1) }
}

/// Предел для первого IconStart: UNC — сетевой; буква диска с неизвестным типом — тоже сетевой, пока опрос не ответил.
fn icon_initial_remote(unc: bool, has_drive: bool, known: Option<bool>) -> bool {
    unc || (has_drive && known.unwrap_or(true))
}

/// Засчитывается ли сброшенный поток в брошенные (висящие): да — если завис, нет — если упал.
fn icon_reset_penalizes(hung: bool) -> bool {
    hung
}

/// Просрочен ли текущий запрос значка.
fn icon_overdue(started: Instant, now: Instant, limit: Duration) -> bool {
    now.saturating_duration_since(started) >= limit
}

/// Путь, на котором воркер завис столько раз, больше не запрашиваем до перезапуска.
fn icon_should_ban(strikes: u8) -> bool {
    strikes >= 2
}

/// Через сколько снова пробовать путь после зависания: первый раз — минута, дальше — 5 минут.
fn icon_retry_after(strikes: u8) -> Duration {
    if strikes <= 1 {
        ICON_RETRY
    } else {
        Duration::from_secs(300)
    }
}

/// не чаще этого шлём громкость программы в Windows, пока тянут ползунок
const MIX_PUSH_EVERY: Duration = Duration::from_millis(40);

/// Пора ли отправить громкость: прошло 40 мс с прошлой отправки или ползунок отпустили.
fn should_push(last: Option<Instant>, now: Instant, released: bool) -> bool {
    released || last.map_or(true, |t| now.saturating_duration_since(t) >= MIX_PUSH_EVERY)
}
/// как часто перечитывать список программ
const REINDEX_EVERY: Duration = Duration::from_secs(600);

/// Открыта ли страница QR-кода.
/// Имя текстуры значка: одно на путь, где бы значок ни показывался.
fn icon_tex_name(path: &str) -> String {
    format!("icon-{path}")
}

/// Нужно ли отправить значок в фоновую загрузку.
/// Брошенных зависших потоков значков не больше этого — дальше значки не грузим до перезапуска.
const ICON_MAX_ABANDONED: usize = 3;

fn worker_allowed(abandoned: usize, stuck: bool) -> bool {
    !stuck && abandoned < ICON_MAX_ABANDONED
}

fn should_request(path: &str, cached: bool, pending: bool, failed_at: Option<Instant>, now: Instant) -> bool {
    !path.is_empty() && !cached && !pending && failed_at.map_or(true, |t| now.saturating_duration_since(t) >= ICON_RETRY)
}

/// Пора ли перечитать список программ.
fn should_reindex(building: bool, last: Instant, now: Instant) -> bool {
    !building && now.saturating_duration_since(last) >= REINDEX_EVERY
}

/// Можно ли применить готовый список: он от последнего запуска и палитра закрыта
/// (или текущий список пуст — тогда ждать закрытия палитры незачем).
fn should_publish(gen: u64, current: u64, palette_open: bool, apps_empty: bool) -> bool {
    gen == current && (!palette_open || apps_empty)
}

/// Какие ключи значков выбросить: если их больше limit — все вне keep.
fn icon_keys_to_drop<'a>(keys: impl Iterator<Item = &'a str>, keep: &std::collections::HashSet<&str>, limit: usize) -> Vec<String> {
    let keys: Vec<&str> = keys.collect();
    if keys.len() <= limit {
        return Vec::new();
    }
    keys.into_iter().filter(|k| !keep.contains(k)).map(str::to_string).collect()
}

/// Подпись вида содержимого кода.
fn qr_kind(text: &str) -> &'static str {
    let has = |pre: &str| text.get(..pre.len()).is_some_and(|h| h.eq_ignore_ascii_case(pre));
    if has("http://") || has("https://") {
        "Ссылка"
    } else if text.starts_with("WIFI:") {
        "Wi‑Fi"
    } else {
        "Текст"
    }
}

#[cfg(test)]
mod fix_tests {
    use super::*;
    fn d(y: i32, m: u32, dd: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    #[test]
    fn qr_kind_requires_scheme() {
        assert_eq!(qr_kind("https://a.ru"), "Ссылка");
        assert_eq!(qr_kind("http://a.ru"), "Ссылка");
        assert_eq!(qr_kind("httpfoo"), "Текст");
        assert_eq!(qr_kind("WIFI:S:x;;"), "Wi‑Fi");
    }

    #[test]
    fn parse_due_keeps_newlines() {
        let (t, dt) = parse_due("купить\nхлеб до 5.12", d(2026, 11, 17));
        assert_eq!(t, "купить\nхлеб");
        assert_eq!(dt, Some(d(2026, 12, 5)));
    }

    #[test]
    fn parse_due_emoji_tomorrow() {
        assert_eq!(parse_due("😀 завтра", d(2026, 11, 17)), ("😀".to_string(), Some(d(2026, 11, 18))));
    }

    #[test]
    fn parse_due_empty_and_bare() {
        let t = d(2026, 11, 17);
        assert_eq!(parse_due("", t).1, None);
        assert_eq!(parse_due("   ", t).1, None);
        assert_eq!(parse_due("до пятницы", t), ("до пятницы".to_string(), None));
    }
}

/// Срок в конце текста дела: «сегодня», «завтра», «послезавтра», «до пятницы», «до 5.12».
/// Возвращает текст без срока и дату; если срока нет — текст как есть.
fn parse_due(text: &str, today: chrono::NaiveDate) -> (String, Option<chrono::NaiveDate>) {
    use chrono::Datelike;
    let plain = (text.trim().to_string(), None);
    // слова с байтовыми позициями — хвост отрезаем по позиции, не трогая пробелы и переводы строк
    let base = text.as_ptr() as usize;
    let starts: Vec<usize> = text.split_whitespace().map(|w| w.as_ptr() as usize - base).collect();
    let words: Vec<&str> = text.split_whitespace().collect();
    let Some(last) = words.last() else { return plain };
    let low = last.to_lowercase();
    let low = low.trim_end_matches(['.', '!', ',']);
    let date = match low {
        "сегодня" => Some(today),
        "завтра" => today.succ_opt(),
        "послезавтра" => today.succ_opt().and_then(|d| d.succ_opt()),
        _ => {
            const WD: [&str; 7] = ["понедельника", "вторника", "среды", "четверга", "пятницы", "субботы", "воскресенья"];
            if let Some(k) = WD.iter().position(|w| *w == low) {
                let now = today.weekday().num_days_from_monday() as i64;
                let ahead = (k as i64 - now).rem_euclid(7);
                Some(today + chrono::Duration::days(if ahead == 0 { 7 } else { ahead }))
            } else if let Some((dd, mm)) = low.split_once('.') {
                match (dd.parse::<u32>(), mm.parse::<u32>()) {
                    // ближайшая такая дата не раньше сегодня; 29.02 — до следующего високосного года
                    (Ok(dd), Ok(mm)) => (today.year()..=today.year() + 8).filter_map(|y| chrono::NaiveDate::from_ymd_opt(y, mm, dd)).find(|d| *d >= today),
                    _ => None,
                }
            } else {
                None
            }
        }
    };
    let Some(date) = date else { return plain };
    // числа и дни недели — только после «до»; «сегодня/завтра» можно и без него
    let needs_do = !matches!(low, "сегодня" | "завтра" | "послезавтра");
    let mut keep = words.len() - 1;
    if keep > 0 && words[keep - 1].to_lowercase() == "до" {
        keep -= 1;
    } else if needs_do {
        return plain;
    }
    if keep == 0 {
        return plain;
    }
    (text[..starts[keep]].trim().to_string(), Some(date))
}

/// Подпись срока и тревога: 0 — спокойно, 1 — сегодня, 2 — просрочено.
fn due_label(due: chrono::NaiveDate, today: chrono::NaiveDate) -> (String, u8) {
    let days = (due - today).num_days();
    match days {
        0 => ("сегодня".into(), 1),
        d if d < 0 => (format!("просрочено {} д", -d), 2),
        1 => ("завтра".into(), 0),
        _ => due_date_label(due),
    }
}

/// «пт, 20 нояб» — дата срока без оценки.
fn due_date_label(due: chrono::NaiveDate) -> (String, u8) {
    use chrono::Datelike;
    const WD: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
    const MON: [&str; 12] = ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "нояб", "дек"];
    (format!("{}, {} {}", WD[due.weekday().num_days_from_monday() as usize], due.day(), MON[due.month0() as usize]), 0)
}

/// Новое дело из строки: срок вынимается из текста.
/// «Сон через 29:41» — подпись отложенного действия питания.
fn power_timer_label(action: &str, secs_left: u64) -> String {
    let name = if action == "sleep" { "Сон" } else { "Блокировка" };
    format!("{name} через {}:{:02}", secs_left / 60, secs_left % 60)
}

/// Отложенное действие: (пора выполнить, пора предупредить за минуту).
fn power_due(secs_left: u64, warned: bool) -> (bool, bool) {
    (secs_left == 0, !warned && secs_left > 0 && secs_left <= 60)
}

/// Какую тему показывать в предпросмотре: под курсором, иначе выбранную.
fn theme_preview_idx(hovered: Option<usize>, current: usize) -> usize {
    hovered.unwrap_or(current).min(THEMES.len() - 1)
}

/// Оттенок стекла темы, осветлённый для кружков и предпросмотра.
fn glass_shade(g: [u8; 3]) -> [u8; 3] {
    g.map(|c| c.saturating_mul(3))
}

/// Ширина мини-пилюли: глаза слева (28), название, поле справа (12).
fn theme_preview_w(name_w: f32) -> f32 {
    28.0 + name_w + 12.0
}

/// Официальные праздничные дни России (ст. 112 ТК РФ). Переносы выходных не учитываются.
fn ru_holiday(month: u32, day: u32) -> Option<&'static str> {
    Some(match (month, day) {
        (1, 1) => "Новый год",
        (1, 7) => "Рождество Христово",
        (1, 2..=8) => "Новогодние каникулы",
        (2, 23) => "День защитника Отечества",
        (3, 8) => "Международный женский день",
        (5, 1) => "Праздник Весны и Труда",
        (5, 9) => "День Победы",
        (6, 12) => "День России",
        (11, 4) => "День народного единства",
        _ => return None,
    })
}

/// Повтор напоминания: 0 — нет, 1 — каждый день, 2 — по будням, 3 — каждую неделю.
fn repeat_name(repeat: u8) -> &'static str {
    match repeat {
        1 => "каждый день",
        2 => "по будням",
        3 => "каждую неделю",
        _ => "без повтора",
    }
}

/// Следующий срок повторяющегося напоминания — первый позже `now`, по местному времени.
/// Первый срок напоминания «по будням» (repeat 2): выпал на субботу или воскресенье — переносим на понедельник.
/// Раньше выходные пропускались только при переносе, и в пятницу вечером «18:30, по будням» звенело в субботу.
fn weekday_first(day: chrono::NaiveDateTime, repeat: u8) -> chrono::NaiveDateTime {
    use chrono::{Datelike, Weekday};
    match (repeat, day.weekday()) {
        (2, Weekday::Sat) => day + chrono::Duration::days(2),
        (2, Weekday::Sun) => day + chrono::Duration::days(1),
        _ => day,
    }
}

fn next_due(at: chrono::NaiveDateTime, repeat: u8, now: chrono::NaiveDateTime) -> Option<chrono::NaiveDateTime> {
    use chrono::Datelike;
    let step = match repeat {
        1 | 2 => chrono::Duration::days(1),
        3 => chrono::Duration::days(7),
        _ => return None,
    };
    let mut next = at;
    // ограничение на всякий случай: больше чем за десять лет не проматываем
    for _ in 0..4000 {
        next += step;
        if repeat == 2 && next.weekday().num_days_from_monday() >= 5 {
            continue;
        }
        if next > now {
            return Some(next);
        }
    }
    None
}

/// Сроки напоминания в окне [from, to): исходный и будущие повторы (только для показа).
/// `start` — местное время исходного срока, `from_naive` — местное начало окна.
#[allow(clippy::too_many_arguments)]
fn occurrences_in<T: chrono::TimeZone>(start: chrono::NaiveDateTime, from_naive: chrono::NaiveDateTime, at: i64, repeat: u8, from: i64, to: i64, max: usize, lookup: impl Fn(chrono::NaiveDateTime) -> chrono::LocalResult<chrono::DateTime<T>>) -> Vec<i64> {
    let mut out = Vec::new();
    if from <= at && at < to {
        out.push(at);
    }
    if repeat == 0 || at >= to {
        return out;
    }
    let skip = (from_naive - chrono::Duration::days(1)).max(start);
    let Some(mut n) = next_due(start, repeat, skip) else { return out };
    for _ in 0..max {
        let Some(ts) = resolve_local(n, &lookup).map(|d| d.timestamp()) else { break };
        if ts >= to {
            break;
        }
        if ts >= from && ts > at {
            out.push(ts);
        }
        match next_due(n, repeat, n) {
            Some(x) => n = x,
            None => break,
        }
    }
    out
}

/// То же для пояса машины.
/// Новый срок сработавшего повторяющегося напоминания — строго позже `stamp`.
/// В двусмысленный осенний час «первый из двух» мог дать момент раньше текущего,
/// и напоминание удалялось навсегда; теперь проматываем дальше.
fn reschedule<T: chrono::TimeZone>(at: chrono::NaiveDateTime, repeat: u8, now: chrono::NaiveDateTime, stamp: i64, lookup: impl Fn(chrono::NaiveDateTime) -> chrono::LocalResult<chrono::DateTime<T>>) -> Option<i64> {
    let mut next = next_due(at, repeat, now)?;
    for _ in 0..8 {
        // в двусмысленный час подходит любой из двух моментов, лишь бы ещё впереди
        let cands: Vec<i64> = match lookup(next) {
            chrono::LocalResult::Ambiguous(x, y) => vec![x.timestamp(), y.timestamp()],
            _ => resolve_local(next, &lookup).map(|d| d.timestamp()).into_iter().collect(),
        };
        if let Some(ts) = cands.into_iter().find(|ts| *ts > stamp) {
            return Some(ts);
        }
        next = next_due(next, repeat, next)?;
    }
    None
}

/// Что показывать на циферблате: (секунд осталось, доля, идёт ли, на паузе ли).
fn timer_view(end: Option<Instant>, paused: Option<Duration>, total: f32, now: Instant) -> (u64, f32, bool, bool) {
    let total = total.max(1.0);
    match (end, paused) {
        (Some(e), _) => {
            let left = e.saturating_duration_since(now).as_secs_f32();
            (left.ceil() as u64, left / total, true, false)
        }
        (None, Some(left)) => (left.as_secs_f32().ceil() as u64, left.as_secs_f32() / total, false, true),
        _ => (0, 0.0, false, false),
    }
}

/// Номера быстрых действий, которые не скрыты, в исходном порядке.
fn visible_actions(ids: &[&str], hidden: &[String]) -> Vec<usize> {
    (0..ids.len()).filter(|i| !hidden.iter().any(|h| h == ids[*i])).collect()
}

/// Скрыть действие: известное, ещё не скрытое и не последнее видимое.
fn hide_action(ids: &[&str], hidden: &[String], id: &str) -> Vec<String> {
    let mut out = hidden.to_vec();
    if ids.contains(&id) && !out.iter().any(|h| h == id) && visible_actions(ids, hidden).len() > 1 {
        out.push(id.to_string());
    }
    out
}

/// Экранирование для строки Wi-Fi в QR: обратная косая, ; , : и кавычка.
fn wifi_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Строка для QR-кода Wi-Fi; пустая, если сеть не указана.
fn wifi_payload(ssid: &str, pass: &str, secure: bool) -> String {
    if ssid.trim().is_empty() {
        return String::new();
    }
    if secure {
        format!("WIFI:T:WPA;S:{};P:{};;", wifi_escape(ssid), wifi_escape(pass))
    } else {
        format!("WIFI:T:nopass;S:{};;", wifi_escape(ssid))
    }
}

/// Допустимое время таймера: больше нуля и не больше суток (NaN — нет: «nan» парсится как число).
/// Местное время → метка. В ночь перевода часов 02:30 бывает дважды (берём первое)
/// или не бывает вовсе (весной в Германии 02:00→03:00 — сдвигаем на час вперёд).
#[cfg(test)]
fn local_ts(t: chrono::NaiveDateTime) -> Option<i64> {
    use chrono::TimeZone;
    let tz = chrono::Local;
    tz.from_local_datetime(&t).earliest().or_else(|| tz.from_local_datetime(&(t + chrono::Duration::hours(1))).earliest()).map(|d| d.timestamp())
}

fn timer_minutes_ok(m: f64) -> bool {
    m.is_finite() && m > 0.0 && m <= 24.0 * 60.0
}

/// Сон короче этого не считаем сном, и опоздание меньше этого — срок наступил уже после пробуждения.
const TIMER_SLEPT: Duration = Duration::from_secs(60);
/// Если часов сна нет — считаем, что спали, только при таком большом опоздании (редкие кадры скрытого острова).
const TIMER_SLEPT_FALLBACK: Duration = Duration::from_secs(10 * 60);

/// Что делать, когда срок таймера прошёл.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimerFinish {
    /// простой таймер вовремя
    Done,
    /// рабочий круг пройден: засчитать 25 минут и уйти на перерыв (номер пройденного круга)
    Break(u32),
    /// перерыв кончился — снова работа
    Work(u32),
    /// срок прошёл, пока компьютер спал: ничего не засчитываем, цикл останавливаем
    Slept,
}

/// `overshoot` — насколько позже срока мы это заметили; `slept` — сколько компьютер реально спал
/// с начала (продолжения) таймера, None — часов сна нет.
fn timer_finish(focus: Option<(bool, u32)>, overshoot: Duration, slept: Option<Duration>) -> TimerFinish {
    let asleep = match slept {
        Some(s) => s > TIMER_SLEPT && overshoot > TIMER_SLEPT,
        None => overshoot > TIMER_SLEPT_FALLBACK,
    };
    if asleep {
        return TimerFinish::Slept;
    }
    match focus {
        Some((false, rounds)) => TimerFinish::Break(rounds + 1),
        Some((true, rounds)) => TimerFinish::Work(rounds),
        None => TimerFinish::Done,
    }
}

/// Сколько минут рабочего круга засчитать при досрочной остановке: только работу и только от 5 минут.
fn focus_credit(total: f32, left: f32, working: bool) -> Option<u32> {
    if !working {
        return None;
    }
    let done = ((total - left).max(0.0) / 60.0).floor() as u32;
    (done >= 5).then_some(done)
}

/// Пауза туда-обратно: возвращает новые (срок, остаток на паузе).
fn pause_toggle(end: Option<Instant>, paused: Option<Duration>, now: Instant) -> (Option<Instant>, Option<Duration>) {
    match (end, paused) {
        (_, Some(left)) => (Some(now + left), None),
        (Some(e), None) => (None, Some(e.saturating_duration_since(now))),
        (None, None) => (None, None),
    }
}


/// Демо отложенного сна: секунд до срока, без ухода в минус при 0 минут.
fn power_demo_secs(m: u64) -> u64 {
    m.saturating_mul(60).saturating_sub(19)
}

/// Местное время → момент с учётом перевода часов: в двусмысленный час — первый из двух,
/// в несуществующий (весной) — на час позже. `lookup` — пояс (обычно `Local`), чтобы тестировать без машины.
fn resolve_local<T>(n: chrono::NaiveDateTime, lookup: impl Fn(chrono::NaiveDateTime) -> chrono::LocalResult<T>) -> Option<T> {
    match lookup(n) {
        chrono::LocalResult::Single(d) => Some(d),
        chrono::LocalResult::Ambiguous(a, _) => Some(a),
        chrono::LocalResult::None => lookup(n + chrono::Duration::hours(1)).earliest(),
    }
}

/// То же для пояса машины.
fn resolve_here(n: chrono::NaiveDateTime) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone;
    resolve_local(n, |x| chrono::Local.from_local_datetime(&x))
}

#[cfg(test)]
mod dst_tests {
    use super::*;
    use chrono::{FixedOffset, LocalResult, NaiveDateTime, TimeZone};
    fn t(y: i32, m: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, mi, 0).unwrap()
    }
    /// Берлин 2026 без привязки к поясу машины: 29.03 02:00–03:00 нет, 25.10 02:00–03:00 дважды.
    fn berlin(n: NaiveDateTime) -> LocalResult<chrono::DateTime<FixedOffset>> {
        let (cet, cest) = (FixedOffset::east_opt(3600).unwrap(), FixedOffset::east_opt(7200).unwrap());
        let (gap0, gap1) = (t(2026, 3, 29, 2, 0), t(2026, 3, 29, 3, 0));
        let (amb0, amb1) = (t(2026, 10, 25, 2, 0), t(2026, 10, 25, 3, 0));
        if n >= gap0 && n < gap1 {
            LocalResult::None
        } else if n >= amb0 && n < amb1 {
            LocalResult::Ambiguous(cest.from_local_datetime(&n).unwrap(), cet.from_local_datetime(&n).unwrap())
        } else if n >= gap1 && n < amb0 {
            cest.from_local_datetime(&n)
        } else {
            cet.from_local_datetime(&n)
        }
    }
    #[test]
    fn gap_moves_hour_forward() {
        let d = resolve_local(t(2026, 3, 29, 2, 30), berlin).unwrap();
        assert_eq!(d.naive_local(), t(2026, 3, 29, 3, 30));
    }
    #[test]
    fn ambiguous_takes_earliest() {
        let d = resolve_local(t(2026, 10, 25, 2, 30), berlin).unwrap();
        assert_eq!(d.offset().local_minus_utc(), 7200);
        assert_eq!(resolve_local(t(2026, 11, 1, 9, 0), berlin).unwrap().naive_local(), t(2026, 11, 1, 9, 0));
    }
    #[test]
    fn repeat_fired_in_ambiguous_hour_is_not_lost() {
        // ежедневное 02:45, ПК спал; проснулся 25.10 в 02:40 по зимнему (второй проход часа)
        let stamp = cet_ts(t(2026, 10, 25, 2, 40));
        let at = t(2026, 10, 24, 2, 45);
        let next = reschedule(at, 1, t(2026, 10, 25, 2, 40), stamp, berlin).unwrap();
        assert!(next > stamp, "новый срок должен быть в будущем, иначе напоминание удалится");
        assert_eq!(next, cet_ts(t(2026, 10, 25, 2, 45)), "второй проход часа ещё впереди");
        // обычный случай: следующий день, без лишних шагов
        assert_eq!(reschedule(t(2026, 11, 2, 9, 0), 1, t(2026, 11, 2, 9, 1), cet_ts(t(2026, 11, 2, 9, 1)), berlin), Some(cet_ts(t(2026, 11, 3, 9, 0))));
        assert_eq!(reschedule(t(2026, 11, 2, 9, 0), 0, t(2026, 11, 2, 9, 1), 0, berlin), None);
    }
    fn cet_ts(n: NaiveDateTime) -> i64 {
        FixedOffset::east_opt(3600).unwrap().from_local_datetime(&n).unwrap().timestamp()
    }
    #[test]
    fn daily_repeat_through_dst_days_survives() {
        // напоминание каждый день в 02:30: ни 29.03, ни 25.10 не теряются
        let next = next_due(t(2026, 3, 28, 2, 30), 1, t(2026, 3, 28, 2, 31)).unwrap();
        let at = resolve_local(next, berlin).unwrap();
        assert!(at.timestamp() > berlin(t(2026, 3, 28, 2, 31)).single().unwrap().timestamp());
        let next = next_due(t(2026, 10, 24, 2, 30), 1, t(2026, 10, 24, 2, 31)).unwrap();
        assert!(resolve_local(next, berlin).is_some());
    }
    fn bts(n: NaiveDateTime) -> i64 {
        resolve_local(n, berlin).unwrap().timestamp()
    }
    fn occ(start: NaiveDateTime, repeat: u8, from: NaiveDateTime, to: NaiveDateTime) -> Vec<i64> {
        occurrences_in(start, from, bts(start), repeat, bts(from), bts(to), 64, berlin)
    }
    #[test]
    fn occ_no_repeat_inside_and_outside() {
        let s = t(2026, 11, 10, 9, 0);
        assert_eq!(occ(s, 0, t(2026, 11, 10, 0, 0), t(2026, 11, 11, 0, 0)), vec![bts(s)]);
        assert!(occ(s, 0, t(2026, 11, 11, 0, 0), t(2026, 11, 12, 0, 0)).is_empty());
    }
    #[test]
    fn occ_daily_seven() {
        let s = t(2026, 11, 2, 9, 0);
        let v = occ(s, 1, t(2026, 11, 2, 0, 0), t(2026, 11, 9, 0, 0));
        assert_eq!(v.len(), 7);
        assert!(v.windows(2).all(|w| w[1] - w[0] == 86400));
    }
    #[test]
    fn occ_weekdays_skip_weekend() {
        // пт 06.11 → пн 09.11
        let v = occ(t(2026, 11, 6, 9, 0), 2, t(2026, 11, 6, 0, 0), t(2026, 11, 10, 0, 0));
        assert_eq!(v, vec![bts(t(2026, 11, 6, 9, 0)), bts(t(2026, 11, 9, 9, 0))]);
    }
    #[test]
    fn occ_weekdays_original_on_saturday_shown() {
        let v = occ(t(2026, 11, 7, 9, 0), 2, t(2026, 11, 7, 0, 0), t(2026, 11, 10, 0, 0));
        assert_eq!(v, vec![bts(t(2026, 11, 7, 9, 0)), bts(t(2026, 11, 9, 9, 0))]);
    }
    #[test]
    fn occ_weekly() {
        let v = occ(t(2026, 11, 2, 9, 0), 3, t(2026, 11, 1, 0, 0), t(2026, 12, 1, 0, 0));
        assert_eq!(v.len(), 5);
        assert!(v.windows(2).all(|w| w[1] - w[0] == 7 * 86400));
    }
    #[test]
    fn occ_spring_dst_23h() {
        let v = occ(t(2026, 3, 29, 2, 30), 1, t(2026, 3, 29, 0, 0), t(2026, 3, 31, 0, 0));
        assert_eq!(v.len(), 2);
        assert_eq!(v[1] - v[0], 23 * 3600);
    }
    #[test]
    fn occ_autumn_dst_one_per_day() {
        let v = occ(t(2026, 10, 20, 2, 30), 1, t(2026, 10, 25, 0, 0), t(2026, 10, 26, 0, 0));
        assert_eq!(v.len(), 1);
    }
    #[test]
    fn occ_years_later_is_fast_and_bounded() {
        let s = t(2026, 1, 1, 9, 0);
        let v = occurrences_in(s, t(2034, 6, 1, 0, 0), bts(s), 1, bts(t(2034, 6, 1, 0, 0)), bts(t(2035, 6, 1, 0, 0)), 10, berlin);
        assert!(!v.is_empty() && v.len() <= 10);
        assert!(v[0] >= bts(t(2034, 6, 1, 0, 0)) && v[0] < bts(t(2034, 6, 2, 0, 0)));
    }
    #[test]
    fn occ_at_after_window_empty() {
        assert!(occ(t(2026, 12, 1, 9, 0), 1, t(2026, 11, 1, 0, 0), t(2026, 11, 8, 0, 0)).is_empty());
    }
}

#[cfg(test)]
mod review_fix_tests {
    use super::*;
    #[test]
    fn demo_power_timer_never_underflows() {
        assert_eq!(power_demo_secs(0), 0);
        assert_eq!(power_demo_secs(30), 30 * 60 - 19);
    }
    #[test]
    fn timer_minutes_validation() {
        assert!(!timer_minutes_ok(0.0));
        assert!(!timer_minutes_ok(-3.0));
        assert!(!timer_minutes_ok(f64::NAN));
        assert!(!timer_minutes_ok(24.0 * 60.0 + 1.0));
        assert!(timer_minutes_ok(0.5));
        assert!(timer_minutes_ok(24.0 * 60.0));
    }
}

#[cfg(test)]
mod actions_row_tests {
    use super::*;
    const IDS: [&str; 4] = ["region", "full", "ocr", "qr"];
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    #[test]
    fn visible_keeps_order() {
        assert_eq!(visible_actions(&IDS, &[]), vec![0, 1, 2, 3]);
        assert_eq!(visible_actions(&IDS, &s(&["full", "qr", "чужое"])), vec![0, 2]);
    }
    #[test]
    fn hide_never_empties() {
        assert_eq!(hide_action(&IDS, &[], "ocr"), s(&["ocr"]));
        // повторное скрытие ничего не меняет
        assert_eq!(hide_action(&IDS, &s(&["ocr"]), "ocr"), s(&["ocr"]));
        // последнее видимое не скрываем
        assert_eq!(hide_action(&IDS, &s(&["region", "full", "ocr"]), "qr"), s(&["region", "full", "ocr"]));
        // неизвестное не добавляем
        assert_eq!(hide_action(&IDS, &[], "zzz"), Vec::<String>::new());
    }
}

#[cfg(test)]
mod holiday_tests {
    use super::*;
    #[test]
    fn russian_holidays() {
        assert_eq!(ru_holiday(1, 1), Some("Новый год"));
        assert_eq!(ru_holiday(1, 5), Some("Новогодние каникулы"));
        assert_eq!(ru_holiday(1, 7), Some("Рождество Христово"));
        assert_eq!(ru_holiday(1, 9), None);
        assert_eq!(ru_holiday(2, 23), Some("День защитника Отечества"));
        assert_eq!(ru_holiday(3, 8), Some("Международный женский день"));
        assert_eq!(ru_holiday(5, 1), Some("Праздник Весны и Труда"));
        assert_eq!(ru_holiday(5, 9), Some("День Победы"));
        assert_eq!(ru_holiday(6, 12), Some("День России"));
        assert_eq!(ru_holiday(11, 4), Some("День народного единства"));
        assert_eq!(ru_holiday(11, 17), None);
        assert_eq!(ru_holiday(13, 1), None);
    }
}

#[cfg(test)]
mod theme_preview_tests {
    use super::*;
    #[test]
    fn width_fits_column() {
        assert_eq!(theme_preview_w(60.0), 100.0);
        // шесть кружков по 30 + отступы + пилюля для самого длинного названия (~60 px) — меньше половины панели
        assert!(6.0 * 30.0 + 5.0 * 8.0 + 6.0 + theme_preview_w(60.0) < PANEL_W / 2.0 - 20.0);
    }
    #[test]
    fn picks_hovered_or_current() {
        assert_eq!(theme_preview_idx(Some(3), 0), 3);
        assert_eq!(theme_preview_idx(None, 2), 2);
        assert_eq!(theme_preview_idx(Some(99), 1), THEMES.len() - 1);
        assert_eq!(theme_preview_idx(None, 99), THEMES.len() - 1);
    }
    #[test]
    fn glass_is_lighter_and_safe() {
        assert_eq!(glass_shade([11, 11, 20]), [33, 33, 60]);
        assert_eq!(glass_shade([200, 90, 0]), [255, 255, 0]);
    }
}

#[cfg(test)]
mod power_timer_tests {
    use super::*;
    #[test]
    fn labels() {
        assert_eq!(power_timer_label("sleep", 1781), "Сон через 29:41");
        assert_eq!(power_timer_label("lock", 59), "Блокировка через 0:59");
        assert_eq!(power_timer_label("lock", 3600), "Блокировка через 60:00");
        assert_eq!(power_timer_label("sleep", 0), "Сон через 0:00");
    }
    #[test]
    fn due_and_warning() {
        // (сработать, предупредить)
        assert_eq!(power_due(120, false), (false, false));
        assert_eq!(power_due(60, false), (false, true));
        assert_eq!(power_due(30, true), (false, false));
        assert_eq!(power_due(0, true), (true, false));
    }
}

#[cfg(test)]
mod due_tests {
    use super::*;
    fn d(m: u32, day: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }
    // 17 ноября 2026 — вторник
    #[test]
    fn parse_words() {
        let t = d(11, 17);
        assert_eq!(parse_due("Обновить драйверы сегодня", t), ("Обновить драйверы".into(), Some(t)));
        assert_eq!(parse_due("Бэкап завтра", t), ("Бэкап".into(), Some(d(11, 18))));
        assert_eq!(parse_due("Бэкап до послезавтра", t), ("Бэкап".into(), Some(d(11, 19))));
        assert_eq!(parse_due("Купить SSD до пятницы", t), ("Купить SSD".into(), Some(d(11, 20))));
        assert_eq!(parse_due("Чистка до вторника", t), ("Чистка".into(), Some(d(11, 24))));
        assert_eq!(parse_due("Сдать отчёт до 5.12", t), ("Сдать отчёт".into(), Some(d(12, 5))));
        assert_eq!(parse_due("Продлить домен до 01.03", t), ("Продлить домен".into(), Some(chrono::NaiveDate::from_ymd_opt(2027, 3, 1).unwrap())));
    }
    #[test]
    fn parse_leaves_plain_text() {
        let t = d(11, 17);
        assert_eq!(parse_due("Переустановить Windows", t), ("Переустановить Windows".into(), None));
        assert_eq!(parse_due("завтра", t), ("завтра".into(), None));
        assert_eq!(parse_due("Разобраться до 31.02", t), ("Разобраться до 31.02".into(), None));
    }
    #[test]
    fn labels() {
        let t = d(11, 17);
        assert_eq!(due_label(t, t), ("сегодня".into(), 1));
        assert_eq!(due_label(d(11, 18), t), ("завтра".into(), 0));
        assert_eq!(due_label(d(11, 15), t), ("просрочено 2 д".into(), 2));
        assert_eq!(due_label(d(11, 20), t), ("пт, 20 нояб".into(), 0));
    }
}

#[cfg(test)]
mod battery_tests {
    use super::*;
    #[test]
    fn shows_only_when_low() {
        assert_eq!(battery_seg(None), None);
        assert_eq!(battery_seg(Some((80, false))), None);
        assert_eq!(battery_seg(Some((21, false))), None);
        assert_eq!(battery_seg(Some((20, false))), Some((20, false)));
        assert_eq!(battery_seg(Some((5, true))), Some((5, true)));
        assert_eq!(battery_seg(Some((60, true))), None);
    }
    #[test]
    fn colors() {
        assert_eq!(battery_rgb(15, true), BATT_GREEN);
        assert_eq!(battery_rgb(15, false), BATT_ORANGE);
        assert_eq!(battery_rgb(10, false), BATT_RED);
        assert_eq!(battery_rgb(0, false), BATT_RED);
    }
}

#[cfg(test)]
mod quiet_tests {
    use super::*;
    #[test]
    fn toggle_remembers_and_restores() {
        assert_eq!(quiet_toggle(0.7, None), (QUIET_LEVEL, Some(0.7)));
        assert_eq!(quiet_toggle(QUIET_LEVEL, Some(0.7)), (0.7, None));
        // громкость уже тише тихого — не поднимаем, но запоминаем
        assert_eq!(quiet_toggle(0.1, None), (0.1, Some(0.1)));
        // пока тихо, громкость сдвинули рукой — выход всё равно возвращает прежнюю
        assert_eq!(quiet_toggle(0.3, Some(0.9)), (0.9, None));
    }
    #[test]
    fn preset_match() {
        assert_eq!(preset_index(0.5), Some(1));
        assert_eq!(preset_index(0.995), Some(3));
        assert_eq!(preset_index(0.252), Some(0));
        assert_eq!(preset_index(0.4), None);
    }
}

#[cfg(test)]
mod moon_tests {
    use super::*;
    fn d(y: i32, m: u32, day: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    #[test]
    fn moon_and_day() {
        // известные даты: новолуние 8 апреля 2024, полнолуние 23 апреля 2024
        let new = moon_age(d(2024, 4, 8));
        assert!(new < 1.2 || new > LUNAR - 1.2, "новолуние: {new}");
        let full = moon_age(d(2024, 4, 23));
        assert!((full - 14.8).abs() < 1.2, "полнолуние: {full}");
        assert_eq!(moon_phase(0.2).1, "Новолуние");
        assert_eq!(moon_phase(10.0).1, "Растущая луна");
        assert!(moon_phase(14.77).0 > 0.99);
        assert_eq!(moon_phase(14.77).3, 0);
        assert_eq!(moon_phase(15.0).3, 0);
        assert_eq!(moon_phase(15.4).3, 29);
        assert_eq!(moon_phase(10.0).3, 5);
        assert!(!moon_phase(20.0).2);
        assert_eq!(day_length(7.5, 16.25), 525);
        assert_eq!(day_length(9.0, 8.0), 0);
    }
}

#[cfg(test)]
mod sky_tests {
    use super::*;
    #[test]
    fn phases() {
        assert_eq!(day_phase(7.5, 7.8, 16.5), 0);
        assert_eq!(day_phase(12.0, 7.8, 16.5), 1);
        assert_eq!(day_phase(16.0, 7.8, 16.5), 2);
        assert_eq!(day_phase(2.5, 7.8, 16.5), 3);
        assert_eq!(day_phase(22.0, 7.8, 16.5), 3);
    }
}

/// Обложка-заглушка: диагональный градиент двух соседних оттенков, выбранных по названию трека,
/// мягкий блик сверху и нота. У каждого трека свой цвет, но всегда в спокойной гамме.
fn art_placeholder(p: &egui::Painter, rect: Rect, r: f32, seed: &str, glyph: f32) {
    let h = seed.bytes().fold(2166136261u32, |a, b| (a ^ b as u32).wrapping_mul(16777619));
    let base = (h % 360) as f32 / 360.0;
    let soft = |c: Color32, k: f32| mix(Color32::from_rgb(24, 22, 40), c, k);
    // зелёно-жёлтые оттенки на тёмном выглядят кисло — сдвигаем их к бирюзе
    let base = if (0.12..0.30).contains(&base) { base + 0.25 } else { base };
    let c1 = soft(hue(base, 1.0), 0.52);
    let c2 = soft(hue(base + 0.11, 1.0), 0.30);
    let pts = contour(rect, r.min(rect.width() / 2.0), 0.0, 8);
    let mut mesh = egui::Mesh::default();
    let diag = (rect.width() + rect.height()).max(1.0);
    // диагональ от первого цвета ко второму плюс мягкое высветление к верхнему краю
    let col = |q: Pos2| {
        let up = 1.0 - ((q.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        mix(mix(c1, c2, ((q.x - rect.left()) + (q.y - rect.top())) / diag), Color32::WHITE, 0.10 * up * up)
    };
    mesh.colored_vertex(rect.center(), col(rect.center()));
    for (q, _) in &pts {
        mesh.colored_vertex(*q, col(*q));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(egui::Shape::mesh(mesh));
    p.rect_stroke(rect, Rounding::same(r), Stroke::new(1.0_f32, rgba(255, 255, 255, 18)));
    p.text(rect.center() + vec2(1.0, 2.0), Align2::CENTER_CENTER, "\u{E8D6}", FontId::proportional(glyph), rgba(0, 0, 0, 60));
    p.text(rect.center(), Align2::CENTER_CENTER, "\u{E8D6}", FontId::proportional(glyph), rgba(255, 255, 255, 225));
}

fn hue(h: f32, a: f32) -> Color32 {
    let h = h.rem_euclid(1.0) * 6.0;
    let ch = |n: f32| {
        let k = (n + h) % 6.0;
        ((1.0 - k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0) as u8
    };
    rgba(ch(5.0), ch(3.0), ch(1.0), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Адрес чата; вопрос подставляется там, где сайт это поддерживает.
fn site_url(site: &str, question: &str) -> String {
    let q = weather::encode(question.trim());
    match site {
        "gemini" => "https://gemini.google.com/app".to_string(),
        "chatgpt" if q.is_empty() => "https://chatgpt.com/".to_string(),
        "chatgpt" => format!("https://chatgpt.com/?q={q}"),
        _ if q.is_empty() => "https://claude.ai/new".to_string(),
        _ => format!("https://claude.ai/new?q={q}"),
    }
}

/// Плавное замедление к концу: быстро стартует, мягко останавливается.
fn ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Упругая кнопка: подсвечивается и чуть растёт под курсором, пружинит при нажатии.
fn jelly(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    jelly_sized(ui, text, None)
}

fn jelly_sized(ui: &mut egui::Ui, text: impl Into<String>, size: Option<Vec2>) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.into(), semi(13.0), fg());
    let want = size.unwrap_or(galley.size() + vec2(26.0, 14.0));
    let (rect, resp) = ui.allocate_exact_size(want, Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.12);
    let down = ui.ctx().animate_bool_with_time(resp.id.with("down"), resp.is_pointer_button_down_on(), 0.06);
    if ui.is_rect_visible(rect) {
        let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.03 * down));
        glass_chip(ui.painter(), r, 11.0f32.min(r.height() / 2.0), 0.55 + 0.45 * hover + 0.25 * down);
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, fg());
    }
    resp
}

/// Общая функция отрисовки питомца: используется и в пилюле, и в живом выборе питомца в Настройках.
#[allow(clippy::too_many_arguments)]
fn draw_pet(p: &egui::Painter, cx: f32, y: f32, ch: u8, t: f32, emo: Emotion, look: Vec2, blink: f32, music: bool) {
    let white = Color32::WHITE;
    let ink = Color32::from_rgb(16, 17, 22);
    let f = Face { p, emo, look, blink, mid: cx };
    match ch {
        1 => {
            // робот: антенна с огоньком, тёмный экран со светящимися глазами, рот-эквалайзер
            p.line_segment([pos2(cx, y - 7.0), pos2(cx, y - 10.0)], Stroke::new(1.2_f32, white));
            let on = (t * if music { 12.0 } else { 3.0 }).sin() > 0.0 && emo != Emotion::Sleepy;
            p.circle_filled(pos2(cx, y - 10.5), 1.6, if on { accent() } else { white });
            p.rect_filled(Rect::from_min_size(pos2(cx - 10.0, y - 7.0), vec2(20.0, 15.0)), Rounding::same(4.5), white);
            p.rect_filled(Rect::from_min_size(pos2(cx - 8.0, y - 5.0), vec2(16.0, 8.0)), Rounding::same(2.5), ink);
            let eh = if emo == Emotion::Happy { 1.2 } else if emo == Emotion::Sleepy { 0.9 } else { 3.6 * (1.0 - blink) }.max(0.8);
            let (ox, oy) = (look.x * 1.3, look.y * 0.8);
            for x0 in [cx - 5.6, cx + 2.4] {
                p.rect_filled(Rect::from_min_size(pos2(x0 + ox, y - 1.0 - eh / 2.0 + oy), vec2(3.2, eh)), Rounding::same(1.0), accent());
            }
            for i in 0..4 {
                let mh = if music { 0.8 + (t * 9.0 + i as f32 * 1.3).sin().abs() * 2.2 } else { 0.9 };
                p.rect_filled(Rect::from_min_size(pos2(cx - 4.4 + i as f32 * 2.4, y + 6.4 - mh), vec2(1.5, mh)), Rounding::ZERO, ink);
            }
        }
        2 => {
            // кот: уши иногда подёргиваются, розовый нос, усы
            let twitch = if (t * 1.3 + 1.0).sin() > 0.97 { 1.2 } else { 0.0 };
            p.add(egui::Shape::convex_polygon(vec![pos2(cx - 9.0, y - 2.0), pos2(cx - 8.5, y - 10.0 - twitch), pos2(cx - 2.5, y - 6.0)], white, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(vec![pos2(cx + 9.0, y - 2.0), pos2(cx + 2.5, y - 6.0), pos2(cx + 8.5, y - 10.0)], white, Stroke::NONE));
            p.add(egui::Shape::ellipse_filled(pos2(cx, y + 1.0), vec2(10.0, 7.6), white));
            f.eye(cx - 4.2, y, 2.6, 3.0, ink, white, true);
            f.eye(cx + 4.2, y, 2.6, 3.0, ink, white, true);
            p.add(egui::Shape::ellipse_filled(pos2(cx, y + 3.4), vec2(1.1, 0.8), Color32::from_rgb(0xFF, 0x8F, 0xA3)));
            p.line_segment([pos2(cx - 9.5, y + 3.0), pos2(cx - 5.5, y + 3.6)], Stroke::new(0.6_f32, ink));
            p.line_segment([pos2(cx + 9.5, y + 3.0), pos2(cx + 5.5, y + 3.6)], Stroke::new(0.6_f32, ink));
        }
        3 => {
            // призрак: парит, подол колышется
            let y = y + (t * 2.4).sin() * 1.2;
            let (l, r, top, bottom) = (cx - 8.0, cx + 8.0, y - 9.0, y + 8.0);
            let body = rgba(255, 255, 255, 245);
            p.circle_filled(pos2(cx, top + 8.0), 8.0, body);
            p.rect_filled(Rect::from_min_max(pos2(l, top + 8.0), pos2(r, bottom - 2.0)), Rounding::ZERO, body);
            for i in 0..4 {
                let x = l + 2.0 + i as f32 * 4.0;
                let dip = (i as f32 * 1.6 + t * 6.0).sin() * 1.1;
                p.circle_filled(pos2(x, bottom - 2.0 + dip * 0.5), 2.0, body);
            }
            f.eye(cx - 3.4, y - 2.0, 2.4, 3.1, ink, white, true);
            f.eye(cx + 3.4, y - 2.0, 2.4, 3.1, ink, white, true);
            if music {
                p.add(egui::Shape::ellipse_filled(pos2(cx, y + 3.0), vec2(1.6, 1.0 + (t * 9.0).sin().abs() * 1.4), ink));
            }
        }
        4 => {
            // слайм: мягкая капля, которая слегка колышется
            let squash = (t * 3.0).sin() * 0.8;
            let (hw, hh, base) = (10.0 + squash * 0.5, 13.0 - squash, y + 8.0);
            let mut pts = Vec::new();
            for i in 0..=16 {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
                pts.push(pos2(cx + a.cos() * hw, base + a.sin() * hh));
            }
            p.add(egui::Shape::convex_polygon(pts, Color32::from_rgb(0x7C, 0xE8, 0x9A), Stroke::NONE));
            p.add(egui::Shape::ellipse_filled(pos2(cx - 3.5, base - hh * 0.72), vec2(2.4, 1.2), rgba(255, 255, 255, 120)));
            f.eye(cx - 3.8, base - hh * 0.42, 2.5, 2.9, ink, white, true);
            f.eye(cx + 3.8, base - hh * 0.42, 2.5, 2.9, ink, white, true);
        }
        5 => {
            // лисёнок: рыжая мордочка, большие уши с тёмными кончиками, белые щёки и чёрный нос
            let fox = Color32::from_rgb(0xFF, 0x9A, 0x4D);
            let tip = Color32::from_rgb(0x5A, 0x34, 0x2A);
            let perk = if (t * 1.1 + 2.0).sin() > 0.96 { 1.0 } else { 0.0 };
            for side in [-1.0f32, 1.0] {
                let base_out = pos2(cx + side * 9.5, y - 1.0);
                let base_in = pos2(cx + side * 2.5, y - 6.0);
                let top = pos2(cx + side * 9.0, y - 12.0 - if side < 0.0 { perk } else { 0.0 });
                p.add(egui::Shape::convex_polygon(vec![base_out, top, base_in], fox, Stroke::NONE));
                let k = 0.38;
                let a = pos2(top.x + (base_out.x - top.x) * k, top.y + (base_out.y - top.y) * k);
                let b = pos2(top.x + (base_in.x - top.x) * k, top.y + (base_in.y - top.y) * k);
                p.add(egui::Shape::convex_polygon(vec![a, top, b], tip, Stroke::NONE));
            }
            p.add(egui::Shape::ellipse_filled(pos2(cx, y + 0.5), vec2(10.5, 7.8), fox));
            p.add(egui::Shape::convex_polygon(vec![pos2(cx - 7.0, y + 2.0), pos2(cx + 7.0, y + 2.0), pos2(cx, y + 8.6)], fox, Stroke::NONE));
            p.add(egui::Shape::ellipse_filled(pos2(cx - 4.6, y + 4.0), vec2(4.2, 3.0), white));
            p.add(egui::Shape::ellipse_filled(pos2(cx + 4.6, y + 4.0), vec2(4.2, 3.0), white));
            p.add(egui::Shape::convex_polygon(vec![pos2(cx - 3.5, y + 4.5), pos2(cx + 3.5, y + 4.5), pos2(cx, y + 8.2)], white, Stroke::NONE));
            f.eye(cx - 4.0, y - 0.6, 2.3, 2.8, ink, white, true);
            f.eye(cx + 4.0, y - 0.6, 2.3, 2.8, ink, white, true);
            p.add(egui::Shape::ellipse_filled(pos2(cx, y + 6.6), vec2(1.5, 1.1), ink));
        }
        6 => {
            // панда: белая мордочка, круглые тёмные ушки и пятна вокруг глаз
            let fur = Color32::from_rgb(38, 40, 48);
            p.circle_filled(pos2(cx - 7.2, y - 6.8), 3.6, fur);
            p.circle_filled(pos2(cx + 7.2, y - 6.8), 3.6, fur);
            p.add(egui::Shape::ellipse_filled(pos2(cx, y + 0.6), vec2(10.2, 8.2), white));
            p.add(egui::Shape::ellipse_filled(pos2(cx - 4.4, y - 0.4), vec2(3.6, 2.9), fur));
            p.add(egui::Shape::ellipse_filled(pos2(cx + 4.4, y - 0.4), vec2(3.6, 2.9), fur));
            f.eye(cx - 4.2, y - 0.5, 1.7, 2.0, white, ink, false);
            f.eye(cx + 4.2, y - 0.5, 1.7, 2.0, white, ink, false);
            p.add(egui::Shape::ellipse_filled(pos2(cx, y + 3.8), vec2(1.7, 1.2), ink));
        }
        7 => {
            // совушка: уютный коричневый шарик, ушки-перья, светлая грудка и золотой клюв
            let body = Color32::from_rgb(0x8D, 0x73, 0x62);
            let belly = Color32::from_rgb(0xEE, 0xE2, 0xD2);
            let beak = Color32::from_rgb(0xFF, 0xB8, 0x4D);
            let y = y + (t * 2.2).sin() * 0.7;
            p.add(egui::Shape::convex_polygon(vec![pos2(cx - 9.0, y - 4.0), pos2(cx - 8.2, y - 10.5), pos2(cx - 3.0, y - 7.2)], body, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(vec![pos2(cx + 9.0, y - 4.0), pos2(cx + 3.0, y - 7.2), pos2(cx + 8.2, y - 10.5)], body, Stroke::NONE));
            p.add(egui::Shape::ellipse_filled(pos2(cx, y + 0.5), vec2(9.4, 8.8), body));
            p.add(egui::Shape::ellipse_filled(pos2(cx, y + 3.8), vec2(5.6, 4.6), belly));
            p.circle_filled(pos2(cx - 3.8, y - 1.2), 3.6, belly);
            p.circle_filled(pos2(cx + 3.8, y - 1.2), 3.6, belly);
            f.eye(cx - 3.8, y - 1.2, 2.0, 2.3, ink, white, true);
            f.eye(cx + 3.8, y - 1.2, 2.0, 2.3, ink, white, true);
            p.add(egui::Shape::convex_polygon(vec![pos2(cx - 1.9, y + 1.0), pos2(cx + 1.9, y + 1.0), pos2(cx, y + 3.8)], beak, Stroke::NONE));
        }
        _ => {
            // глазки: два больших глаза с бликами в зрачках
            f.eye(cx - 6.4, y - 0.5, 5.9, 6.5, white, ink, false);
            f.eye(cx + 6.4, y - 0.5, 5.9, 6.5, white, ink, false);
        }
    }
}

/// Глаз персонажа: белок, зрачок с двумя бликами, моргание и варианты для эмоций.
struct Face<'a> {
    p: &'a egui::Painter,
    emo: Emotion,
    look: Vec2,
    blink: f32,
    /// середина персонажа по горизонтали — чтобы брови сходились к центру
    mid: f32,
}

impl Face<'_> {
    fn arc(&self, a: Pos2, b: Pos2, bulge: f32, color: Color32, width: f32) {
        let ctrl = pos2((a.x + b.x) / 2.0, a.y + bulge * 2.0);
        self.p.add(egui::epaint::QuadraticBezierShape::from_points_stroke([a, ctrl, b], false, Color32::TRANSPARENT, Stroke::new(width, color)));
    }

    fn eye(&self, x: f32, y: f32, rx: f32, ry: f32, white: Color32, pupil: Color32, small: bool) {
        let p = self.p;
        let ell = |c: Pos2, r: Vec2, color: Color32| {
            p.add(egui::Shape::ellipse_filled(c, r, color));
        };
        match self.emo {
            Emotion::Love => {
                p.text(pos2(x, y + 0.4), Align2::CENTER_CENTER, "♥", FontId::proportional(rx * 2.6), Color32::from_rgb(255, 82, 110));
            }
            Emotion::Surprised => {
                ell(pos2(x, y), vec2(rx * 1.05, ry * 1.12), white);
                ell(pos2(x, y), vec2(rx * 0.3, rx * 0.3), pupil);
            }
            Emotion::Angry => {
                let side = if x < self.mid { -1.0 } else { 1.0 };
                ell(pos2(x, y + 0.6), vec2(rx, ry * 0.8), white);
                ell(pos2(x - side * 0.8, y + 1.0), vec2(rx * 0.6, rx * 0.6), pupil);
                p.line_segment([pos2(x - side * rx * 1.05, y - ry * 0.55), pos2(x + side * rx * 0.95, y - ry * 1.3)], Stroke::new(if small { 1.1_f32 } else { 1.5 }, white));
            }
            Emotion::Sleepy => self.arc(pos2(x - rx * 0.8, y + 1.0), pos2(x + rx * 0.8, y + 1.0), rx * 0.5, white, if small { 1.2 } else { 1.6 }),
            Emotion::Happy => self.arc(pos2(x - rx * 0.8, y + 1.5), pos2(x + rx * 0.8, y + 1.5), -rx * 0.9, white, if small { 1.3 } else { 1.8 }),
            Emotion::Normal | Emotion::Cool => {
                // моргание сплющивает глаз и чуть расширяет его — мягче, чем резкая смена
                let open = 1.0 - self.blink;
                ell(pos2(x, y + (1.0 - open) * ry * 0.35), vec2(rx * (1.0 + (1.0 - open) * 0.12), (ry * open).max(0.6)), white);
                if open < 0.4 {
                    return;
                }
                let pr = rx * if small { 0.66 } else { 0.64 };
                let c = pos2(x + self.look.x * (rx - pr) * 0.9, y + self.look.y * (ry - pr) * 0.85);
                ell(c, vec2(pr, pr), pupil);
                let shine = if small { pupil } else { Color32::WHITE };
                if !small {
                    ell(pos2(c.x + pr * 0.32, c.y - pr * 0.36), vec2(pr * 0.36, pr * 0.36), shine);
                    ell(pos2(c.x - pr * 0.38, c.y + pr * 0.38), vec2(pr * 0.15, pr * 0.15), shine);
                }
            }
        }
    }
}

/// Круглый цветной значок с переливом сверху вниз — как у действий в Atoll.
fn icon_disc(p: &egui::Painter, center: Pos2, radius: f32, top: [u8; 3], bottom: [u8; 3], glyph: &str, size: f32) {
    use egui::epaint::{Vertex, WHITE_UV};
    const N: u32 = 28;
    let at = |y: f32| {
        let k = ((y - (center.y - radius)) / (2.0 * radius)).clamp(0.0, 1.0);
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k) as u8;
        Color32::from_rgb(ch(top[0], bottom[0]), ch(top[1], bottom[1]), ch(top[2], bottom[2]))
    };
    let mut mesh = egui::Mesh::default();
    mesh.vertices.push(Vertex { pos: center, uv: WHITE_UV, color: at(center.y) });
    for i in 0..N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        let pos = center + vec2(a.cos(), a.sin()) * radius;
        mesh.vertices.push(Vertex { pos, uv: WHITE_UV, color: at(pos.y) });
    }
    for i in 0..N {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % N]);
    }
    p.add(egui::Shape::mesh(mesh));
    p.circle_stroke(center, radius, Stroke::new(1.0_f32, rgba(255, 255, 255, 40)));
    p.text(center, Align2::CENTER_CENTER, glyph, FontId::proportional(size), Color32::WHITE);
}

/// Матовая карточка/кнопка: тонкая полупрозрачная заливка + деликатный hairline-бордер.
fn glass_chip(p: &egui::Painter, r: Rect, radius: f32, k: f32) {
    if k <= 0.01 {
        return;
    }
    let round = Rounding::same(radius);
    if theme().flat {
        let a = (0.055 * k).clamp(0.0, 0.11);
        let c = theme().fg;
        p.rect_filled(r, round, rgba(c[0], c[1], c[2], (a * 255.0) as u8));
        if k > 0.25 {
            p.rect_stroke(r, round, Stroke::new(1.0_f32, rgba(255, 255, 255, ((0.09 * k).clamp(0.0, 0.18) * 255.0) as u8)));
            if r.width() > radius * 2.2 {
                let pad = radius.min(r.width() * 0.28);
                p.line_segment(
                    [pos2(r.left() + pad, r.top() + 0.75), pos2(r.right() - pad, r.top() + 0.75)],
                    Stroke::new(1.0_f32, rgba(255, 255, 255, (0.11 * k.min(1.0) * 255.0) as u8)),
                );
            }
        }
        return;
    }
    let fill_a = (0.056 * k).clamp(0.0, 0.14);
    p.rect_filled(r, round, rgba(255, 255, 255, (fill_a * 255.0) as u8));
    // деликатный направленный бордер: чуть ярче сверху-слева, мягче внизу
    let stroke_a = (0.085 * (0.65 + 0.55 * k)).clamp(0.0, 0.21);
    p.rect_stroke(r, round, Stroke::new(1.0_f32, rgba(255, 255, 255, (stroke_a * 255.0) as u8)));
    if k > 0.30 && r.width() > radius * 2.2 {
        let pad = radius.min(r.width() * 0.28);
        p.line_segment(
            [pos2(r.left() + pad, r.top() + 0.75), pos2(r.right() - pad, r.top() + 0.75)],
            Stroke::new(1.0_f32, rgba(255, 255, 255, (0.14 * k.min(1.1) * 255.0) as u8)),
        );
        p.line_segment(
            [pos2(r.left() + pad, r.bottom() - 0.75), pos2(r.right() - pad, r.bottom() - 0.75)],
            Stroke::new(1.0_f32, rgba(255, 255, 255, (0.05 * k.min(1.1) * 255.0) as u8)),
        );
    }
}

/// Тонкий ползунок: дорожка утолщается под курсором, значение меняется перетаскиванием и колесом мыши.
fn slim_slider(ui: &egui::Ui, id: Id, r: Rect, v: &mut f32, color: Color32, off: bool) -> bool {
    let resp = ui.interact(r.expand2(vec2(4.0, 3.0)), id, Sense::click_and_drag());
    let mut changed = false;
    if resp.is_pointer_button_down_on() || resp.dragged() {
        // ползунок нулевой ширины дал бы NaN вместо громкости
        if let Some(p) = resp.interact_pointer_pos().filter(|_| r.width() > 0.0 && r.width().is_finite()) {
            let nv = ((p.x - r.left()) / r.width()).clamp(0.0, 1.0);
            if (nv - *v).abs() > 0.002 {
                *v = nv;
                changed = true;
            }
        }
    } else if resp.hovered() {
        let wheel = ui.input(|i| i.raw_scroll_delta.y);
        if wheel != 0.0 {
            *v = (*v + wheel.signum() * 0.02).clamp(0.0, 1.0);
            changed = true;
        }
    }
    let hot = ui.ctx().animate_bool_with_time(id.with("hot"), resp.hovered() || resp.dragged(), 0.10);
    let h = 5.0 + 3.0 * hot;
    let track = Rect::from_center_size(r.center(), vec2(r.width(), h));
    let p = ui.painter();
    p.rect_filled(track, h / 2.0, rgba(255, 255, 255, 28));
    let end = track.left() + (track.width() * *v).max(h);
    let fill = if off { rgba(255, 255, 255, 80) } else { color };
    p.rect_filled(Rect::from_min_max(track.min, pos2(end, track.bottom())), h / 2.0, fill);
    p.circle_filled(pos2(end - h / 2.0, track.center().y), 3.5 + 3.0 * hot, Color32::WHITE);
    changed
}

/// Что остров предлагает сделать со скопированным текстом.
#[derive(Clone)]
enum HintAct {
    Open(String),
    Copy(String),
}

#[derive(Clone)]
struct Hint {
    glyph: &'static str,
    label: String,
    color: [u8; 3],
    act: HintAct,
}

/// «Умный буфер»: узнаёт в скопированном ссылку, почту, цвет, путь к файлу или пример и подбирает действие.
/// Ничего не открывает сам — только по щелчку.
/// smart_hint с запоминанием: для списка буфера, который перерисовывается каждый кадр.
fn cached_hint(cache: &mut std::collections::HashMap<String, Option<Hint>>, text: &str) -> Option<Hint> {
    if let Some(h) = cache.get(text) {
        return h.clone();
    }
    if cache.len() > 300 {
        cache.clear();
    }
    let h = smart_hint(text);
    cache.insert(text.to_string(), h.clone());
    h
}

fn smart_hint(text: &str) -> Option<Hint> {
    let t = text.trim().trim_matches('"');
    if t.is_empty() || t.len() > 600 || t.contains('\n') {
        return None;
    }
    let solid = !t.contains(char::is_whitespace);
    let low = t.to_lowercase();
    if solid && (low.starts_with("http://") || low.starts_with("https://") || low.starts_with("www.")) {
        let url = if low.starts_with("www.") { format!("https://{t}") } else { t.to_string() };
        return Some(Hint { glyph: "\u{E71B}", label: "Открыть ссылку".into(), color: [0x5A, 0xAB, 0xFF], act: HintAct::Open(url) });
    }
    if solid
        && t.matches('@').count() == 1
        && !t.starts_with('@')
        && t.rsplit('@').next().is_some_and(|d| d.contains('.') && !d.ends_with('.') && !d.starts_with('.'))
        && t.chars().all(|c| c.is_ascii_alphanumeric() || "@._-+".contains(c))
    {
        return Some(Hint { glyph: "\u{E715}", label: "Написать письмо".into(), color: [0x7B, 0xE0, 0x9A], act: HintAct::Open(format!("mailto:{t}")) });
    }
    if let Some(hex) = t.strip_prefix('#') {
        if (hex.len() == 3 || hex.len() == 6) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let full: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_string() };
            let ch = |i: usize| u8::from_str_radix(&full[i..i + 2], 16).unwrap_or(0);
            let (r, g, b) = (ch(0), ch(2), ch(4));
            let rgb = format!("rgb({r}, {g}, {b})");
            return Some(Hint { glyph: "\u{EF3C}", label: rgb.clone(), color: [r.max(70), g.max(70), b.max(70)], act: HintAct::Copy(rgb) });
        }
    }
    let bytes = t.as_bytes();
    if t.len() < 260 && bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        let path = std::path::Path::new(t);
        if path.exists() {
            let dir = if path.is_dir() { Some(path) } else { path.parent() };
            if let Some(dir) = dir {
                return Some(Hint { glyph: "\u{E8B7}", label: "Открыть папку".into(), color: [0xFF, 0xD0, 0x60], act: HintAct::Open(dir.display().to_string()) });
            }
        }
    }
    // пример: только цифры и знаки, и знак действия стоит после первой цифры (номера телефонов и даты не считаем)
    if calc_candidate(t) {
        let n = sys::pct_of(t);
        if let Some(first) = n.find(|c: char| c.is_ascii_digit()) {
            let rest = &n[first..];
            if rest.contains(['+', '*', '/', '^']) || rest.contains(" - ") {
                if let Some(ans) = calc_answer(&t.replace(',', ".")) {
                    let num = ans.trim_end_matches('%').to_string();
                    if num.parse::<f64>().is_ok_and(f64::is_finite) {
                        return Some(Hint { glyph: "\u{E8EF}", label: format!("= {ans}"), color: [0xB9, 0xA4, 0xFF], act: HintAct::Copy(num) });
                    }
                }
            }
        }
    }
    // «ghbdtn, rfr ltkf?» — русский текст в английской раскладке: гласных почти нет
    if wrong_layout(t) {
        // аккуратный перевод раскладки из «Буфера»: запятая после слова остаётся запятой
        let fixed = clip_transform(ClipTx::Layout, t);
        return Some(Hint { glyph: "\u{E8D3}", label: format!("→ {}", fixed.chars().take(28).collect::<String>()), color: [0x7B, 0xE0, 0x9A], act: HintAct::Copy(fixed) });
    }
    if foreign_phrase(t) {
        let url = format!("https://translate.google.com/?sl=auto&tl=ru&op=translate&text={}", weather::encode(t));
        return Some(Hint { glyph: "\u{E774}", label: "Перевести".into(), color: [0x7F, 0xC8, 0xFF], act: HintAct::Open(url) });
    }
    None
}

/// Ответ калькулятора строкой: «сколько процентов 30 от 200» → «15%», иначе просто число.
fn calc_answer(q: &str) -> Option<String> {
    let v = sys::eval(q)?;
    let s = fmt_num(v);
    Some(if sys::asks_percent(q) { format!("{s}%") } else { s })
}

fn is_ru_letter(c: char) -> bool {
    LAYOUT_RU.contains(c.to_lowercase().next().unwrap_or(c))
}

/// Переводит текст, набранный не в той раскладке: ЙЦУКЕН ↔ QWERTY по положению клавиш.
/// Направление — по большинству букв (поровну — по первой букве).
/// Первая буква сохраняет регистр исходника («Ntktuhfv» → «Телеграм»), остальные строчные:
/// поиск сравнивает без учёта регистра, а Caps Lock не даёт «ТЕЛЕГРАМ». Shift-знаки («<» → «б») тоже переводятся.
fn swap_layout(s: &str) -> String {
    let latin = s.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let cyr = s.chars().filter(|&c| is_ru_letter(c)).count();
    let to_en = if latin != cyr { cyr > latin } else { s.chars().find(|c| c.is_alphabetic()).is_some_and(is_ru_letter) };
    let mut first = true;
    s.chars()
        .map(|c| {
            let t = map_key(c, !to_en).unwrap_or(c);
            if !t.is_alphabetic() {
                return t;
            }
            let keep = first && (c.is_uppercase() || (!c.is_alphabetic() && t.is_uppercase()));
            first = false;
            if keep { t.to_uppercase().next().unwrap_or(t) } else { t.to_lowercase().next().unwrap_or(t) }
        })
        .collect()
}

const LAYOUT_EN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";
const LAYOUT_RU: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";
const LAYOUT_EN_UP: &str = "QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>~";
const LAYOUT_RU_UP: &str = "ЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮЁ";
/// Знаки без своей буквы: та же клавиша в другой раскладке. Таблица для каждого направления своя,
/// поэтому «?» → «,» (EN→RU) и «?» → «&» (RU→EN) не спорят друг с другом.
const SYM_EN: &str = "/?@#$^&";
const SYM_RU: &str = ".,\"№;:?";

/// Та же клавиша в другой раскладке (to_ru: QWERTY → ЙЦУКЕН), с учётом Shift-знаков.
/// Сначала точный символ в верхнем ряду, потом нижний регистр (регистр буквы сохраняется), потом знаки.
fn map_key(c: char, to_ru: bool) -> Option<char> {
    let (from_up, to_up, from, to, sym_from, sym_to) = if to_ru {
        (LAYOUT_EN_UP, LAYOUT_RU_UP, LAYOUT_EN, LAYOUT_RU, SYM_EN, SYM_RU)
    } else {
        (LAYOUT_RU_UP, LAYOUT_EN_UP, LAYOUT_RU, LAYOUT_EN, SYM_RU, SYM_EN)
    };
    if let Some(k) = from_up.chars().position(|x| x == c) {
        return to_up.chars().nth(k);
    }
    let low = c.to_lowercase().next().unwrap_or(c);
    if let Some(k) = from.chars().position(|x| x == low) {
        let t = to.chars().nth(k)?;
        return Some(if c != low { t.to_uppercase().next().unwrap_or(t) } else { t });
    }
    sym_to.chars().nth(sym_from.chars().position(|x| x == c)?)
}

/// Строка из калькулятора: цифры и знаки « +-*/^().,%» (и «% от»), хоть одна цифра и хоть один оператор.
fn calc_candidate(q: &str) -> bool {
    let n = sys::pct_of(q);
    n.chars().all(|c| c.is_ascii_digit() || " +-*/^().,%".contains(c))
        && n.chars().any(|c| c.is_ascii_digit())
        && n.chars().any(|c| "+-*/^%".contains(c))
}

/// Латиница, в которой почти нет гласных, — скорее всего русский текст, набранный в английской раскладке.
fn wrong_layout(t: &str) -> bool {
    let letters: Vec<char> = t.chars().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_lowercase()).collect();
    if letters.len() < 4 || t.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c)) || t.contains("://") || t.contains('@') {
        return false;
    }
    let vowels = letters.iter().filter(|c| "aeiouy".contains(**c)).count();
    vowels * 100 / letters.len() < 15 && swap_layout(t).chars().filter(|c| ('\u{400}'..='\u{4FF}').contains(c)).count() >= letters.len()
}

/// Фраза на иностранном языке, которую стоит предложить перевести: хотя бы два слова, почти все буквы
/// латинские, кириллицы нет, и это не похоже на код или команду.
fn foreign_phrase(t: &str) -> bool {
    let words = t.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 2).count();
    let letters = t.chars().filter(|c| c.is_alphabetic()).count();
    let latin = t.chars().filter(|c| c.is_ascii_alphabetic() || ('\u{C0}'..='\u{24F}').contains(c)).count();
    let cyr = t.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c));
    let code = t.chars().filter(|c| "{}[]<>=;$\\|`_".contains(*c)).count();
    words >= 2 && letters >= 6 && !cyr && latin * 10 >= letters * 9 && code == 0 && letters * 2 >= t.chars().count()
}

#[cfg(test)]
mod hint_tests {
    use super::*;
    #[test]
    fn translate_hint() {
        assert!(foreign_phrase("Hello, how are you?"));
        assert!(foreign_phrase("Où est la bibliothèque"));
        assert!(!foreign_phrase("Привет, как дела"));
        assert!(!foreign_phrase("hello"));
        assert!(!foreign_phrase("let x = vec![1, 2];"));
        assert!(!foreign_phrase("cargo build --release_mode"));
        assert!(!foreign_phrase("12 34 56 ab"));
        assert!(matches!(smart_hint("good morning everyone").map(|h| h.label), Some(l) if l == "Перевести"));
        assert!(wrong_layout("ghbdtn, rfr ltkf?"));
        assert!(!wrong_layout("Hello, how are you?"));
        assert!(!wrong_layout("https://x.org"));
        assert!(matches!(smart_hint("ghbdtn, rfr ltkf?").map(|h| h.label), Some(l) if l.starts_with("→ привет, как")));
        assert_eq!(swap_layout("тщеузфв"), "notepad");
        assert_eq!(swap_layout("ghbdtn"), "привет");
        assert_eq!(swap_layout("Ntktuhfv"), "Телеграм");
        assert_eq!(swap_layout("Ghbdtn"), "Привет");
        assert_eq!(swap_layout("Ntktuhfv").to_lowercase(), "телеграм");
        assert_eq!(swap_layout("123"), "123");
        // проценты в «Умном буфере»
        let lbl = |s: &str| smart_hint(s).map(|h| h.label);
        assert_eq!(lbl("10%"), None);
        assert_eq!(lbl("15 процентов от 200").as_deref(), Some("= 30"));
        assert_eq!(lbl("15% от 200").as_deref(), Some("= 30"));
        assert_eq!(lbl("200+10%").as_deref(), Some("= 220"));
        assert_eq!(lbl("скидка 10%"), None);
        // ссылки и почта по-прежнему узнаются первыми
        assert!(matches!(smart_hint("https://example.org").map(|h| h.label), Some(l) if l == "Открыть ссылку"));
    }
}

/// Кольцо-шкала: тусклая дорожка и сплошная цветная дуга со скруглёнными концами без наложений.
fn ring(p: &egui::Painter, c: Pos2, r: f32, w: f32, frac: f32, color: Color32) {
    use egui::epaint::{Vertex, WHITE_UV};
    p.circle_stroke(c, r, Stroke::new(w, rgba(255, 255, 255, 26)));
    let frac = frac.clamp(0.0, 1.0);
    if frac <= 0.002 {
        return;
    }
    if frac >= 0.999 {
        p.circle_stroke(c, r, Stroke::new(w, color));
        return;
    }
    let hw = w * 0.5;
    let (ri, ro) = ((r - hw).max(0.0), r + hw);
    let a0 = -std::f32::consts::FRAC_PI_2;
    let a1 = a0 + std::f32::consts::TAU * frac;
    let steps = (frac * 72.0).ceil().max(4.0) as usize;
    let mut mesh = egui::Mesh::default();
    let v = |pos: Pos2| Vertex { pos, uv: WHITE_UV, color };
    // тело дуги — чистая треугольная лента без пересечений и двойного сглаживания
    for s in 0..=steps {
        let a = a0 + (a1 - a0) * s as f32 / steps as f32;
        let dir = vec2(a.cos(), a.sin());
        mesh.vertices.push(v(c + dir * ri));
        mesh.vertices.push(v(c + dir * ro));
        if s > 0 {
            let i = (s * 2) as u32;
            mesh.indices.extend_from_slice(&[i - 2, i - 1, i, i - 1, i + 1, i]);
        }
    }
    // скруглённые заглушки — строго внешние полукруги, не перекрывающие дугу
    let push_half_cap = |mesh: &mut egui::Mesh, angle: f32, sign: f32| {
        let rad = vec2(angle.cos(), angle.sin());
        let tan = vec2(-angle.sin(), angle.cos()) * sign;
        let cap_c = c + rad * r;
        let center_i = mesh.vertices.len() as u32;
        mesh.vertices.push(v(cap_c));
        const CAP_N: usize = 12;
        for i in 0..=CAP_N {
            let t = std::f32::consts::PI * (i as f32 / CAP_N as f32);
            let pt = cap_c + (rad * t.cos() + tan * t.sin()) * hw;
            mesh.vertices.push(v(pt));
            if i > 0 {
                mesh.indices.extend_from_slice(&[center_i, center_i + i as u32, center_i + i as u32 + 1]);
            }
        }
    };
    push_half_cap(&mut mesh, a0, -1.0);
    push_half_cap(&mut mesh, a1, 1.0);
    // тонкая прозрачная кайма (AA) по внешнему и внутреннему краям дуги и заглушек
    let clear = Color32::TRANSPARENT;
    let feather = 0.85;
    let f_start = mesh.vertices.len() as u32;
    for s in 0..=steps {
        let a = a0 + (a1 - a0) * s as f32 / steps as f32;
        let dir = vec2(a.cos(), a.sin());
        mesh.vertices.push(v(c + dir * ro));
        mesh.vertices.push(Vertex { pos: c + dir * (ro + feather), uv: WHITE_UV, color: clear });
        if s > 0 {
            let i = f_start + (s * 2) as u32;
            mesh.indices.extend_from_slice(&[i - 2, i - 1, i, i - 1, i + 1, i]);
        }
    }
    let f_in = mesh.vertices.len() as u32;
    for s in 0..=steps {
        let a = a0 + (a1 - a0) * s as f32 / steps as f32;
        let dir = vec2(a.cos(), a.sin());
        mesh.vertices.push(v(c + dir * ri));
        mesh.vertices.push(Vertex { pos: c + dir * (ri - feather).max(0.0), uv: WHITE_UV, color: clear });
        if s > 0 {
            let i = f_in + (s * 2) as u32;
            mesh.indices.extend_from_slice(&[i - 2, i - 1, i, i - 1, i + 1, i]);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Пустая страница: значок в кружке, заголовок и подсказка, что сделать.
fn empty_at(p: &egui::Painter, center: Pos2, glyph: &str, title: &str, hint: &str) {
    let c = center - vec2(0.0, 26.0);
    p.circle_filled(c, 24.0, rgba(255, 255, 255, 16));
    p.text(c, Align2::CENTER_CENTER, glyph, FontId::proportional(20.0), dim());
    p.text(c + vec2(0.0, 42.0), Align2::CENTER_CENTER, title, semi(14.0), fg());
    p.text(c + vec2(0.0, 62.0), Align2::CENTER_CENTER, hint, FontId::proportional(12.0), dim());
}

fn empty_state(ui: &mut egui::Ui, glyph: &str, title: &str, hint: &str) {
    ui.add_space(14.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
    empty_at(ui.painter(), r.center(), glyph, title, hint);
}

/// Эквалайзер: столбики от нижнего края области. alpha — яркость, fill — какую долю высоты занимает самый громкий.
fn spectrum(p: &egui::Painter, area: Rect, bars: &[f32], color: Color32, alpha: f32, fill: f32) {
    if bars.is_empty() {
        return;
    }
    const M: usize = 48;
    let step = area.width() / M as f32;
    let w = (step * 0.42).clamp(2.0, 5.5);
    let last = (bars.len() - 1) as f32;
    for i in 0..M {
        let u = (i as f32 / (M - 1) as f32) * last;
        let idx = u.floor() as usize;
        let frac = u - idx as f32;
        let a_v = bars[idx];
        let b_v = bars[(idx + 1).min(bars.len() - 1)];
        let v = (a_v + (b_v - a_v) * frac).clamp(0.0, 1.0);
        let h = (2.5 + (area.height() * fill - 2.5) * v.powf(1.25)).min(area.height());
        let x = area.left() + step * (i as f32 + 0.5) - w / 2.0;
        let r = Rect::from_min_max(pos2(x, area.bottom() - h), pos2(x + w, area.bottom()));
        let a = (255.0 * alpha * (0.38 + 0.62 * v)).min(255.0) as u8;
        p.rect_filled(r, Rounding { nw: w / 2.0, ne: w / 2.0, sw: 0.0, se: 0.0 }, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a));
    }
}

/// Эквалайзер, отражённый от средней линии: столбики растут вверх и вниз. Когда плеер играет,
/// а настоящий звук не слышен (например, звук идёт в наушники мимо устройства), столбики мягко дышат.
fn spectrum_mirror(p: &egui::Painter, area: Rect, bars: &[f32], color: Color32, time: f32, playing: bool) {
    // полос мало (16), поэтому рисуем втрое больше тонких столбиков, плавно переходя между полосами
    const M: usize = 48;
    let step = area.width() / M as f32;
    let w = (step * 0.42).clamp(2.0, 7.0);
    let mid = area.center().y;
    let band = |f: f32| -> f32 {
        if bars.is_empty() {
            return 0.0;
        }
        let x = f * (bars.len() - 1) as f32;
        let (a, k) = (x.floor() as usize, x.fract());
        let b = (a + 1).min(bars.len() - 1);
        bars[a] * (1.0 - k) + bars[b] * k
    };
    for i in 0..M {
        let idle = if playing { 0.10 + 0.08 * (time * 2.1 + i as f32 * 0.35).sin().abs() } else { 0.03 };
        let v = band(i as f32 / (M - 1) as f32).max(idle);
        let h = (area.height() / 2.0 * v.powf(1.1)).max(1.5);
        let x = area.left() + step * (i as f32 + 0.5) - w / 2.0;
        let r = Rect::from_min_max(pos2(x, mid - h), pos2(x + w, mid + h));
        let a = (60.0 + 170.0 * v).min(235.0) as u8;
        p.rect_filled(r, Rounding::same(w / 2.0), Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a));
        // отражение тусклее: нижняя половина приглушена
        p.rect_filled(Rect::from_min_max(pos2(x, mid), pos2(x + w, mid + h)), Rounding { nw: 0.0, ne: 0.0, sw: w / 2.0, se: w / 2.0 }, Color32::from_rgba_unmultiplied(20, 18, 34, 90));
    }
}

/// Строка настройки с переключателем справа; щёлкать можно по всей строке. Возвращает true, если переключили.
/// Текст, укороченный многоточием до ширины `max_w` (в точках).
fn elide(p: &egui::Painter, text: &str, font: FontId, max_w: f32) -> String {
    let width = |s: &str| p.layout_no_wrap(s.to_string(), font.clone(), fg()).size().x;
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if width(&s) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
}

const IDLE_SLIM_SECS: f32 = 15.0;
const MATCH_MIN_PROC_AGE_SECS: f64 = 60.0;

/// Может ли островок свернуться в тонкую полоску вверху экрана.
fn idle_slim_eligible(no_slim: bool, mode_pill: bool, has_toast: bool, hidden: bool, busy_event: bool, idle_secs: f32) -> bool {
    !no_slim && mode_pill && !has_toast && !hidden && !busy_event && idle_secs >= IDLE_SLIM_SECS
}

/// Является ли мигание окна настоящим «матч найден», а не запуском/загрузкой игры.
fn match_flash_valid(known_game: bool, repeat: bool, is_fg: bool, proc_age_secs: Option<f64>) -> bool {
    known_game && !repeat && !is_fg && proc_age_secs.is_none_or(|s| s >= MATCH_MIN_PROC_AGE_SECS)
}

#[cfg(test)]
mod slim_tests {
    use super::*;
    #[test]
    fn idle_slim_rules() {
        assert!(!idle_slim_eligible(false, true, false, false, false, 14.9));
        assert!(idle_slim_eligible(false, true, false, false, false, 15.0));
        assert!(!idle_slim_eligible(true, true, false, false, false, 60.0));
        assert!(!idle_slim_eligible(false, false, false, false, false, 60.0));
        assert!(!idle_slim_eligible(false, true, true, false, false, 60.0));
        assert!(!idle_slim_eligible(false, true, false, true, false, 60.0));
        assert!(!idle_slim_eligible(false, true, false, false, true, 60.0));
    }

    #[test]
    fn match_flash_skips_startup_and_foreground() {
        assert!(!match_flash_valid(false, false, false, Some(300.0)));
        assert!(!match_flash_valid(true, true, false, Some(300.0)));
        assert!(!match_flash_valid(true, false, true, Some(300.0)));
        assert!(!match_flash_valid(true, false, false, Some(12.0)));
        assert!(match_flash_valid(true, false, false, Some(90.0)));
        assert!(match_flash_valid(true, false, false, None));
    }
}

fn lum(c: Color32) -> f32 {
    (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
}

fn ui_divider(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment([pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)], Stroke::new(1.0_f32, rgba(255, 255, 255, 11)));
}

fn ui_card_head(p: &egui::Painter, x: f32, y: f32, text: &str) {
    p.text(pos2(x, y), Align2::LEFT_CENTER, text.to_uppercase(), semi(10.0), rgba(244, 246, 250, 124));
}

fn ui_action_btn(ui: &mut egui::Ui, id: Id, label: &str, w: f32, h: f32, enabled: bool, danger: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let hov = ui.ctx().animate_bool_with_time(id.with("hov"), resp.hovered() && enabled, 0.10);
    let p = ui.painter();
    let (fill, border, text_c) = if !enabled {
        (rgba(255, 255, 255, 6), rgba(255, 255, 255, 10), rgba(244, 246, 250, 72))
    } else if danger {
        (
            mix_a(rgba(255, 255, 255, 10), rgba(235, 87, 87, 46), hov),
            mix_a(rgba(255, 255, 255, 18), rgba(255, 120, 120, 96), hov),
            mix(dim(), Color32::from_rgb(0xFF, 0xA8, 0xA8), hov),
        )
    } else {
        (
            rgba(255, 255, 255, (11.0 + 11.0 * hov) as u8),
            rgba(255, 255, 255, (18.0 + 18.0 * hov) as u8),
            mix(dim(), fg(), 0.72 + 0.28 * hov),
        )
    };
    p.rect_filled(r, Rounding::same(8.0), fill);
    p.rect_stroke(r, Rounding::same(8.0), Stroke::new(1.0_f32, border));
    p.text(r.center(), Align2::CENTER_CENTER, label, semi(11.5), text_c);
    resp
}

fn ui_primary_btn(ui: &mut egui::Ui, id: Id, label: &str, w: f32, h: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hov = ui.ctx().animate_bool_with_time(id.with("hov"), resp.hovered(), 0.10);
    let a = accent();
    let ink = if lum(a) > 0.62 { Color32::from_rgb(18, 19, 24) } else { Color32::WHITE };
    ui.painter().rect_filled(r, Rounding::same(8.0), mix(a, Color32::WHITE, 0.12 * hov));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, semi(11.5), ink);
    resp
}

fn ui_accordion(ui: &mut egui::Ui, id_key: &str, title: &str, subtitle: &str, default_open: bool, add: &mut dyn FnMut(&mut egui::Ui)) {
    let id = ui.id().with(("acc", id_key));
    let h_id = id.with("full_h");
    let mut open = ui.ctx().data_mut(|d| *d.get_temp_mut_or(id, default_open));
    let raw_t = ui.ctx().animate_bool_with_time(id.with("anim"), open, 0.22);
    let ease = 1.0 - (1.0 - raw_t).powi(3);
    egui::Frame::none()
        .fill(rgba(255, 255, 255, if open { 9 } else { 7 }))
        .stroke(Stroke::new(1.0_f32, rgba(255, 255, 255, if open { 22 } else { 15 })))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::symmetric(14.0, 2.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let (hr, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(id.with("hov"), resp.hovered(), 0.10);
            let p = ui.painter();
            let title_col = mix(fg(), Color32::WHITE, 0.25 * hov);
            p.text(pos2(hr.left(), hr.top() + if subtitle.is_empty() { 21.0 } else { 15.0 }), Align2::LEFT_CENTER, title, semi(12.5), title_col);
            if !subtitle.is_empty() {
                p.text(pos2(hr.left(), hr.top() + 29.0), Align2::LEFT_CENTER, subtitle, FontId::proportional(10.5), dim());
            }
            let cc = pos2(hr.right() - 7.0, hr.center().y);
            let ang = std::f32::consts::FRAC_PI_2 * ease;
            let (sn, cs) = ang.sin_cos();
            let rot = |v: Vec2| cc + vec2(v.x * cs - v.y * sn, v.x * sn + v.y * cs);
            let chev_col = mix(dim(), fg(), 0.55 + 0.45 * hov);
            p.line_segment([rot(vec2(-2.2, -4.0)), rot(vec2(2.2, 0.0))], Stroke::new(1.5_f32, chev_col));
            p.line_segment([rot(vec2(2.2, 0.0)), rot(vec2(-2.2, 4.0))], Stroke::new(1.5_f32, chev_col));
            if resp.clicked() {
                open = !open;
                ui.ctx().data_mut(|d| d.insert_temp(id, open));
            }
            if raw_t > 0.005 {
                let full_h = ui.ctx().data(|d| d.get_temp::<f32>(h_id)).unwrap_or(160.0);
                let vis_h = (full_h * ease).max(1.0);
                let (dr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                let da = (13.0 * ease) as u8;
                ui.painter().line_segment([pos2(dr.left(), dr.center().y), pos2(dr.right(), dr.center().y)], Stroke::new(1.0_f32, rgba(255, 255, 255, da)));
                let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), vis_h), Sense::hover());
                let clip = slot;
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(slot.min, vec2(slot.width(), full_h.max(600.0)))));
                if raw_t < 0.999 {
                    child.set_clip_rect(clip.intersect(ui.clip_rect()));
                } else {
                    child.set_clip_rect(ui.clip_rect());
                }
                child.set_opacity(ease);
                child.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let top_y = child.cursor().top();
                add(&mut child);
                child.add_space(4.0);
                let measured = (child.min_rect().bottom() - top_y + 2.0).max(1.0);
                if (measured - full_h).abs() > 0.5 && raw_t >= 0.05 {
                    ui.ctx().data_mut(|d| d.insert_temp(h_id, measured));
                }
                if raw_t < 0.999 {
                    ui.ctx().request_repaint();
                }
            }
        });
}

fn switch_row(ui: &mut egui::Ui, on: &mut bool, title: &str, hint: &str) -> bool {
    let h = if hint.is_empty() { 31.0 } else { 38.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let k = ui.ctx().animate_bool_with_time(resp.id.with("on"), *on, 0.14);
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.10);
    let p = ui.painter();
    if hov > 0.01 {
        p.rect_filled(r.expand2(vec2(7.0, -1.0)), Rounding::same(8.0), rgba(255, 255, 255, (9.0 * hov) as u8));
    }
    let text = p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 42.0, r.bottom())));
    if hint.is_empty() {
        text.text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, title, semi(12.2), fg());
    } else {
        text.text(pos2(r.left(), r.top() + 12.0), Align2::LEFT_CENTER, title, semi(12.2), fg());
        let hint = elide(&text, hint, FontId::proportional(10.5), r.width() - 46.0);
        text.text(pos2(r.left(), r.top() + 27.0), Align2::LEFT_CENTER, hint, FontId::proportional(10.5), dim());
    }
    // аккуратный переключатель 32×18 с контрастным бегунком (виден даже на светлом акценте «Графита»)
    let track = Rect::from_min_size(pos2(r.right() - 32.0, r.center().y - 9.0), vec2(32.0, 18.0));
    let a = accent();
    let on_fill = Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), (k * 235.0) as u8);
    p.rect_filled(track, Rounding::same(9.0), rgba(255, 255, 255, 22));
    p.rect_stroke(track, Rounding::same(9.0), Stroke::new(1.0_f32, rgba(255, 255, 255, ((1.0 - k) * 20.0) as u8)));
    if k > 0.01 {
        p.rect_filled(track, Rounding::same(9.0), on_fill);
    }
    let knob_on = if lum(a) > 0.62 { Color32::from_rgb(18, 20, 24) } else { Color32::WHITE };
    let knob_off = Color32::from_rgb(220, 224, 232);
    p.circle_filled(pos2(track.left() + 9.0 + 14.0 * k, track.center().y), 6.2, mix(knob_off, knob_on, k));
    resp.clicked()
}

/// Смешение двух непрозрачных цветов.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// Как mix, но сохраняет прозрачность: смешивает и цвет, и непрозрачность (в egui цвета хранятся
/// уже умноженными на прозрачность, поэтому каналы можно смешивать напрямую).
fn mix_a(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}

fn rounded_image(p: &egui::Painter, tex: &egui::TextureHandle, rect: Rect, radius: f32) {
    let mut s = egui::epaint::RectShape::filled(rect, Rounding::same(radius), Color32::WHITE);
    s.fill_texture_id = tex.id();
    s.uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    p.add(s);
}

fn fmt_left(end: Instant) -> String {
    fmt_secs(end.saturating_duration_since(Instant::now()).as_secs_f64().ceil() as u64)
}

/// «02:05» или «1:02:05».
fn fmt_secs(s: u64) -> String {
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

fn fmt_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into(); // и -0.0
    }
    if v.abs() >= 1e15 {
        return format!("{v:e}");
    }
    let s = if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    // крошечное ненулевое число не должно превращаться в «0»
    if s == "0" || s == "-0" { format!("{v:e}") } else { s }
}

/// Полужирный Segoe UI — заголовки, вкладки, кнопки, часы.
fn semi(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("semi".into()))
}

/// Строка в одну линию, обрезанная многоточием по ширине (короткая возвращается как есть).
fn fit_text(p: &egui::Painter, text: &str, font: FontId, max_w: f32) -> String {
    let g = p.layout_no_wrap(text.to_string(), font.clone(), fg());
    if g.size().x <= max_w {
        return text.to_string();
    }
    let ell = p.layout_no_wrap("…".to_string(), font, fg()).size().x;
    // в egui один символ — один глиф, поэтому число глифов равно числу символов
    let keep = g.rows.first().map_or(0, |row| row.glyphs.iter().take_while(|gl| gl.pos.x + gl.advance_width <= max_w - ell).count());
    let mut s: String = text.chars().take(keep).collect::<String>().trim_end().to_string();
    s.push('…');
    s
}

/// Среднее/полужирное начертание (Inter Medium / SemiBold).
fn light(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("light".into()))
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("inter".into(), egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf")));
    fonts.font_data.insert("inter-med".into(), egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Medium.ttf")));
    fonts.font_data.insert("inter-semi".into(), egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")));

    // иконки: сначала Windows 11 Segoe Fluent Icons, затем фолбэк на symbols / Win10 mdl2
    let dir = format!("{}/Fonts", std::env::var("WINDIR").unwrap_or_else(|_| "C:/Windows".into()));
    let mut have = std::collections::HashSet::new();
    for (name, file) in [
        ("fluent", "SegoeIcons.ttf"),
        ("symbols", "seguisym.ttf"),
        ("icons", "segmdl2.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(format!("{dir}/{file}")) {
            fonts.font_data.insert(name.to_string(), egui::FontData::from_owned(bytes));
            have.insert(name);
        }
    }
    let fallback: Vec<String> = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    let chain = |first: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = first.iter().map(|s| (*s).to_string()).collect();
        v.extend(["fluent", "icons", "symbols"].iter().filter(|n| have.contains(*n)).map(|n| (*n).to_string()));
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(egui::FontFamily::Proportional, chain(&["inter"]));
    fonts.families.insert(egui::FontFamily::Name("semi".into()), chain(&["inter-semi", "inter-med", "inter"]));
    fonts.families.insert(egui::FontFamily::Name("light".into()), chain(&["inter-med", "inter-semi", "inter"]));
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::TRANSPARENT;
    // Непрозрачный тёмный фон для всплывающих подсказок и меню — иначе текст подсказки накладывается на карточки под ним
    v.window_fill = rgba(16, 17, 22, 246);
    v.window_stroke = Stroke::new(1.0_f32, rgba(255, 255, 255, 30));
    v.window_rounding = Rounding::same(10.0);
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow::NONE;
    v.override_text_color = Some(fg());
    v.extreme_bg_color = tint(14);
    v.selection.bg_fill = tint(46);
    v.selection.stroke = Stroke::new(1.0_f32, fg());
    for (w, alpha) in [
        (&mut v.widgets.inactive, 18),
        (&mut v.widgets.hovered, 40),
        (&mut v.widgets.active, 60),
        (&mut v.widgets.open, 40),
    ] {
        w.weak_bg_fill = tint(alpha);
        w.bg_fill = tint(alpha);
        w.bg_stroke = Stroke::NONE;
        w.rounding = Rounding::same(9.0);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.interaction.selectable_labels = false;
        s.animation_time = 0.12;
        // единая шкала размеров: основной текст 14, подписи 12, заголовки 17
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Button, semi(13.5));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Heading, semi(17.0));
    });
}

fn main() -> eframe::Result<()> {
    let test = test_mode();
    // «Ostrovok.exe --install»: установить и запустить установленную копию без окна настроек
    if std::env::args().any(|a| a == "--install") {
        match install::install() {
            Ok(new) => {
                println!("установлено: {}", new.display());
                if !test {
                    let _ = std::process::Command::new(&new).spawn();
                }
            }
            Err(e) => eprintln!("{e}"),
        }
        return Ok(());
    }
    let updated = std::env::args().any(|a| a == "--updated");
    if !test && !(if updated { sys::wait_single_instance() } else { sys::single_instance() }) {
        return Ok(());
    }
    // мы — единственная копия, значит новая версия сейчас не работает. Если она не прошла испытание
    // (упала в первые секунды), возвращаем прежнюю и запускаем её; та подождёт, пока эта копия выйдет.
    // OSTROVOK_TEST_ROLLBACK — только для проверки отката проверочной копией во временной папке
    let rollback_on = !test || std::env::var_os("OSTROVOK_TEST_ROLLBACK").is_some();
    if rollback_on && !updated && update::rollback_if_failed() {
        return Ok(());
    }
    let test_x = std::env::var("OSTROVOK_TEST_X").ok().and_then(|v| v.parse::<f32>().ok());
    let x = if let Some(tx) = test_x { tx } else if test { -6000.0 } else { ((sys::screen_width() as f32 - WIN_W) / 2.0).max(0.0) };
    // Если сейчас идёт полноэкранная игра, окно создаётся сразу за пределами экрана: окно «поверх всех»,
    // появившееся над игрой хоть на кадр, сворачивает её. На место остров встанет сам, когда игра уйдёт.
    let start_at = if !test && sys::fullscreen_app_active() { [-9000.0, 0.0] } else { [x + WIN_W / 2.0 - 90.0, TOP - 2.0] };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(if test { "Островок (тест)" } else { "Островок" })
        .with_inner_size([180.0, PILL_H + 4.0])
        .with_position(start_at)
        .with_decorations(false)
        .with_transparent(true)
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(false);
    if !test || test_x.is_some() {
        viewport = viewport.with_always_on_top();
    }
    // без вертикальной синхронизации: частоту кадров остров задаёт сам (request_repaint_after),
    // а драйвер, ожидая синхронизацию, крутил процессор вхолостую. Окно составляет DWM — разрывов нет.
    // multisampling: 0 — MSAA-буфер на AMD/Intel ломает прозрачные WGL-форматы пикселей.
    let options = eframe::NativeOptions { viewport, vsync: false, multisampling: 0, depth_buffer: 0, stencil_buffer: 0, ..Default::default() };
    eframe::run_native("Островок", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// Быстрые преобразования текста на странице «Буфер».
#[derive(Clone, Copy, PartialEq, Debug)]
enum ClipTx {
    Upper,
    Lower,
    OneLine,
    Translit,
    Layout,
}

impl ClipTx {
    const ALL: [(ClipTx, &'static str, &'static str); 5] = [
        (ClipTx::Upper, "ВЕРХНИЙ", "Все буквы заглавные"),
        (ClipTx::Lower, "нижний", "Все буквы строчные"),
        (ClipTx::OneLine, "Одной строкой", "Убрать переносы и лишние пробелы"),
        (ClipTx::Translit, "Транслит", "Русские буквы латиницей: Щука → Shchuka"),
        (ClipTx::Layout, "Раскладка", "Набрано не в той раскладке: ghbdtn → привет"),
    ];
}

/// Размер миниатюры картинки из буфера (длинная сторона 256). Пустая картинка 0×N
/// из чужой программы раньше роняла панель делением на ноль.
fn clip_thumb_size(w: usize, h: usize) -> Option<(u32, u32)> {
    if w == 0 || h == 0 || w > u32::MAX as usize || h > u32::MAX as usize {
        return None;
    }
    let m = w.max(h) as u64;
    Some(((256 * w as u64 / m).max(1) as u32, (256 * h as u64 / m).max(1) as u32))
}

#[cfg(test)]
mod clip_thumb_tests {
    #[test]
    fn empty_image_does_not_panic() {
        assert_eq!(super::clip_thumb_size(0, 0), None);
        assert_eq!(super::clip_thumb_size(0, 10), None);
        assert_eq!(super::clip_thumb_size(1000, 500), Some((256, 128)));
        assert_eq!(super::clip_thumb_size(1, 100000), Some((1, 256)));
    }
}

fn clip_transform(tx: ClipTx, text: &str) -> String {
    match tx {
        ClipTx::Upper => text.to_uppercase(),
        ClipTx::Lower => text.to_lowercase(),
        ClipTx::OneLine => text.split_whitespace().collect::<Vec<_>>().join(" "),
        ClipTx::Translit => translit(text),
        ClipTx::Layout => fix_layout(text),
    }
}

fn translit(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in cs.iter().enumerate() {
        let low = c.to_lowercase().next().unwrap_or(c);
        let lat = match low {
            'а' => "a", 'б' => "b", 'в' => "v", 'г' => "g", 'д' => "d", 'е' => "e", 'ё' => "yo", 'ж' => "zh", 'з' => "z", 'и' => "i", 'й' => "y",
            'к' => "k", 'л' => "l", 'м' => "m", 'н' => "n", 'о' => "o", 'п' => "p", 'р' => "r", 'с' => "s", 'т' => "t", 'у' => "u", 'ф' => "f",
            'х' => "kh", 'ц' => "ts", 'ч' => "ch", 'ш' => "sh", 'щ' => "shch", 'ъ' | 'ь' => "", 'ы' => "y", 'э' => "e", 'ю' => "yu", 'я' => "ya",
            _ => {
                out.push(c);
                continue;
            }
        };
        if c == low {
            out.push_str(lat);
            continue;
        }
        // заглавная: всё слово заглавными (ЖУК → ZHUK) или только первая буква (Щука → Shchuka)
        let next_up = cs.get(i + 1).is_some_and(|n| n.is_uppercase());
        let next_letter = cs.get(i + 1).is_some_and(|n| n.is_alphabetic());
        let prev_up = i > 0 && cs[i - 1].is_uppercase();
        if next_up || (!next_letter && prev_up) {
            out.push_str(&lat.to_uppercase());
        } else {
            let mut l = lat.chars();
            if let Some(f) = l.next() {
                out.extend(f.to_uppercase());
                out.push_str(l.as_str());
            }
        }
    }
    out
}

/// Текст, набранный не в той раскладке: латиницу в кириллицу или наоборот.
/// Только одна азбука — переводим всё; смешанный текст («привет ghbdtn») — направление по каждому слову:
/// латинские слова переводятся в кириллицу, русские остаются.
fn fix_layout(text: &str) -> String {
    let latin = text.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let cyr = text.chars().filter(|&c| is_ru_letter(c)).count();
    let mixed = latin > 0 && cyr > 0;
    let cs: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_whitespace() {
            out.push(cs[i]);
            i += 1;
            continue;
        }
        let end = (i..cs.len()).find(|&j| cs[j].is_whitespace()).unwrap_or(cs.len());
        let word = &cs[i..end];
        let w_latin = word.iter().filter(|c| c.is_ascii_alphabetic()).count();
        let w_cyr = word.iter().filter(|&&c| is_ru_letter(c)).count();
        let to_ru = if mixed { w_latin > 0 && w_latin >= w_cyr } else { latin >= cyr };
        let keep = mixed && !to_ru; // русское слово в смешанном тексте не трогаем
        let src = |c: char| if to_ru { c.is_ascii_alphabetic() } else { is_ru_letter(c) };
        for (k, &c) in word.iter().enumerate() {
            let t = if keep { None } else { map_key(c, to_ru) };
            let Some(t) = t else {
                out.push(c);
                continue;
            };
            // знаки препинания меняем только внутри слова: «j,tl» → «обед», а запятая в «ghbdtn, vbh»
            // и точка в «enhj.» остаются; [ ] ; ' ` и их Shift-версии — буквы (х ъ ж э ё), их меняем и в конце слова
            if !src(c) {
                let next = word.get(k + 1).is_some_and(|&n| src(n));
                let prev = k > 0 && src(word[k - 1]);
                if !(next || (to_ru && prev && "[];'`{}:\"~".contains(c))) {
                    out.push(c);
                    continue;
                }
            }
            out.push(t);
        }
        i = end;
    }
    out
}


/// Рамка, протянутая мышью от a до b по миниатюре img, в координатах снимка size: [x0, y0, x1, y1), x1/y1 не включительно.
/// Выход за край обрезается; рамка меньше двух точек миниатюры (просто щелчок) не считается.
fn view_to_image(a: Pos2, b: Pos2, img: Rect, size: (usize, usize)) -> Option<[u32; 4]> {
    let (a, b) = (img.clamp(a), img.clamp(b));
    let r = Rect::from_two_pos(a, b);
    if r.width() < 2.0 || r.height() < 2.0 || img.width() <= 0.0 || img.height() <= 0.0 {
        return None;
    }
    let sx = |x: f32| (((x - img.left()) / img.width()) * size.0 as f32).round().clamp(0.0, size.0 as f32) as u32;
    let sy = |y: f32| (((y - img.top()) / img.height()) * size.1 as f32).round().clamp(0.0, size.1 as f32) as u32;
    Some([sx(r.left()), sy(r.top()), sx(r.right()), sy(r.bottom())])
}

/// PNG без обрезков: пишем во временный файл рядом и только целый переименовываем в итоговый.
/// Не вышло (диск полон, нет прав) — временный файл убираем.
fn save_png_atomic(out: &std::path::Path, px: &[u8], w: usize, h: usize) -> Result<(), String> {
    let (Ok(w32), Ok(h32)) = (u32::try_from(w), u32::try_from(h)) else { return Err("слишком большой снимок".into()) };
    if w == 0 || h == 0 || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(px.len()) {
        return Err("неверный размер снимка".into());
    }
    let tmp = out.with_extension(format!("{}.tmp", std::process::id()));
    let res = image::save_buffer_with_format(&tmp, px, w32, h32, image::ExtendedColorType::Rgba8, image::ImageFormat::Png)
        .map_err(|e| e.to_string())
        .and_then(|_| std::fs::rename(&tmp, out).map_err(|e| e.to_string()));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Куда сохранить размеченную копию снимка: «<имя> (разметка).png» рядом, при занятом — «(разметка 2)» и т.д.
fn marked_path(path: &str, exists: impl Fn(&std::path::Path) -> bool) -> std::path::PathBuf {
    let p = std::path::Path::new(path);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Снимок".into());
    let dir = p.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    (1..1000)
        .map(|n| dir.join(if n == 1 { format!("{stem} (разметка).png") } else { format!("{stem} (разметка {n}).png") }))
        .find(|c| !exists(c))
        .unwrap_or_else(|| dir.join(format!("{stem} (разметка {}).png", chrono::Local::now().timestamp())))
}

/// Рисует прямоугольную рамку толщиной t прямо в RGBA-снимке w×h; всё за краем пропускается.
fn draw_frame_rgba(px: &mut [u8], w: usize, h: usize, r: [u32; 4], t: usize, color: [u8; 3]) {
    // рамку могли получить перевёрнутой или за краями — упорядочиваем и обрезаем по снимку
    let (x0, x1) = ((r[0].min(r[2]) as usize).min(w), (r[0].max(r[2]) as usize).min(w));
    let (y0, y1) = ((r[1].min(r[3]) as usize).min(h), (r[1].max(r[3]) as usize).min(h));
    if px.len() < w.saturating_mul(h).saturating_mul(4) {
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let edge = x < x0 + t || x >= x1.saturating_sub(t) || y < y0 + t || y >= y1.saturating_sub(t);
            let i = (y * w + x) * 4;
            if edge && i + 4 <= px.len() {
                px[i..i + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
            }
        }
    }
}

#[cfg(test)]
mod shot_mark_tests {
    use super::*;

    #[test]
    fn view_to_image_scales_and_clamps() {
        // миниатюра 100×50 в точке (10,20) показывает снимок 1000×500
        let img = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 50.0));
        assert_eq!(view_to_image(pos2(20.0, 30.0), pos2(60.0, 45.0), img, (1000, 500)), Some([100, 100, 500, 250]));
        // протянули справа налево и за край — упорядочиваем и обрезаем
        assert_eq!(view_to_image(pos2(200.0, 90.0), pos2(60.0, 0.0), img, (1000, 500)), Some([500, 0, 1000, 500]));
        assert_eq!(view_to_image(pos2(20.0, 30.0), pos2(20.5, 30.2), img, (1000, 500)), None, "просто щелчок — не рамка");
        assert_eq!(view_to_image(pos2(0.0, 0.0), pos2(5.0, 5.0), img, (1000, 500)), None, "целиком мимо снимка");
    }

    #[test]
    fn frame_inverted_outside_and_empty() {
        let (w, h) = (10, 8);
        let count = |px: &[u8]| px.chunks(4).filter(|c| c[0] == 255).count();
        // перевёрнутая рамка рисуется так же, как прямая
        let mut a = vec![0u8; w * h * 4];
        let mut b = a.clone();
        draw_frame_rgba(&mut a, w, h, [1, 1, 6, 5], 1, [255, 0, 0]);
        draw_frame_rgba(&mut b, w, h, [6, 5, 1, 1], 1, [255, 0, 0]);
        assert_eq!(a, b);
        assert_eq!(count(&a), 14);
        // целиком за краями и нулевая — ничего, без паники
        let mut c = vec![0u8; w * h * 4];
        draw_frame_rgba(&mut c, w, h, [50, 50, 4000000000, 4000000000], 3, [255, 0, 0]);
        draw_frame_rgba(&mut c, w, h, [3, 3, 3, 3], 3, [255, 0, 0]);
        assert_eq!(count(&c), 0);
        // буфер короче заявленного размера — тоже без паники
        let mut d = vec![0u8; 10];
        draw_frame_rgba(&mut d, w, h, [0, 0, 10, 8], 2, [255, 0, 0]);
    }

    #[test]
    fn png_saved_whole_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("ostrovok-png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("a (разметка).png");
        save_png_atomic(&out, &[255u8; 2 * 2 * 4], 2, 2).unwrap();
        assert_eq!(image::open(&out).unwrap().width(), 2);
        assert!(save_png_atomic(&dir.join("b.png"), &[0u8; 3], 2, 2).is_err());
        assert!(save_png_atomic(&dir.join("c.png"), &[], 0, 0).is_err());
        let bad = dir.join("нет такой папки").join("d.png");
        assert!(save_png_atomic(&bad, &[0u8; 16], 2, 2).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "временных файлов не осталось");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn marked_copy_name() {
        let none = |_: &std::path::Path| false;
        assert_eq!(marked_path(r"C:\P\Снимок 1.png", none), std::path::PathBuf::from(r"C:\P\Снимок 1 (разметка).png"));
        let taken = |p: &std::path::Path| {
            let s = p.to_string_lossy();
            s.ends_with("(разметка).png") || s.ends_with("(разметка 2).png")
        };
        assert_eq!(marked_path(r"C:\P\a.png", taken), std::path::PathBuf::from(r"C:\P\a (разметка 3).png"));
        assert_eq!(marked_path(r"C:\P\b", none), std::path::PathBuf::from(r"C:\P\b (разметка).png"), "без расширения — png");
    }

    #[test]
    fn frame_drawn_only_on_border() {
        let (w, h) = (10usize, 8usize);
        let mut px = vec![0u8; w * h * 4];
        draw_frame_rgba(&mut px, w, h, [2, 2, 8, 6], 1, [255, 0, 0]);
        let at = |px: &[u8], x: usize, y: usize| px[(y * w + x) * 4..(y * w + x) * 4 + 4].to_vec();
        assert_eq!(at(&px, 2, 2), [255, 0, 0, 255]);
        assert_eq!(at(&px, 7, 5), [255, 0, 0, 255]);
        assert_eq!(at(&px, 5, 2), [255, 0, 0, 255]);
        assert_eq!(at(&px, 4, 4), [0, 0, 0, 0], "внутри пусто");
        assert_eq!(at(&px, 9, 7), [0, 0, 0, 0], "снаружи не тронуто");
        // толщина больше рамки и выход за край не роняют программу
        draw_frame_rgba(&mut px, w, h, [0, 0, 99, 99], 50, [0, 255, 0]);
        assert_eq!(at(&px, 9, 7), [0, 255, 0, 255]);
    }
}

#[cfg(test)]
mod recent_tests {
    use super::*;

    #[test]
    fn push_dedup_cap() {
        let mut r = Vec::new();
        for q in ["таймер 5", "notepad", "100 usd в рублях", "время токио", "до нового года", "калькулятор"] {
            push_recent(&mut r, q);
        }
        assert_eq!(r, vec!["калькулятор", "до нового года", "время токио", "100 usd в рублях", "notepad"]);
        push_recent(&mut r, "  Время Токио ");
        assert_eq!(r[0], "Время Токио", "повтор поднимается наверх, без дубля");
        assert_eq!(r.len(), 5);
        push_recent(&mut r, "   ");
        push_recent(&mut r, &"я".repeat(61));
        assert_eq!(r[0], "Время Токио", "пустое и слишком длинное не сохраняем");
    }

    #[test]
    fn what_is_remembered() {
        assert!(recent_worthy(&Action::Launch("C:\\x.exe".into())));
        assert!(recent_worthy(&Action::Url("https://ya.ru".into())));
        assert!(recent_worthy(&Action::Copy("42".into())));
    }
}

#[cfg(test)]
mod inbox_filter_tests {
    use super::*;

    fn it(app: &str, c: u8) -> InboxItem {
        InboxItem { app: app.into(), title: "t".into(), body: String::new(), color: [c, 0, 0], at: chrono::Local::now() }
    }

    #[test]
    fn apps_counted_in_order_of_first_message() {
        let list = [it("Telegram", 1), it("Discord", 2), it("Telegram", 1), it("WhatsApp", 3)];
        assert_eq!(inbox_apps(&list), vec![("Telegram".to_string(), 2, [1, 0, 0]), ("Discord".to_string(), 1, [2, 0, 0]), ("WhatsApp".to_string(), 1, [3, 0, 0])]);
        assert!(inbox_apps(&[]).is_empty());
    }

    #[test]
    fn visible_by_filter() {
        let list = [it("Telegram", 1), it("Discord", 2), it("Telegram", 1)];
        assert_eq!(inbox_visible(&list, None), vec![0, 1, 2]);
        assert_eq!(inbox_visible(&list, Some("Telegram")), vec![0, 2]);
        assert_eq!(inbox_visible(&list, Some("Discord")), vec![1]);
        assert!(inbox_visible(&list, Some("Slack")).is_empty());
    }
}


#[cfg(test)]
mod clip_transform_tests {
    use super::*;

    #[test]
    fn case_and_one_line() {
        assert_eq!(clip_transform(ClipTx::Upper, "Привет, world"), "ПРИВЕТ, WORLD");
        assert_eq!(clip_transform(ClipTx::Lower, "ПРИВЕТ, World"), "привет, world");
        assert_eq!(clip_transform(ClipTx::OneLine, "  первая\r\nвторая\n\n\tтретья  "), "первая вторая третья");
        assert_eq!(clip_transform(ClipTx::OneLine, ""), "");
    }

    #[test]
    fn translit_keeps_case_and_other_chars() {
        assert_eq!(clip_transform(ClipTx::Translit, "Щука ёж, Юля!"), "Shchuka yozh, Yulya!");
        assert_eq!(clip_transform(ClipTx::Translit, "объём 5 GB"), "obyom 5 GB");
        assert_eq!(clip_transform(ClipTx::Translit, "ЖУК"), "ZHUK");
    }

    #[test]
    fn layout_both_ways() {
        assert_eq!(clip_transform(ClipTx::Layout, "ghbdtn, vbh!"), "привет, мир!");
        assert_eq!(clip_transform(ClipTx::Layout, "Ghbdtn"), "Привет");
        assert_eq!(clip_transform(ClipTx::Layout, "руддщ цщкдв"), "hello world");
        assert_eq!(clip_transform(ClipTx::Layout, "123 - !"), "123 - !");
    }
}

#[cfg(test)]
mod cache_lock_tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn qr_kind_case_insensitive_and_safe() {
        assert_eq!(qr_kind("HTTPS://A.RU"), "Ссылка");
        assert_eq!(qr_kind("Http://x"), "Ссылка");
        assert_eq!(qr_kind("httpsx"), "Текст");
        assert_eq!(qr_kind("приветмир"), "Текст");
        assert_eq!(qr_kind("пр"), "Текст");
        assert_eq!(qr_kind(""), "Текст");
    }

    #[test]
    fn lock_reads_poisoned_mutex() {
        let m = Arc::new(Mutex::new(5));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let _g = m2.lock().unwrap();
            panic!("отравляем");
        })
        .join();
        assert!(m.is_poisoned());
        assert_eq!(*lock(&m), 5);
    }

    #[test]
    fn icon_keys_drop_only_over_limit() {
        let keys: Vec<String> = vec!["a".into(), "b".into(), "c".into()];
        let keep: HashSet<&str> = ["a"].into_iter().collect();
        assert!(icon_keys_to_drop(keys.iter().map(|s| s.as_str()), &keep, 3).is_empty());
        let mut d = icon_keys_to_drop(keys.iter().map(|s| s.as_str()), &keep, 2);
        d.sort();
        assert_eq!(d, vec!["b".to_string(), "c".to_string()]);
    }
}

#[cfg(test)]
mod bg_tests {
    use super::*;

    #[test]
    fn icon_tex_name_uses_path() {
        assert_eq!(icon_tex_name(r"C:\a.exe"), r"icon-C:\a.exe");
    }

    #[test]
    fn should_request_rules() {
        let now = Instant::now();
        assert!(worker_allowed(0, false));
        assert!(!worker_allowed(0, true));
        assert!(!worker_allowed(ICON_MAX_ABANDONED, false));
        assert!(should_request("a", false, false, None, now));
        assert!(!should_request("", false, false, None, now));
        assert!(!should_request("a", true, false, None, now));
        assert!(!should_request("a", false, true, None, now));
        assert!(!should_request("a", false, false, Some(now), now));
        assert!(!should_request("a", false, false, Some(now), now + ICON_RETRY - Duration::from_secs(1)));
        assert!(should_request("a", false, false, Some(now), now + ICON_RETRY));
    }

    #[test]
    fn icon_limit_local_and_remote() {
        assert_eq!(icon_limit(false), ICON_STALL_LOCAL);
        assert_eq!(icon_limit(true), ICON_STALL_REMOTE);
        assert_eq!(ICON_STALL_LOCAL, Duration::from_secs(5));
        assert_eq!(ICON_STALL_REMOTE, Duration::from_secs(15));
    }

    #[test]
    fn clip_busy_retry_backs_off() {
        assert_eq!(clip_busy_retry(Duration::ZERO), Duration::from_millis(100));
        assert_eq!(clip_busy_retry(Duration::from_millis(1999)), Duration::from_millis(100));
        assert_eq!(clip_busy_retry(Duration::from_secs(2)), Duration::from_secs(1));
        assert_eq!(clip_busy_retry(Duration::from_secs(3600)), Duration::from_secs(1));
    }

    #[test]
    fn icon_overdue_rules() {
        let t = Instant::now();
        let lim = Duration::from_secs(5);
        assert!(!icon_overdue(t, t + Duration::from_millis(4900), lim));
        assert!(icon_overdue(t, t + lim, lim));
        assert!(!icon_overdue(t + Duration::from_secs(1), t, lim), "часы назад — не просрочка");
        assert!(!icon_overdue(t, t + Duration::from_secs(14), ICON_STALL_REMOTE));
        assert_eq!(icon_limit(icon_initial_remote(false, true, None)), ICON_STALL_REMOTE);
    }

    #[test]
    fn icon_initial_remote_rules() {
        for k in [None, Some(false), Some(true)] {
            assert!(icon_initial_remote(true, false, k), "UNC всегда сетевой");
            assert!(icon_initial_remote(true, true, k));
            assert!(!icon_initial_remote(false, false, k), "ни буквы, ни UNC — локальный");
        }
        assert!(icon_initial_remote(false, true, None), "тип диска неизвестен — сетевой");
        assert!(icon_initial_remote(false, true, Some(true)));
        assert!(!icon_initial_remote(false, true, Some(false)));
    }

    #[test]
    fn icon_reset_penalizes_only_hung() {
        assert!(icon_reset_penalizes(true));
        assert!(!icon_reset_penalizes(false));
    }

    #[test]
    fn icon_ban_and_retry() {
        assert!(!icon_should_ban(0));
        assert!(!icon_should_ban(1));
        assert!(icon_should_ban(2));
        assert!(icon_should_ban(255));
        assert_eq!(icon_retry_after(1), Duration::from_secs(60));
        assert_eq!(icon_retry_after(2), Duration::from_secs(300));
        assert_eq!(icon_retry_after(9), Duration::from_secs(300));
    }

    #[test]
    fn mixer_push_throttle() {
        let t = Instant::now();
        assert!(should_push(None, t, false));
        assert!(!should_push(Some(t), t + Duration::from_millis(39), false));
        assert!(should_push(Some(t), t + Duration::from_millis(40), false));
        assert!(should_push(Some(t), t + Duration::from_millis(1), true), "отпускание шлёт последнее значение");
        assert!(!should_push(Some(t + Duration::from_secs(1)), t, false));
    }

    #[test]
    fn should_reindex_rules() {
        let now = Instant::now();
        assert!(!should_reindex(true, now, now + REINDEX_EVERY * 2));
        assert!(!should_reindex(false, now, now + REINDEX_EVERY - Duration::from_secs(1)));
        assert!(should_reindex(false, now, now + REINDEX_EVERY));
    }

    #[test]
    fn should_publish_rules() {
        assert!(should_publish(3, 3, false, false));
        assert!(!should_publish(2, 3, false, false));
        assert!(!should_publish(3, 3, true, false));
        assert!(should_publish(3, 3, true, true));
        assert!(!should_publish(2, 3, true, true));
    }
}

/// Затирает байты строки нулями перед очисткой (пароль Wi-Fi не остаётся в памяти).
fn wipe_string(s: &mut String) {
    let mut v = std::mem::take(s).into_bytes();
    for b in v.iter_mut() {
        // volatile, чтобы компилятор не выкинул запись
        unsafe { std::ptr::write_volatile(b, 0) };
    }
}

#[cfg(test)]
mod wipe_tests {
    #[test]
    fn wipe_clears() {
        let mut s = String::from("пароль123");
        super::wipe_string(&mut s);
        assert!(s.is_empty());
    }
}

/// Шаг кадра: мусор (NaN, бесконечность) — как обычный кадр 60 Гц, иначе в разумных пределах.
fn frame_dt(raw: f32) -> f32 {
    if raw.is_finite() { raw.clamp(0.001, 0.05) } else { 1.0 / 60.0 }
}

/// Период фазы волны: phase идёт в sin с множителем 1, а лицо берёт t = phase/7.5
/// с множителями, кратными 0.1, — t повторяется через 20π, фаза через 150π.
const RIPPLE_PERIOD: f32 = 150.0 * std::f32::consts::PI;
/// Период фазы капель: множители 1, 0.7, 2.6, 37 — все кратны 0.1, общий период 20π.
const DRIP_PERIOD: f32 = 20.0 * std::f32::consts::PI;

/// Держит растущую фазу в [0, period), чтобы f32 не терял точность за дни работы.
fn wrap_phase(p: f32, period: f32) -> f32 {
    if !p.is_finite() {
        return 0.0;
    }
    let w = p.rem_euclid(period);
    if w >= period { 0.0 } else { w }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    #[test]
    fn frame_dt_sane() {
        assert_eq!(frame_dt(0.0), 0.001);
        assert_eq!(frame_dt(-1.0), 0.001);
        assert_eq!(frame_dt(1e9), 0.05);
        assert_eq!(frame_dt(f32::NAN), 1.0 / 60.0);
        assert_eq!(frame_dt(f32::INFINITY), 1.0 / 60.0);
        assert_eq!(frame_dt(0.02), 0.02);
    }

    #[test]
    fn phases_wrap_without_jump() {
        for &(p, m) in &[(RIPPLE_PERIOD, [1.0f32, 1.0 / 7.5 * 2.2, 1.0 / 7.5 * 55.0]), (DRIP_PERIOD, [0.7, 2.6, 37.0])] {
            let before = p - 0.01;
            let after = wrap_phase(before + 0.02, p);
            assert!(after < 0.02 && after >= 0.0);
            for k in m {
                assert!((((before + 0.02) * k).sin() - (after * k).sin()).abs() < 2e-3, "рывок при множителе {k}");
            }
        }
        assert_eq!(wrap_phase(1.0, DRIP_PERIOD), 1.0);
        assert!(wrap_phase(f32::NAN, DRIP_PERIOD) == 0.0);
    }
}

#[cfg(test)]
mod brigade_a_tests {
    use super::*;
    #[test]
    fn fmt_num_edges() {
        assert_eq!(fmt_num(2.5), "2.5");
        assert_eq!(fmt_num(1000000.0), "1000000");
        assert_eq!(fmt_num(-0.0), "0");
        assert_eq!(fmt_num(0.0), "0");
        for v in [1e-7, -1e-7, 1e20, -3e18] {
            let s = fmt_num(v);
            assert!(s.contains('e') && s.parse::<f64>().unwrap() == v, "{v} → {s}");
        }
    }
}

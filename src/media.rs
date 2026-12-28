//! Что сейчас играет в системе (Spotify, браузер, плееры) — через системный медиасеанс Windows.
//! Опрос идёт в отдельном потоке, интерфейс только читает готовое состояние.

use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;

#[derive(Clone)]
pub struct Info {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub pos: f64,
    pub dur: f64,
    pub at: Instant,
}

#[derive(Default)]
pub struct State {
    pub info: Option<Info>,
    /// ширина, высота, RGBA
    pub thumb: Option<(usize, usize, Vec<u8>)>,
    pub thumb_gen: u64,
    /// яркий цвет обложки — для эквалайзера, прогресса и свечения
    pub accent: Option<[u8; 3]>,
}

pub enum Cmd {
    Toggle,
    Next,
    Prev,
    /// перемотать на позицию, секунды от начала
    Seek(f64),
}

/// Куда перемотать по щелчку в точке x на полосе [left, left+width] трека длиной dur секунд.
pub fn seek_secs(x: f32, left: f32, width: f32, dur: f64) -> Option<f64> {
    if width <= 0.0 || !(dur > 0.0) {
        return None;
    }
    Some(((x - left) / width).clamp(0.0, 1.0) as f64 * dur)
}

/// Секунды → единицы Windows Media (100 нс); отрицательное — в ноль.
pub fn secs_to_ticks(secs: f64) -> i64 {
    (secs.max(0.0) * 10_000_000.0).round() as i64
}

/// Сколько раз на трек пытаться получить обложку.
const MAX_THUMB_TRIES: u32 = 10;

/// Следующая пауза (с) перед повторным запросом менеджера медиасеансов: 1, 2, 4 … до 30.
fn mgr_backoff(prev: u32) -> u32 {
    if prev == 0 { 1 } else { (prev * 2).min(30) }
}

/// Позиция для показа: сразу после смены трека Windows ещё отдаёт позицию прошлого
/// (та же длительность, далеко от начала) — тогда показываем начало.
/// Не дольше 4 с после смены: иначе трек той же длины, начатый с середины, навсегда показывал бы 0.
pub fn sane_timeline(stale_dur: Option<f64>, pos: f64, dur: f64, since_switch: f64) -> f64 {
    match stale_dur {
        Some(d) if since_switch < 4.0 && (d - dur).abs() < 0.5 && pos > 5.0 => 0.0,
        _ => pos,
    }
}

/// Обрезает строку до max символов (не байт) с «…» на конце.
pub fn ellipsize_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

pub fn spawn() -> (Arc<Mutex<State>>, mpsc::Sender<Cmd>) {
    let state = Arc::new(Mutex::new(State::default()));
    let (tx, rx) = mpsc::channel::<Cmd>();
    let shared = state.clone();
    std::thread::spawn(move || {
        let mut mgr: Option<Manager> = None;
        let mut key = String::new();
        let mut have_thumb = false;
        let mut thumb_tries = 0u32;
        // нет менеджера медиасеансов — повторяем запрос всё реже (до 30 с)
        let mut mgr_wait = 0u32;
        let mut mgr_next = Instant::now();
        // длительность прошлого трека: пока Windows отдаёт его позицию для нового — показываем 0
        let mut stale_dur: Option<f64> = None;
        let mut last_dur = 0.0f64;
        let mut switched_at = Instant::now();
        loop {
            let cmd = match rx.recv_timeout(crate::quiet::poll_every(crate::quiet::Src::Media, crate::quiet::in_game())) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            if mgr.is_none() && Instant::now() >= mgr_next {
                mgr = Manager::RequestAsync().and_then(|op| op.get()).ok();
                if mgr.is_none() {
                    mgr_wait = mgr_backoff(mgr_wait);
                    mgr_next = Instant::now() + Duration::from_secs(mgr_wait as u64);
                } else {
                    mgr_wait = 0;
                }
            }
            let Some(m) = &mgr else { continue };
            let session = match m.GetCurrentSession() {
                Ok(s) => Some(s),
                Err(e) => {
                    // «нет сеанса» приходит пустой ошибкой; настоящая (перезапустился explorer, RPC отвалился)
                    // означает, что менеджер мёртв — без сброса музыка пропадала до перезапуска острова
                    if e.code().is_err() {
                        mgr = None;
                        mgr_next = Instant::now() + Duration::from_secs(2);
                    }
                    None
                }
            };

            if let (Some(c), Some(s)) = (&cmd, &session) {
                let _ = match c {
                    Cmd::Toggle => s.TryTogglePlayPauseAsync().and_then(|o| o.get()),
                    Cmd::Next => s.TrySkipNextAsync().and_then(|o| o.get()),
                    Cmd::Prev => s.TrySkipPreviousAsync().and_then(|o| o.get()),
                    // плеер может не уметь перематывать — тогда Windows просто ответит отказом
                    Cmd::Seek(secs) => s.TryChangePlaybackPositionAsync(secs_to_ticks(*secs)).and_then(|o| o.get()),
                };
                std::thread::sleep(Duration::from_millis(120));
            }

            let polled = session.as_ref().and_then(|s| poll(s).ok());
            match polled {
                None => {
                    let mut st = shared.lock().unwrap();
                    if st.info.is_some() || st.thumb.is_some() {
                        st.info = None;
                        st.thumb = None;
                        st.accent = None;
                        st.thumb_gen += 1;
                    }
                    key.clear();
                    have_thumb = false;
                }
                Some(mut info) => {
                    let new_key = format!("{}|{}", info.title, info.artist);
                    if new_key != key {
                        stale_dur = (!key.is_empty()).then_some(last_dur);
                        switched_at = Instant::now();
                        key = new_key;
                        have_thumb = false;
                        thumb_tries = 0;
                        let mut st = shared.lock().unwrap();
                        st.thumb = None;
                        st.accent = None;
                        st.thumb_gen += 1;
                    }
                    last_dur = info.dur;
                    let pos = sane_timeline(stale_dur, info.pos, info.dur, switched_at.elapsed().as_secs_f64());
                    if pos == info.pos {
                        stale_dur = None;
                    }
                    info.pos = pos;
                    shared.lock().unwrap().info = Some(info);
                    if !have_thumb && thumb_tries < MAX_THUMB_TRIES {
                        thumb_tries += 1;
                        // обложка могла прийти от прошлого трека — берём только с меткой текущего
                        if let Some((t, _, _)) = session.as_ref().and_then(|s| thumbnail(s, &key).ok()) {
                            have_thumb = true;
                            let mut st = shared.lock().unwrap();
                            st.accent = dominant(&t.2);
                            st.thumb = Some(t);
                            st.thumb_gen += 1;
                        }
                    }
                }
            }
        }
    });
    (state, tx)
}

fn poll(s: &Session) -> windows::core::Result<Info> {
    let p = s.TryGetMediaPropertiesAsync()?.get()?;
    let title = clean_title(&p.Title()?.to_string());
    if title.trim().is_empty() {
        return Err(windows::core::Error::empty());
    }
    let artist = clean_artist(&p.Artist().map(|a| a.to_string()).unwrap_or_default());
    let playing = s
        .GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .map(|st| st == Status::Playing)
        .unwrap_or(false);

    let (mut pos, mut dur) = (0.0, 0.0);
    if let Ok(tl) = s.GetTimelineProperties() {
        let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
        let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
        let mut p100 = tl.Position().map(|t| t.Duration).unwrap_or(0);
        if playing {
            if let Ok(upd) = tl.LastUpdatedTime() {
                // отсчёт Windows — от 1601 года, шаг 100 нс
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() / 100).unwrap_or(0) as i64
                    + 116_444_736_000_000_000;
                let delta = now - upd.UniversalTime;
                if upd.UniversalTime > 116_444_736_000_000_000 && delta > 0 {
                    p100 += delta;
                }
            }
        }
        if end > start {
            dur = (end - start) as f64 / 1e7;
            pos = ((p100 - start) as f64 / 1e7).clamp(0.0, dur);
        }
    }
    Ok(Info { title, artist, playing, pos, dur, at: Instant::now() })
}

type Thumb = (usize, usize, Vec<u8>);

/// Ключ трека в том же виде, что строит опрос.
fn track_key(title: &str, artist: &str) -> String {
    format!("{}|{}", clean_title(title), clean_artist(artist))
}

/// Обложка с «сырыми» заголовком и исполнителем относится к текущему треку.
fn thumb_matches(key: &str, title: &str, artist: &str) -> bool {
    !key.is_empty() && track_key(title, artist) == key
}

/// Доля прошедшего трека в 0..1; 0 при неизвестной длительности.
pub fn track_frac(pos: f64, elapsed: f64, dur: f64, playing: bool) -> f32 {
    if !(dur > 0.0) {
        return 0.0;
    }
    let at = if playing { pos + elapsed } else { pos };
    ((at.min(dur) / dur) as f32).clamp(0.0, 1.0)
}

/// Обложка вместе с заголовком и исполнителем из тех же свойств.
fn thumbnail(s: &Session, key: &str) -> Result<(Thumb, String, String), String> {
    let e = |e: windows::core::Error| e.to_string();
    let p = s.TryGetMediaPropertiesAsync().map_err(e)?.get().map_err(e)?;
    let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
    let artist = p.Artist().map(|a| a.to_string()).unwrap_or_default();
    // свойства ещё от прошлого трека — не читаем и не декодируем картинку зря
    if !thumb_matches(key, &title, &artist) {
        return Err("обложка другого трека".into());
    }
    let stream = p.Thumbnail().map_err(e)?.OpenReadAsync().map_err(e)?.get().map_err(e)?;
    let size = stream.Size().map_err(e)? as u32;
    if size == 0 || size > 8_000_000 {
        return Err("пустая обложка".into());
    }
    let reader = DataReader::CreateDataReader(&stream).map_err(e)?;
    reader.LoadAsync(size).map_err(e)?.get().map_err(e)?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).map_err(e)?;
    let img = image::load_from_memory(&buf).map_err(|e| e.to_string())?;
    let img = img.thumbnail(160, 160).to_rgba8();
    Ok(((img.width() as usize, img.height() as usize, img.into_raw()), title, artist))
}

const LYRICS_UA: &str = "Ostrovok/0.4 (https://github.com/qutlawsoasis-debug/Ostrovok)";

fn parse_lrc_stamp(stamp: &str) -> Option<f64> {
    let s = stamp.trim();
    let (mm, ss) = s.split_once(':')?;
    let mm = mm.trim().parse::<f64>().ok()?;
    let ss = ss.trim().replace(',', ".").parse::<f64>().ok()?;
    if !mm.is_finite() || !ss.is_finite() || mm < 0.0 || ss < 0.0 {
        return None;
    }
    Some(mm * 60.0 + ss)
}

/// Убирает встроенные пословные метки формата `<00:12.34>` (enhanced LRC).
fn strip_inline_stamps(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find('>') {
            let inside = &after[..close];
            if parse_lrc_stamp(inside).is_some() {
                rest = &after[close + 1..];
                continue;
            }
        }
        out.push('<');
        rest = after;
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Разбирает LRC: учитывает `[offset:мс]`, несколько меток на одной строке
/// (`[00:12.00][01:02.00] текст`) и убирает `<мм:сс.сс>` из текста.
pub fn parse_lrc(synced: &str) -> Vec<(f64, String)> {
    let mut offset_ms = 0.0f64;
    let mut out: Vec<(f64, String)> = Vec::new();
    for line in synced.lines() {
        let mut rest = line.trim();
        let mut stamps: Vec<f64> = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some((tag, tail)) = after_open.split_once(']') else { break };
            if let Some(t) = parse_lrc_stamp(tag) {
                stamps.push(t);
                rest = tail.trim_start();
                continue;
            }
            if let Some((k, v)) = tag.split_once(':') {
                if k.trim().eq_ignore_ascii_case("offset") {
                    if let Ok(ms) = v.trim().parse::<f64>() {
                        offset_ms = ms;
                    }
                    rest = "";
                    break;
                }
            }
            break;
        }
        if stamps.is_empty() {
            continue;
        }
        let text = strip_inline_stamps(rest);
        if text.is_empty() {
            continue;
        }
        for t in stamps {
            out.push((t, text.clone()));
        }
    }
    let shift = offset_ms / 1000.0;
    if shift.abs() > 0.001 {
        for item in &mut out {
            item.0 = (item.0 - shift).max(0.0);
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Убирает из названия клиповые и сервисные пометки в скобках (`(Official Video)`, `[Lyrics]` и т. п.).
fn strip_title_noise(raw: &str) -> String {
    const NOISE: [&str; 16] = [
        "official video",
        "official music video",
        "official audio",
        "official lyric video",
        "lyric video",
        "lyrics",
        "audio",
        "music video",
        "visualizer",
        "клип",
        "премьера клипа",
        "премьера",
        "текст песни",
        "текст",
        "hd",
        "4k",
    ];
    let mut s = raw.trim().to_string();
    loop {
        let before = s.clone();
        for (open, close) in [('(', ')'), ('[', ']')] {
            if let Some(start) = s.rfind(open) {
                if s[start..].ends_with(close) {
                    let inner = s[start + open.len_utf8()..s.len() - close.len_utf8()].trim().to_lowercase();
                    if NOISE.iter().any(|n| inner == *n) {
                        s = s[..start].trim_end().to_string();
                    }
                }
            }
        }
        if s == before {
            break;
        }
    }
    s
}

/// Если заголовок записан как `Исполнитель - Трек`, разделяет его на пару.
fn split_artist_title(title: &str) -> Option<(String, String)> {
    for sep in [" - ", " — ", " – ", " | "] {
        if let Some((a, b)) = title.split_once(sep) {
            let a = a.trim();
            let b = b.trim();
            if !a.is_empty() && !b.is_empty() {
                return Some((a.to_string(), b.to_string()));
            }
        }
    }
    None
}

/// Собирает пары `(артист, трек)` для поиска: сначала точная, потом из заголовка вида `Artist - Track`.
fn lyrics_candidates(artist: &str, title: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push_uniq = |a: &str, t: &str| {
        let (a, t) = (a.trim(), t.trim());
        if t.is_empty() {
            return;
        }
        if !out.iter().any(|(ea, et)| ea.eq_ignore_ascii_case(a) && et.eq_ignore_ascii_case(t)) {
            out.push((a.to_string(), t.to_string()));
        }
    };
    let t_clean = strip_title_noise(title);
    push_uniq(artist, title);
    if t_clean != title {
        push_uniq(artist, &t_clean);
    }
    if let Some((left, right)) = split_artist_title(&t_clean) {
        push_uniq(&left, &right);
        push_uniq(&right, &left);
    }
    out
}

fn pick_best_synced(items: &[serde_json::Value], dur: f64, want_artist: &str, want_title: &str) -> Option<(f64, String)> {
    let wa = want_artist.trim().to_lowercase();
    let wt = want_title.trim().to_lowercase();
    let mut best: Option<(f64, String)> = None;
    for v in items {
        let Some(synced) = v["syncedLyrics"].as_str() else { continue };
        if synced.trim().is_empty() {
            continue;
        }
        let v_dur = v["duration"].as_f64().unwrap_or(0.0);
        let diff = if dur > 1.0 && v_dur > 1.0 { (v_dur - dur).abs() } else { 0.0 };
        let va = v["artistName"].as_str().unwrap_or("").trim().to_lowercase();
        let vt = v["trackName"].as_str().unwrap_or("").trim().to_lowercase();
        let match_bonus = (if !wa.is_empty() && (va == wa || va.contains(&wa) || wa.contains(&va)) { 0.6 } else { 0.0 })
            + (if !wt.is_empty() && (vt == wt || vt.contains(&wt) || wt.contains(&vt)) { 0.6 } else { 0.0 });
        let score = diff - match_bonus;
        match &best {
            Some((best_score, _)) if score >= *best_score => {}
            _ => best = Some((score, synced.to_string())),
        }
    }
    best
}

fn lrclib_get_json(url: &str) -> Option<serde_json::Value> {
    ureq::get(url)
        .timeout(Duration::from_secs(6))
        .set("user-agent", LYRICS_UA)
        .call()
        .ok()?
        .into_json()
        .ok()
}

/// Текст песни с отметками времени с lrclib.net (бесплатно, без ключа).
/// Учитывает длительность трека (чтобы не подтягивать другую версию с чужим таймингом),
/// а для роликов с каналами вида `artist = uploader`, `title = Artist - Track`
/// ищет и по разобранной паре, и свободным поиском.
pub fn fetch_lyrics(artist: &str, title: &str, dur: f64) -> Option<Vec<(f64, String)>> {
    let candidates = lyrics_candidates(artist, title);
    let dur_param = if dur > 1.0 { format!("&duration={}", dur.round() as u64) } else { String::new() };
    let mut fallback: Option<(f64, String)> = None;

    // 1. Точный запрос с длительностью. Если разница <= 3.0 с — сразу берём.
    for (a, t) in &candidates {
        if a.is_empty() {
            continue;
        }
        let url = format!(
            "https://lrclib.net/api/get?artist_name={}&track_name={}{}",
            crate::weather::encode(a),
            crate::weather::encode(t),
            dur_param
        );
        if let Some(v) = lrclib_get_json(&url) {
            if let Some(synced) = v["syncedLyrics"].as_str().filter(|s| !s.trim().is_empty()) {
                let v_dur = v["duration"].as_f64().unwrap_or(0.0);
                let diff = if dur > 1.0 && v_dur > 1.0 { (v_dur - dur).abs() } else { 0.0 };
                if diff <= 3.0 {
                    let parsed = parse_lrc(synced);
                    if !parsed.is_empty() {
                        return Some(parsed);
                    }
                }
                match &fallback {
                    Some((best_diff, _)) if diff >= *best_diff => {}
                    _ => fallback = Some((diff, synced.to_string())),
                }
            }
        }
    }

    // 2. Поиск по artist/track — выбираем синхронный текст с ближайшей длительностью.
    for (a, t) in &candidates {
        if a.is_empty() {
            continue;
        }
        let url = format!(
            "https://lrclib.net/api/search?artist_name={}&track_name={}",
            crate::weather::encode(a),
            crate::weather::encode(t)
        );
        if let Some(serde_json::Value::Array(items)) = lrclib_get_json(&url) {
            if let Some((score, synced)) = pick_best_synced(&items, dur, a, t) {
                match &fallback {
                    Some((best_diff, _)) if score >= *best_diff => {}
                    _ => fallback = Some((score, synced)),
                }
                if score <= 2.5 {
                    break;
                }
            }
        }
    }

    // 3. Свободный поиск по очищенному названию (ловит YouTube/SoundCloud, где artist — имя канала).
    if fallback.as_ref().is_none_or(|(s, _)| *s > 4.0) {
        let q = strip_title_noise(title);
        if !q.is_empty() {
            let url = format!("https://lrclib.net/api/search?q={}", crate::weather::encode(&q));
            if let Some(serde_json::Value::Array(items)) = lrclib_get_json(&url) {
                let (want_a, want_t) = split_artist_title(&q).unwrap_or_else(|| (artist.to_string(), q.clone()));
                if let Some((score, synced)) = pick_best_synced(&items, dur, &want_a, &want_t) {
                    match &fallback {
                        Some((best_diff, _)) if score >= *best_diff => {}
                        _ => fallback = Some((score, synced)),
                    }
                }
            }
        }
    }

    fallback.and_then(|(_, synced)| {
        let parsed = parse_lrc(&synced);
        (!parsed.is_empty()).then_some(parsed)
    })
}

/// Чистит название из вкладки браузера: счётчик уведомлений «(18) », хвост « - YouTube» и т. п.
pub fn clean_title(raw: &str) -> String {
    let mut t = raw.trim();
    // «(18) …», «(3)…», «• …» — счётчики и точки непрочитанного в начале
    loop {
        let before = t;
        if let Some(rest) = t.strip_prefix('(') {
            if let Some((num, after)) = rest.split_once(')') {
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit() || c == '+') {
                    t = after.trim_start();
                }
            }
        }
        t = t.trim_start_matches(['•', '●', '▶', '►']).trim_start();
        if t == before {
            break;
        }
    }
    const TAILS: [&str; 12] = [
        "YouTube Music", "YouTube", "TikTok", "SoundCloud", "Яндекс Музыка", "Яндекс.Музыка",
        "VK Музыка", "ВКонтакте", "Twitch", "Spotify", "Deezer", "Rutube",
    ];
    for _ in 0..2 {
        for tail in TAILS {
            for sep in [" - ", " — ", " – ", " | ", " · "] {
                let suffix = format!("{sep}{tail}");
                if t.len() > suffix.len() && t.ends_with(&suffix) {
                    t = t[..t.len() - suffix.len()].trim_end();
                }
            }
        }
    }
    t.to_string()
}

/// Исполнитель: YouTube отдаёт «Канал - Topic», это не часть имени.
pub fn clean_artist(raw: &str) -> String {
    raw.trim().trim_end_matches(" - Topic").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_only_for_current_track() {
        assert!(thumb_matches("Song|Band", "Song", "Band"));
        assert!(!thumb_matches("Song|Band", "Other", "Band"));
        assert!(thumb_matches("Song|Band", "(3) Song - YouTube", "Band"));
        assert!(!thumb_matches("", "Song", "Band"));
    }

    #[test]
    fn frac_bounds() {
        assert_eq!(track_frac(10.0, 0.0, 0.0, true), 0.0);
        assert_eq!(track_frac(10.0, 0.0, f64::NAN, true), 0.0);
        assert_eq!(track_frac(50.0, 0.0, 100.0, false), 0.5);
        assert_eq!(track_frac(50.0, 25.0, 100.0, true), 0.75);
        assert_eq!(track_frac(50.0, 25.0, 100.0, false), 0.5);
        assert_eq!(track_frac(90.0, 30.0, 100.0, true), 1.0);
        assert_eq!(track_frac(-5.0, 0.0, 100.0, false), 0.0);
    }

    #[test]
    fn seek_by_click() {
        // полоса от x=100 шириной 200, трек 240 с
        assert_eq!(seek_secs(100.0, 100.0, 200.0, 240.0), Some(0.0));
        assert_eq!(seek_secs(200.0, 100.0, 200.0, 240.0), Some(120.0));
        assert_eq!(seek_secs(300.0, 100.0, 200.0, 240.0), Some(240.0));
        assert_eq!(seek_secs(50.0, 100.0, 200.0, 240.0), Some(0.0), "левее полосы — начало");
        assert_eq!(seek_secs(999.0, 100.0, 200.0, 240.0), Some(240.0), "правее — конец");
        assert_eq!(seek_secs(150.0, 100.0, 200.0, 0.0), None, "длительность неизвестна");
        assert_eq!(seek_secs(150.0, 100.0, 0.0, 240.0), None);
        assert_eq!(seek_secs(150.0, 100.0, 200.0, f64::NAN), None);
    }

    #[test]
    fn ticks() {
        assert_eq!(secs_to_ticks(1.5), 15_000_000);
        assert_eq!(secs_to_ticks(0.0), 0);
        assert_eq!(secs_to_ticks(-3.0), 0);
    }

    #[test]
    fn titles() {
        assert_eq!(clean_title("(18)TikTok - Make Your Day"), "TikTok - Make Your Day");
        assert_eq!(clean_title("(3) Linkin Park - Numb - YouTube"), "Linkin Park - Numb");
        assert_eq!(clean_title("• Song — Яндекс Музыка"), "Song");
        assert_eq!(clean_title("Numb (Live)"), "Numb (Live)");
        assert_eq!(clean_title("(Intro)"), "(Intro)");
        assert_eq!(clean_title("YouTube"), "YouTube");
        assert_eq!(clean_title("(99+) Trap mix | SoundCloud"), "Trap mix");
        assert_eq!(clean_artist("Daft Punk - Topic"), "Daft Punk");
        assert_eq!(clean_title("Кино — Группа крови — Яндекс Музыка"), "Кино — Группа крови");
    }

    #[test]
    fn ellipsize() {
        assert_eq!(ellipsize_chars("Коротко", 20), "Коротко");
        assert_eq!(ellipsize_chars("Группа крови", 7), "Группа…");
        assert_eq!(ellipsize_chars("🎵🎶🎵🎶", 3), "🎵🎶…");
        assert_eq!(ellipsize_chars("abc", 3), "abc");
        assert_eq!(ellipsize_chars("abcd", 0), "");
    }

    #[test]
    fn timeline_after_switch() {
        assert_eq!(sane_timeline(Some(200.0), 120.0, 200.0, 1.0), 0.0, "старая позиция при той же длительности");
        assert_eq!(sane_timeline(Some(200.0), 3.0, 200.0, 1.0), 3.0, "уже с начала");
        assert_eq!(sane_timeline(Some(200.0), 120.0, 180.0, 1.0), 120.0, "длительность сменилась — позиция свежая");
        assert_eq!(sane_timeline(None, 120.0, 200.0, 1.0), 120.0);
    }

    #[test]
    fn backoff() {
        assert_eq!(mgr_backoff(0), 1);
        assert_eq!(mgr_backoff(1), 2);
        assert_eq!(mgr_backoff(2), 4);
        assert_eq!(mgr_backoff(16), 30);
        assert_eq!(mgr_backoff(30), 30);
    }

    #[test]
    fn lrc_parses_offset_multi_and_inline() {
        let raw = "[offset:500]\n[00:10.00][01:00.00] Chorus\n[00:02,50] <00:02.50>First <00:03.10>line\n[ar:Artist]\n";
        let out = parse_lrc(raw);
        assert_eq!(out.len(), 3);
        assert!((out[0].0 - 2.0).abs() < 1e-3);
        assert_eq!(out[0].1, "First line");
        assert!((out[1].0 - 9.5).abs() < 1e-3);
        assert_eq!(out[1].1, "Chorus");
        assert!((out[2].0 - 59.5).abs() < 1e-3);
        assert_eq!(out[2].1, "Chorus");
    }

    #[test]
    fn candidates_handle_uploader_channel() {
        let c = lyrics_candidates("everlov3d", "CUPSIZE - воздух (Official Audio)");
        assert!(c.iter().any(|(a, t)| a == "CUPSIZE" && t == "воздух"));
        assert!(c.iter().any(|(a, t)| a == "everlov3d" && t == "CUPSIZE - воздух"));
    }

    #[test]
    fn picks_closest_duration_synced() {
        let items = vec![
            serde_json::json!({"artistName": "CUPSIZE", "trackName": "воздух", "duration": 180.0, "syncedLyrics": "[00:01.00] long"}),
            serde_json::json!({"artistName": "CUPSIZE", "trackName": "воздух", "duration": 123.0, "syncedLyrics": "[00:01.00] exact"}),
            serde_json::json!({"artistName": "CUPSIZE", "trackName": "воздух", "duration": 123.0, "syncedLyrics": ""}),
        ];
        let (_, lrc) = pick_best_synced(&items, 123.0, "CUPSIZE", "воздух").unwrap();
        assert!(lrc.contains("exact"));
    }
}

/// Яркий цвет обложки: насыщенные и светлые точки весят больше (приём из Atoll, MainWindow.Liquid.cs, MIT).
fn dominant(rgba: &[u8]) -> Option<[u8; 3]> {
    let (mut r, mut g, mut b, mut total) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for px in rgba.chunks_exact(4).step_by(7) {
        let (rr, gg, bb) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let max = rr.max(gg).max(bb);
        let min = rr.min(gg).min(bb);
        let weight = 0.05 + (max - min) / 255.0 * (max / 255.0);
        r += rr * weight;
        g += gg * weight;
        b += bb * weight;
        total += weight;
    }
    if total <= 0.0 {
        return None;
    }
    let (r, g, b) = (r / total, g / total, b / total);
    let top = r.max(g).max(b);
    if top < 1.0 {
        return None;
    }
    // достаточно светлый, чтобы читаться на тёмном острове
    let boost = 235.0 / top;
    Some([(r * boost).min(255.0) as u8, (g * boost).min(255.0) as u8, (b * boost).min(255.0) as u8])
}

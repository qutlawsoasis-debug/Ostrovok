//! Настройки в %APPDATA%\Ostrovok и автозапуск.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Settings {
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub city_name: String,
    /// город выбран новой версией (или уже перепроверен по часовому поясу) — больше его не трогаем
    #[serde(default)]
    pub city_checked: bool,
    /// раздачи игр, о которых уже сказали («steam:1222140»), — плашка о каждой только раз
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free_seen: Vec<String>,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lon: Option<f64>,
    /// номер персонажа в пилюле
    #[serde(default)]
    pub character: u8,
    /// показывать текст песен (название трека уходит на lrclib.net)
    #[serde(default)]
    pub lyrics: bool,
    /// выключить караоке-строку текста песен в пилюле
    #[serde(default)]
    pub no_pill_lyrics: bool,
    /// горячие клавиши переключения конкретного устройства вывода звука (наушники / колонки)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_binds: Vec<AudioBind>,
    /// закреплённые приложения на сводке
    #[serde(default)]
    pub apps: Vec<PinnedApp>,
    /// быстрые действия на сводке, скрытые правым щелчком (в порядке скрытия)
    #[serde(default)]
    pub hidden_actions: Vec<String>,
    /// показывать на острове уведомления мессенджеров
    #[serde(default)]
    pub mirror: bool,
    /// остров виден на демонстрации и записи экрана (тогда стекло непрозрачное)
    #[serde(default)]
    pub capture_visible: bool,
    /// режим совместимости окна (чёрный фон вокруг острова на AMD/Intel): None — по видеокарте
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compat_win: Option<bool>,
    /// куда пользователь перетащил остров: по монитору, последний — первым
    #[serde(default)]
    pub spots: Vec<Spot>,
    /// выключить жидкость в пилюле (остров-колбу)
    #[serde(default)]
    pub no_flask: bool,
    /// не показывать в пилюле громкость и смену раскладки
    #[serde(default)]
    pub no_hud: bool,
    /// показывать остров и поверх полноэкранных игр и видео
    #[serde(default)]
    pub over_games: bool,
    /// «Не беспокоить»: уведомления копятся тихо, переживает перезапуск
    #[serde(default)]
    pub dnd: bool,
    /// не рисовать в пилюле дождь и снег по погоде
    #[serde(default)]
    pub no_wx: bool,
    /// плотность стекла, 1…100; 0 — не задана (тогда 84)
    #[serde(default)]
    pub clear: u8,
    /// не обновляться с GitHub самостоятельно
    #[serde(default)]
    pub no_update: bool,
    /// автозапуск выключен галочкой в настройках (по умолчанию — запускать вместе с Windows).
    #[serde(default)]
    pub no_autostart: bool,
    /// разовый переход на тему «Графит» при обновлении с 0.2.x
    #[serde(default)]
    pub graphite_v3: bool,
    /// новогоднее настроение выключено (по умолчанию в сезон оно включено)
    #[serde(default)]
    pub ny_off: bool,
    /// без снега на экране
    #[serde(default)]
    pub ny_no_snow: bool,
    /// снег только на рабочем столе, не поверх программ
    #[serde(default)]
    pub ny_desk: bool,
    /// без гирлянды над панелью задач
    #[serde(default)]
    pub ny_no_garland: bool,
    /// без снега на верхних краях окон
    #[serde(default)]
    pub ny_no_win_snow: bool,
    /// не сворачивать островок в тонкую полоску в покое
    #[serde(default)]
    pub no_slim: bool,
    /// версия, которая запускалась в прошлый раз, — чтобы сказать «обновлено»
    #[serde(default)]
    pub last_version: String,
    /// номер темы оформления (0 — Графит)
    #[serde(default)]
    pub theme: u8,
    /// свой цвет акцента [R, G, B] поверх темы
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_accent: Option<[u8; 3]>,
    /// свой цвет фона стекла [R, G, B] поверх темы
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_bg: Option<[u8; 3]>,
    /// скругление углов открытой панели (0 — стандарт 26 px, иначе 10…38)
    #[serde(default)]
    pub panel_radius: u8,
    /// яркость обводки/канта островка в % (None — стандарт 100%, иначе 0…200)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rim_pct: Option<u8>,
    /// виджет рабочего стола: часы и дата
    #[serde(default)]
    pub w_clock: bool,
    /// виджет рабочего стола: мини-плеер
    #[serde(default)]
    pub w_music: bool,
    /// виджет рабочего стола: система (CPU/RAM/диск)
    #[serde(default)]
    pub w_sys: bool,
    /// показывать виджеты поверх обычных окон
    #[serde(default)]
    pub w_on_top: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w_clock_pos: Option<[i32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w_music_pos: Option<[i32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w_sys_pos: Option<[i32; 2]>,
    /// закреплённые записи буфера обмена — переживают перезапуск
    #[serde(default)]
    pub pins: Vec<String>,
    /// «Недавнее» строки поиска: только тексты запросов, не больше пяти
    #[serde(default)]
    pub recent: Vec<String>,
}

/// Место острова на одном мониторе: ключ монитора и начало поля острова в пикселях экрана.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Spot {
    pub mon: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct PinnedApp {
    pub name: String,
    pub path: String,
}

/// Горячая клавиша для точного переключения вывода звука на выбранное устройство.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct AudioBind {
    pub id: String,
    pub name: String,
    pub mods: u32,
    pub vk: u32,
}

/// Подмена каталога данных (для тестов).
#[cfg(test)]
pub static OVERRIDE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Предупреждение о загрузке настроек — показывается один раз при старте.
pub static LOAD_WARN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Добавляет предупреждение к уже накопленным, не затирая их.
fn add_warn(msg: &str) {
    let mut w = LOAD_WARN.lock().unwrap_or_else(|e| e.into_inner());
    *w = Some(match w.take() {
        Some(old) if !old.is_empty() => format!("{old}\n{msg}"),
        _ => msg.to_string(),
    });
}

pub fn dir() -> PathBuf {
    #[cfg(test)]
    if let Some(p) = OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return p;
    }
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("Ostrovok")
}

/// Надёжная запись: сначала во временный файл, сброс на диск, затем подмена.
/// Если питание пропадёт посреди записи, останется прежний целый файл, а не обрезок.
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    // своё имя временного файла на каждую запись: два одновременных сохранения
    // не должны писать в один и тот же .tmp и подменять файл обрезком
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}.{n}.tmp", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        if let Err(e) = f.write_all(data).and_then(|_| f.sync_all()) {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    }
    // антивирус или OneDrive могут на мгновение держать файл — пробуем несколько раз
    let mut last = Ok(());
    for _ in 0..10 {
        last = std::fs::rename(&tmp, path);
        if last.is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    let _ = std::fs::remove_file(&tmp);
    last
}

/// Настройки не прочитались по непонятной причине — в этом запуске их не перезаписываем,
/// чтобы не затереть настоящие пустыми.
static NO_SAVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// settings.json.bak в этом запуске уже обновлялся (или решено не обновлять).
static BAK_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// errors.log больше этого — уходит в errors.log.old
const LOG_MAX: u64 = 1024 * 1024;
/// сколько копий испорченного файла хранить
const KEEP_COPIES: usize = 5;

/// Запись в errors.log, чтобы сбои записи не терялись молча.
pub fn log_err(text: &str) {
    use std::io::Write;
    if !test_free() {
        return;
    }
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    let log = d.join("errors.log");
    if std::fs::metadata(&log).map(|m| m.len() > LOG_MAX).unwrap_or(false) {
        let _ = std::fs::rename(&log, d.join("errors.log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log) {
        let _ = writeln!(f, "[{}] данные: {text}", unix_now());
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Копия испорченных байт файла `name` рядом (`name.bak-<время>`), без перезаписи прежних копий.
/// Хранятся последние KEEP_COPIES копий.
fn keep_corrupt_copy(name: &str, bytes: &[u8]) -> bool {
    use std::io::Write;
    if !test_free() {
        return false;
    }
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    let t = unix_now();
    // номер после уже занятых в эту секунду, чтобы новая копия всегда была «новее» оставшихся
    let first = std::fs::read_dir(&d)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| copy_index(&e.file_name().to_string_lossy(), name))
                .filter(|k| k.0 == t)
                .map(|k| k.1 + 1)
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    for i in first..first + 100 {
        let file = if i == 0 { format!("{name}.bak-{t}") } else { format!("{name}.bak-{t}-{i}") };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(d.join(file)) {
            Ok(mut f) => {
                let ok = f.write_all(bytes).and_then(|_| f.sync_all()).is_ok();
                drop(f);
                prune_copies(&d, name);
                return ok;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return false,
        }
    }
    false
}

/// Удаляет старые копии `name.bak-*`, оставляя KEEP_COPIES самых новых.
fn prune_copies(d: &std::path::Path, name: &str) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    let mut list: Vec<((u64, u64), PathBuf)> = rd
        .flatten()
        .filter_map(|e| Some((copy_index(&e.file_name().to_string_lossy(), name)?, e.path())))
        .collect();
    if list.len() <= KEEP_COPIES {
        return;
    }
    list.sort_by_key(|x| x.0);
    let extra = list.len() - KEEP_COPIES;
    for (_, p) in list.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
}

/// (время, номер) из имени копии «<name>.bak-<время>[-<номер>]».
fn copy_index(file: &str, name: &str) -> Option<(u64, u64)> {
    let tail = file.strip_prefix(name)?.strip_prefix(".bak-")?;
    let mut it = tail.splitn(2, '-');
    let t = it.next()?.parse::<u64>().ok()?;
    let i = match it.next() {
        Some(x) => x.parse::<u64>().ok()?,
        None => 0,
    };
    Some((t, i))
}

impl Settings {
    pub fn load() -> Self {
        let path = dir().join("settings.json");
        let mut bytes = None;
        for _ in 0..5 {
            match std::fs::read(&path) {
                Ok(b) => {
                    bytes = Some(b);
                    break;
                }
                // файла нет — первый запуск, это нормально
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
                // файл занят (антивирус, индексатор) — подождать и повторить
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(150)),
            }
        }
        let Some(bytes) = bytes else {
            NO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
            log_err("settings.json не читается — сохранение в этом запуске отключено");
            add_warn("Настройки не удалось прочитать — изменения в этом запуске не запишутся");
            return Self::default();
        };
        if let Ok(s) = serde_json::from_slice(&bytes) {
            return s;
        }
        // файл испорчен — копию исходных байт откладываем в сторону, а не затираем
        let kept = keep_corrupt_copy("settings.json", &bytes);
        if kept {
            log_err("settings.json испорчен — копия сохранена в settings.json.bak-*");
        } else {
            NO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
            log_err("settings.json испорчен, копию сделать не удалось — сохранение отключено");
        }
        let restored = std::fs::read(dir().join("settings.json.bak"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Settings>(&b).ok());
        let msg = match (&restored, kept) {
            (Some(_), true) => "Настройки были повреждены — копия сохранена, восстановлены из резервной",
            (None, true) => "Настройки были повреждены — копия сохранена, заданы заново",
            (_, false) => "Настройки были повреждены — копию сохранить не удалось, изменения не запишутся",
        };
        add_warn(msg);
        restored.unwrap_or_default()
    }

    pub fn save(&self) {
        use std::sync::atomic::Ordering;
        // проверочный запуск не должен менять настоящие настройки
        if !test_free() || NO_SAVE.load(Ordering::Relaxed) {
            return;
        }
        let _ = std::fs::create_dir_all(dir());
        let path = dir().join("settings.json");
        // резервная копия — один раз за запуск, при первом сохранении, только если нынешний файл исправен
        if !BAK_DONE.swap(true, Ordering::Relaxed) {
            if let Ok(cur) = std::fs::read(&path) {
                if serde_json::from_slice::<Settings>(&cur).is_ok() {
                    if let Err(e) = write_atomic(&dir().join("settings.json.bak"), &cur) {
                        log_err(&format!("не удалось обновить settings.json.bak: {e}"));
                    }
                }
            }
        }
        match serde_json::to_string_pretty(self) {
            Ok(s) => {
                // снимок для записи при завершении сеанса Windows держим, только пока на диск не легло
                let snap = match write_atomic(&path, s.as_bytes()) {
                    Ok(()) => None,
                    Err(e) => {
                        log_err(&format!("не удалось записать settings.json: {e}"));
                        Some(s.into_bytes())
                    }
                };
                *SNAP_SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = snap;
            }
            Err(e) => log_err(&format!("не удалось собрать settings.json: {e}")),
        }
    }
}

fn test_free() -> bool {
    std::env::var_os("OSTROVOK_TEST").is_none()
}

#[cfg(test)]
mod tests {
    #[test]
    fn atomic_write_replaces_file() {
        let dir = std::env::temp_dir().join(format!("ostrovok-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.json");
        super::write_atomic(&path, b"first").unwrap();
        super::write_atomic(&path, "второй".as_bytes()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "второй");
        let hs: Vec<_> = (0..8).map(|i| { let p = path.clone(); std::thread::spawn(move || super::write_atomic(&p, format!("поток {i} ").repeat(5000).as_bytes()).unwrap()) }).collect();
        hs.into_iter().for_each(|h| h.join().unwrap());
        let got = std::fs::read_to_string(&path).unwrap();
        assert!((0..8).any(|i| got == format!("поток {i} ").repeat(5000)), "файл склеен из разных записей");
        let tmp = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).count();
        assert_eq!(tmp, 0, "остались временные файлы");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod data_tests {
    use super::*;

    #[test]
    fn dnd_survives_restart() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert!(!s.dnd);
        let s: Settings = serde_json::from_str(r#"{"dnd":true}"#).unwrap();
        assert!(s.dnd);
        let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(again.dnd);
    }
    use std::sync::atomic::Ordering;

    /// общий замок: каталог данных и флаги — глобальные
    pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct Tmp(PathBuf, #[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
    impl Drop for Tmp {
        fn drop(&mut self) {
            *OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = None;
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(name: &str) -> Tmp {
        let g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("ostrovok-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        *OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = Some(d.clone());
        NO_SAVE.store(false, Ordering::Relaxed);
        BAK_DONE.store(false, Ordering::Relaxed);
        *LOAD_WARN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Tmp(d, g)
    }
    #[test]
    fn snapshot_written_and_loads_back() {
        let t = tmp("snap");
        clear_snapshot();
        assert_eq!(write_snapshot(), 0, "пустой снимок ничего не пишет");
        assert!(std::fs::read_dir(&t.0).unwrap().next().is_none());
        let mut s = Settings::default();
        s.city = "Снимокград".into();
        s.save();
        assert_eq!(Settings::load().city, "Снимокград");
        no_tmp(&t.0);
        clear_snapshot();
    }

    fn baks(d: &std::path::Path) -> Vec<PathBuf> {
        std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("settings.json.bak-")).collect()
    }
    fn no_tmp(d: &std::path::Path) {
        assert!(!std::fs::read_dir(d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
    }

    #[test]
    fn settings_roundtrip() {
        let t = tmp("rt");
        let mut s = Settings::default();
        s.city = "Москва".into();
        s.pins.push("текст".into());
        s.theme = 2;
        s.save();
        BAK_DONE.store(false, Ordering::Relaxed); // «следующий запуск»
        s.save();
        let l = Settings::load();
        assert_eq!(l.city, "Москва");
        assert_eq!(l.pins, vec!["текст"]);
        assert_eq!(l.theme, 2);
        assert!(t.0.join("settings.json.bak").exists());
        no_tmp(&t.0);
    }

    #[test]
    fn legacy_settings_ignore_removed_fields() {
        let t = tmp("legacy");
        let old = r#"{"city":"Minden","theme":6,"clear":96,"todos":[{"text":"x"}],"jarvis_dir":"foo","api_key":"bar"}"#;
        std::fs::write(t.0.join("settings.json"), old).unwrap();
        let s = Settings::load();
        assert_eq!(s.city, "Minden");
        assert_eq!(s.theme, 6);
        assert_eq!(s.clear, 96);
    }

    #[test]
    fn corrupt_settings_keeps_backup() {
        let t = tmp("bad");
        let junk: &[u8] = b"{ \"city\": \xff\xfe broken";
        std::fs::write(t.0.join("settings.json"), junk).unwrap();
        let s = Settings::load();
        let b = baks(&t.0);
        assert_eq!(b.len(), 1);
        assert_eq!(std::fs::read(&b[0]).unwrap(), junk);
        let w = LOAD_WARN.lock().unwrap().clone().unwrap();
        assert!(w.starts_with("Настройки были повреждены — копия сохранена"), "{w}");
        s.save();
        s.save();
        assert_eq!(std::fs::read(&b[0]).unwrap(), junk);
        assert_eq!(baks(&t.0).len(), 1);
        // испорченный файл не попал в .bak
        assert!(!t.0.join("settings.json.bak").exists());
        no_tmp(&t.0);
    }

    #[test]
    fn corrupt_restores_from_bak() {
        let t = tmp("restore");
        let mut s = Settings::default();
        s.pins.push("важное".into());
        s.save();
        BAK_DONE.store(false, Ordering::Relaxed); // «следующий запуск»
        s.save(); // теперь .bak содержит закреплённое
        std::fs::write(t.0.join("settings.json"), b"\0\0\0").unwrap();
        let l = Settings::load();
        assert_eq!(l.pins[0], "важное");
        assert_eq!(baks(&t.0).len(), 1);
        assert!(LOAD_WARN.lock().unwrap().as_deref().unwrap().contains("восстановлены"));
    }

    #[test]
    fn corrupt_copies_limited_to_five() {
        let t = tmp("prune");
        for i in 0..8u8 {
            assert!(keep_corrupt_copy("settings.json", &[i]));
        }
        let b = baks(&t.0);
        assert_eq!(b.len(), 5);
        let mut got: Vec<u8> = b.iter().map(|p| std::fs::read(p).unwrap()[0]).collect();
        got.sort();
        assert_eq!(got, vec![3, 4, 5, 6, 7]);
    }

    #[test]
    fn big_log_rotated() {
        let t = tmp("log");
        std::fs::write(t.0.join("errors.log"), vec![b'x'; (LOG_MAX + 1) as usize]).unwrap();
        log_err("новое");
        assert_eq!(std::fs::metadata(t.0.join("errors.log.old")).unwrap().len(), LOG_MAX + 1);
        let l = std::fs::read_to_string(t.0.join("errors.log")).unwrap();
        assert!(l.contains("новое") && l.len() < 200);
    }

    #[test]
    fn bak_updated_once_per_run() {
        let t = tmp("once");
        let mut s = Settings::default();
        s.city = "a".into();
        s.save(); // файла не было — .bak нет
        assert!(!t.0.join("settings.json.bak").exists());
        s.city = "b".into();
        s.save(); // флаг уже взведён — .bak не появляется
        assert!(!t.0.join("settings.json.bak").exists());
        BAK_DONE.store(false, Ordering::Relaxed);
        s.city = "c".into();
        s.save();
        s.city = "d".into();
        s.save();
        let bak: Settings = serde_json::from_slice(&std::fs::read(t.0.join("settings.json.bak")).unwrap()).unwrap();
        assert_eq!(bak.city, "b");
    }

    #[test]
    fn warnings_accumulate() {
        let _t = tmp("warn");
        add_warn("первое");
        add_warn("второе");
        let w = LOAD_WARN.lock().unwrap().clone().unwrap();
        assert_eq!(w, "первое\nвторое");
    }

    #[test]
    fn run_value_quotes_spaces_and_cyrillic() {
        let p = std::path::Path::new(r"C:\Program Files\Островок\ostrovok.exe");
        assert_eq!(run_value(p), r#""C:\Program Files\Островок\ostrovok.exe""#);
    }
}

/// Снимок настроек для записи при завершении сеанса Windows (без участия UI).
static SNAP_SETTINGS: std::sync::Mutex<Option<Vec<u8>>> = std::sync::Mutex::new(None);

#[cfg(test)]
fn clear_snapshot() {
    *SNAP_SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Пишет снимок на диск (вызывается из WM_ENDSESSION). Возвращает число записанных файлов.
pub fn write_snapshot() -> usize {
    if !test_free() {
        return 0;
    }
    let settings = SNAP_SETTINGS.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(bytes) = settings {
        if !NO_SAVE.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = std::fs::create_dir_all(dir());
            if write_atomic(&dir().join("settings.json"), &bytes).is_ok() {
                return 1;
            }
        }
    }
    0
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "Ostrovok";

/// Значение для ключа Run: путь в кавычках.
pub fn run_value(exe: &std::path::Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Есть ли запись автозапуска. Путь не сверяем: установщик по этой отметке переносит
/// автозапуск на установленную копию, даже если запущен другой скачанный файл.
pub fn autostart_enabled() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_NAME))
        .is_ok()
}

/// Переносит автозапуск на другой файл (после установки в свою папку).
pub fn set_autostart_path(exe: &std::path::Path) {
    use winreg::{enums::*, RegKey};
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
        let _ = key.set_value(RUN_NAME, &run_value(&exe));
    }
}

/// Восстанавливает автозапуск, если его ждут (галочка не снята), а записи в реестре нет или она
/// указывает на другой файл (антивирус стёр, файл перенесли, обновление легло в другое место).
/// true — запись пришлось написать заново.
pub fn heal_autostart(wanted: bool) -> bool {
    use winreg::{enums::*, RegKey};
    if !wanted || !test_free() {
        return false;
    }
    let have = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY).and_then(|k| k.get_value::<String, _>(RUN_NAME)).ok();
    // Чужую рабочую запись не трогаем: установленная копия могла перенести автозапуск на себя, и
    // запущенный скачанный файл не должен забирать его обратно. Чиним только пропавшую запись
    // или запись на файл, которого больше нет (антивирус удалил, файл перенесли).
    if !autostart_needs_fix(have.as_deref(), |p| std::path::Path::new(p).exists()) {
        return false;
    }
    // цель — установленная копия, если она есть, иначе этот файл
    let installed = crate::install::home().map(|h| h.join("Ostrovok.exe")).filter(|p| p.exists());
    let Some(target) = installed.or_else(|| std::env::current_exe().ok()) else { return false };
    set_autostart_path(&target);
    true
}

/// Нужно ли чинить автозапуск: записи нет или файл, на который она ведёт, не существует.
pub fn autostart_needs_fix(have: Option<&str>, exists: impl Fn(&str) -> bool) -> bool {
    match have {
        None => true,
        Some(h) => {
            let path = h.trim().trim_matches('"');
            path.is_empty() || !exists(path)
        }
    }
}

#[cfg(test)]
mod heal_tests {
    #[test]
    fn heals_only_missing_or_dead_entry() {
        use super::autostart_needs_fix as f;
        let alive = |p: &str| p.ends_with("Programs\\Ostrovok\\Ostrovok.exe") || p.ends_with("Downloads\\Ostrovok.exe");
        // записи нет — чиним
        assert!(f(None, alive));
        // запись на удалённый файл — чиним
        assert!(f(Some(r#""D:\old\Ostrovok.exe""#), alive));
        // рабочая запись (в том числе на установленную копию) — не трогаем
        assert!(!f(Some(r#""C:\Users\u\AppData\Local\Programs\Ostrovok\Ostrovok.exe""#), alive));
        assert!(!f(Some(r#""C:\Users\u\Downloads\Ostrovok.exe""#), alive));
        assert!(f(Some("  "), alive));
    }
}

/// Меняется только по галочке в настройках.
pub fn set_autostart(on: bool) {
    use winreg::{enums::*, RegKey};
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) else {
        return;
    };
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let _ = key.set_value(RUN_NAME, &run_value(&exe));
        }
    } else {
        let _ = key.delete_value(RUN_NAME);
    }
}

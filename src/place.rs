//! Где стоит окно острова: пружина размера, округление к пикселям экрана, магнит и перетаскивание.
//! Только чистые функции — их легко проверять тестами.

use eframe::egui::{vec2, Rect, Vec2};

/// Порог, после которого нажатие становится перетаскиванием (в точках экрана).
pub const DRAG_START: f32 = 4.0;
/// Радиус магнита к краям и к центру экрана (в точках экрана).
pub const SNAP: f32 = 28.0;
/// Отступ от левого, правого и нижнего края экрана при прилипании.
pub const EDGE_PAD: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SnapX {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SnapY {
    Top,
    Bottom,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SnapResult {
    pub pos: [f32; 2],
    pub x: Option<SnapX>,
    pub y: Option<SnapY>,
}

impl SnapResult {
    /// Короткая подпись активной привязки для подсказки при перетаскивании.
    pub fn label(self) -> Option<&'static str> {
        match (self.y, self.x) {
            (Some(SnapY::Top), Some(SnapX::Center)) => Some("верх · центр"),
            (Some(SnapY::Top), Some(SnapX::Left)) => Some("верх · слева"),
            (Some(SnapY::Top), Some(SnapX::Right)) => Some("верх · справа"),
            (Some(SnapY::Bottom), Some(SnapX::Center)) => Some("низ · центр"),
            (Some(SnapY::Bottom), Some(SnapX::Left)) => Some("низ · слева"),
            (Some(SnapY::Bottom), Some(SnapX::Right)) => Some("низ · справа"),
            (Some(SnapY::Top), None) => Some("верх"),
            (Some(SnapY::Bottom), None) => Some("низ"),
            (None, Some(SnapX::Center)) => Some("центр"),
            (None, Some(SnapX::Left)) => Some("слева"),
            (None, Some(SnapX::Right)) => Some("справа"),
            (None, None) => None,
        }
    }
}

/// Один шаг пружины размера. Возвращает новый размер, скорость и «пришла ли к цели».
/// Около цели пружина останавливается ровно на цели, а не дрожит на долях пикселя.
pub fn spring(size: Vec2, vel: Vec2, target: Vec2, dt: f32) -> (Vec2, Vec2, bool) {
    let dt = dt.clamp(0.0, 0.02);
    let mut vel = vel + ((target - size) * 340.0 - vel * 31.0) * dt;
    let mut size = size + vel * dt;
    let settled = (target - size).length() < 0.3 && vel.length() < 4.0;
    if settled {
        size = target;
        vel = Vec2::ZERO;
    }
    (size, vel, settled)
}

/// Прямоугольник окна в пикселях экрана: x, y, ширина, высота.
/// Края округляются по отдельности, поэтому ширина не «дышит» от дробной позиции.
pub fn phys_rect(base: [f32; 2], win: Rect, ppp: f32) -> [i32; 4] {
    let l = (base[0] + win.left() * ppp).round() as i32;
    let t = (base[1] + win.top() * ppp).round() as i32;
    let r = (base[0] + win.right() * ppp).round() as i32;
    let b = (base[1] + win.bottom() * ppp).round() as i32;
    [l, t, (r - l).max(1), (b - t).max(1)]
}

/// Перешло ли нажатие в перетаскивание.
pub fn drag_started(press: [f32; 2], now: [f32; 2], ppp: f32) -> bool {
    vec2(now[0] - press[0], now[1] - press[1]).length() > DRAG_START * ppp
}

/// Начало «поля» острова (в пикселях экрана) так, чтобы его кусок `part` (в точках поля) не вылезал за монитор `mon` [l, t, r, b].
pub fn clamp_into(base: [f32; 2], part: Rect, ppp: f32, mon: [i32; 4]) -> [f32; 2] {
    let fit = |v: f32, lo: f32, hi: f32| if hi < lo { lo } else { v.clamp(lo, hi) };
    let x = fit(base[0], mon[0] as f32 - part.left() * ppp, mon[2] as f32 - part.right() * ppp);
    let y = fit(base[1], mon[1] as f32 - part.top() * ppp, mon[3] as f32 - part.bottom() * ppp);
    [x.round(), y.round()]
}

/// Живой магнит для видимой части `part` (в точках поля шириной `field_w`):
/// прилипает к центру, левому и правому краям, верху монитора и низу рабочей области (над панелью задач).
pub fn snap_live(base: [f32; 2], part: Rect, field_w: f32, ppp: f32, mon: [i32; 4], work: [i32; 4]) -> SnapResult {
    let r = SNAP * ppp;
    let pad = EDGE_PAD * ppp;
    let x_targets = [
        (SnapX::Left, mon[0] as f32 + pad - part.left() * ppp),
        (SnapX::Center, (mon[0] + mon[2]) as f32 / 2.0 - field_w * ppp / 2.0),
        (SnapX::Right, mon[2] as f32 - pad - part.right() * ppp),
    ];
    let y_targets = [
        (SnapY::Top, mon[1] as f32),
        (SnapY::Bottom, work[3] as f32 - pad - part.bottom() * ppp),
    ];
    let pick_x = x_targets
        .into_iter()
        .map(|(k, tx)| (k, tx, (base[0] - tx).abs()))
        .filter(|(_, _, d)| *d <= r)
        .min_by(|a, b| a.2.total_cmp(&b.2));
    let pick_y = y_targets
        .into_iter()
        .map(|(k, ty)| (k, ty, (base[1] - ty).abs()))
        .filter(|(_, _, d)| *d <= r)
        .min_by(|a, b| a.2.total_cmp(&b.2));
    SnapResult {
        pos: [
            pick_x.map_or(base[0], |(_, tx, _)| tx).round(),
            pick_y.map_or(base[1], |(_, ty, _)| ty).round(),
        ],
        x: pick_x.map(|(k, _, _)| k),
        y: pick_y.map(|(k, _, _)| k),
    }
}

/// Магнит к верху и центру монитора (упрощённый вариант).
pub fn snap(base: [f32; 2], field_w: f32, ppp: f32, mon: [i32; 4]) -> [f32; 2] {
    let r = SNAP * ppp;
    let center = (mon[0] + mon[2]) as f32 / 2.0 - field_w * ppp / 2.0;
    let x = if (base[0] - center).abs() <= r { center } else { base[0] };
    let y = if (base[1] - mon[1] as f32).abs() <= r { mon[1] as f32 } else { base[1] };
    [x.round(), y.round()]
}

/// Место по умолчанию: по центру сверху.
pub fn home(field_w: f32, ppp: f32, mon: [i32; 4]) -> [f32; 2] {
    [((mon[0] + mon[2]) as f32 / 2.0 - field_w * ppp / 2.0).round(), mon[1] as f32]
}

/// Прятать ли остров: активное окно `win` стоит на мониторе `win_mon`, остров — на `island_mon`.
/// Прячемся, только если это тот же монитор и окно заняло его целиком (или система говорит, что идёт игра).
pub fn hides_island(win: [i32; 4], win_mon: [i32; 4], island_mon: [i32; 4], game: bool) -> bool {
    win_mon == island_mon && (win == win_mon || game)
}

/// Ключ монитора для настроек.
pub fn mon_key(mon: [i32; 4]) -> String {
    format!("{},{},{},{}", mon[0], mon[1], mon[2], mon[3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn spring_comes_to_rest_exactly() {
        let (mut s, mut v) = (vec2(120.0, 36.0), Vec2::ZERO);
        let t = vec2(520.0, 300.0);
        let mut done = false;
        for _ in 0..400 {
            let r = spring(s, v, t, 1.0 / 60.0);
            (s, v, done) = r;
            if done {
                break;
            }
        }
        assert!(done);
        assert_eq!(s, t);
        assert_eq!(v, Vec2::ZERO);
        // и дальше стоит на месте
        assert_eq!(spring(s, v, t, 1.0 / 60.0), (t, Vec2::ZERO, true));
    }

    #[test]
    fn spring_big_dt_is_stable() {
        let r = spring(vec2(10.0, 10.0), Vec2::ZERO, vec2(500.0, 500.0), 1.0);
        assert!(r.0.x.is_finite() && r.0.x < 600.0);
    }

    #[test]
    fn phys_rect_width_stable_with_fractional_pos() {
        let win = Rect::from_min_size(pos2(10.3, 0.0), vec2(200.0, 50.0));
        let a = phys_rect([100.0, 0.0], win, 1.25);
        let b = phys_rect([100.0, 0.0], win.translate(vec2(0.2, 0.0)), 1.25);
        assert_eq!(a[2], 250);
        assert_eq!(b[2], 250);
        assert_eq!(phys_rect([0.0, 0.0], win, 1.25), phys_rect([0.0, 0.0], win, 1.25));
    }

    #[test]
    fn drag_threshold() {
        assert!(!drag_started([0.0, 0.0], [3.0, 2.0], 1.0));
        assert!(drag_started([0.0, 0.0], [5.0, 0.0], 1.0));
        assert!(!drag_started([0.0, 0.0], [5.0, 0.0], 1.5));
    }

    #[test]
    fn snap_to_top_and_center() {
        let mon = [0, 0, 1920, 1080];
        assert_eq!(snap([580.0, 15.0], 780.0, 1.0, mon), [570.0, 0.0]);
        assert_eq!(snap([300.0, 200.0], 780.0, 1.0, mon), [300.0, 200.0]);
        // второй монитор справа
        assert_eq!(snap([1920.0 + 575.0, 10.0], 780.0, 1.0, [1920, 0, 3840, 1080]), [2490.0, 0.0]);
    }

    #[test]
    fn snap_live_edges_center_and_work_bottom() {
        let mon = [0, 0, 1920, 1080];
        let work = [0, 0, 1920, 1032];
        let pill = Rect::from_min_size(pos2(300.0, 6.0), vec2(180.0, 36.0));
        // верх + центр
        let c = snap_live([582.0, 18.0], pill, 780.0, 1.0, mon, work);
        assert_eq!((c.pos, c.x, c.y), ([570.0, 0.0], Some(SnapX::Center), Some(SnapY::Top)));
        assert_eq!(c.label(), Some("верх · центр"));
        // левый край (отступ 12 px)
        let l = snap_live([-280.0, 200.0], pill, 780.0, 1.0, mon, work);
        assert_eq!((l.pos, l.x, l.y), ([-288.0, 200.0], Some(SnapX::Left), None));
        // правый край (отступ 12 px)
        let r = snap_live([1418.0, 200.0], pill, 780.0, 1.0, mon, work);
        assert_eq!((r.pos, r.x, r.y), ([1428.0, 200.0], Some(SnapX::Right), None));
        // нижний край над панелью задач (1032 - 12 - 42 = 978)
        let b = snap_live([572.0, 968.0], pill, 780.0, 1.0, mon, work);
        assert_eq!((b.pos, b.x, b.y), ([570.0, 978.0], Some(SnapX::Center), Some(SnapY::Bottom)));
        assert_eq!(b.label(), Some("низ · центр"));
    }

    #[test]
    fn clamp_keeps_panel_on_screen() {
        let mon = [0, 0, 1920, 1080];
        let panel = Rect::from_min_size(pos2(130.0, 6.0), vec2(520.0, 400.0));
        let b = clamp_into([1700.0, 900.0], panel, 1.0, mon);
        assert_eq!(b, [1920.0 - 650.0, 1080.0 - 406.0]);
        assert_eq!(clamp_into([-500.0, -50.0], panel, 1.0, mon), [-130.0, -6.0]);
        assert_eq!(clamp_into([100.0, 50.0], panel, 1.0, mon), [100.0, 50.0]);
    }

    #[test]
    fn hides_only_on_island_monitor() {
        let a = [0, 0, 1920, 1080];
        let b = [1920, 0, 4480, 1440];
        // окно на весь экран острова
        assert!(hides_island(a, a, a, false));
        // на весь второй монитор, остров на первом
        assert!(!hides_island(b, b, a, false));
        assert!(!hides_island(b, b, a, true));
        // игра на мониторе острова, окно не на весь экран (оконный режим без рамки с панелью задач)
        assert!(hides_island([0, 0, 1920, 1040], a, a, true));
        assert!(!hides_island([0, 0, 1920, 1040], a, a, false));
        // остров перетащили на второй монитор, игра там
        assert!(hides_island(b, b, b, false));
    }

    #[test]
    fn home_and_key() {
        assert_eq!(home(780.0, 1.0, [0, 0, 1920, 1080]), [570.0, 0.0]);
        assert_eq!(mon_key([1, 2, 3, 4]), "1,2,3,4");
    }
}

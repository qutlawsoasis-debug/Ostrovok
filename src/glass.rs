//! Жидкое стекло: снимок того, что на экране под островом, лёгкое размытие и «линза» у края.
//!
//! Алгоритм преломления перенесён из Atoll (Fuwni/dynamic-island-windows, MainWindow.LiquidGlass.cs,
//! лицензия MIT, © 2026 mykolaichechelnytskyi): у кромки картинка стягивается к краю, как под толстым
//! выпуклым стеклом, а красный преломляется чуть сильнее синего — получается тонкая радужная кайма.
//! Снимок берётся редко (раз в ~0,7 с) и в отдельном потоке, поэтому почти ничего не стоит.

use std::sync::mpsc;

pub struct Req {
    /// область экрана в пикселях
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// остров внутри этой области: левый верхний угол, размер, радиус скругления (в пикселях)
    pub ix: f64,
    pub iy: f64,
    pub iw: f64,
    pub ih: f64,
    pub rr: f64,
    /// та же область в координатах поля острова (точки) — возвращается вместе с кадром
    pub cap: [f32; 4],
    /// сила размытия фона в пикселях: пилюле хватает лёгкого, открытой панели нужно матовое стекло,
    /// иначе текст и картинки под ней спорят с её содержимым
    pub soft: usize,
}

pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    pub cap: [f32; 4],
}

pub fn spawn(ctx: eframe::egui::Context) -> (mpsc::Sender<Req>, mpsc::Receiver<Frame>) {
    let (req_tx, req_rx) = mpsc::channel::<Req>();
    let (out_tx, out_rx) = mpsc::channel::<Frame>();
    std::thread::spawn(move || {
        let mut scratch = Vec::new();
        while let Ok(mut req) = req_rx.recv() {
            // если запросов накопилось несколько, нужен только последний
            while let Ok(newer) = req_rx.try_recv() {
                req = newer;
            }
            let Some(mut px) = crate::sys::grab_bgrx(req.x, req.y, req.w, req.h) else { continue };
            let (w, h) = (req.w as usize, req.h as usize);
            let soft = req.soft.clamp(1, (w.min(h) / 3).max(1));
            blur(&mut px, &mut scratch, w, h, soft, if soft > 4 { 3 } else { 2 });
            // преломление и дисперсия теперь считаются на видеокарте прямо по форме squircle (fx.rs),
            // без двойного искажения на процессоре
            let mut out = px;
            let _ = (req.ix, req.iy, req.iw, req.ih, req.rr);
            for c in out.chunks_exact_mut(4) {
                c.swap(0, 2); // BGRX -> RGBA
                c[3] = 255;
            }
            if let Ok(path) = std::env::var("OSTROVOK_GLASS_DUMP") {
                let _ = image::save_buffer(&path, &out, w as u32, h as u32, image::ExtendedColorType::Rgba8);
            }
            if out_tx.send(Frame { w, h, rgba: out, cap: req.cap }).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    (req_tx, out_rx)
}

/// Быстрое размытие: несколько проходов усреднения по горизонтали и вертикали.
fn blur(px: &mut [u8], tmp: &mut Vec<u8>, w: usize, h: usize, r: usize, passes: usize) {
    tmp.resize(px.len(), 0);
    let win = (2 * r + 1) as u32;
    for _ in 0..passes {
        for y in 0..h {
            for c in 0..3 {
                let row = y * w * 4 + c;
                let mut sum: u32 = (0..=2 * r).map(|k| px[row + k.saturating_sub(r).min(w - 1) * 4] as u32).sum();
                for x in 0..w {
                    tmp[row + x * 4] = (sum / win) as u8;
                    let add = (x + r + 1).min(w - 1);
                    let sub = x.saturating_sub(r);
                    sum = sum + px[row + add * 4] as u32 - px[row + sub * 4] as u32;
                }
            }
        }
        for x in 0..w {
            for c in 0..3 {
                let col = x * 4 + c;
                let mut sum: u32 = (0..=2 * r).map(|k| tmp[col + k.saturating_sub(r).min(h - 1) * w * 4] as u32).sum();
                for y in 0..h {
                    px[col + y * w * 4] = (sum / win) as u8;
                    let add = (y + r + 1).min(h - 1);
                    let sub = y.saturating_sub(r);
                    sum = sum + tmp[col + add * w * 4] as u32 - tmp[col + sub * w * 4] as u32;
                }
            }
        }
    }
}

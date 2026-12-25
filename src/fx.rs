//! Корпус острова на видеокарте: стекло считается для каждой точки отдельной программой (шейдером).
//!
//! Форма задаётся как набор скруглённых «капель», которые плавно сливаются друг с другом, если оказываются
//! рядом, — так от пилюли отпочковываются капли таймера и звонка. Внутри формы фон экрана преломляется
//! у кромки, цвета чуть расслаиваются, по ободку идёт свет со стороны курсора; снаружи — тень и свечение.

use eframe::glow::{self, HasContext};

pub const MAX_BLOBS: usize = 5;

#[derive(Clone, Copy)]
pub struct Params {
    /// капли: центр x, центр y, полуширина, полувысота (в точках окна) и радиус скругления
    pub blobs: [[f32; 4]; MAX_BLOBS],
    pub radius: [f32; MAX_BLOBS],
    pub count: i32,
    /// насколько мягко капли сливаются (в точках)
    pub merge: f32,
    pub time: f32,
    pub ripple: f32,
    /// положение курсора в точках окна — оттуда «светит»
    pub light: [f32; 2],
    /// область снимка фона в точках окна (лево, верх, право, низ)
    pub cap: [f32; 4],
    pub has_tex: bool,
    pub tint: [f32; 3],
    /// доля затемнения поверх фона, 0…1
    pub dim: f32,
    /// цвет и сила свечения
    pub glow: [f32; 4],
    /// ширина скруглённой кромки в точках
    pub thick: f32,
    /// ход световой полосы 0…1 (вне этого промежутка её нет)
    pub sheen: f32,
    /// яркость светлой линии по всему ободку: у открытой панели она сильнее, чтобы панель не терялась на тёмном фоне
    pub rim: f32,
    /// размер вогнутых «ушек» на верхнем крае экрана (> 0 — режим пристыкованной чёлки/notch)
    pub ear: f32,
    /// режим совместимости (AMD/Intel, окно обрезано SetWindowRgn без LAYERED)
    pub compat: bool,
}

struct Uniforms {
    org: Option<glow::UniformLocation>,
    ppp: Option<glow::UniformLocation>,
    blob: Option<glow::UniformLocation>,
    rad: Option<glow::UniformLocation>,
    n: Option<glow::UniformLocation>,
    k: Option<glow::UniformLocation>,
    time: Option<glow::UniformLocation>,
    rip: Option<glow::UniformLocation>,
    tex: Option<glow::UniformLocation>,
    cap: Option<glow::UniformLocation>,
    has: Option<glow::UniformLocation>,
    tint: Option<glow::UniformLocation>,
    dim: Option<glow::UniformLocation>,
    glow: Option<glow::UniformLocation>,
    thick: Option<glow::UniformLocation>,
    sheen: Option<glow::UniformLocation>,
    rim: Option<glow::UniformLocation>,
    ear: Option<glow::UniformLocation>,
    compat: Option<glow::UniformLocation>,
}

struct RainUniforms {
    org: Option<glow::UniformLocation>,
    vp: Option<glow::UniformLocation>,
    ppp: Option<glow::UniformLocation>,
    blob: Option<glow::UniformLocation>,
    rad: Option<glow::UniformLocation>,
    n: Option<glow::UniformLocation>,
    k: Option<glow::UniformLocation>,
    time: Option<glow::UniformLocation>,
    rip: Option<glow::UniformLocation>,
    ear: Option<glow::UniformLocation>,
    compat: Option<glow::UniformLocation>,
    strength: Option<glow::UniformLocation>,
    bg: Option<glow::UniformLocation>,
}

pub struct Fx {
    program: glow::Program,
    vao: glow::VertexArray,
    u: Uniforms,
    rain_prog: Option<glow::Program>,
    rain_u: Option<RainUniforms>,
    rain_bg: std::sync::Mutex<(Option<glow::Texture>, i32, i32)>,
}

const VS: &str = r#"#version 330
const vec2 v[3] = vec2[3](vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
void main() { gl_Position = vec4(v[gl_VertexID], 0.0, 1.0); }
"#;

const FS: &str = r#"#version 330
uniform vec2 u_org;        // левый край и верх области в пикселях кадра (верх — от нижнего края)
uniform float u_ppp;
uniform vec4 u_blob[5];
uniform float u_rad[5];
uniform int u_n;
uniform float u_k;
uniform float u_time;
uniform float u_rip;
uniform sampler2D u_tex;
uniform vec4 u_cap;
uniform float u_has;
uniform vec3 u_tint;
uniform float u_dim;
uniform vec4 u_glow;
uniform float u_thick;
uniform float u_sheen;
uniform float u_rim;
uniform float u_ear;
uniform float u_compat;
out vec4 o;

// Безопасная степень: по спецификации GLSL pow(x, y) не определена при x <= 0
// (строгие драйверы AMD/Intel возвращают NaN и чёрные квадраты).
float spow(float x, float y) {
    return (x > 0.0) ? pow(x, y) : 0.0;
}

// Плавный Apple squircle для плавающего режима (без «квадратности» и без «подушки»).
// В режиме совместимости — точная круглая дуга, совпадающая с CreateRoundRectRgn.
float sdSquircle(vec2 p, vec2 b, float r) {
    float minB = min(b.x, b.y);
    float capMix = smoothstep(minB - 6.0, minB - 0.5, r);
    float k = mix(2.6, 2.0, capMix);
    float rc = min(r * mix(1.06, 1.0, capMix), minB);
    vec2 q = abs(p) - b + rc;
    float mx = max(q.x, q.y);
    if (mx <= 0.0) {
        return mx - rc;
    }
    vec2 o = max(q, vec2(0.0));
    if (u_compat > 0.5) {
        return length(o) - rc;
    }
    if (o.x <= 0.0 || o.y <= 0.0) {
        return max(o.x, o.y) - rc;
    }
    float lp = spow(spow(o.x, k) + spow(o.y, k), 1.0 / k);
    return lp - rc;
}

// Форма чёлки MacBook / macOS Notch: ровный стык с верхним краем экрана, вогнутые «ушки» сверху
// и мягкие нижние углы (C1-гладко на стыке ушка со стенкой — без внутренней перегородки и шва).
float sdNotch(vec2 p, vec2 b, float r, float ear) {
    vec2 ap = vec2(abs(p.x), p.y);
    float rb = min(r, min(b.x, b.y * 1.4));
    vec2 hb = vec2(b.x, b.y + rb * 0.5);
    vec2 bp = vec2(ap.x, p.y + rb * 0.5);
    vec2 q = bp - hb + rb;
    float mx = max(q.x, q.y);
    float dBody = (mx <= 0.0) ? (mx - rb) : (length(max(q, vec2(0.0))) - rb);
    float dTop = -b.y - p.y;
    float body = max(dBody, dTop);
    if (ear <= 0.5) return body;
    vec2 c = vec2(b.x + ear, -b.y + ear);
    if (p.y < c.y) {
        if (ap.x <= c.x) {
            return max(dTop, ear - length(ap - c));
        }
        float dTip = length(ap - vec2(c.x, -b.y));
        return (p.y < -b.y) ? dTip : min(body, dTip);
    }
    return body;
}

// плавное объединение: рядом стоящие капли срастаются «шейкой»
float smin(float a, float b, float k) {
    float ks = max(k, 0.5);
    float h = clamp(0.5 + 0.5 * (b - a) / ks, 0.0, 1.0);
    return mix(b, a, h) - ks * h * (1.0 - h);
}

float map(vec2 p) {
    float d = 1e5;
    for (int i = 0; i < 5; i++) {
        if (i >= u_n) break;
        float di = (i == 0 && u_ear > 0.5)
            ? sdNotch(p - u_blob[i].xy, u_blob[i].zw, u_rad[i], u_ear)
            : sdSquircle(p - u_blob[i].xy, u_blob[i].zw, u_rad[i]);
        d = (i == 0) ? di : smin(d, di, u_k);
    }
    // рябь по кромке
    d += u_rip * 0.5 * sin(p.x * 0.11 + p.y * 0.07 - u_time * 7.5);
    return d;
}

float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }

void main() {
    float ppp = max(u_ppp, 0.25);
    vec2 px = vec2(gl_FragCoord.x - u_org.x, u_org.y - gl_FragCoord.y);
    vec2 p = px / ppp;
    float d = map(p);
    float body = clamp(0.5 - d * ppp, 0.0, 1.0);

    // при стыке с верхом экрана глушим рамку на кромке монитора и тень у вогнутых «ушек»
    float topY = u_blob[0].y - u_blob[0].w;
    float edgeMask = (u_ear > 0.5) ? smoothstep(topY, topY + 3.0, p.y) : 1.0;
    float shadowMask = (u_ear > 0.5) ? smoothstep(topY + u_ear * 0.65, topY + u_ear * 1.35, p.y) : 1.0;

    // в режиме совместимости окна (без LAYERED) тень и ореол за контуром обрезаются регионом
    // и выглядят как чёрная кайма — там оставляем только чистый корпус
    vec3 outside = vec3(0.0);
    float outside_a = 0.0;
    if (u_compat < 0.5) {
        float wide = smoothstep(20.0, 0.0, map(p - vec2(0.0, 5.0)));
        float tight = smoothstep(4.0, 0.0, map(p - vec2(0.0, 1.2)));
        float shadow = (0.13 * wide * wide + 0.14 * tight) * shadowMask;
        float halo = u_glow.a * exp(-max(d, 0.0) / 4.0) * edgeMask;
        outside = u_glow.rgb * halo * 0.50;
        outside_a = clamp(shadow + halo * 0.28, 0.0, 1.0);
    }
    if (body <= 0.0) { o = vec4(outside, outside_a); return; }

    // тонкая плоская хрустальная грань (без «надутой подушки» в середине)
    vec2 e = vec2(0.65, 0.0);
    vec2 grad = vec2(map(p + e.xy) - map(p - e.xy), map(p + e.yx) - map(p - e.yx));
    float gLen = length(grad);
    vec2 n = (gLen > 1e-5) ? (grad / gLen) : vec2(0.0, -1.0);
    float thick = max(u_thick, 0.5);
    float t = clamp(1.0 + d / thick, 0.0, 1.0);
    float bend = spow(t, 2.8);

    // спокойный верхне-левый свет + еле заметный контровой отскок справа-снизу
    vec2 l2 = normalize(vec2(-0.38, -0.92));
    float toward = max(dot(n, l2), 0.0);
    float away = max(dot(n, -l2), 0.0);

    vec2 b0 = u_blob[0].zw;
    vec2 rel = clamp((p - (u_blob[0].xy - b0)) / max(b0 * 2.0, vec2(1.0)), 0.0, 1.0);

    vec3 col;
    if (u_has > 0.5) {
        // тонкая линза строго по фаске кромки (центр — оптически чистое плоское стекло)
        vec2 size = max(u_cap.zw - u_cap.xy, vec2(1.0));
        float shift = thick * 1.05 * bend;
        vec2 uv = (p - n * shift - u_cap.xy) / size;
        vec2 disp = n * bend * 2.8 / size;
        vec2 uvR = clamp(uv + disp, 0.002, 0.998);
        vec2 uvG = clamp(uv, 0.002, 0.998);
        vec2 uvB = clamp(uv - disp, 0.002, 0.998);
        col = vec3(texture(u_tex, uvR).r, texture(u_tex, uvG).g, texture(u_tex, uvB).b);
        float g = dot(col, vec3(0.299, 0.587, 0.114));
        col = mix(vec3(g), col, 1.24);
        vec3 adaptTint = mix(u_tint * 1.35 + 0.015, u_tint * 0.95 + 0.005, rel.y);
        col = mix(col, adaptTint, u_dim);
    } else {
        // спокойное дымчатое обсидиановое стекло без «пятен» и подушечного купола
        vec3 top = u_tint * 1.48 + vec3(0.022, 0.024, 0.028);
        vec3 bot = u_tint * 0.88 + vec3(0.005, 0.006, 0.008);
        col = mix(top, bot, rel.y);
        float topEdge = exp(-rel.y * 14.0) * edgeMask;
        float botEdge = exp(-(1.0 - rel.y) * 18.0);
        col += vec3(0.86, 0.90, 1.0) * 0.022 * topEdge;
        col += vec3(0.75, 0.82, 0.96) * 0.012 * botEdge;
    }

    // бритвенно тонкий внутренний отблеск только у самой фаски + точная hairline-кромка
    float t2 = t * t;
    float t4 = t2 * t2;
    col += mix(vec3(0.92, 0.95, 1.0), u_glow.rgb, u_glow.a * 0.5) * 0.052 * t4 * (0.45 + 0.55 * toward) * edgeMask;
    float rimLine = smoothstep(1.15, 0.0, -d) * edgeMask;
    float rimSpec = u_rim * 0.62 + 0.16 * spow(toward, 1.6) + 0.09 * (away * away);
    col += vec3(0.92, 0.95, 1.0) * rimLine * rimSpec;
    col += u_glow.rgb * u_glow.a * spow(t, 4.2) * 0.20 * edgeMask;

    // световая полоса, пробегающая по корпусу при раскрытии и наведении
    if (u_sheen > 0.0 && u_sheen < 1.0) {
        float x0 = u_blob[0].x - u_blob[0].z - 60.0 + (2.0 * u_blob[0].z + 120.0) * u_sheen;
        float sx = p.x + (p.y - u_blob[0].y) * 0.55;
        float dsh = (sx - x0) / 28.0;
        float band = exp(-(dsh * dsh));
        col += vec3(1.0) * band * 0.08 * sin(3.14159 * u_sheen);
    }

    col += (hash(px) - 0.5) * 0.009;
    col = clamp(col, 0.0, 1.0);

    // без LAYERED прозрачность пикселя смешивается с чёрным буфером — корпус рисуем плотно
    float op = (u_has > 0.5 || u_compat > 0.5) ? 1.0 : u_dim;
    if (u_compat > 0.5) {
        o = vec4(col, 1.0);
    } else {
        o = vec4(col * body * op + outside * (1.0 - body), body * op + outside_a * (1.0 - body));
    }
}
"#;

const RAIN_FS: &str = r#"#version 330
uniform vec2 u_org;
uniform vec4 u_vp;      // (left_px, bottom_px, width_px, height_px)
uniform float u_ppp;
uniform vec4 u_blob[5];
uniform float u_rad[5];
uniform int u_n;
uniform float u_k;
uniform float u_time;
uniform float u_rip;
uniform float u_ear;
uniform float u_compat;
uniform float u_strength;
uniform sampler2D u_bg;
out vec4 o;

float spow(float x, float y) {
    return (x > 0.0) ? pow(x, y) : 0.0;
}

vec3 snorm3(vec3 v) {
    float l = length(v);
    return (l > 1e-5) ? (v / l) : vec3(0.0, 0.0, 1.0);
}

float hash11(float p) {
    p = fract(p * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return fract(p);
}

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

float vnoise1(float x) {
    float i = floor(x);
    float f = fract(x);
    float u = f * f * (3.0 - 2.0 * f);
    return mix(hash11(i), hash11(i + 1.0), u);
}

float smax(float a, float b, float k) {
    // Без раздувания пустого пространства: если одна из высот нулевая, возвращаем вторую как есть.
    if (a <= 0.001) return b;
    if (b <= 0.001) return a;
    if (k <= 0.0) return max(a, b);
    float c = max(a, b);
    float m = min(a, b);
    return c + max(0.0, k - (c - m)) * (m / (m + k + 1e-4)) * 0.25;
}

float sdSquircle(vec2 p, vec2 b, float r) {
    float minB = min(b.x, b.y);
    float capMix = smoothstep(minB - 6.0, minB - 0.5, r);
    float k = mix(2.6, 2.0, capMix);
    float rc = min(r * mix(1.06, 1.0, capMix), minB);
    vec2 q = abs(p) - b + rc;
    float mx = max(q.x, q.y);
    if (mx <= 0.0) return mx - rc;
    vec2 o2 = max(q, vec2(0.0));
    if (u_compat > 0.5) return length(o2) - rc;
    if (o2.x <= 0.0 || o2.y <= 0.0) return max(o2.x, o2.y) - rc;
    return spow(spow(o2.x, k) + spow(o2.y, k), 1.0 / k) - rc;
}

float sdNotch(vec2 p, vec2 b, float r, float ear) {
    vec2 ap = vec2(abs(p.x), p.y);
    float rb = min(r, min(b.x, b.y * 1.4));
    vec2 hb = vec2(b.x, b.y + rb * 0.5);
    vec2 bp = vec2(ap.x, p.y + rb * 0.5);
    vec2 q = bp - hb + rb;
    float mx = max(q.x, q.y);
    float dBody = (mx <= 0.0) ? (mx - rb) : (length(max(q, vec2(0.0))) - rb);
    float dTop = -b.y - p.y;
    float body = max(dBody, dTop);
    if (ear <= 0.5) return body;
    vec2 c = vec2(b.x + ear, -b.y + ear);
    if (p.y < c.y) {
        if (ap.x <= c.x) return max(dTop, ear - length(ap - c));
        float dTip = length(ap - vec2(c.x, -b.y));
        return (p.y < -b.y) ? dTip : min(body, dTip);
    }
    return body;
}

float smin(float a, float b, float k) {
    float ks = max(k, 0.5);
    float h = clamp(0.5 + 0.5 * (b - a) / ks, 0.0, 1.0);
    return mix(b, a, h) - ks * h * (1.0 - h);
}

float map(vec2 p) {
    float d = 1e5;
    for (int i = 0; i < 5; i++) {
        if (i >= u_n) break;
        float di = (i == 0 && u_ear > 0.5)
            ? sdNotch(p - u_blob[i].xy, u_blob[i].zw, u_rad[i], u_ear)
            : sdSquircle(p - u_blob[i].xy, u_blob[i].zw, u_rad[i]);
        d = (i == 0) ? di : smin(d, di, u_k);
    }
    d += u_rip * 0.5 * sin(p.x * 0.11 + p.y * 0.07 - u_time * 7.5);
    return d;
}

// Профиль объёмной капли воды на стекле: полный, сочный 3D-купол (как в макро-съёмке),
// чуть приплюснутый снизу и мягко вытянутый кверху по хвосту.
float dropHeight(vec2 delta, float rad, float tailPull, float squashX) {
    float r = max(rad, 0.35);
    float yn = delta.y / r;
    float yScaled = (yn > 0.0) ? (yn * 1.12) : (yn * mix(0.95, 0.68, tailPull));
    float neck = clamp(-yn, 0.0, 1.45);
    float xScaled = (delta.x / (r * squashX)) * (1.0 + (0.34 * tailPull + 0.05) * neck * neck * 0.42);
    float u2 = xScaled * xScaled + yScaled * yScaled;
    if (u2 >= 1.0) return 0.0;
    return r * sqrt(max(1.0 - u2, 0.0));
}

float pathOffset(float y, float h1, float h2, float seed, float amp) {
    float n1 = vnoise1(y * 0.044 + h1 * 17.3 + seed) - 0.5;
    float n2 = vnoise1(y * 0.118 + h2 * 29.1 + seed * 1.9) - 0.5;
    return (n1 * 2.0 + n2 * 0.72) * amp;
}

// Непрерывное поле высоты стекающих капель:
// - каждый цикл получает новые случайные seed (без повтора одной и той же анимации);
// - крупные капли (allowDrip) нависают на ровном нижнем крае, отрываются и быстро падают вниз.
void slidingField(
    vec2 lp, float glassH, float t, float cellW,
    float minR, float maxR, float minPer, float maxPer, float skipProb, bool allowDrip, float seed,
    inout float hGlass, inout float effR, inout float wakeOut,
    inout float hAir, inout float rAir, inout float aAir
) {
    float col = floor(lp.x / cellW);
    float localX = lp.x - (col + 0.5) * cellW;
    float period = mix(minPer, maxPer, hash12(vec2(col * 13.7 + seed, 5.3 + seed)));
    float colPhase = hash12(vec2(col * 29.1 + seed, 7.9 + seed));
    float raw = t / period + colPhase;
    float cycleIdx = mod(floor(raw), 4096.0);
    float phase = fract(raw);

    float r1 = hash12(vec2(col * 17.3 + seed, cycleIdx * 31.7 + 11.1));
    float r2 = hash12(vec2(col * 41.1 + seed, cycleIdx * 53.3 + 23.9));
    float r3 = hash12(vec2(col * 29.7 + seed, cycleIdx * 19.9 + 73.3));
    float r4 = hash12(vec2(col * 59.3 + seed, cycleIdx * 43.1 + 41.7));
    if (r1 < skipProb) return;

    float rad = mix(minR, maxR, r3 * 0.65 + r4 * 0.35);
    float baseOff = (r2 - 0.5) * cellW * 0.34;
    float amp = cellW * 0.11;
    float pSeed = seed + cycleIdx * 7.13;

    // Учитываем скругление нижних углов острова; капаем только с ровной центральной кромки.
    float midX = (col + 0.5) * cellW + baseOff;
    float dxCenter = abs(midX - u_blob[0].z);
    float flatHalf = max(0.0, u_blob[0].z - u_rad[0]);
    float dxC = max(0.0, dxCenter - flatHalf);
    float cornerDrop = (dxC < u_rad[0])
        ? (u_rad[0] - sqrt(max(0.0, u_rad[0] * u_rad[0] - dxC * dxC)))
        : u_rad[0];
    float edgeY = glassH - cornerDrop;
    bool canDrip = allowDrip && (u_compat < 0.5) && (dxC <= 0.5);

    float tSlide = mix(0.48, 0.60, r2);
    float tHang = canDrip ? mix(0.09, 0.15, r4) : 0.04;
    float tDetach = tSlide + tHang;
    float startY = (r4 > 0.72) ? mix(2.0, glassH * 0.22, r3) : (-rad * 2.4);
    float stopY = canDrip ? (edgeY - rad * 0.55) : (edgeY + rad * 1.4);

    float headY = stopY;
    float trailFade = 1.0;
    float sq = mix(0.94, 1.08, r1);
    float dripX = baseOff + pathOffset(edgeY, r1, r2, pSeed, amp);

    if (phase < tSlide) {
        float uSlide = phase / tSlide;
        float p0 = smoothstep(0.0, 1.0, uSlide);
        float jerkEnv = smoothstep(0.05, 0.22, uSlide) * smoothstep(0.96, 0.78, uSlide);
        float jerk = (vnoise1(uSlide * 7.0 + r1 * 19.0 + pSeed) - 0.5) * 0.075 * jerkEnv;
        headY = mix(startY, stopY, clamp(p0 + jerk, 0.0, 1.0));
        float speedNow = 0.28 + 0.72 * sin(uSlide * 3.14159);
        float hx = baseOff + pathOffset(headY, r1, r2, pSeed, amp);
        vec2 dHead = vec2(localX - hx, lp.y - headY);
        if (abs(dHead.x) < rad * 1.3 && abs(dHead.y) < rad * 1.8) {
            float hd = dropHeight(dHead, rad, 0.55 + 0.36 * speedNow, sq);
            if (hd > 0.001) {
                hGlass = smax(hGlass, hd, 0.18);
                if (hd > 0.08) effR = max(effR, rad);
            }
        }
    } else if (canDrip && phase < tDetach) {
        // Капля повисает на ровной нижней кромке, набухает и вытягивает короткую шейку.
        float uHang = (phase - tSlide) / max(tHang, 0.02);
        trailFade = 1.0 - 0.36 * uHang;
        float hangRad = rad * (0.98 + 0.16 * sin(uHang * 1.5708));
        float neckRad = rad * mix(0.68, 0.34, uHang);
        float sag = hangRad * (0.28 + 0.92 * uHang * uHang);
        float bellyY = stopY + sag;
        float dx = localX - dripX;

        if (abs(dx) < hangRad * 1.25 && lp.y > stopY - rad * 1.2 && lp.y < bellyY + hangRad * 1.35) {
            float neckH = dropHeight(vec2(dx, lp.y - (edgeY - rad * 0.35)), neckRad, 0.12, 1.02);
            float bellyH = dropHeight(vec2(dx, lp.y - bellyY), hangRad, 0.58 * uHang, mix(0.96, 0.80, uHang));
            float comb = smax(neckH, bellyH, 0.50);
            if (comb > 0.001) {
                hGlass = smax(hGlass, comb, 0.18);
                if (comb > 0.08) effR = max(effR, hangRad);
                hAir = smax(hAir, comb, 0.18);
                if (comb > 0.06) { rAir = max(rAir, hangRad); aAir = max(aAir, 1.0); }
            }
        }
    } else if (canDrip) {
        // Отрыв и быстрое ускорение вниз в прозрачную пустоту под островком.
        float uFall = (phase - tDetach) / max(1.0 - tDetach, 0.04);
        trailFade = smoothstep(0.55, 0.0, uFall);
        float dx = localX - dripX;

        float remK = smoothstep(0.32, 0.0, uFall);
        if (remK > 0.03 && abs(dx) < rad && abs(lp.y - (edgeY - 0.5)) < rad) {
            float remR = rad * 0.44 * remK;
            float remH = dropHeight(vec2(dx, lp.y - (edgeY - 0.45)), remR, 0.05, 1.15);
            if (remH > 0.001) {
                hGlass = smax(hGlass, remH, 0.12);
                if (remH > 0.06) effR = max(effR, remR);
                hAir = smax(hAir, remH, 0.12);
                if (remH > 0.05) { rAir = max(rAir, remR); aAir = max(aAir, remK); }
            }
        }

        float fallStart = edgeY + rad * 0.90;
        float fallDist = uFall * uFall * 96.0;
        float fallFade = smoothstep(38.0, 14.0, fallDist);
        if (fallFade > 0.01) {
            float fallY = fallStart + fallDist;
            float fallR = rad * mix(0.96, 0.72, uFall);
            float fSq = mix(0.84, 0.64, min(uFall * 1.5, 1.0));
            float fTail = 0.70 + 0.75 * min(uFall * 1.6, 1.0);
            if (abs(dx) < fallR * 1.25 && lp.y > fallY - fallR * 2.3 && lp.y < fallY + fallR * 1.35) {
                float fd = dropHeight(vec2(dx, lp.y - fallY), fallR, fTail, fSq);
                if (fd > 0.001) {
                    hAir = smax(hAir, fd, 0.12);
                    if (fd > 0.05) { rAir = max(rAir, fallR); aAir = max(aAir, fallFade); }
                }
            }
        }
    } else {
        float uEnd = (phase - tSlide) / max(1.0 - tSlide, 0.04);
        trailFade = smoothstep(0.50, 0.0, uEnd);
    }

    // Влажный след и неровные остаточные капли только на самом стекле
    float behind = headY - lp.y;
    float trailLen = min(glassH * 0.72 + 16.0, 180.0);
    if (trailFade > 0.01 && behind > rad * 0.35 && behind < trailLen && lp.y > startY - 2.0 && lp.y < edgeY) {
        float tFade = smoothstep(trailLen, rad * 0.35, behind) * trailFade;
        float lineX = baseOff + pathOffset(lp.y, r1, r2, pSeed, amp);
        float dxLine = abs(localX - lineX);
        float wHalf = rad * mix(0.28, 0.82, tFade);
        wakeOut = max(wakeOut, smoothstep(wHalf, wHalf * 0.16, dxLine) * tFade);

        float stepY = mix(7.2, 11.2, r2);
        float rowF = lp.y / stepY;
        float r0 = floor(rowF);
        float r1i = r0 + ((fract(rowF) > 0.5) ? 1.0 : -1.0);
        for (int i = 0; i < 2; i++) {
            float row = (i == 0) ? r0 : r1i;
            float hr = hash12(vec2(col * 31.3 + pSeed, row * 13.7 + seed));
            if (hr < 0.42) continue;
            float hry = hash12(vec2(row * 19.1 + pSeed, col * 7.9 + seed));
            float hrx = hash12(vec2(row * 23.7 + pSeed, col * 43.3 + seed));
            float ty = (row + 0.18 + 0.64 * hry) * stepY;
            if (ty < startY || ty > edgeY - 0.6) continue;
            float tBeh = headY - ty;
            if (tBeh <= rad * 0.5 || tBeh >= trailLen) continue;
            float tf = smoothstep(trailLen, rad * 0.5, tBeh) * trailFade;
            float tx = baseOff + pathOffset(ty, r1, r2, pSeed, amp) + (hrx - 0.5) * rad * 0.78;
            float sizeMix = (hr - 0.42) / 0.58;
            float trR = mix(0.85, 2.05, sizeMix * sizeMix) * (0.52 + 0.48 * tf) * (0.76 + 0.24 * (rad / 3.8));
            if (abs(localX - tx) < trR * 1.3 && abs(lp.y - ty) < trR * 1.6) {
                float td = dropHeight(vec2(localX - tx, lp.y - ty), trR, 0.20, mix(0.92, 1.08, hrx)) * (0.65 + 0.35 * tf);
                if (td > 0.001) {
                    hGlass = smax(hGlass, td, 0.14);
                    if (td > 0.08) effR = max(effR, trR);
                }
            }
        }
    }
}

// Чистые сидящие капли на стекле (без пыльной мелкой крошки по всему чёрному корпусу).
void staticField(
    vec2 lp, float t, float cell, float minR, float maxR, float density, float seed,
    float clearMask,
    inout float hOut, inout float effR
) {
    vec2 gv = lp / cell;
    vec2 base = floor(gv);
    vec2 fr = fract(gv);
    float sx = (fr.x > 0.5) ? 1.0 : -1.0;
    float sy = (fr.y > 0.5) ? 1.0 : -1.0;
    for (int i = 0; i < 4; i++) {
        vec2 offs = (i == 0) ? vec2(0.0, 0.0)
                  : (i == 1) ? vec2(sx, 0.0)
                  : (i == 2) ? vec2(0.0, sy)
                             : vec2(sx, sy);
        vec2 id = base + offs;
        float rate = 0.06 + 0.06 * hash12(id * 0.91 + vec2(seed, 3.7));
        float lifeRaw = t * rate + hash12(id * 1.37 + vec2(9.1, seed));
        float lIdx = mod(floor(lifeRaw), 2048.0);
        float lPh = fract(lifeRaw);

        float h1 = hash12(id + vec2(seed + lIdx * 17.3, lIdx * 9.7 + seed * 0.37));
        if (h1 > density) continue;
        float h2 = hash12(id * 1.7 + vec2(17.3 + lIdx * 13.1, 4.9 + seed));
        float h3 = hash12(id * 2.3 + vec2(5.1 + seed, 29.7 + lIdx * 23.3));
        float maxOff = cell * 0.32;
        vec2 off = (vec2(h2, h3) - 0.5) * 2.0 * maxOff;
        vec2 dp = (lp - (id + 0.5) * cell) - off;
        dp.x += sin(dp.y * 0.8 + h2 * 6.28318) * 0.04 * maxR;
        float appear = smoothstep(0.0, 0.16, lPh) * smoothstep(1.0, 0.82, lPh) * clearMask;
        if (appear <= 0.02) continue;
        float rad = mix(minR, maxR, h2 * h3) * (0.76 + 0.24 * appear);
        if (abs(dp.x) >= rad * 1.25 || abs(dp.y) >= rad * 1.35) continue;
        float sq = mix(0.90, 1.12, h1 / max(density, 0.01));
        float dh = dropHeight(dp, rad, 0.10 + 0.22 * h3, sq) * appear;
        if (dh > 0.001) {
            hOut = smax(hOut, dh, 0.12);
            if (dh > 0.08) effR = max(effR, rad);
        }
    }
}

void evalWater(
    vec2 lp, float glassH, bool isCompact, float t, bool wantStatic,
    out float hGlass, out float effR, out float wakeOut,
    out float hAir, out float rAir, out float aAir
) {
    hGlass = 0.0;
    effR = 0.0;
    wakeOut = 0.0;
    hAir = 0.0;
    rAir = 0.0;
    aAir = 0.0;
    if (isCompact) {
        // Только редкий первый слой отрывается и падает вниз с ровной нижней кромки.
        slidingField(lp, glassH, t, 64.0, 3.0, 4.9, 5.8, 9.8, 0.30, true, 1.7, hGlass, effR, wakeOut, hAir, rAir, aAir);
        slidingField(lp + vec2(31.0, 0.0), glassH, t + 4.3, 44.0, 1.8, 3.0, 4.4, 7.6, 0.32, false, 11.3, hGlass, effR, wakeOut, hAir, rAir, aAir);
    } else {
        slidingField(lp, glassH, t, 96.0, 3.0, 4.8, 7.4, 12.6, 0.32, true, 3.1, hGlass, effR, wakeOut, hAir, rAir, aAir);
        slidingField(lp + vec2(47.0, 0.0), glassH, t + 5.7, 64.0, 1.8, 3.1, 5.8, 10.2, 0.30, false, 17.9, hGlass, effR, wakeOut, hAir, rAir, aAir);
    }
    float wake = clamp(wakeOut, 0.0, 1.0);
    if (wantStatic) {
        float clear = 1.0 - smoothstep(0.06, 0.42, wake);
        if (clear > 0.01) {
            if (isCompact) {
                staticField(lp, t, 20.0, 1.25, 2.55, 0.28, 7.2, clear, hGlass, effR);
            } else {
                staticField(lp, t, 32.0, 1.25, 2.50, 0.18, 23.5, clear, hGlass, effR);
            }
        }
    }
    wakeOut = wake;
}

void main() {
    float ppp = max(u_ppp, 0.25);
    vec2 px = vec2(gl_FragCoord.x - u_org.x, u_org.y - gl_FragCoord.y);
    vec2 p = px / ppp;
    float d = map(p);
    float body = clamp(0.5 - d * ppp, 0.0, 1.0);

    float topY = u_blob[0].y - u_blob[0].w;
    float botY = u_blob[0].y + u_blob[0].w;
    bool inDripZone = (u_compat < 0.5) && (p.y >= botY - 6.0) && (p.y <= botY + 46.0)
        && (abs(p.x - u_blob[0].x) <= max(0.0, u_blob[0].z - u_rad[0]) + 12.0);
    if (body <= 0.01 && !inDripZone) { o = vec4(0.0); return; }

    float earClip = (u_ear > 0.5) ? smoothstep(u_blob[0].z + 1.0, u_blob[0].z - 3.0, abs(p.x - u_blob[0].x)) : 1.0;
    float edgeFade = ((u_ear > 0.5) ? smoothstep(topY, topY + 1.4, p.y) : 1.0) * earClip;
    float glassH = max(u_blob[0].w * 2.0, 24.0);
    bool isCompact = glassH < 85.0;
    vec2 lp = p - (u_blob[0].xy - u_blob[0].zw);
    float t = u_time;

    float hC, effR, wake, hAir, rAir, aAir;
    evalWater(lp, glassH, isCompact, t, body > 0.01, hC, effR, wake, hAir, rAir, aAir);

    // Свободно висящая/падающая капля: гладкая наполненная стеклянная бусина
    // (тёмный полупрозрачный верх, прохладная каустика снизу и резкий блик — БЕЗ полой обводки!).
    vec3 airPre = vec3(0.0);
    float airOutA = 0.0;
    if (inDripZone && hAir > 0.01 && aAir > 0.01) {
        float eps = 0.28;
        float hX, rX, wX, aX, rAX, aAX, hY, rY, wY, aY, rAY, aAY;
        evalWater(lp + vec2(eps, 0.0), glassH, isCompact, t, false, hX, rX, wX, aX, rAX, aAX);
        evalWater(lp + vec2(0.0, eps), glassH, isCompact, t, false, hY, rY, wY, aY, rAY, aAY);
        vec2 gA = vec2(hAir - aX, hAir - aY) / eps;
        float glA = length(gA);
        vec2 gnA = (glA > 1e-5) ? (gA / glA) : vec2(0.0);
        float stA = spow(min(glA, 2.6) / 2.6, 0.72);
        vec3 nA = snorm3(vec3(gnA * stA * 0.92, sqrt(max(0.05, 1.0 - stA * stA * 0.85))));

        float aMask = smoothstep(0.02, 0.30, hAir) * aAir * u_strength;
        float fresA = spow(clamp(1.0 - nA.z, 0.0, 1.0), 3.0) * 0.16;
        float lowGlow = spow(clamp(nA.y * 0.82 + 0.18, 0.0, 1.0), 2.1);
        vec3 lKeyA = snorm3(vec3(-0.44, -0.68, 0.58));
        vec3 rVecA = reflect(-lKeyA, nA);
        float specA = spow(max(rVecA.z, 0.0), 30.0) * 0.95;
        vec3 baseA = mix(vec3(0.07, 0.09, 0.12), vec3(0.42, 0.54, 0.70), smoothstep(-0.35, 0.85, nA.y));
        vec3 colA = baseA
            + vec3(0.68, 0.82, 0.98) * (lowGlow * 0.44 + fresA)
            + vec3(1.0) * specA;
        float alphaA = clamp(aMask * (0.68 + lowGlow * 0.16 + specA * 0.28), 0.0, 0.94);
        airPre = clamp(colA, 0.0, 1.0) * alphaA;
        airOutA = alphaA;
    }

    if (body <= 0.01) {
        o = vec4(airPre, airOutA);
        return;
    }

    float shA = 0.0;
    float dropMask = smoothstep(0.02, 0.28, hC) * body * edgeFade * u_strength;
    vec2 fbUv = (gl_FragCoord.xy - u_vp.xy) / max(u_vp.zw, vec2(1.0));
    vec4 bgCenter = texture(u_bg, fbUv);
    float bgLum = dot(bgCenter.rgb, vec3(0.299, 0.587, 0.114));

    if (dropMask < 0.85) {
        float hSh, rSh, wSh, d1, d2, d3;
        evalWater(lp - vec2(0.20, 0.95), glassH, isCompact, t, true, hSh, rSh, wSh, d1, d2, d3);
        float shMask = smoothstep(0.06, 0.65, hSh) * (1.0 - dropMask) * smoothstep(0.95, 2.35, rSh);
        shA = shMask * body * edgeFade * u_strength * mix(0.28, 0.10, smoothstep(0.18, 0.72, bgLum));
    }

    float wakeGloss = wake * body * edgeFade * u_strength * (0.048 + 0.022 * bgLum);

    vec3 outPre = vec3(0.84, 0.91, 1.0) * wakeGloss;
    float outA = clamp(max(shA, wakeGloss), 0.0, 1.0);

    if (dropMask > 0.004) {
        float eps = 0.28;
        float hX, rX, wX, d1, d2, d3, hY, rY, wY, d4, d5, d6;
        evalWater(lp + vec2(eps, 0.0), glassH, isCompact, t, true, hX, rX, wX, d1, d2, d3);
        evalWater(lp + vec2(0.0, eps), glassH, isCompact, t, true, hY, rY, wY, d4, d5, d6);
        vec2 grad = vec2(hC - hX, hC - hY) / eps;
        float gLen = length(grad);
        vec2 gn = (gLen > 1e-5) ? (grad / gLen) : vec2(0.0);
        float slope = min(gLen, 2.6) / 2.6;
        float steep = spow(slope, 0.70);
        vec3 n = snorm3(vec3(gn.x * steep * 0.94, gn.y * steep * 0.94, sqrt(max(0.04, 1.0 - steep * steep * 0.88))));

        // Масштаб преломления зависит от размера самой капли:
        // крупные капли сочно увеличивают буквы, мелкие на цветной иконке не тянут чёрный фон извне.
        vec2 margin = 1.5 / max(u_vp.zw, vec2(1.0));
        float effPx = clamp(effR * 1.05, 0.65, 4.40) * ppp;
        vec2 disp = vec2(-n.x, n.y) * effPx / max(u_vp.zw, vec2(1.0));
        vec2 chr = disp * 0.038;
        vec2 uvR = clamp(fbUv + disp + chr, margin, vec2(1.0) - margin);
        vec2 uvG = clamp(fbUv + disp,       margin, vec2(1.0) - margin);
        vec2 uvB = clamp(fbUv + disp - chr, margin, vec2(1.0) - margin);
        vec4 sR = texture(u_bg, uvR);
        vec4 sG = texture(u_bg, uvG);
        vec4 sB = texture(u_bg, uvB);
        float refrOk = smoothstep(0.45, 0.88, min(sR.a, min(sG.a, sB.a)));
        vec3 refr = mix(bgCenter.rgb, vec3(sR.r, sG.g, sB.b), refrOk) * 1.06;

        float sizeVis = smoothstep(0.75, 2.1, effR);
        float glintDim = mix(1.0, 0.68, smoothstep(0.28, 0.78, bgLum));
        float topShade = mix(0.84, 1.0, smoothstep(-0.78, 0.30, n.y));
        float rimBand = smoothstep(0.18, 0.86, 1.0 - n.z);

        float lowerArc = spow(clamp(n.y * 0.88 + 0.16, 0.0, 1.0), 1.65) * rimBand;
        vec3 causticTint = mix(
            vec3(0.70, 0.82, 0.96),
            refr * 1.32 + vec3(0.10, 0.14, 0.18),
            smoothstep(0.03, 0.32, bgLum)
        );
        vec3 caustic = causticTint * lowerArc * (0.36 + 0.24 * sizeVis);

        vec3 lKey = snorm3(vec3(-0.46, -0.68, 0.57));
        vec3 lSky = snorm3(vec3(-0.26, -0.80, 0.54));
        vec3 rVec = reflect(-lKey, n);
        float specTight = spow(max(rVec.z, 0.0), 28.0) * 0.86 * sizeVis * glintDim;
        float specBroad = spow(max(dot(n, lSky), 0.0), 4.8) * 0.20 * (0.32 + 0.68 * sizeVis) * glintDim;
        float fresnel = spow(clamp(1.0 - n.z, 0.0, 1.0), 2.5) * (0.20 + 0.10 * sizeVis) * mix(1.0, 0.48, smoothstep(0.25, 0.75, bgLum));

        vec3 dropCol = refr * topShade
            + caustic
            + vec3(0.86, 0.92, 1.0) * (specBroad + fresnel)
            + vec3(1.0) * specTight;
        dropCol = clamp(dropCol, 0.0, 1.0);

        outPre = dropCol * dropMask + outPre * (1.0 - dropMask);
        outA = clamp(dropMask + (1.0 - dropMask) * outA, 0.0, 1.0);
    }

    if (airOutA > 0.004) {
        outPre = outPre * body + airPre * (1.0 - body);
        outA = outA * body + airOutA * (1.0 - body);
    }

    o = vec4(outPre, outA);
}
"#;

fn log(text: &str) {
    let dir = crate::store::dir();
    let _ = std::fs::create_dir_all(&dir);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("errors.log")) {
        let _ = writeln!(f, "шейдер: {text}");
    }
}

fn gl_info(gl: &glow::Context) -> String {
    unsafe {
        let v = gl.get_parameter_string(glow::VENDOR);
        let r = gl.get_parameter_string(glow::RENDERER);
        let ver = gl.get_parameter_string(glow::VERSION);
        format!("{v} | {r} | OpenGL {ver}")
    }
}

unsafe fn compile_program(gl: &glow::Context, vs: &str, fs: &str) -> Option<glow::Program> {
    let program = gl.create_program().ok()?;
    let mut shaders = Vec::with_capacity(2);
    for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
        let shader = match gl.create_shader(kind) {
            Ok(s) => s,
            Err(e) => {
                for s in shaders {
                    gl.delete_shader(s);
                }
                gl.delete_program(program);
                log(&format!("{} | {e}", gl_info(gl)));
                return None;
            }
        };
        gl.shader_source(shader, src);
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            let msg = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            for s in shaders {
                gl.delete_shader(s);
            }
            gl.delete_program(program);
            log(&format!("{} | {msg}", gl_info(gl)));
            return None;
        }
        gl.attach_shader(program, shader);
        shaders.push(shader);
    }
    gl.link_program(program);
    for s in shaders {
        gl.detach_shader(program, s);
        gl.delete_shader(s);
    }
    if !gl.get_program_link_status(program) {
        let msg = gl.get_program_info_log(program);
        gl.delete_program(program);
        log(&format!("{} | {msg}", gl_info(gl)));
        return None;
    }
    Some(program)
}

impl Fx {
    pub fn new(gl: &glow::Context) -> Option<Self> {
        unsafe {
            let program = gl.create_program().ok()?;
            let mut shaders = Vec::with_capacity(2);
            for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
                let shader = match gl.create_shader(kind) {
                    Ok(s) => s,
                    Err(e) => {
                        for s in shaders {
                            gl.delete_shader(s);
                        }
                        gl.delete_program(program);
                        log(&format!("{} | {e}", gl_info(gl)));
                        return None;
                    }
                };
                gl.shader_source(shader, src);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let msg = gl.get_shader_info_log(shader);
                    gl.delete_shader(shader);
                    for s in shaders {
                        gl.delete_shader(s);
                    }
                    gl.delete_program(program);
                    log(&format!("{} | {msg}", gl_info(gl)));
                    return None;
                }
                gl.attach_shader(program, shader);
                shaders.push(shader);
            }
            gl.link_program(program);
            for s in shaders {
                gl.detach_shader(program, s);
                gl.delete_shader(s);
            }
            if !gl.get_program_link_status(program) {
                let msg = gl.get_program_info_log(program);
                gl.delete_program(program);
                log(&format!("{} | {msg}", gl_info(gl)));
                return None;
            }
            let vao = match gl.create_vertex_array() {
                Ok(v) => v,
                Err(e) => {
                    gl.delete_program(program);
                    log(&format!("{} | {e}", gl_info(gl)));
                    return None;
                }
            };
            let loc = |name: &str| gl.get_uniform_location(program, name);
            let u = Uniforms {
                org: loc("u_org"),
                ppp: loc("u_ppp"),
                blob: loc("u_blob"),
                rad: loc("u_rad"),
                n: loc("u_n"),
                k: loc("u_k"),
                time: loc("u_time"),
                rip: loc("u_rip"),
                tex: loc("u_tex"),
                cap: loc("u_cap"),
                has: loc("u_has"),
                tint: loc("u_tint"),
                dim: loc("u_dim"),
                glow: loc("u_glow"),
                thick: loc("u_thick"),
                sheen: loc("u_sheen"),
                rim: loc("u_rim"),
                ear: loc("u_ear"),
                compat: loc("u_compat"),
            };
            let (rain_prog, rain_u) = match compile_program(gl, VS, RAIN_FS) {
                Some(rp) => {
                    let rl = |name: &str| gl.get_uniform_location(rp, name);
                    let ru = RainUniforms {
                        org: rl("u_org"),
                        vp: rl("u_vp"),
                        ppp: rl("u_ppp"),
                        blob: rl("u_blob"),
                        rad: rl("u_rad"),
                        n: rl("u_n"),
                        k: rl("u_k"),
                        time: rl("u_time"),
                        rip: rl("u_rip"),
                        ear: rl("u_ear"),
                        compat: rl("u_compat"),
                        strength: rl("u_strength"),
                        bg: rl("u_bg"),
                    };
                    (Some(rp), Some(ru))
                }
                None => (None, None),
            };
            Some(Self {
                program,
                vao,
                u,
                rain_prog,
                rain_u,
                rain_bg: std::sync::Mutex::new((None, 0, 0)),
            })
        }
    }

    /// Поверхностный слой реалистичных дождевых капель: копирует готовый кадр острова с видеокарты
    /// в маленькую текстуру и рисует поверх капли с настоящим преломлением, бликами и следами.
    pub fn paint_rain(&self, gl: &glow::Context, vp: [i32; 4], ppp: f32, p: &Params, strength: f32) {
        let (Some(prog), Some(u)) = (self.rain_prog, self.rain_u.as_ref()) else { return };
        let [vx, vy, vw, vh] = vp;
        if vw < 4 || vh < 4 || vw > 4096 || vh > 4096 || strength <= 0.01 {
            return;
        }
        unsafe {
            let tex = {
                let Ok(mut slot) = self.rain_bg.lock() else { return };
                if slot.0.is_none() || slot.1 != vw || slot.2 != vh {
                    if let Some(old) = slot.0.take() {
                        gl.delete_texture(old);
                    }
                    let Ok(t) = gl.create_texture() else { return };
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, vw, vh, 0, glow::RGBA, glow::UNSIGNED_BYTE, None);
                    *slot = (Some(t), vw, vh);
                }
                let Some(t) = slot.0 else { return };
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
                gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, vx, vy, vw, vh);
                t
            };
            gl.use_program(Some(prog));
            gl.uniform_2_f32(u.org.as_ref(), vx as f32, (vy + vh) as f32);
            gl.uniform_4_f32(u.vp.as_ref(), vx as f32, vy as f32, vw as f32, vh as f32);
            gl.uniform_1_f32(u.ppp.as_ref(), ppp);
            let mut flat = [0.0f32; MAX_BLOBS * 4];
            for (i, b) in p.blobs.iter().enumerate() {
                flat[i * 4..i * 4 + 4].copy_from_slice(b);
            }
            gl.uniform_4_f32_slice(u.blob.as_ref(), &flat);
            gl.uniform_1_f32_slice(u.rad.as_ref(), &p.radius);
            gl.uniform_1_i32(u.n.as_ref(), p.count.clamp(1, MAX_BLOBS as i32));
            gl.uniform_1_f32(u.k.as_ref(), p.merge);
            gl.uniform_1_f32(u.time.as_ref(), p.time);
            gl.uniform_1_f32(u.rip.as_ref(), p.ripple);
            gl.uniform_1_f32(u.ear.as_ref(), p.ear);
            gl.uniform_1_f32(u.compat.as_ref(), if p.compat { 1.0 } else { 0.0 });
            gl.uniform_1_f32(u.strength.as_ref(), strength.clamp(0.0, 1.0));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.uniform_1_i32(u.bg.as_ref(), 0);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    /// left и top_from_bottom — положение области рисования в пикселях кадра.
    pub fn paint(&self, gl: &glow::Context, tex: Option<glow::Texture>, left: f32, top_from_bottom: f32, ppp: f32, p: &Params) {
        unsafe {
            gl.use_program(Some(self.program));
            let u = &self.u;
            gl.uniform_2_f32(u.org.as_ref(), left, top_from_bottom);
            gl.uniform_1_f32(u.ppp.as_ref(), ppp);
            let mut flat = [0.0f32; MAX_BLOBS * 4];
            for (i, b) in p.blobs.iter().enumerate() {
                flat[i * 4..i * 4 + 4].copy_from_slice(b);
            }
            gl.uniform_4_f32_slice(u.blob.as_ref(), &flat);
            gl.uniform_1_f32_slice(u.rad.as_ref(), &p.radius);
            gl.uniform_1_i32(u.n.as_ref(), p.count.clamp(1, MAX_BLOBS as i32));
            gl.uniform_1_f32(u.k.as_ref(), p.merge);
            gl.uniform_1_f32(u.time.as_ref(), p.time);
            gl.uniform_1_f32(u.rip.as_ref(), p.ripple);
            gl.uniform_4_f32(u.cap.as_ref(), p.cap[0], p.cap[1], p.cap[2], p.cap[3]);
            gl.uniform_1_f32(u.has.as_ref(), if p.has_tex && tex.is_some() { 1.0 } else { 0.0 });
            gl.uniform_3_f32(u.tint.as_ref(), p.tint[0], p.tint[1], p.tint[2]);
            gl.uniform_1_f32(u.dim.as_ref(), p.dim);
            gl.uniform_4_f32(u.glow.as_ref(), p.glow[0], p.glow[1], p.glow[2], p.glow[3]);
            gl.uniform_1_f32(u.thick.as_ref(), p.thick);
            gl.uniform_1_f32(u.sheen.as_ref(), p.sheen);
            gl.uniform_1_f32(u.rim.as_ref(), p.rim);
            gl.uniform_1_f32(u.ear.as_ref(), p.ear);
            gl.uniform_1_f32(u.compat.as_ref(), if p.compat { 1.0 } else { 0.0 });
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, tex);
            gl.uniform_1_i32(u.tex.as_ref(), 0);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_has_no_unguarded_pow() {
        for (name, src) in [("FS", FS), ("RAIN_FS", RAIN_FS)] {
            let mut raw_pow = Vec::new();
            for line in src.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("//") {
                    continue;
                }
                for (idx, _) in trimmed.match_indices("pow(") {
                    let prev = idx.checked_sub(1).and_then(|i| trimmed.as_bytes().get(i)).copied();
                    if prev != Some(b's') {
                        raw_pow.push(trimmed);
                    }
                }
            }
            assert_eq!(raw_pow.len(), 1, "{name}: raw pow( allowed only inside spow(), found: {raw_pow:?}");
            assert!(raw_pow[0].contains("return (x > 0.0) ? pow(x, y) : 0.0;"), "{name}");
        }
    }

    #[test]
    fn shader_guards_normalize_and_compat() {
        assert!(!FS.contains("normalize(vec2(map("));
        assert!(FS.contains("gLen > 1e-5"));
        assert!(FS.contains("uniform float u_compat;"));
        assert!(!FS.contains("dEarBox"), "старая коробка ушка давала шов и вертикальную линию внутри угла");
        assert!(!FS.contains("b.x - 0.5"));
        assert!(!RAIN_FS.contains("normalize("), "RAIN_FS должен использовать snorm3");
    }
}

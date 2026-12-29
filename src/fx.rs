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
    mode: Option<glow::UniformLocation>,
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
        d = (i == 0) ? di : (u_k > 0.01 ? smin(d, di, u_k) : min(d, di));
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
        if (u_dim > 0.65) {
            // 9-точечное матовое размытие фона для открытых панелей — текст позади не мешает чтению.
            vec2 step = 3.2 / size;
            vec3 c0 = vec3(texture(u_tex, uvR).r, texture(u_tex, uvG).g, texture(u_tex, uvB).b);
            vec3 acc = c0 * 0.24;
            acc += texture(u_tex, clamp(uv + vec2( step.x,  0.0), 0.002, 0.998)).rgb * 0.12;
            acc += texture(u_tex, clamp(uv + vec2(-step.x,  0.0), 0.002, 0.998)).rgb * 0.12;
            acc += texture(u_tex, clamp(uv + vec2( 0.0,  step.y), 0.002, 0.998)).rgb * 0.12;
            acc += texture(u_tex, clamp(uv + vec2( 0.0, -step.y), 0.002, 0.998)).rgb * 0.12;
            acc += texture(u_tex, clamp(uv + vec2( step.x,  step.y), 0.002, 0.998)).rgb * 0.07;
            acc += texture(u_tex, clamp(uv + vec2(-step.x,  step.y), 0.002, 0.998)).rgb * 0.07;
            acc += texture(u_tex, clamp(uv + vec2( step.x, -step.y), 0.002, 0.998)).rgb * 0.07;
            acc += texture(u_tex, clamp(uv + vec2(-step.x, -step.y), 0.002, 0.998)).rgb * 0.07;
            col = acc;
        } else {
            col = vec3(texture(u_tex, uvR).r, texture(u_tex, uvG).g, texture(u_tex, uvB).b);
        }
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
uniform float u_mode;   // 1.0 = дождь, 2.0 = снег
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

float vnoise2(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    float a = hash12(i);
    float b = hash12(i + vec2(1.0, 0.0));
    float c = hash12(i + vec2(0.0, 1.0));
    float d = hash12(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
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
        d = (i == 0) ? di : (u_k > 0.01 ? smin(d, di, u_k) : min(d, di));
    }
    d += u_rip * 0.5 * sin(p.x * 0.11 + p.y * 0.07 - u_time * 7.5);
    return d;
}

// Профиль объёмной капли воды на стекле: полный 3D-купол с более тяжёлым низом,
// слегка суженным хвостом и лёгкой органической асимметрией.
float dropHeight(vec2 delta, float rad, float tailPull, float squashX) {
    float r = max(rad, 0.35);
    float yn = delta.y / r;
    float yScaled = (yn > 0.0) ? (yn * 1.15) : (yn * mix(0.95, 0.66, tailPull));
    float neck = clamp(-yn, 0.0, 1.48);
    float xScaled = (delta.x / (r * squashX)) * (1.0 + (0.36 * tailPull + 0.05) * neck * neck * 0.44);
    float u2 = xScaled * xScaled + yScaled * yScaled;
    if (u2 >= 1.0) return 0.0;
    return r * sqrt(max(1.0 - u2, 0.0));
}

float pathOffset(float y, float h1, float h2, float seed, float amp) {
    float n1 = vnoise1(y * 0.044 + h1 * 17.3 + seed) - 0.5;
    float n2 = vnoise1(y * 0.118 + h2 * 29.1 + seed * 1.9) - 0.5;
    return (n1 * 2.0 + n2 * 0.72) * amp;
}

// Непрерывное поле высоты стекающих капель строго ВНУТРИ стекла островка:
// каждый цикл получает свежие случайные координаты, размер, кривую дорожки и след.
void slidingField(
    vec2 lp, float glassH, float t, float cellW,
    float minR, float maxR, float minPer, float maxPer, float skipProb, float seed,
    inout float hGlass, inout float effR, inout float wakeOut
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

    float tSlide = mix(0.56, 0.72, r2);
    float startY = (r4 > 0.70) ? mix(2.0, glassH * 0.24, r3) : (-rad * 2.4);
    float endY = glassH + rad * 2.6;

    float headY = endY;
    float trailFade = 1.0;
    float sq = mix(0.92, 1.10, r1);

    if (phase < tSlide) {
        float uSlide = phase / tSlide;
        float p0 = smoothstep(0.0, 1.0, uSlide);
        float jerkEnv = smoothstep(0.05, 0.22, uSlide) * smoothstep(0.96, 0.78, uSlide);
        float jerk = (vnoise1(uSlide * 7.2 + r1 * 19.0 + pSeed) - 0.5) * 0.08 * jerkEnv;
        headY = mix(startY, endY, clamp(p0 + jerk, 0.0, 1.0));
        float speedNow = 0.28 + 0.72 * sin(uSlide * 3.14159);
        float hx = baseOff + pathOffset(headY, r1, r2, pSeed, amp);
        vec2 dHead = vec2(localX - hx, lp.y - headY);
        dHead.x += sin(dHead.y * 0.65 + r2 * 6.28318) * 0.04 * rad;
        if (abs(dHead.x) < rad * 1.3 && abs(dHead.y) < rad * 1.85) {
            float hd = dropHeight(dHead, rad, 0.58 + 0.38 * speedNow, sq);
            if (hd > 0.001) {
                hGlass = smax(hGlass, hd, 0.18);
                if (hd > 0.08) effR = max(effR, rad);
            }
        }
    } else {
        float uEnd = (phase - tSlide) / max(1.0 - tSlide, 0.04);
        trailFade = smoothstep(0.85, 0.0, uEnd);
    }

    // Влажный след и неровные остаточные капли позади головы
    float behind = headY - lp.y;
    float trailLen = min(glassH * 0.76 + 18.0, 190.0);
    if (trailFade > 0.01 && behind > rad * 0.35 && behind < trailLen && lp.y > startY - 2.0) {
        float tFade = smoothstep(trailLen, rad * 0.35, behind) * trailFade;
        float lineX = baseOff + pathOffset(lp.y, r1, r2, pSeed, amp);
        float dxLine = abs(localX - lineX);
        float wHalf = rad * mix(0.28, 0.84, tFade);
        wakeOut = max(wakeOut, smoothstep(wHalf, wHalf * 0.16, dxLine) * tFade);

        float stepY = mix(6.8, 10.8, r2);
        float rowF = lp.y / stepY;
        float r0 = floor(rowF);
        float r1i = r0 + ((fract(rowF) > 0.5) ? 1.0 : -1.0);
        for (int i = 0; i < 2; i++) {
            float row = (i == 0) ? r0 : r1i;
            float hr = hash12(vec2(col * 31.3 + pSeed, row * 13.7 + seed));
            if (hr < 0.40) continue;
            float hry = hash12(vec2(row * 19.1 + pSeed, col * 7.9 + seed));
            float hrx = hash12(vec2(row * 23.7 + pSeed, col * 43.3 + seed));
            float ty = (row + 0.18 + 0.64 * hry) * stepY;
            if (ty < startY) continue;
            float tBeh = headY - ty;
            if (tBeh <= rad * 0.48 || tBeh >= trailLen) continue;
            float tf = smoothstep(trailLen, rad * 0.48, tBeh) * trailFade;
            float tx = baseOff + pathOffset(ty, r1, r2, pSeed, amp) + (hrx - 0.5) * rad * 0.80;
            float sizeMix = (hr - 0.40) / 0.60;
            float trR = mix(0.85, 2.05, sizeMix * sizeMix) * (0.50 + 0.50 * tf) * (0.76 + 0.24 * (rad / 3.8));
            if (abs(localX - tx) < trR * 1.3 && abs(lp.y - ty) < trR * 1.6) {
                float td = dropHeight(vec2(localX - tx, lp.y - ty), trR, 0.22, mix(0.92, 1.08, hrx)) * (0.62 + 0.38 * tf);
                if (td > 0.001) {
                    hGlass = smax(hGlass, td, 0.14);
                    if (td > 0.08) effR = max(effR, trR);
                }
            }
        }
    }
}

// Чистые сидящие капли на стекле: перерождаются в новых точках каждый цикл.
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
        float dh = dropHeight(dp, rad, 0.12 + 0.24 * h3, sq) * appear;
        if (dh > 0.001) {
            hOut = smax(hOut, dh, 0.12);
            if (dh > 0.08) effR = max(effR, rad);
        }
    }
}

void evalWater(vec2 lp, float glassH, bool isCompact, float t, out float hGlass, out float effR, out float wakeOut) {
    hGlass = 0.0;
    effR = 0.0;
    wakeOut = 0.0;
    if (isCompact) {
        slidingField(lp, glassH, t, 54.0, 3.0, 5.0, 4.8, 8.4, 0.24, 1.7, hGlass, effR, wakeOut);
        slidingField(lp + vec2(26.0, 0.0), glassH, t + 4.3, 38.0, 1.8, 3.0, 3.8, 6.8, 0.28, 11.3, hGlass, effR, wakeOut);
    } else {
        slidingField(lp, glassH, t, 82.0, 3.0, 4.9, 6.8, 11.8, 0.20, 3.1, hGlass, effR, wakeOut);
        slidingField(lp + vec2(41.0, 0.0), glassH, t + 5.7, 56.0, 1.8, 3.1, 5.2, 9.6, 0.26, 17.9, hGlass, effR, wakeOut);
    }
    float wake = clamp(wakeOut, 0.0, 1.0);
    float clear = 1.0 - smoothstep(0.06, 0.42, wake);
    if (clear > 0.01) {
        if (isCompact) {
            staticField(lp, t, 20.0, 1.25, 2.55, 0.30, 7.2, clear, hGlass, effR);
        } else {
            staticField(lp, t, 32.0, 1.25, 2.50, 0.20, 23.5, clear, hGlass, effR);
        }
    }
    wakeOut = wake;
}

// Слой падающего снега внутри стекла с честным рандомом на каждый цикл:
// вместо плоских звёздочек — мягкие пушистые комочки разного размера, глубины и скорости.
float snowLayer(vec2 lp, float glassH, float t, float cellW, float minR, float maxR, float minPer, float maxPer, float skipProb, float swayAmp, bool clump, bool bokeh, float seed, out float glint) {
    glint = 0.0;
    float col = floor(lp.x / cellW);
    float localX = lp.x - (col + 0.5) * cellW;
    float period = mix(minPer, maxPer, hash12(vec2(col * 11.9 + seed, 5.7 + seed)));
    float colPhase = hash12(vec2(col * 27.3 + seed, 9.1 + seed));
    float raw = t / period + colPhase;
    float cycleIdx = mod(floor(raw), 4096.0);
    float phase = fract(raw);

    float r1 = hash12(vec2(col * 17.3 + seed, cycleIdx * 31.7 + 13.1));
    float r2 = hash12(vec2(col * 41.1 + seed, cycleIdx * 53.3 + 29.7));
    float r3 = hash12(vec2(col * 29.7 + seed, cycleIdx * 19.9 + 71.3));
    float r4 = hash12(vec2(col * 59.3 + seed, cycleIdx * 43.1 + 47.9));
    float r5 = hash12(vec2(col * 73.7 + seed, cycleIdx * 61.3 + 19.3));
    if (r1 < skipProb) return 0.0;

    float rad = mix(minR, maxR, r3 * 0.55 + r4 * 0.45);
    float baseOff = (r2 - 0.5) * cellW * 0.36;
    float wind = sin(t * mix(0.55, 1.45, r1) + r3 * 6.28318) * swayAmp
               + (vnoise1(t * 0.32 + col * 3.1 + seed + cycleIdx * 0.17) - 0.5) * swayAmp * 1.35;
    float fx = baseOff + wind;
    float fy = -rad * 2.4 + phase * (glassH + rad * 4.8);
    vec2 dp = vec2(localX - fx, lp.y - fy);
    float dist = length(dp);
    if (dist > rad * 2.1) return 0.0;

    float u = dist / max(rad, 0.3);
    float alpha = 0.0;
    if (bokeh) {
        // мягкий расфокусированный комочек на переднем плане
        alpha = exp(-1.9 * u * u) * smoothstep(1.65, 0.65, u) * (0.65 + 0.35 * sin(t * 1.8 + r4 * 6.28318));
    } else if (clump) {
        // деликатная слегка овальная снежная пылинка с плотной мягкой сердцевиной (без звёздочек и «гантелей»)
        float ang = t * mix(-1.2, 1.2, r4) + r2 * 6.28318;
        float ca = cos(ang);
        float sa = sin(ang);
        float asp = mix(1.0, 1.28, r5);
        vec2 rp = vec2((dp.x * ca - dp.y * sa) / (max(rad, 0.3) * asp), (dp.x * sa + dp.y * ca) / max(rad, 0.3));
        float d2 = dot(rp, rp);
        float base = exp(-2.15 * d2);
        alpha = base * (0.78 + 0.22 * exp(-2.2 * d2));
        glint = smoothstep(0.60, 0.0, sqrt(d2)) * max(0.0, sin(t * 3.1 + r3 * 6.28318 + cycleIdx)) * 0.35;
    } else {
        // мелкий дальний снежный шарик
        alpha = exp(-2.2 * u * u);
        glint = smoothstep(0.65, 0.0, u) * max(0.0, sin(t * 3.6 + r2 * 6.28318 + cycleIdx)) * 0.35;
    }
    return alpha * mix(0.62, 1.0, r4);
}

// Снег и лёгкая морозная кромка строго внутри островка.
vec4 renderSnow(vec2 lp, float glassH, float d, float body, float edgeFade, float t, bool isCompact, vec2 fbUv) {
    float frostBand = isCompact ? 10.0 : 18.0;
    float edgeIn = smoothstep(frostBand, 0.0, -d);
    float sideWeight = smoothstep(0.32, 0.94, abs(lp.x / max(u_blob[0].z, 1.0) - 1.0));
    float botWeight = smoothstep(0.50, 1.0, lp.y / max(glassH, 1.0));
    float f1 = vnoise2(lp * 0.16 + vec2(3.7, 9.1));
    float f2 = vnoise2(lp * 0.42 + vec2(17.3, 5.9));
    float f3 = vnoise2(lp * 0.85 + vec2(7.1, 29.3));
    float frostPattern = smoothstep(0.42, 0.84, f1 * 0.48 + f2 * 0.32 + f3 * 0.20);
    float frostMask = edgeIn * max(sideWeight * 0.80, botWeight * 0.62) * frostPattern * (isCompact ? 0.22 : 0.26);
    float frostSparkle = smoothstep(0.89, 0.99, vnoise2(lp * 0.72 + vec2(t * 0.14, -t * 0.09))) * frostMask * 1.15;

    // Нежный налёт снега по самой нижней внутренней кромке (не перекрывает полосу прогресса и подписи)
    float ridge = (vnoise1(lp.x * 0.085 + 1.9) * 0.68 + vnoise1(lp.x * 0.23 + 7.4) * 0.32);
    float driftH = isCompact ? mix(0.8, 2.2, ridge) : mix(1.4, 3.6, ridge);
    float fromBot = glassH - lp.y;
    float drift = smoothstep(driftH, 0.0, fromBot) * (isCompact ? 0.24 : 0.32);
    float driftSpark = smoothstep(0.87, 0.99, vnoise2(lp * 0.88 + vec2(t * 0.18, 2.3))) * drift * 1.05;

    // 3 слоя падающего снега + редкие тающие снежинки на самом стекле
    float g1, g2, g3;
    float sFar, sMid, sNear;
    if (isCompact) {
        sFar  = snowLayer(lp, glassH, t, 20.0, 0.70, 1.25, 3.6, 6.2, 0.24, 2.0, false, false, 2.3, g1) * 0.46;
        sMid  = snowLayer(lp + vec2(9.0, 0.0), glassH, t + 2.7, 32.0, 1.50, 2.60, 4.4, 7.6, 0.28, 3.8, true, false, 13.7, g2) * 0.86;
        sNear = snowLayer(lp + vec2(21.0, 0.0), glassH, t + 6.1, 72.0, 3.0, 4.8, 5.2, 8.8, 0.44, 6.5, false, true, 29.1, g3) * 0.36;
    } else {
        sFar  = snowLayer(lp, glassH, t, 26.0, 0.85, 1.45, 8.5, 14.5, 0.22, 4.5, false, false, 5.1, g1) * 0.44;
        sMid  = snowLayer(lp + vec2(17.0, 0.0), glassH, t + 3.4, 38.0, 1.85, 3.15, 10.0, 16.5, 0.24, 7.0, true, false, 19.3, g2) * 0.88;
        sNear = snowLayer(lp + vec2(37.0, 0.0), glassH, t + 8.3, 88.0, 3.4, 5.6, 11.5, 18.5, 0.40, 10.0, false, true, 41.7, g3) * 0.34;
    }

    // Редкие прилипшие снежинки, которые мягко тают на тёплом стекле
    float melt = 0.0;
    float cell = isCompact ? 28.0 : 44.0;
    vec2 gv = lp / cell;
    vec2 id = floor(gv);
    float rate = 0.08 + 0.06 * hash12(id + vec2(7.1, 3.3));
    float lRaw = t * rate + hash12(id * 1.4 + vec2(2.7, 11.9));
    float lIdx = mod(floor(lRaw), 2048.0);
    float lPh = fract(lRaw);
    float h1 = hash12(id + vec2(lIdx * 13.7, 5.3));
    if (h1 < (isCompact ? 0.28 : 0.22)) {
        float h2 = hash12(id * 1.9 + vec2(lIdx * 7.3, 19.1));
        float h3 = hash12(id * 2.1 + vec2(23.7, lIdx * 11.3));
        vec2 off = (vec2(h2, h3) - 0.5) * cell * 0.55;
        vec2 mp = (lp - (id + 0.5) * cell) - off;
        float mr = mix(1.0, 1.85, h2 * h3);
        float app = smoothstep(0.0, 0.16, lPh) * smoothstep(1.0, 0.45, lPh);
        melt = smoothstep(mr, mr * 0.15, length(mp)) * app * 0.42;
    }

    float flakeA = clamp(sFar + sMid + sNear + melt, 0.0, 0.95);
    float sparkle = clamp(g1 * 0.25 + g2 * 0.65 + g3 * 0.18 + frostSparkle + driftSpark, 0.0, 1.0);
    float edgeIce = clamp(frostMask + drift, 0.0, 0.65);

    vec4 bg = texture(u_bg, fbUv);
    float bgLum = dot(bg.rgb, vec3(0.299, 0.587, 0.114));
    // на светлых иконках снег остаётся чистым белым, на тёмном стекле — с лёгким ледяным оттенком
    vec3 iceCol = mix(vec3(0.84, 0.92, 1.0), vec3(0.95, 0.98, 1.0), smoothstep(0.15, 0.65, bgLum));
    vec3 flakeCol = mix(vec3(0.90, 0.95, 1.0), vec3(1.0), clamp(sMid + sparkle, 0.0, 1.0));

    float totalA = clamp(max(edgeIce, flakeA) * body * edgeFade * u_strength, 0.0, 0.95);
    if (totalA <= 0.004) return vec4(0.0);
    float wFlake = flakeA / max(flakeA + edgeIce * 0.65, 1e-4);
    vec3 col = mix(iceCol, flakeCol, clamp(wFlake, 0.0, 1.0)) + vec3(0.94, 0.98, 1.0) * sparkle * 0.35;
    return vec4(clamp(col, 0.0, 1.0) * totalA, totalA);
}

void main() {
    float ppp = max(u_ppp, 0.25);
    vec2 px = vec2(gl_FragCoord.x - u_org.x, u_org.y - gl_FragCoord.y);
    vec2 p = px / ppp;
    float d = map(p);
    float body = clamp(0.5 - d * ppp, 0.0, 1.0);
    // Осадки строго внутри островка — ни одна капля и снежинка не вылезает за границы.
    if (body <= 0.01) { o = vec4(0.0); return; }

    float topY = u_blob[0].y - u_blob[0].w;
    float earClip = (u_ear > 0.5) ? smoothstep(u_blob[0].z + 1.0, u_blob[0].z - 3.0, abs(p.x - u_blob[0].x)) : 1.0;
    float edgeFade = ((u_ear > 0.5) ? smoothstep(topY, topY + 1.4, p.y) : 1.0) * earClip;
    float glassH = max(u_blob[0].w * 2.0, 24.0);
    bool isCompact = glassH < 85.0;
    vec2 lp = p - (u_blob[0].xy - u_blob[0].zw);
    float t = u_time;
    vec2 fbUv = (gl_FragCoord.xy - u_vp.xy) / max(u_vp.zw, vec2(1.0));

    if (u_mode > 1.5) {
        o = renderSnow(lp, glassH, d, body, edgeFade, t, isCompact, fbUv);
        return;
    }

    float hC, effR, wake;
    evalWater(lp, glassH, isCompact, t, hC, effR, wake);

    float shA = 0.0;
    float dropMask = smoothstep(0.02, 0.28, hC) * body * edgeFade * u_strength;
    vec4 bgCenter = texture(u_bg, fbUv);
    float bgLum = dot(bgCenter.rgb, vec3(0.299, 0.587, 0.114));

    if (dropMask < 0.85) {
        float hSh, rSh, wSh;
        evalWater(lp - vec2(0.22, 0.95), glassH, isCompact, t, hSh, rSh, wSh);
        float shMask = smoothstep(0.06, 0.65, hSh) * (1.0 - dropMask) * smoothstep(0.95, 2.35, rSh);
        shA = shMask * body * edgeFade * u_strength * mix(0.28, 0.09, smoothstep(0.18, 0.72, bgLum));
    }

    float wakeGloss = wake * body * edgeFade * u_strength * (0.052 + 0.022 * bgLum);
    if (dropMask <= 0.004 && shA <= 0.004 && wakeGloss <= 0.004) {
        o = vec4(0.0);
        return;
    }

    vec3 outPre = vec3(0.84, 0.91, 1.0) * wakeGloss;
    float outA = clamp(max(shA, wakeGloss), 0.0, 1.0);

    if (dropMask > 0.004) {
        float eps = 0.28;
        float hX, rX, wX, hY, rY, wY;
        evalWater(lp + vec2(eps, 0.0), glassH, isCompact, t, hX, rX, wX);
        evalWater(lp + vec2(0.0, eps), glassH, isCompact, t, hY, rY, wY);
        vec2 grad = vec2(hC - hX, hC - hY) / eps;
        float gLen = length(grad);
        vec2 gn = (gLen > 1e-5) ? (grad / gLen) : vec2(0.0);
        float slope = min(gLen, 2.65) / 2.65;
        float steep = spow(slope, 0.70);
        vec3 n = snorm3(vec3(gn.x * steep * 0.95, gn.y * steep * 0.95, sqrt(max(0.04, 1.0 - steep * steep * 0.90))));

        // Масштаб преломления строго зависит от размера самой капли —
        // крупные линзы сочно гнут буквы, мелкие на цветной иконке не тянут чёрный фон.
        vec2 margin = 1.5 / max(u_vp.zw, vec2(1.0));
        float effPx = clamp(effR * 1.12, 0.70, 4.50) * ppp;
        vec2 disp = vec2(-n.x, n.y) * effPx / max(u_vp.zw, vec2(1.0));
        vec2 chr = disp * 0.032;
        vec2 uvR = clamp(fbUv + disp + chr, margin, vec2(1.0) - margin);
        vec2 uvG = clamp(fbUv + disp,       margin, vec2(1.0) - margin);
        vec2 uvB = clamp(fbUv + disp - chr, margin, vec2(1.0) - margin);
        vec4 sR = texture(u_bg, uvR);
        vec4 sG = texture(u_bg, uvG);
        vec4 sB = texture(u_bg, uvB);
        float refrOk = smoothstep(0.45, 0.88, min(sR.a, min(sG.a, sB.a)));
        vec3 refr = mix(bgCenter.rgb, vec3(sR.r, sG.g, sB.b), refrOk) * 1.06;

        // Реалистичный свет на воде: изогнутый блик-полумесяц по мениску, точечная искра,
        // затемнённый верх для объёма и нижняя каустика цвета фона под каплей.
        float sizeVis = smoothstep(0.75, 2.05, effR);
        float glintDim = mix(1.0, 0.68, smoothstep(0.28, 0.78, bgLum));
        float topShade = mix(0.80, 1.0, smoothstep(-0.82, 0.25, n.y));
        float rimBand = smoothstep(0.16, 0.86, 1.0 - n.z);

        float lowerArc = spow(clamp(n.y * 0.88 + 0.16, 0.0, 1.0), 1.60) * rimBand;
        vec3 causticTint = mix(
            vec3(0.68, 0.80, 0.96),
            refr * 1.38 + vec3(0.10, 0.14, 0.18),
            smoothstep(0.03, 0.32, bgLum)
        );
        vec3 caustic = causticTint * lowerArc * (0.38 + 0.26 * sizeVis);

        vec3 nArc = snorm3(vec3(n.x * 0.62, n.y * 1.18, n.z));
        vec3 lArc = snorm3(vec3(-0.52, -0.62, 0.58));
        float specArc = spow(max(dot(nArc, lArc), 0.0), 11.0) * rimBand * 0.40 * sizeVis * glintDim;

        vec3 lKey = snorm3(vec3(-0.46, -0.68, 0.57));
        vec3 rVec = reflect(-lKey, n);
        float specPin = spow(max(rVec.z, 0.0), 42.0) * 0.78 * sizeVis * glintDim;
        float fresnel = spow(clamp(1.0 - n.z, 0.0, 1.0), 2.5) * (0.20 + 0.08 * sizeVis) * mix(1.0, 0.45, smoothstep(0.25, 0.75, bgLum));

        vec3 dropCol = refr * topShade
            + caustic
            + vec3(0.86, 0.92, 1.0) * (specArc + fresnel)
            + vec3(1.0) * specPin;
        dropCol = clamp(dropCol, 0.0, 1.0);

        outPre = dropCol * dropMask + outPre * (1.0 - dropMask);
        outA = clamp(dropMask + (1.0 - dropMask) * outA, 0.0, 1.0);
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
                        mode: rl("u_mode"),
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

    /// Поверхностный слой живой погоды (kind: 1 — дождь, 2 — снег): копирует готовый кадр острова
    /// с видеокарты в маленькую текстуру и рисует поверх капли или снег с инеем строго внутри формы.
    pub fn paint_weather(&self, gl: &glow::Context, vp: [i32; 4], ppp: f32, p: &Params, strength: f32, kind: u8) {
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
            gl.uniform_1_f32(u.mode.as_ref(), kind as f32);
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
        let code: String = RAIN_FS.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect::<Vec<_>>().join("\n");
        assert!(!code.contains("normalize("), "RAIN_FS должен использовать snorm3");
        assert!(!code.contains("atan("), "RAIN_FS не должен зависеть от atan(");
    }
}

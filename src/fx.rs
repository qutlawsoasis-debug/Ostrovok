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
}

pub struct Fx {
    program: glow::Program,
    vao: glow::VertexArray,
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
uniform vec2 u_light;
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
out vec4 o;

// Плавный Apple squircle для плавающего режима (без «квадратности» и без «подушки»).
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
    float lp = pow(pow(o.x, k) + pow(o.y, k), 1.0 / k);
    return lp - rc;
}

// Форма чёлки MacBook / macOS Notch: ровный стык с верхним краем экрана, вогнутые «ушки» сверху
// и мягкие нижние углы.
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
    vec2 earMin = vec2(b.x - 0.5, -b.y);
    vec2 earMax = vec2(b.x + ear, -b.y + ear);
    vec2 ec = (earMin + earMax) * 0.5;
    vec2 eh = (earMax - earMin) * 0.5;
    vec2 eq = abs(ap - ec) - eh;
    float dEarBox = length(max(eq, vec2(0.0))) + min(max(eq.x, eq.y), 0.0);
    float dCut = length(ap - vec2(b.x + ear, -b.y + ear)) - ear;
    return min(body, max(dEarBox, -dCut));
}

// плавное объединение: рядом стоящие капли срастаются «шейкой»
float smin(float a, float b, float k) {
    float h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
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
    vec2 px = vec2(gl_FragCoord.x - u_org.x, u_org.y - gl_FragCoord.y);
    vec2 p = px / u_ppp;
    float d = map(p);
    float body = clamp(0.5 - d * u_ppp, 0.0, 1.0);

    // при стыке с верхом экрана глушим рамку на кромке монитора и тень у вогнутых «ушек»
    float topY = u_blob[0].y - u_blob[0].w;
    float edgeMask = (u_ear > 0.5) ? smoothstep(topY, topY + 3.0, p.y) : 1.0;
    float shadowMask = (u_ear > 0.5) ? smoothstep(topY + u_ear * 0.65, topY + u_ear * 1.35, p.y) : 1.0;

    // чистая негромкая тень без «пухлого» ореола и без петель у «ушек»
    float wide = smoothstep(20.0, 0.0, map(p - vec2(0.0, 5.0)));
    float tight = smoothstep(4.0, 0.0, map(p - vec2(0.0, 1.2)));
    float shadow = (0.13 * wide * wide + 0.14 * tight) * shadowMask;
    float halo = u_glow.a * exp(-max(d, 0.0) / 4.0) * edgeMask;
    vec3 outside = u_glow.rgb * halo * 0.50;
    float outside_a = clamp(shadow + halo * 0.28, 0.0, 1.0);
    if (body <= 0.0) { o = vec4(outside, outside_a); return; }

    // тонкая плоская хрустальная грань (без «надутой подушки» в середине)
    vec2 e = vec2(0.65, 0.0);
    vec2 n = normalize(vec2(map(p + e.xy) - map(p - e.xy), map(p + e.yx) - map(p - e.yx)) + 1e-5);
    float t = clamp(1.0 + d / u_thick, 0.0, 1.0);
    float bend = pow(t, 2.8);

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
        float shift = u_thick * 1.05 * bend;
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
        // чистый матово-чёрный корпус чёлки / обсидиановое стекло без «пятнистых» бликов
        col = mix(u_tint * 1.25 + vec3(0.016, 0.017, 0.020), u_tint * 0.92 + vec3(0.006, 0.007, 0.009), rel.y);
    }

    // бритвенно тонкий внутренний отблеск только у самой фаски + точная hairline-кромка
    col += mix(vec3(0.92, 0.95, 1.0), u_glow.rgb, u_glow.a * 0.5) * 0.045 * pow(t, 4.0) * (0.45 + 0.55 * toward) * edgeMask;
    float rimLine = smoothstep(1.15, 0.0, -d) * edgeMask;
    float rimSpec = u_rim * 0.55 + 0.14 * pow(toward, 1.6) + 0.08 * pow(away, 2.0);
    col += vec3(0.92, 0.95, 1.0) * rimLine * rimSpec;
    col += u_glow.rgb * u_glow.a * pow(t, 4.2) * 0.20 * edgeMask;

    // световая полоса, пробегающая по корпусу при раскрытии и наведении
    if (u_sheen > 0.0 && u_sheen < 1.0) {
        float x0 = u_blob[0].x - u_blob[0].z - 60.0 + (2.0 * u_blob[0].z + 120.0) * u_sheen;
        float sx = p.x + (p.y - u_blob[0].y) * 0.55;
        float band = exp(-pow((sx - x0) / 28.0, 2.0));
        col += vec3(1.0) * band * 0.08 * sin(3.14159 * u_sheen);
    }

    col += (hash(px) - 0.5) * 0.009;
    col = clamp(col, 0.0, 1.0);

    float op = (u_has > 0.5) ? 1.0 : u_dim;
    o = vec4(col * body * op + outside * (1.0 - body), body * op + outside_a * (1.0 - body));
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

impl Fx {
    pub fn new(gl: &glow::Context) -> Option<Self> {
        unsafe {
            let program = gl.create_program().ok()?;
            for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
                let shader = gl.create_shader(kind).ok()?;
                gl.shader_source(shader, src);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    log(&gl.get_shader_info_log(shader));
                    return None;
                }
                gl.attach_shader(program, shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                log(&gl.get_program_info_log(program));
                return None;
            }
            let vao = gl.create_vertex_array().ok()?;
            Some(Self { program, vao })
        }
    }

    /// left и top_from_bottom — положение области рисования в пикселях кадра.
    pub fn paint(&self, gl: &glow::Context, tex: Option<glow::Texture>, left: f32, top_from_bottom: f32, ppp: f32, p: &Params) {
        unsafe {
            gl.use_program(Some(self.program));
            let loc = |name: &str| gl.get_uniform_location(self.program, name);
            gl.uniform_2_f32(loc("u_org").as_ref(), left, top_from_bottom);
            gl.uniform_1_f32(loc("u_ppp").as_ref(), ppp);
            let flat: Vec<f32> = p.blobs.iter().flatten().copied().collect();
            gl.uniform_4_f32_slice(loc("u_blob").as_ref(), &flat);
            gl.uniform_1_f32_slice(loc("u_rad").as_ref(), &p.radius);
            gl.uniform_1_i32(loc("u_n").as_ref(), p.count);
            gl.uniform_1_f32(loc("u_k").as_ref(), p.merge);
            gl.uniform_1_f32(loc("u_time").as_ref(), p.time);
            gl.uniform_1_f32(loc("u_rip").as_ref(), p.ripple);
            gl.uniform_2_f32(loc("u_light").as_ref(), p.light[0], p.light[1]);
            gl.uniform_4_f32(loc("u_cap").as_ref(), p.cap[0], p.cap[1], p.cap[2], p.cap[3]);
            gl.uniform_1_f32(loc("u_has").as_ref(), if p.has_tex && tex.is_some() { 1.0 } else { 0.0 });
            gl.uniform_3_f32(loc("u_tint").as_ref(), p.tint[0], p.tint[1], p.tint[2]);
            gl.uniform_1_f32(loc("u_dim").as_ref(), p.dim);
            gl.uniform_4_f32(loc("u_glow").as_ref(), p.glow[0], p.glow[1], p.glow[2], p.glow[3]);
            gl.uniform_1_f32(loc("u_thick").as_ref(), p.thick);
            gl.uniform_1_f32(loc("u_sheen").as_ref(), p.sheen);
            gl.uniform_1_f32(loc("u_rim").as_ref(), p.rim);
            gl.uniform_1_f32(loc("u_ear").as_ref(), p.ear);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, tex);
            gl.uniform_1_i32(loc("u_tex").as_ref(), 0);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}

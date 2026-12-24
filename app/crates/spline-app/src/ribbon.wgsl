// Prism ribbon background effect. Drawn by an egui_wgpu custom paint callback
// inside the page panel (the native counterpart of PrismRibbons.tsx).
// Seven tilted luminous elliptical strands cross each other with a white-hot
// core and a soft accent halo, matching the reference ribbon.

struct Uniforms {
    time: f32,
    aspect: f32,
    intensity: f32,
    _pad: f32,
    accent: vec4<f32>,
    accent_secondary: vec4<f32>,
    base: vec4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct VertexOutput {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let points = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = points[idx];
    var out: VertexOutput;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let aspect = max(uniforms.aspect, 0.1);
    let p = vec2<f32>((uv.x - 0.5) * aspect, uv.y - 0.5);
    let t = uniforms.time * 0.42;

    var core = 0.0;
    var halo = 0.0;
    for (var i = 0; i < 7; i = i + 1) {
        let fi = f32(i);
        let ph = fi * 1.37;
        let speed = 0.32 + fi * 0.06;
        let tilt = 0.32 * sin(ph * 1.9 + t * speed * 0.6);
        let ax = 0.78 + 0.075 * sin(ph * 1.7 + t * speed);
        let ay = 0.315 + 0.095 * cos(ph * 1.3 - t * speed * 0.8);
        let cx = 0.055 * sin(ph * 2.1 + t * speed * 0.8);
        let cy = 0.045 * cos(ph * 1.9 + t * speed * 0.6);
        let q0 = p - vec2<f32>(cx, cy);
        let c = cos(tilt);
        let s = sin(tilt);
        let q = vec2<f32>(q0.x * c + q0.y * s, -q0.x * s + q0.y * c);
        let ang = atan2(q.y / ay, q.x / ax);
        let wob = 0.03 * sin(ang * 2.0 + ph + t * 0.4);
        let r = length(vec2<f32>(q.x / ax, q.y / ay)) + wob;
        let d = abs(r - 1.0) * min(ax, ay) * 0.85;
        let thick = 0.011 + 0.005 * (0.5 + 0.5 * sin(ph * 2.0));
        let flow = 0.32 + 0.68 * pow(
            0.5 + 0.5 * sin(ang * 2.0 + ph * 2.3 + t * (1.1 + fi * 0.13)),
            2.0,
        );
        let band = smoothstep(thick, thick * 0.22, d) * flow;
        let glow = smoothstep(0.085, 0.0, d) * (0.28 + 0.72 * flow);
        core = max(core, band * (0.52 - fi * 0.03));
        halo = max(halo, glow * 0.34);
    }

    let edge = smoothstep(0.0, 0.03, uv.x) * smoothstep(1.0, 0.97, uv.x)
        * smoothstep(0.0, 0.05, uv.y) * smoothstep(1.0, 0.95, uv.y);
    let halo_edge = smoothstep(0.0, 0.09, uv.x) * smoothstep(1.0, 0.91, uv.x)
        * smoothstep(0.0, 0.12, uv.y) * smoothstep(1.0, 0.88, uv.y);
    let a_core = clamp(core, 0.0, 1.0) * edge;
    let a_halo = clamp(halo, 0.0, 1.0) * halo_edge;
    let acc = uniforms.accent.rgb;
    let sec = uniforms.accent_secondary.rgb;
    let col_core = mix(vec3<f32>(1.0), acc, 0.42);
    let col_halo = mix(acc, sec, 0.06);
    let k = uniforms.intensity;
    let total = clamp((a_core * 1.05 + a_halo * 0.85) * k, 0.0, 1.0);
    let rgb = (col_core * a_core * 1.05 + col_halo * a_halo * 0.85) * k / max(total, 0.0001);
    return vec4<f32>(min(rgb, vec3<f32>(1.0)) * total, total);
}

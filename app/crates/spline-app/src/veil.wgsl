// Fullscreen player backdrop: blurred and swirled cover art with accent
// tinting. Drawn by an egui_wgpu custom paint callback behind the controls.

struct Uniforms {
    time: f32,
    aspect: f32,
    intensity: f32,
    _pad: f32,
    accent: vec4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var cover_tex: texture_2d<f32>;
@group(0) @binding(2) var cover_sampler: sampler;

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

fn sample_cover(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(
        cover_tex,
        cover_sampler,
        clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)),
        0.0,
    ).rgb;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let aspect = max(uniforms.aspect, 0.1);
    let t = uniforms.time * 0.16;
    let centered = in.uv - vec2<f32>(0.5);
    // Swirl the cover smoothly around the centre.
    let twist = 0.75 * sin(t + length(centered) * 3.2) + 0.28 * sin(t * 0.7 + in.uv.x * 4.0);
    let rot = mat2x2<f32>(cos(twist), -sin(twist), sin(twist), cos(twist));
    var center = rot * (centered * 0.72) + vec2<f32>(0.5);
    center = clamp(center, vec2<f32>(0.02), vec2<f32>(0.98));
    // 25-tap two-ring blur keeps the veil soft without mipmaps.
    var sum = sample_cover(center) * 2.0;
    var weight = 2.0;
    let radius = 0.065 + 0.012 * sin(t * 1.4 + in.uv.y * 2.4);
    for (var i = 0; i < 12; i = i + 1) {
        let a = f32(i) / 12.0 * 6.2831853;
        let o = vec2<f32>(cos(a), sin(a)) / aspect;
        sum = sum + sample_cover(center + o * radius);
        sum = sum + sample_cover(center + o * radius * 0.45) * 0.8;
        weight = weight + 1.8;
    }
    var color = sum / weight;
    // Gentle brightening keeps the cover colours visible under the scrim.
    color = pow(color, vec3<f32>(0.98)) * 0.92;
    // Accent tint and vignette.
    let glow = 0.30 * exp(-length(centered * vec2<f32>(aspect, 1.0)) * 1.7);
    color = mix(color, uniforms.accent.rgb, 0.10 + 0.12 * glow);
    color = color * (0.78 + 0.22 * uniforms.intensity);
    let vignette = smoothstep(1.05, 0.30, length(centered * vec2<f32>(aspect, 1.0)));
    color = color * (0.72 + 0.28 * vignette);
    return vec4<f32>(color, 1.0);
}

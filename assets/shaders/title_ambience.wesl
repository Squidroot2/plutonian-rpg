import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(1) @binding(0)
var<uniform> phase: f32;

fn over(top: vec4<f32>, bottom: vec4<f32>) -> vec4<f32> {
    let out_a = top.a + bottom.a * (1.0 - top.a);
    if (out_a <= 0.00001) {
        return vec4<f32>(0.0);
    }
    let rgb = (top.rgb * top.a + bottom.rgb * bottom.a * (1.0 - top.a)) / out_a;
    return vec4<f32>(rgb, out_a);
}

// Gaussian mist stratum lying along a valley contour. The stratum's center
// heaves gently along x and inner wisps ripple through it; every temporal term
// uses an integer harmonic of `angle` (`TAU * phase`) so the loop seam matches.
fn mist_stratum(
    y: f32,
    qx: f32,
    center_y: f32,
    half_h: f32,
    angle: f32,
    seed: f32,
) -> f32 {
    let heave = sin(qx * 5.5 + angle + seed) * 0.020
        + sin(qx * 9.0 + 2.0 * angle + seed * 1.9) * 0.011;
    let dy = (y - (center_y + heave)) / half_h;
    let band = exp(-dy * dy);
    let ripple = sin(qx * 15.0 + angle + seed * 2.3) * 0.5
        + sin(qx * 24.0 + 2.0 * angle + seed * 4.1) * 0.3
        + sin(qx * 39.0 + 3.0 * angle + seed * 0.9) * 0.2;
    let wisps = 0.45 + 0.55 * smoothstep(-0.65, 0.80, ripple);
    return band * wisps;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let tau = 6.28318530718;
    let angle = fract(phase) * tau;
    let uv = in.uv;
    let size_y = max(in.size.y, 1.0);
    let aspect = in.size.x / size_y;
    let p = vec2<f32>(uv.x * aspect, uv.y);

    // Distant sky light: two undulating Gaussian aurora ribbons in the cold
    // sea-green and ice-cyan palette, kept clear of the menu side of the frame.
    let fade_x = smoothstep(0.34, 0.68, uv.x);
    let und1 = sin(uv.x * 6.5 - angle + 0.3) * 0.030
        + sin(uv.x * 11.0 + 2.0 * angle) * 0.014;
    let d1 = (uv.y - (0.165 + und1)) / 0.048;
    let fil1 = exp(-d1 * d1)
        * (0.45 + 0.55 * (0.5 + 0.5 * sin(uv.x * 19.0 - 2.0 * angle + 0.8)));

    let und2 = sin(uv.x * 5.0 - angle + 2.1) * 0.025
        + cos(uv.x * 9.0 + angle) * 0.015;
    let d2 = (uv.y - (0.215 + und2)) / 0.075;
    let fil2 = exp(-d2 * d2)
        * (0.40 + 0.60 * (0.5 + 0.5 * sin(uv.x * 13.0 - angle + 2.4)));

    let breath = 0.65 + 0.35 * sin(angle - 0.8);
    let aurora = (fil1 * 0.095 + fil2 * 0.060) * fade_x * breath;
    let aurora_rgb = mix(
        vec3<f32>(0.20, 0.50, 0.48),
        vec3<f32>(0.28, 0.58, 0.70),
        0.5 + 0.5 * sin(angle + 0.4)
    );
    var layer = vec4<f32>(aurora_rgb, aurora);

    // Faint halo around Charon, swelling once per cycle.
    let moon_d = length(vec2<f32>((uv.x - 0.839) * aspect, uv.y - 0.196));
    let halo = exp(-moon_d * moon_d * 120.0) * (0.5 + 0.5 * sin(angle + 2.2));
    layer = over(vec4<f32>(vec3<f32>(0.50, 0.66, 0.74), halo * 0.06), layer);

    // Two horizontal mist banks drifting from the mountains toward the settlement.
    let high_mask = smoothstep(0.26, 0.58, uv.x);
    let low_mask = smoothstep(0.38, 0.66, uv.x);
    let high_mist = mist_stratum(uv.y, p.x, 0.585, 0.065, angle, 1.7) * high_mask;
    let low_mist = mist_stratum(uv.y, p.x, 0.860, 0.110, angle, 4.3) * low_mask;

    // Mist picks up cold beacon cyan and restrained warm amber from nearby lamps.
    let beacon_d = length(vec2<f32>((uv.x - 0.648) * aspect, uv.y - 0.60));
    let beacon_tint = exp(-beacon_d * beacon_d * 30.0) * (0.75 + 0.25 * sin(angle + 0.5));
    let window_d = length(vec2<f32>((uv.x - 0.355) * aspect, uv.y - 0.835));
    let lamp_d = length(vec2<f32>((uv.x - 0.763) * aspect, uv.y - 0.75));
    let warm_d = min(window_d, lamp_d);
    let warm_tint = exp(-warm_d * warm_d * 60.0);

    let cold_mist = mix(
        vec3<f32>(0.56, 0.69, 0.78),
        vec3<f32>(0.46, 0.80, 0.86),
        beacon_tint * 0.55
    );
    let high_rgb = mix(cold_mist, vec3<f32>(0.70, 0.77, 0.82), 0.2);
    let low_rgb = mix(cold_mist, vec3<f32>(0.80, 0.68, 0.54), warm_tint * 0.40);

    layer = over(vec4<f32>(high_rgb, high_mist * 0.15), layer);
    layer = over(vec4<f32>(low_rgb, low_mist * 0.17), layer);
    return vec4<f32>(layer.rgb, clamp(layer.a, 0.0, 1.0));
}

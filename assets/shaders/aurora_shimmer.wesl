import bevy_pbr::render::forward_io::VertexOutput;

// Cycle and gain.
@group(constants::MATERIAL_BIND_GROUP) @binding(0)
var<uniform> state: vec4<f32>;

const TAU: f32 = 6.28318530718;

// Follow the curtains that `sky_map` in scripts/blender/firmament.py bakes into
// the panorama: its fold, lower edge and vertical falloff are repeated here.
// Only light is added, so the stars, dust lane and Charon never move.
@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let azimuth = TAU * in.uv.x;
    let v = 1.0 - in.uv.y;
    let altitude = v * 72.0 - 12.0;
    let fold = azimuth + 0.08 * sin(7.0 * azimuth) + 0.03 * sin(17.0 * azimuth + v * 2.0)
        + v * 0.16;
    let edge = 13.0 + 6.0 * sin(3.0 * fold) + 3.0 * sin(6.0 * fold + 0.8)
        + 1.2 * sin(14.0 * fold);
    let above = altitude - edge;
    let below = max(-above, 0.0);
    let curtain = exp(-max(above, 0.0) / 4.0 - below * below / 1.8)
        * (0.56 + 0.44 * cos(azimuth * 2.0 + 0.4));

    // Whole harmonics of the azimuth and cycle leave no seam in space or time.
    let turn = TAU * state.x;
    let swell = 0.6 * sin(5.0 * fold - turn) + 0.4 * sin(11.0 * fold + 2.0 * turn + 1.3);
    let rays = 0.72 + 0.28 * sin(47.0 * fold - 3.0 * turn);
    let light = curtain * smoothstep(-0.3, 1.0, swell) * rays * state.y;

    let crown = smoothstep(1.0, 9.0, above);
    let color = mix(vec3(0.004, 0.038, 0.027), vec3(0.020, 0.016, 0.042), crown);
    // Zero alpha makes premultiplied blending purely additive.
    return vec4(color * light, 0.0);
}

import bevy_pbr::render::{
    mesh_functions::get_world_from_local,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

struct Motes {
    color: vec4<f32>,
    // Half extents of the volume, then its vertical offset from the source.
    extent_offset: vec4<f32>,
    // Travel over one lifetime, then the wobble radius.
    drift_wobble: vec4<f32>,
    // Half width, half length, growth over a lifetime, near fade distance.
    shape: vec4<f32>,
    // Visible range, strength, animation cycle, and 1.0 for a volume that
    // wraps around the anchor instead of rising from its source.
    state: vec4<f32>,
    anchor: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0)
var<uniform> motes: Motes;

struct MoteVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) seed: vec3<f32>,
    @location(2) corner: vec2<f32>,
    // Rate in eighths of a cycle, and starting phase. Eighths keep every
    // repeating term continuous when the cycle wraps.
    @location(3) rate_phase: vec2<f32>,
}

struct MoteOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) alpha: f32,
}

const TAU: f32 = 6.28318530718;

struct Placement {
    position: vec3<f32>,
    alpha: f32,
    size: f32,
}

fn rising(in: MoteVertex) -> Placement {
    let world_from_source = get_world_from_local(in.instance_index);
    let scale = length(world_from_source[1].xyz);
    let origin = world_from_source[3].xyz;
    // Neighbouring sources share a mesh; their positions set them out of step.
    let phase = in.rate_phase.y + fract(dot(origin, vec3(0.37, 0.53, 0.71)));
    let age = fract(motes.state.z * in.rate_phase.x + phase);
    let sway = vec3(sin(TAU * (age + in.seed.x)), 0.0, cos(TAU * (age + in.seed.z)));

    var out: Placement;
    out.position = origin + scale * (
        vec3(0.0, motes.extent_offset.w, 0.0)
        + (in.seed * 2.0 - 1.0) * motes.extent_offset.xyz
        + motes.drift_wobble.xyz * age
        + motes.drift_wobble.w * sway
    );
    out.alpha = smoothstep(0.0, 0.25, age) * (1.0 - smoothstep(0.55, 1.0, age));
    out.size = mix(1.0, motes.shape.z, age);
    return out;
}

// Grains are fixed to the world and wrap at the edges of a box around the
// player, so walking moves through them instead of carrying them along.
fn blowing(in: MoteVertex, along: vec3<f32>, across: vec3<f32>) -> Placement {
    let cycle = motes.state.z;
    let size = 2.0 * motes.extent_offset.xyz;
    let anchor = motes.anchor.xyz + vec3(0.0, motes.extent_offset.w, 0.0);
    let cell = fract(vec3(
        in.seed.x + cycle * in.rate_phase.x - dot(anchor, along) / size.x,
        in.seed.y - cycle * 0.25 - anchor.y / size.y,
        in.seed.z - dot(anchor, across) / size.z,
    )) - 0.5;
    let flutter = motes.drift_wobble.w * sin(TAU * (cycle * 2.0 + in.rate_phase.y));

    var out: Placement;
    out.position = anchor + along * cell.x * size.x + across * (cell.z * size.z + flutter)
        + vec3(0.0, cell.y * size.y + flutter * 0.4, 0.0);
    let edge = 1.0 - smoothstep(vec3(0.35), vec3(0.5), abs(cell));
    // Loose ice stays low, and arrives in bands as gusts cross the ground.
    let height = 1.0 - 0.95 * smoothstep(-0.25, 0.2, cell.y);
    let gust = 0.5 + 0.5 * sin(TAU * (
        dot(out.position, along) / 23.0 + dot(out.position, across) / 41.0 - cycle
    ));
    out.alpha = edge.x * edge.y * edge.z * height * mix(0.25, 1.0, gust);
    out.size = 1.0;
    return out;
}

@vertex
fn vertex(in: MoteVertex) -> MoteOutput {
    let wraps = motes.state.w > 0.5;
    var mote: Placement;
    var side = view.world_from_view[0].xyz;
    var up = view.world_from_view[1].xyz;
    if (wraps) {
        let along = normalize(motes.drift_wobble.xyz);
        mote = blowing(in, along, vec3(-along.z, 0.0, along.x));
        up = along;
        side = normalize(cross(along, view.world_position - mote.position) + vec3(0.0, 1e-5, 0.0));
    } else {
        mote = rising(in);
    }

    let distance = distance(view.world_position, mote.position);
    let near = motes.shape.w;
    let range = motes.state.x;
    let alpha = mote.alpha * motes.color.a * motes.state.y
        * smoothstep(0.35 * near, near, distance)
        * (1.0 - smoothstep(0.6 * range, range, distance));

    // Collapse the quad of an invisible mote so it costs no fill.
    let half_size = motes.shape.xy * mote.size * step(0.002, alpha);
    let world = mote.position + side * in.corner.x * half_size.x + up * in.corner.y * half_size.y;

    var out: MoteOutput;
    out.position = position_world_to_clip(world);
    out.corner = in.corner;
    out.alpha = alpha;
    return out;
}

@fragment
fn fragment(in: MoteOutput) -> @location(0) vec4<f32> {
    let falloff = max(0.0, 1.0 - dot(in.corner, in.corner));
    return vec4(motes.color.rgb, in.alpha * falloff * falloff);
}

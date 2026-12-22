import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_functions::get_world_from_local,
    view_transformations::{frag_coord_to_ndc, position_ndc_to_world},
};
import bevy_pbr::prepass::utils::prepass_depth;

@group(constants::MATERIAL_BIND_GROUP) @binding(0)
var<uniform> radii_and_opacity: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    @if(DEPTH_PREPASS) {
        let depth = prepass_depth(in.position, 0u);
        let ndc = frag_coord_to_ndc(vec4(in.position.xy, depth, 1.0));
        let world_from_sole = get_world_from_local(in.instance_index);
        let offset = position_ndc_to_world(ndc) - world_from_sole[3].xyz;

        // Keep the footprint horizontal as the boot swings. Fade vertically
        // against the actual surface so lifting a foot cannot leave a mark.
        let right = normalize(world_from_sole[0].xz);
        let forward = vec2(-right.y, right.x);
        let local = vec3(dot(offset.xz, right), offset.y, dot(offset.xz, forward));
        let p = local / radii_and_opacity.xyz;
        let weight = max(0.0, 1.0 - dot(p, p));
        return vec4(0.0, 0.0, 0.0, radii_and_opacity.w * weight * weight);
    }
    @else {
        return vec4(0.0);
    }
}

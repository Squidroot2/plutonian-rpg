use super::recipe::Pose;
use crate::{
    player::{WEAPON_MASK_REFERENCE, add_weapon_mask_groups, preview_overlay_mask},
    weapon::ATTACK_CLIP_FPS,
};
use bevy::{gltf::Gltf, prelude::*};

pub(super) struct SampledPose {
    pub graph: AnimationGraph,
    pub base: (AnimationNodeIndex, f32),
    pub overlay: Option<(AnimationNodeIndex, f32)>,
}

impl SampledPose {
    pub(super) fn new(
        pose: &Pose,
        model: &Gltf,
        label: &str,
        clips: &Assets<AnimationClip>,
    ) -> Result<Self, String> {
        let (base_clip, base_time) = sample(model, label, clips, &pose.clip, pose.frame)?;
        let Some(overlay) = &pose.overlay else {
            let (graph, node) = AnimationGraph::from_clip(base_clip);
            return Ok(Self {
                graph,
                base: (node, base_time),
                overlay: None,
            });
        };
        let (overlay_clip, overlay_time) =
            sample(model, label, clips, &overlay.clip, overlay.frame)?;
        let mask = preview_overlay_mask(&overlay.clip)
            .ok_or_else(|| format!("{:?} has no unambiguous weapon overlay mask", overlay.clip))?;
        let reference = clips
            .get(animation(model, label, WEAPON_MASK_REFERENCE)?)
            .ok_or_else(|| format!("{WEAPON_MASK_REFERENCE} animation is unavailable"))?;
        let mut graph = AnimationGraph::new();
        add_weapon_mask_groups(&mut graph, reference)?;
        let base = graph.add_clip_with_mask(base_clip, mask.base(), 1.0, graph.root);
        let overlay = graph.add_clip_with_mask(overlay_clip, mask.overlay(), 1.0, graph.root);
        Ok(Self {
            graph,
            base: (base, base_time),
            overlay: Some((overlay, overlay_time)),
        })
    }
}

fn animation<'a>(
    model: &'a Gltf,
    label: &str,
    name: &str,
) -> Result<&'a Handle<AnimationClip>, String> {
    model
        .named_animations
        .get(name)
        .ok_or_else(|| format!("{label} has no animation named {name:?}"))
}

fn sample(
    model: &Gltf,
    label: &str,
    clips: &Assets<AnimationClip>,
    name: &str,
    frame: u16,
) -> Result<(Handle<AnimationClip>, f32), String> {
    let handle = animation(model, label, name)?;
    let duration = clips
        .get(handle)
        .ok_or_else(|| format!("{name:?} animation is unavailable"))?
        .duration();
    let time = f32::from(frame) / ATTACK_CLIP_FPS;
    if time > duration {
        return Err(format!(
            "Frame {frame} is after the end of {name:?} ({duration:.3} s)"
        ));
    }
    Ok((handle.clone(), time))
}

use super::recipe::{Filmstrip, MIN_FILMSTRIP_FRAMES, Pose};
use bevy::{gltf::Gltf, prelude::*};
use plutonian_rpg::runtime::{
    player::{WEAPON_MASK_REFERENCE, WeaponPoseMask, add_weapon_mask_groups, overlay_mask},
    weapon::{ATTACK_CLIP_FPS, Hand},
};

pub(super) struct SampledPose {
    pub graph: AnimationGraph,
    pub base: (AnimationNodeIndex, f32),
    pub overlay: Option<(AnimationNodeIndex, f32)>,
    pub scrub_node: AnimationNodeIndex,
    pub scrub_duration: f32,
}

impl SampledPose {
    pub(super) fn new(
        pose: &Pose,
        model: &Gltf,
        label: &str,
        clips: &Assets<AnimationClip>,
    ) -> Result<Self, String> {
        let (base_clip, base_time, base_duration) =
            sample(model, label, clips, &pose.clip, pose.frame)?;
        let Some(overlay) = &pose.overlay else {
            let (graph, node) = AnimationGraph::from_clip(base_clip);
            return Ok(Self {
                graph,
                base: (node, base_time),
                overlay: None,
                scrub_node: node,
                scrub_duration: base_duration,
            });
        };
        let (overlay_clip, overlay_time, overlay_duration) =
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
            scrub_node: overlay,
            scrub_duration: overlay_duration,
        })
    }
}

/// Compute evenly spaced seek times in seconds across a clip (or explicit frame window).
pub(super) fn filmstrip_times(duration: f32, filmstrip: Filmstrip) -> Result<Vec<f32>, String> {
    if !duration.is_finite() || duration < 0.0 {
        return Err(format!(
            "Animation clip duration must be non-negative (got {duration})"
        ));
    }
    if filmstrip.frames < MIN_FILMSTRIP_FRAMES {
        return Err(format!(
            "Filmstrip requires at least {MIN_FILMSTRIP_FRAMES} frames"
        ));
    }
    let start_time = filmstrip
        .start_frame
        .map_or(0.0, |frame| f32::from(frame) / ATTACK_CLIP_FPS);
    let end_time = filmstrip
        .end_frame
        .map_or(duration, |frame| f32::from(frame) / ATTACK_CLIP_FPS);
    if start_time > duration {
        return Err(format!(
            "Filmstrip start_frame ({start_time:.3} s) is after clip end ({duration:.3} s)"
        ));
    }
    if end_time > duration {
        return Err(format!(
            "Filmstrip end_frame ({end_time:.3} s) is after clip end ({duration:.3} s)"
        ));
    }
    if end_time < start_time {
        return Err("Filmstrip end_frame must not be earlier than start_frame".into());
    }
    let steps = f32::from(filmstrip.frames - 1);
    let span = end_time - start_time;
    Ok((0..filmstrip.frames)
        .map(|index| {
            if index + 1 == filmstrip.frames {
                end_time
            } else {
                start_time + span * (f32::from(index) / steps)
            }
        })
        .collect())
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
) -> Result<(Handle<AnimationClip>, f32, f32), String> {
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
    Ok((handle.clone(), time, duration))
}

fn preview_overlay_mask(clip: &str) -> Option<WeaponPoseMask> {
    // The shield art contract uses the off-hand mask; stance playback is integrated separately.
    if matches!(
        clip,
        "ShieldRaise" | "ShieldLower" | "ShieldBlockIdle" | "ShieldBlockedHit"
    ) {
        return Some(WeaponPoseMask::Arm(Hand::Off));
    }
    if clip == "PowerCast" {
        return Some(WeaponPoseMask::BothArms);
    }
    if clip == "FistMainPunch" {
        return Some(WeaponPoseMask::Arm(Hand::Main));
    }
    if clip == "FistOffPunch" {
        return Some(WeaponPoseMask::Arm(Hand::Off));
    }
    overlay_mask(clip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pistol_preview_masks_aim_as_both_arms_and_fire_or_reload_per_hand() {
        assert!(matches!(
            preview_overlay_mask("PistolMainAim"),
            Some(WeaponPoseMask::BothArms)
        ));
        assert!(matches!(
            preview_overlay_mask("PistolOffAim"),
            Some(WeaponPoseMask::BothArms)
        ));
        assert!(matches!(
            preview_overlay_mask("PistolMainFire"),
            Some(WeaponPoseMask::Arm(Hand::Main))
        ));
        assert!(matches!(
            preview_overlay_mask("PistolMainReload"),
            Some(WeaponPoseMask::Arm(Hand::Main))
        ));
        assert!(matches!(
            preview_overlay_mask("PistolOffFire"),
            Some(WeaponPoseMask::Arm(Hand::Off))
        ));
        assert!(matches!(
            preview_overlay_mask("PistolOffReload"),
            Some(WeaponPoseMask::Arm(Hand::Off))
        ));
        assert!(matches!(
            preview_overlay_mask("FistMainPunch"),
            Some(WeaponPoseMask::Arm(Hand::Main))
        ));
        assert!(matches!(
            preview_overlay_mask("FistOffPunch"),
            Some(WeaponPoseMask::Arm(Hand::Off))
        ));
    }

    #[test]
    fn filmstrip_times_span_clip_or_window_and_reject_out_of_bounds() {
        let full = filmstrip_times(
            1.0,
            Filmstrip {
                frames: 5,
                start_frame: None,
                end_frame: None,
            },
        )
        .expect("full-clip filmstrip");
        assert_eq!(full, vec![0.0, 0.25, 0.5, 0.75, 1.0]);

        let windowed = filmstrip_times(
            2.0,
            Filmstrip {
                frames: 3,
                start_frame: Some(6),
                end_frame: Some(18),
            },
        )
        .expect("windowed filmstrip");
        assert_eq!(windowed, vec![0.25, 0.5, 0.75]);

        let past_end = filmstrip_times(
            0.5,
            Filmstrip {
                frames: 4,
                start_frame: None,
                end_frame: Some(24),
            },
        )
        .expect_err("end_frame past clip duration");
        assert!(past_end.contains("after clip end"), "{past_end}");
    }
}

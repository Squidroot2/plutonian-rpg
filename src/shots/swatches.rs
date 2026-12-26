//! The swatch review: every colour a player may choose, one surface per
//! lineup, staged like the recognition review. People stand left to right in
//! registry order, so the authored colour is always on the left.
use super::roster::{Light, Shot};
use crate::{
    content::{
        AppearanceChoices, GrowthStyle, MarkingStyle, PlutonianAppearance, SurfaceRole, Swatch,
    },
    player::PlayerAppearance,
};

/// Everybody in the review, and the lineups that show them.
pub(super) fn plan() -> (Vec<PlutonianAppearance>, Vec<Shot>) {
    let mut looks = Vec::new();
    let mut shots = Vec::new();
    for role in SurfaceRole::ALL {
        let first = looks.len();
        looks.extend(role.swatches().iter().map(|swatch| look(role, swatch)));
        for light in Light::ALL {
            for rear in [false, true] {
                let facing = if rear { "rear" } else { "front" };
                shots.push(Shot {
                    file: format!("swatches-{}-{}-{facing}.png", role.key(), light.key()),
                    subjects: (first..looks.len()).collect(),
                    light,
                    rear,
                    walking: false,
                });
            }
        }
    }
    (looks, shots)
}

/// An otherwise neutral person wearing one swatch, with the piece it needs.
fn look(role: SurfaceRole, swatch: &Swatch) -> PlutonianAppearance {
    let mut choices = AppearanceChoices {
        growth: (role == SurfaceRole::Growth).then_some(GrowthStyle::BroadFan),
        marking: (role == SurfaceRole::Marking).then_some(MarkingStyle::TorsoWrap),
        ..AppearanceChoices::default()
    };
    choices.paint(role, swatch);
    PlayerAppearance::new(choices)
        .expect("every swatch is a valid player colour")
        .profile()
        .clone()
}

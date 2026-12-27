//! Contextual tutorial tip for Ilo's belt lantern.

use super::tutorial::{TipId, TipPriority, TipRequest, TutorialTips};
use bevy::prelude::*;
use plutonian_game::{
    GameState,
    combat::{CombatState, Dead},
    content::ContentId,
    controls::Control,
    lantern::LanternState,
    player::Player,
    world::lighting::LightingState,
};

const TIP_LESSON: ContentId = ContentId::new("ilos_lantern");

pub const LANTERN_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("toggle_lantern"));

const LANTERN_TIP: TipRequest = TipRequest {
    id: LANTERN_TIP_ID,
    priority: TipPriority::Normal,
    controls: &[Control::Lantern],
    objective: None,
};

/// Show the lantern toggle tip once Ilo's lantern is restored and no fight is
/// under way. If the tip times out, re-arm it the next time the player enters
/// somewhere dark. Retire it permanently once the lantern has ever been lit.
pub(super) fn sync_lantern_tip(
    state: Res<State<GameState>>,
    combat: Option<Res<CombatState>>,
    lighting: Option<Res<LightingState>>,
    player: Query<&LanternState, (With<Player>, Without<Dead>)>,
    tips: Option<ResMut<TutorialTips>>,
    mut was_dark: Local<bool>,
) {
    let Some(mut tips) = tips else {
        return;
    };
    let in_dark = lighting
        .as_deref()
        .is_some_and(|lighting| lighting.target_profile.is_dark());
    let entered_dark = in_dark && !*was_dark;
    *was_dark = in_dark;

    if *state.get() != GameState::Playing {
        return;
    }
    let Ok(lantern) = player.single() else {
        return;
    };
    if !lantern.owned || !lantern.restored || lantern.ever_lit {
        if tips.can_retire(LANTERN_TIP_ID) {
            tips.retire(LANTERN_TIP_ID);
        }
        return;
    }
    if !tips.is_enabled() {
        return;
    }
    if tips.is_exhausted(LANTERN_TIP_ID) {
        if entered_dark {
            tips.rearm_exhausted(LANTERN_TIP_ID);
        } else {
            return;
        }
    }
    if combat.as_deref() == Some(&CombatState::Engaged) {
        if tips.can_withdraw(LANTERN_TIP_ID) {
            tips.withdraw(LANTERN_TIP_ID);
        }
        return;
    }
    if !tips.has_entry(LANTERN_TIP_ID) || tips.is_pending_withdraw(LANTERN_TIP_ID) {
        tips.request(LANTERN_TIP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tutorial::{TIP_REARM_COOLDOWN_SECONDS, TIP_VISIBLE_SECONDS, TutorialPlugin};
    use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};
    use plutonian_game::{
        combat::CombatState,
        controls::Keybinds,
        dialogue::Dialogue,
        world::lighting::{LightingProfileId, LightingState},
    };
    use std::time::Duration;

    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .init_state::<GameState>()
            .init_resource::<Keybinds>()
            .init_resource::<Dialogue>()
            .init_resource::<CombatState>()
            .init_resource::<LightingState>()
            .add_plugins(TutorialPlugin);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app
    }

    fn visible_tip(app: &App) -> Option<TipId> {
        app.world()
            .resource::<TutorialTips>()
            .visible_tip()
            .map(|tip| tip.id)
    }

    fn advance(app: &mut App, seconds: f32) {
        let ticks = (seconds * 10.0).ceil().max(1.0);
        let mut elapsed = 0.0;
        while elapsed < ticks {
            app.update();
            elapsed += 1.0;
        }
    }

    #[test]
    fn lantern_tip_waits_for_combat_rearms_in_dark_and_retires_after_lighting() {
        let mut app = test_app();
        let player = app
            .world_mut()
            .spawn((Player::default(), LanternState::default()))
            .id();

        // Dead/unowned lantern never shows the tip.
        app.update();
        assert_eq!(visible_tip(&app), None);

        // Restoring while in combat waits until the fight ends.
        *app.world_mut().resource_mut::<CombatState>() = CombatState::Engaged;
        *app.world_mut()
            .get_mut::<LanternState>(player)
            .expect("lantern") = LanternState {
            owned: true,
            restored: true,
            ever_lit: false,
            lit: false,
        };
        app.update();
        assert_eq!(visible_tip(&app), None);

        *app.world_mut().resource_mut::<CombatState>() = CombatState::Clear;
        app.update();
        assert_eq!(visible_tip(&app), Some(LANTERN_TIP_ID));

        // Missing the tip exhausts it until the player enters somewhere dark.
        advance(&mut app, TIP_VISIBLE_SECONDS + 1.0);
        assert_eq!(visible_tip(&app), None);
        assert!(
            app.world()
                .resource::<TutorialTips>()
                .is_exhausted(LANTERN_TIP_ID)
        );

        // Combat in a bright area must not re-arm an exhausted tip.
        *app.world_mut().resource_mut::<CombatState>() = CombatState::Engaged;
        app.update();
        *app.world_mut().resource_mut::<CombatState>() = CombatState::Clear;
        advance(&mut app, TIP_REARM_COOLDOWN_SECONDS + 1.0);
        assert_eq!(visible_tip(&app), None);

        app.world_mut()
            .resource_mut::<LightingState>()
            .target_profile = LightingProfileId::SawjawCave;
        app.update();
        assert_eq!(visible_tip(&app), Some(LANTERN_TIP_ID));

        // Once ever lit, the tip retires for good even when entering dark again.
        app.world_mut()
            .get_mut::<LanternState>(player)
            .expect("lantern")
            .toggle();
        advance(&mut app, TIP_VISIBLE_SECONDS + 1.0);
        assert_eq!(visible_tip(&app), None);
        app.world_mut()
            .resource_mut::<LightingState>()
            .target_profile = LightingProfileId::SurfaceTrail;
        app.update();
        app.world_mut()
            .resource_mut::<LightingState>()
            .target_profile = LightingProfileId::HushcapCaverns;
        app.update();
        assert_eq!(visible_tip(&app), None);
    }
}

use crate::{
    GameState,
    charger_roach::{ChargerPhase, ChargerPursuit},
    clan::{ClanCasterAction, ClanHunterAction},
    combat::Dead,
    enemy::{MeleePhase, MeleePursuit, ranged::RangedAttack},
    guard::{GuardPost, outpost_defends},
    gullet_moth::{BoundedFlight, FlightPhase},
    hostility::{DefenseGroup, Hostility},
    player::Player,
    sawjaw::{SawjawFlight, SawjawPhase},
    spitter_roach::{SpitterPhase, SpitterPursuit},
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

/// Immediate player engagement. Consumers own any delay after disengagement.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CombatState {
    #[default]
    Clear,
    Engaged,
}

pub(super) fn update_engagement(
    state: Res<State<GameState>>,
    threats: Threats,
    mut combat: ResMut<CombatState>,
) {
    let next = match state.get() {
        GameState::Playing if threats.engaged() => CombatState::Engaged,
        // Menus freeze the encounter until the next gameplay update.
        GameState::Paused
        | GameState::Console
        | GameState::Looting
        | GameState::Storage
        | GameState::Trading
        | GameState::Crafting
        | GameState::SleepMenu
        | GameState::Sleeping => return,
        _ => CombatState::Clear,
    };
    combat.set_if_neq(next);
}

#[derive(SystemParam)]
pub(super) struct Threats<'w, 's> {
    melee: Query<'w, 's, &'static MeleePursuit, Without<Dead>>,
    chargers: Query<'w, 's, &'static ChargerPursuit, Without<Dead>>,
    spitters: Query<'w, 's, &'static SpitterPursuit, Without<Dead>>,
    rooted: Query<'w, 's, &'static RangedAttack, Without<Dead>>,
    moths: Query<'w, 's, &'static BoundedFlight, Without<Dead>>,
    sawjaws: Query<'w, 's, &'static SawjawFlight, Without<Dead>>,
    guards: Query<'w, 's, (), (With<GuardPost>, Without<Dead>)>,
    casters: Query<'w, 's, &'static ClanCasterAction, Without<Dead>>,
    hunters: Query<'w, 's, (&'static ClanHunterAction, &'static DefenseGroup), Without<Dead>>,
    hostility: Option<Res<'w, Hostility>>,
    player: Query<'w, 's, &'static Transform, With<Player>>,
}

impl Threats<'_, '_> {
    fn engaged(&self) -> bool {
        self.melee
            .iter()
            .any(|e| !matches!(e.phase, MeleePhase::Waiting | MeleePhase::Returning))
            || self
                .chargers
                .iter()
                .any(|e| !matches!(e.phase, ChargerPhase::Waiting | ChargerPhase::Returning))
            || self
                .spitters
                .iter()
                .any(|e| !matches!(e.phase, SpitterPhase::Waiting | SpitterPhase::Returning))
            || self.rooted.iter().any(RangedAttack::engaged)
            || self
                .moths
                .iter()
                .any(|e| !matches!(e.phase, FlightPhase::Patrol | FlightPhase::Returning))
            || self
                .sawjaws
                .iter()
                .any(|e| !matches!(e.phase, SawjawPhase::Roosting | SawjawPhase::Returning))
            || (!self.guards.is_empty()
                && self.hostility.as_deref().is_some_and(|hostility| {
                    self.player
                        .single()
                        .is_ok_and(|pose| outpost_defends(hostility, pose.translation))
                }))
            || self.casters.iter().any(ClanCasterAction::engaged)
            || (self.hunters.iter().any(|(action, group)| {
                action.is_chasing()
                    && self
                        .hostility
                        .as_deref()
                        .is_some_and(|hostility| hostility.is_hostile(*group))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{combat::CombatPlugin, dialogue::Dialogue, guard::OUTPOST_GROUP};
    use bevy::state::app::StatesPlugin;

    #[test]
    fn guard_engagement_survives_pause_and_ends_on_transfer_or_last_guard_death() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<Dialogue>()
            .init_resource::<Hostility>();
        app.world_mut()
            .resource_mut::<Hostility>()
            .raise(OUTPOST_GROUP);
        app.world_mut()
            .spawn((Player::default(), Transform::default()));
        let west = app.world_mut().spawn(GuardPost::West).id();
        let east = app.world_mut().spawn(GuardPost::East).id();
        let step = |app: &mut App, state, expected| {
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(state);
            app.update();
            assert_eq!(*app.world().resource::<CombatState>(), expected);
        };
        step(&mut app, GameState::Playing, CombatState::Engaged);
        step(&mut app, GameState::Paused, CombatState::Engaged);
        step(&mut app, GameState::Playing, CombatState::Engaged);
        step(&mut app, GameState::Transferring, CombatState::Clear);
        app.world_mut().entity_mut(west).insert(Dead);
        step(&mut app, GameState::Playing, CombatState::Engaged);
        app.world_mut().entity_mut(east).insert(Dead);
        step(&mut app, GameState::Playing, CombatState::Clear);
    }
}

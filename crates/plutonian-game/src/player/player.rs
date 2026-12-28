use super::{animation, petting, progression};
pub use petting::Petting;
pub(crate) use petting::{
    advance_petting, caravan_parked_and_ready, clear_petting, pet_approach_allowed,
    resolve_pet_stance,
};
pub use progression::{CharacterProgress, SavedProgress};

use crate::{
    GameState,
    attributes::{
        AttributeRanks, CarryLimits, MeleeDamageMultiplier, MovementCosts, PowerStrengthMultiplier,
        RangedDamageMultiplier,
    },
    combat::{CombatSystems, Dead, Defense, Health, HealthRecovery, Uumma},
    content::{AppearanceChoices, Items, PlutonianAppearance},
    equipment::Equipment,
    interaction::InteractionSystems,
    inventory::Inventory,
    ranged::RangedCycle,
    weapon::{WeaponAttack, WeaponStance},
    world::AreaId,
};
use bevy::prelude::*;

pub use super::movement::PLAYER_COLLIDER_LENGTH;
use super::movement::PLAYER_HIT_PROTECTION_SECONDS;
pub use super::movement::PLUTONIAN_COLLIDER_RADIUS_M;
#[cfg(any(test, feature = "test-support"))]
pub use super::movement::WALK_SPEED;
#[cfg(test)]
use super::movement::{AIR_CONTROL_ACCEL_MPS2, SPRINT_SPEED};
pub use super::movement::{
    DODGE_KEY, Dodge, MovementInput, MovementTuning, PLAYER_GROUND_OFFSET, Pace, Stamina,
    TuningEdit, TuningField, TuningTrial, WALK_STAMINA_RECOVERY_FACTOR, input,
};
use super::movement::{FootstepCadence, footsteps};
pub(crate) use super::movement::{SPRINT_STAMINA_PER_SECOND, face_camera, movement};
pub use animation::{
    ACTOR_DEATH_CLIP, CLIPS, PET_VELLIK, PET_VELLIK_CLIP, PROFILE_CLIPS, SWORD_SLASH_CLIPS,
    WEAPON_ARM_BONES, directional_walk_clips, profile_clips,
};
pub use animation::{ActorVisual, AnimationLibrary, NpcGait, bind_actor_animation, idle_clip_name};
#[cfg(any(test, feature = "test-support"))]
pub use animation::{Gait, PISTOL_MAIN_AIM_CLIP, PISTOL_MAIN_FIRE_CLIP};
pub use animation::{
    PetVellikContract, ProfileClips, WEAPON_MASK_REFERENCE, WeaponPoseMask, add_weapon_mask_groups,
    overlay_mask,
};
pub(crate) use animation::{add_weapon_animation_masks, grip_profile};
use animation::{animate, freeze, resume};

pub struct PlayerPlugin;
impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MovementInput>()
            .init_resource::<MovementTuning>()
            .add_systems(OnEnter(GameState::Console), freeze)
            .add_systems(OnEnter(GameState::Paused), freeze)
            .add_systems(OnEnter(GameState::Looting), freeze)
            .add_systems(OnEnter(GameState::Storage), freeze)
            .add_systems(OnEnter(GameState::Trading), freeze)
            .add_systems(OnEnter(GameState::Crafting), freeze)
            .add_systems(OnEnter(GameState::SleepMenu), freeze)
            .add_systems(OnEnter(GameState::Sleeping), freeze)
            .add_systems(OnEnter(GameState::Transferring), freeze)
            .add_systems(OnExit(GameState::Console), resume)
            .add_systems(OnExit(GameState::Paused), resume)
            .add_systems(OnExit(GameState::Looting), resume)
            .add_systems(OnExit(GameState::Storage), resume)
            .add_systems(OnExit(GameState::Trading), resume)
            .add_systems(OnExit(GameState::Crafting), resume)
            .add_systems(OnExit(GameState::SleepMenu), resume)
            .add_systems(OnExit(GameState::Sleeping), resume)
            .add_systems(OnExit(GameState::Transferring), resume)
            .add_systems(OnExit(GameState::Playing), clear_petting)
            .add_systems(
                PreUpdate,
                input
                    .after(crate::pause::PauseInputSystems)
                    .run_if(crate::world::transfer::input_unlocked)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(FixedUpdate, movement.run_if(in_state(GameState::Playing)))
            .add_systems(Update, footsteps.run_if(in_state(GameState::Playing)))
            .add_systems(
                Update,
                (advance_petting, face_camera)
                    .chain()
                    .after(InteractionSystems)
                    .before(CombatSystems::Detect)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                sync_defense
                    .after(CombatSystems::Detect)
                    .before(CombatSystems::Resolve)
                    .run_if(resource_exists::<Items>),
            )
            .add_systems(
                Update,
                animate
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
/// Maximum character count for a player name.
/// The title-screen entry cap and its error message share this limit,
/// so the three cannot drift apart.
pub const MAX_PLAYER_NAME_CHARS: usize = 24;

/// The player's validated, immutable identity for this run.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct PlayerName(pub String);

impl PlayerName {
    pub fn valid(name: &str) -> bool {
        !name.is_empty()
            && name.trim() == name
            && name.chars().count() <= MAX_PLAYER_NAME_CHARS
            && name.chars().all(|c| c.is_alphanumeric() || c == ' ')
    }
}

#[derive(Resource, Default)]
pub struct NewPlayerName(pub String);

/// The background chosen on the title screen for the run being created.
/// `None` outside the creation flow; the arena keeps its fixed baseline then.
#[derive(Resource, Default)]
pub struct NewBackground(pub Option<crate::content::BackgroundId>);

/// Visual scales a player may choose: the spread of the authored roster,
/// tighter than the NPC catalog allows because the camera and collider are
/// tuned for the neutral body.
pub const PLAYER_APPEARANCE_SCALE: std::ops::RangeInclusive<f32> = 0.88..=1.12;

/// The player's validated look for this run, saved with their identity.
/// The visual child carries its own copy for the shared appearance binder.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct PlayerAppearance(PlutonianAppearance);

impl PlayerAppearance {
    pub fn new(choices: AppearanceChoices) -> Result<Self, String> {
        PlutonianAppearance::new(choices, PLAYER_APPEARANCE_SCALE).map(Self)
    }

    pub fn profile(&self) -> &PlutonianAppearance {
        &self.0
    }
}

/// The look chosen for the run being created, neutral until one is chosen.
#[derive(Resource, Default)]
pub struct NewAppearance(pub PlayerAppearance);

#[derive(Component, Default)]
#[require(PlayerAppearance)]
#[require(Dodge, Health = Health::new(AttributeRanks::default().effects().health), Defense, crate::combat::HitProtection = crate::combat::HitProtection::new(PLAYER_HIT_PROTECTION_SECONDS))]
#[require(HealthRecovery = HealthRecovery::character(AttributeRanks::default().effects().health_per_second))]
#[require(
    Uumma = Uumma::new(
        AttributeRanks::default().effects().uumma,
        AttributeRanks::default().effects().uumma_per_second
    )
)]
#[require(
    AttributeRanks,
    CharacterProgress,
    crate::experience::Experience,
    crate::trading::Scrip,
    CarryLimits,
    MovementCosts,
    MeleeDamageMultiplier,
    RangedDamageMultiplier,
    PowerStrengthMultiplier,
    crate::attributes::BlockCostMultiplier,
    crate::attributes::PriceMultiplier
)]
#[require(
    Stamina,
    WeaponStance,
    WeaponAttack,
    crate::blocking::BlockStance,
    RangedCycle,
    crate::powers::KnownPowers,
    crate::order::OrderRank,
    crate::skills::SkillRanks,
    crate::skills::SkillModifiers,
    crate::inventory::EquippedConsumable,
    crate::crafting::KnownRecipes,
    crate::food::Meal,
    crate::experience::DiscoveredLocations,
    crate::experience::VisitedAreas,
    crate::experience::LastDiscovery,
    crate::powers::CastCycle,
    crate::consumables::DrinkCycle,
    crate::lantern::LanternState,
    Petting,
    FootstepCadence,
    Inventory,
    Equipment
)]
pub struct Player {
    pub area: AreaId,
    /// Where the player last entered the current Area: a transfer
    /// landing, a checkpoint bed, or the start of a new run. Falling
    /// outside the map returns the player here, keeping live progress.
    pub(crate) area_entry_pose: Option<Transform>,
    pub velocity: Vec3,
    pub grounded: bool,
    pub pace: Pace,
    pub run_enabled: bool,
    pub sprint_exhausted: bool,
    pub(super) jumping: bool,
    pub(super) movement_direction: Vec2,
}
/// Access to the current player’s actor-owned data in systems.
pub type PlayerRead<'w, 's, T> = Single<'w, 's, Ref<'static, T>, With<Player>>;
pub type PlayerWrite<'w, 's, T> = Single<'w, 's, &'static mut T, With<Player>>;

pub trait PlayerWorldExt {
    fn player_entity(&self) -> Entity;
    fn actor_data<T: Component>(&self) -> &T;
    fn actor_data_mut<T: Component<Mutability = bevy::ecs::component::Mutable>>(
        &mut self,
    ) -> Mut<'_, T>;
    fn set_player_data(&mut self, data: impl Bundle);
}

impl PlayerWorldExt for World {
    fn player_entity(&self) -> Entity {
        self.try_query_filtered::<Entity, With<Player>>()
            .expect("a player must have been spawned")
            .single(self)
            .expect("this operation requires one player")
    }

    fn actor_data<T: Component>(&self) -> &T {
        self.get::<T>(self.player_entity())
            .expect("the component belongs to the player")
    }

    fn actor_data_mut<T: Component<Mutability = bevy::ecs::component::Mutable>>(
        &mut self,
    ) -> Mut<'_, T> {
        let player = self.player_entity();
        self.get_mut::<T>(player)
            .expect("the mutable component belongs to the player")
    }

    fn set_player_data(&mut self, data: impl Bundle) {
        let player = self.player_entity();
        self.entity_mut(player).insert(data);
    }
}

impl Player {
    /// Reset motion at `start`. Callers that cross Areas set `area` and
    /// `area_entry_pose` themselves; this never changes either.
    pub fn respawn(&mut self, dodge: &mut Dodge, transform: &mut Transform, start: Vec3) {
        transform.translation = start;
        self.velocity = Vec3::ZERO;
        self.jumping = false;
        self.grounded = false;
        self.pace = Pace::Walk;
        self.movement_direction = Vec2::ZERO;
        *dodge = Dodge::default();
    }
}

pub(crate) fn sync_defense(
    items: Res<Items>,
    mut actors: Query<(
        Ref<Equipment>,
        Option<Ref<crate::blocking::BlockStance>>,
        &mut Defense,
    )>,
) {
    for (equipment, block, mut armor) in &mut actors {
        if equipment.is_changed() || block.as_ref().is_some_and(Ref::is_changed) || armor.is_added()
        {
            let blocking = block.as_ref().is_some_and(|b| b.is_blocking());
            armor.set_if_neq(Defense(equipment.total_defense(&items, blocking)));
        }
    }
}

/// A newly dead player ends the run.
pub(crate) fn request_game_over(
    players: Query<(), (With<Player>, Added<Dead>)>,
    mut next: ResMut<NextState<GameState>>,
) {
    if !players.is_empty() {
        next.set(GameState::GameOver);
    }
}

#[cfg(test)]
mod tests {
    use super::super::movement::{RUN_SPEED, WALK_SPEED};
    use super::*;
    use crate::content::test_items;
    use crate::{
        camera::Orbit,
        controls::{Control, Keybinds},
        dialogue::Dialogue,
        world::WorldLayout,
    };
    use crate::{
        combat::{CombatPlugin, Hit},
        inventory::ItemKind,
        test_app::{base_app, finish_app, spawn_player, spawn_primary_window, spawn_static_floor},
        weapon::WeaponPlugin,
    };
    use avian3d::prelude::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    const STEP: Duration = Duration::from_micros(15_625);

    fn player_attack(app: &App, player: Entity) -> &WeaponAttack {
        app.world()
            .get::<WeaponAttack>(player)
            .expect("the test player must have its required attack component")
    }

    fn test_app() -> (App, Entity) {
        let mut app = base_app(STEP);
        app.insert_resource(WorldLayout::SmokeArena)
            .init_resource::<Dialogue>()
            .init_resource::<Orbit>()
            .init_resource::<MovementInput>()
            .init_resource::<Keybinds>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins((CombatPlugin, WeaponPlugin))
            .add_systems(PreUpdate, input.run_if(in_state(GameState::Playing)))
            .add_systems(FixedUpdate, movement.run_if(in_state(GameState::Playing)))
            .add_systems(Update, footsteps.run_if(in_state(GameState::Playing)))
            .add_systems(Update, face_camera.before(CombatSystems::Detect))
            .add_systems(OnEnter(GameState::Paused), freeze);
        spawn_primary_window(&mut app);
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app);
        finish_app(&mut app, 3);
        assert!(
            app.world()
                .get::<Player>(player)
                .is_some_and(|player| player.grounded)
        );
        (app, player)
    }

    fn test_app_big_floor() -> (App, Entity) {
        let mut app = base_app(STEP);
        app.insert_resource(WorldLayout::SmokeArena)
            .init_resource::<Dialogue>()
            .init_resource::<Orbit>()
            .init_resource::<MovementInput>()
            .init_resource::<Keybinds>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins((CombatPlugin, WeaponPlugin))
            .add_systems(PreUpdate, input.run_if(in_state(GameState::Playing)))
            .add_systems(FixedUpdate, movement.run_if(in_state(GameState::Playing)))
            .add_systems(Update, footsteps.run_if(in_state(GameState::Playing)))
            .add_systems(Update, face_camera.before(CombatSystems::Detect))
            .add_systems(OnEnter(GameState::Paused), freeze);
        spawn_primary_window(&mut app);
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(100.0, 0.2, 100.0),
            Transform::from_xyz(0.0, -0.1, -40.0),
        ));
        let player = spawn_player(&mut app);
        finish_app(&mut app, 3);
        assert!(
            app.world()
                .get::<Player>(player)
                .is_some_and(|player| player.grounded)
        );
        (app, player)
    }

    fn tick(app: &mut App, count: usize) {
        for _ in 0..count {
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .clear();
        }
    }

    fn press(app: &mut App, keys: &[KeyCode]) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for &key in keys {
            input.press(key);
        }
    }

    fn release(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(key);
    }

    fn transform(app: &App, player: Entity) -> Transform {
        *app.world()
            .get::<Transform>(player)
            .expect("the movement fixture must have a transform")
    }

    fn active(app: &App, player: Entity) -> bool {
        app.world()
            .get::<Dodge>(player)
            .expect("Player must supply its Dodge component")
            .active()
    }

    fn dodge_ready(app: &App, player: Entity) -> bool {
        app.world()
            .get::<Dodge>(player)
            .expect("Player must supply its Dodge component")
            .ready()
    }

    fn stamina(app: &App, player: Entity) -> f64 {
        app.world()
            .get::<Stamina>(player)
            .expect("Player must supply its Stamina component")
            .current()
    }

    fn horizontal(app: &App, player: Entity) -> Vec3 {
        let velocity = app
            .world()
            .get::<Player>(player)
            .expect("the movement fixture must have a controller")
            .velocity;
        Vec3::new(velocity.x, 0.0, velocity.z)
    }

    fn pace_of(app: &App, player: Entity) -> Pace {
        app.world()
            .get::<Player>(player)
            .expect("the movement fixture must have a controller")
            .pace
    }

    fn is_grounded(app: &App, player: Entity) -> bool {
        app.world()
            .get::<Player>(player)
            .expect("the movement fixture must have a controller")
            .grounded
    }

    fn equip_spear(app: &mut App) {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::FieldSpear, 1, crate::content::test_items()));
        assert_eq!(
            app.world_mut().actor_data_mut::<Equipment>().equip(
                &mut bag,
                ItemKind::FieldSpear,
                10,
                5,
                test_items()
            ),
            Ok(true)
        );
    }

    #[test]
    fn player_name_at_the_character_limit_is_valid_and_over_it_is_not() {
        let at_limit = "a".repeat(MAX_PLAYER_NAME_CHARS);
        let over_limit = "a".repeat(MAX_PLAYER_NAME_CHARS + 1);
        assert!(PlayerName::valid(&at_limit));
        assert!(!PlayerName::valid(&over_limit));
    }

    #[test]
    fn only_rank_100_can_dodge_or_jump_at_empty_stamina() {
        use crate::{attributes::AttributeId, player::SavedProgress};

        for rank in [99, 100] {
            for key in [DODGE_KEY, KeyCode::Space] {
                let (mut app, player) = test_app();
                let ranks = AttributeRanks::default().with_rank(AttributeId::Agility, rank);
                let profile = SavedProgress::capture(
                    &ranks,
                    CharacterProgress::default(),
                    &crate::skills::SkillRanks::default(),
                );
                app.world_mut()
                    .entity_mut(player)
                    .insert(profile.player_components(
                        crate::food::Meal::default(),
                        crate::content::test_skills(),
                    ));
                app.world_mut()
                    .get_mut::<Stamina>(player)
                    .expect("player must have stamina")
                    .set_current(0.0);
                press(&mut app, &[key]);
                tick(&mut app, 1);
                let controller = app
                    .world()
                    .get::<Player>(player)
                    .expect("player controller");
                let moved = if key == DODGE_KEY {
                    active(&app, player)
                } else {
                    controller.jumping
                };
                assert_eq!(moved, rank == 100);
                if moved {
                    assert_eq!(stamina(&app, player), 0.0);
                }
            }
        }
    }

    #[test]
    fn jump_costs_stamina_once_and_recovery_begins_on_landing() {
        let (mut app, player) = test_app();
        press(&mut app, &[KeyCode::Space]);
        tick(&mut app, 1);
        assert_eq!(stamina(&app, player), 80.0);
        release(&mut app, KeyCode::Space);
        press(&mut app, &[KeyCode::Space]);
        tick(&mut app, 32);
        assert_eq!(stamina(&app, player), 80.0);

        for _ in 0..128 {
            tick(&mut app, 1);
            if app
                .world()
                .get::<Player>(player)
                .is_some_and(|p| p.grounded)
            {
                assert_eq!(stamina(&app, player), 80.0 + 25.0 * STEP.as_secs_f64());
                return;
            }
            assert_eq!(stamina(&app, player), 80.0);
        }
        panic!("the player must land within two seconds of jumping");
    }

    #[test]
    fn walking_up_a_ramp_does_not_build_up_jump_velocity() {
        let (mut app, player) = test_app();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 0.2, 2.4),
            Transform::from_xyz(0.0, 0.5, -1.5)
                .with_rotation(Quat::from_rotation_x(30_f32.to_radians())),
        ));
        app.world_mut().resource_mut::<Orbit>().yaw = 0.25;
        tick(&mut app, 2);
        let start = transform(&app, player).translation;

        press(&mut app, &[KeyCode::KeyW]);
        for _ in 0..48 {
            tick(&mut app, 1);
            let velocity = app
                .world()
                .get::<Player>(player)
                .expect("the ramp fixture must have a player")
                .velocity;
            assert!(velocity.y <= 0.0, "ramp contact added upward velocity");
        }
        assert!(transform(&app, player).translation.y > start.y + 0.5);
    }

    #[test]
    fn exhausted_sprint_waits_for_a_new_press_while_walking_recovers_stamina() {
        let (mut app, player) = test_app();
        press(&mut app, &[KeyCode::KeyW, KeyCode::ShiftLeft]);
        tick(&mut app, 64);
        assert_eq!(stamina(&app, player), 86.0);
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("Player must supply its Stamina component")
            .set_current(0.25);
        tick(&mut app, 2);
        assert_eq!(stamina(&app, player), 0.0);

        press(&mut app, &[KeyCode::Space, DODGE_KEY]);
        tick(&mut app, 16);
        assert_eq!(stamina(&app, player), 3.125);
        let controller = app
            .world()
            .get::<Player>(player)
            .expect("the movement fixture must have a controller");
        assert_eq!(controller.pace, Pace::Walk);
        assert_eq!(controller.velocity.z, -WALK_SPEED);
        assert!(controller.grounded);
        assert!(!active(&app, player));

        release(&mut app, KeyCode::ShiftLeft);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        tick(&mut app, 1);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
        press(&mut app, &[KeyCode::ShiftLeft]);
        tick(&mut app, 1);
        assert_eq!(stamina(&app, player), 3.125 - 14.0 * STEP.as_secs_f64());
        assert!(
            app.world()
                .get::<Player>(player)
                .is_some_and(|p| p.pace == Pace::Sprint)
        );
    }

    #[test]
    fn caps_lock_toggles_the_movement_pace_and_running_holds_stamina_steady() {
        let (mut app, player) = test_app();
        assert!(
            app.world_mut()
                .get_mut::<Stamina>(player)
                .expect("Player must supply its Stamina component")
                .try_spend(50.0)
        );
        let velocity = |app: &App| {
            app.world()
                .get::<Player>(player)
                .expect("the movement fixture must have a controller")
                .velocity
                .xz()
        };
        press(&mut app, &[KeyCode::KeyD]);
        tick(&mut app, 16);
        assert_eq!(velocity(&app), Vec2::X * WALK_SPEED);
        assert_eq!(stamina(&app, player), 53.125);

        press(&mut app, &[KeyCode::CapsLock]);
        tick(&mut app, 16);
        assert_eq!(velocity(&app), Vec2::X * RUN_SPEED);
        assert_eq!(stamina(&app, player), 53.125);
        release(&mut app, KeyCode::KeyD);
        tick(&mut app, 32);
        assert_eq!(stamina(&app, player), 65.625);

        release(&mut app, KeyCode::CapsLock);
        press(&mut app, &[KeyCode::CapsLock, KeyCode::KeyW]);
        tick(&mut app, 16);
        assert_eq!(velocity(&app), Vec2::NEG_Y * WALK_SPEED);
        assert_eq!(stamina(&app, player), 68.75);
    }

    #[test]
    fn movement_uses_the_rebound_forward_key() {
        let (mut app, player) = test_app();
        app.world_mut()
            .resource_mut::<Keybinds>()
            .assign(
                Control::Forward,
                crate::controls::KeybindSlot::Primary,
                crate::controls::Binding::Key(KeyCode::ArrowUp),
            )
            .expect("the up arrow must be available for forward movement");

        let start = transform(&app, player).translation.z;
        press(&mut app, &[KeyCode::KeyW]);
        tick(&mut app, 3);
        assert_eq!(transform(&app, player).translation.z, start);
        press(&mut app, &[KeyCode::ArrowUp]);
        tick(&mut app, 3);
        assert!(transform(&app, player).translation.z < start - 0.1);
    }

    #[test]
    fn idle_player_faces_camera_yaw_even_without_a_fixed_step() {
        let (mut app, player) = test_app();
        equip_spear(&mut app);
        let start = transform(&app, player).translation;
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        let mut orbit = app.world_mut().resource_mut::<Orbit>();
        orbit.yaw = std::f32::consts::FRAC_PI_2;
        orbit.pitch = 0.8;
        tick(&mut app, 1);
        let facing = transform(&app, player);
        assert_eq!(facing.translation, start);
        assert!((facing.rotation * Vec3::Z).abs_diff_eq(Vec3::NEG_X, 0.001));
        assert!((facing.rotation * Vec3::Y).abs_diff_eq(Vec3::Y, 0.001));
    }

    #[test]
    fn camera_relative_walking_and_sprint_choose_the_expected_gaits() {
        let (mut app, player) = test_app();
        equip_spear(&mut app);
        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::FRAC_PI_2;
        let cases: &[(&[KeyCode], Vec3, Gait, Pace)] = &[
            (&[KeyCode::KeyW], Vec3::NEG_X, Gait::Run, Pace::Sprint),
            (&[KeyCode::KeyA], Vec3::Z, Gait::StrafeLeft, Pace::Walk),
            (&[KeyCode::KeyD], Vec3::NEG_Z, Gait::StrafeRight, Pace::Walk),
            (&[KeyCode::KeyS], Vec3::X, Gait::WalkBack, Pace::Walk),
            (
                &[KeyCode::KeyW, KeyCode::KeyA],
                Vec3::NEG_X + Vec3::Z,
                Gait::WalkForwardLeft,
                Pace::Walk,
            ),
            (
                &[KeyCode::KeyW, KeyCode::KeyD],
                Vec3::NEG_X + Vec3::NEG_Z,
                Gait::WalkForwardRight,
                Pace::Walk,
            ),
            (
                &[KeyCode::KeyS, KeyCode::KeyA],
                Vec3::X + Vec3::Z,
                Gait::WalkBackLeft,
                Pace::Walk,
            ),
            (
                &[KeyCode::KeyS, KeyCode::KeyD],
                Vec3::X + Vec3::NEG_Z,
                Gait::WalkBackRight,
                Pace::Walk,
            ),
        ];
        for &(keys, heading, gait, pace) in cases {
            press(&mut app, &[KeyCode::ShiftLeft]);
            press(&mut app, keys);
            let start = transform(&app, player).translation;
            tick(&mut app, 3);
            let end = transform(&app, player);
            let controller = app
                .world()
                .get::<Player>(player)
                .expect("the movement fixture must have a controller");
            let meters = pace.speed() * STEP.as_secs_f32() * 3.0;
            assert!(
                (end.translation - start)
                    .xz()
                    .abs_diff_eq((heading.normalize() * meters).xz(), 0.003)
            );
            assert!((end.rotation * Vec3::Z).abs_diff_eq(Vec3::NEG_X, 0.001));
            assert_eq!(Gait::for_player(controller, false), gait);
            assert_eq!(controller.pace, pace);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
        }
        assert_eq!(
            Gait::WalkForwardRight.playback_speed(
                Pace::Sprint,
                false,
                false,
                crate::ranged::AIM_SPEED_MPS
            ),
            SPRINT_SPEED / WALK_SPEED
        );
        assert_eq!(
            Gait::Run.playback_speed(Pace::Sprint, false, false, crate::ranged::AIM_SPEED_MPS),
            SPRINT_SPEED / RUN_SPEED
        );
        assert_eq!(
            Gait::StrafeRight.playback_speed(Pace::Run, false, false, crate::ranged::AIM_SPEED_MPS),
            RUN_SPEED / WALK_SPEED
        );
        assert_eq!(
            Gait::WalkForwardRight.playback_speed(
                Pace::Walk,
                false,
                false,
                crate::ranged::AIM_SPEED_MPS
            ),
            1.0
        );
        assert_eq!(
            Gait::StrafeRight.playback_speed(Pace::Walk, true, false, crate::ranged::AIM_SPEED_MPS),
            crate::ranged::AIM_SPEED_MPS / WALK_SPEED
        );
        // A slowed effective aim speed slows the aiming gait cadence to match.
        let slowed_aim_speed_mps = crate::ranged::AIM_SPEED_MPS / 2.0;
        assert_eq!(
            Gait::StrafeRight.playback_speed(Pace::Walk, true, false, slowed_aim_speed_mps),
            slowed_aim_speed_mps / WALK_SPEED
        );
        assert_eq!(
            Gait::StrafeRight.playback_speed(Pace::Walk, false, true, slowed_aim_speed_mps),
            crate::blocking::BLOCK_SPEED_MPS / WALK_SPEED
        );
    }

    #[test]
    fn steady_aim_drawback_begins_and_ends_with_aim_while_moving() {
        use crate::{
            content::{ContentId, SkillModifierTarget, test_skills},
            ranged::Aiming,
            skills::{SkillContext, SkillModifiers, SkillRanks},
        };
        use az::CheckedAs as _;

        // One continuous flow per build: move aimed, leave aim still
        // moving, aim again, then stop. Multipliers are read from the
        // shipped catalog through the same derivation live play uses,
        // never restated as constants, so the footwork build pins how
        // unconditional travel speed and the aiming drawback compose.
        let builds: [(&str, SkillRanks); 3] = [
            ("no movement perk", SkillRanks::default()),
            (
                "steady aim",
                SkillRanks::default().with_rank(ContentId::new("steady_aim"), 1),
            ),
            (
                "footwork and steady aim",
                SkillRanks::default()
                    .with_rank(ContentId::new("footwork"), 1)
                    .with_rank(ContentId::new("steady_aim"), 1),
            ),
        ];
        for (label, ranks) in builds {
            let (mut app, player) = test_app();
            let modifiers = SkillModifiers::derive(test_skills(), &ranks)
                .expect("movement perks derive from the catalog");
            let (aimed_factor, unaimed_factor) = {
                let factor = |aiming: bool| -> f32 {
                    modifiers
                        .multiplier(
                            SkillModifierTarget::MovementSpeed,
                            &SkillContext {
                                stationary: false,
                                aiming,
                                weapon_kind: None,
                            },
                        )
                        .checked_as::<f32>()
                        .expect("catalog movement multiplier fits in f32")
                };
                (factor(true), factor(false))
            };
            app.world_mut().entity_mut(player).insert(modifiers);
            let assert_speed = |app: &App, aiming: bool, phase: &str| {
                let expected = if aiming {
                    crate::ranged::AIM_SPEED_MPS * aimed_factor
                } else {
                    WALK_SPEED * unaimed_factor
                };
                let speed = horizontal(app, player).length();
                assert!(
                    (speed - expected).abs() < 0.05,
                    "{label} {phase}: speed {speed} must be {expected}"
                );
                assert_eq!(
                    pace_of(app, player),
                    Pace::Walk,
                    "{label} {phase}: stance speed, never a gait speedup"
                );
            };

            app.world_mut().entity_mut(player).insert(Aiming);
            press(&mut app, &[KeyCode::KeyW]);
            tick(&mut app, 3);
            assert_speed(&app, true, "moving aimed");

            app.world_mut().entity_mut(player).remove::<Aiming>();
            tick(&mut app, 3);
            assert_speed(&app, false, "aim left while still moving");

            app.world_mut().entity_mut(player).insert(Aiming);
            tick(&mut app, 3);
            assert_speed(&app, true, "re-aimed while moving");

            app.world_mut().entity_mut(player).remove::<Aiming>();
            release(&mut app, KeyCode::KeyW);
            tick(&mut app, 3);
            assert!(
                horizontal(&app, player).length() < 0.05,
                "{label} stopped: no travel input means no movement"
            );
        }
    }

    #[test]
    fn face_travel_movement_uses_forward_gaits_in_every_direction() {
        for armed in [false, true] {
            let (mut app, player) = test_app();
            if armed {
                equip_spear(&mut app);
            }
            // Holstered is the travel-facing stance for both an armed
            // player and an empty-handed one (fists holstered, as spawned).
            app.world_mut()
                .entity_mut(player)
                .insert(WeaponStance::Holstered);
            app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::FRAC_PI_2;
            let cases: &[(&[KeyCode], Vec3)] = &[
                (&[KeyCode::KeyW], Vec3::NEG_X),
                (&[KeyCode::KeyS], Vec3::X),
                (&[KeyCode::KeyA], Vec3::Z),
                (&[KeyCode::KeyD], Vec3::NEG_Z),
                (&[KeyCode::KeyW, KeyCode::KeyA], Vec3::NEG_X + Vec3::Z),
                (&[KeyCode::KeyW, KeyCode::KeyD], Vec3::NEG_X + Vec3::NEG_Z),
                (&[KeyCode::KeyS, KeyCode::KeyA], Vec3::X + Vec3::Z),
                (&[KeyCode::KeyS, KeyCode::KeyD], Vec3::X + Vec3::NEG_Z),
            ];
            for &(keys, heading) in cases {
                press(&mut app, keys);
                tick(&mut app, 3);
                let controller = app
                    .world()
                    .get::<Player>(player)
                    .expect("player controller");
                assert_eq!(Gait::for_player(controller, true), Gait::Walk);
                assert!(
                    (transform(&app, player).rotation * Vec3::Z)
                        .abs_diff_eq(heading.normalize(), 0.05)
                );
                app.world_mut()
                    .get_mut::<Player>(player)
                    .expect("player controller")
                    .pace = Pace::Sprint;
                assert_eq!(
                    Gait::for_player(
                        app.world()
                            .get::<Player>(player)
                            .expect("player controller"),
                        true
                    ),
                    Gait::Run
                );
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .reset_all();
            }
            tick(&mut app, 3);
            let mut controller = app
                .world_mut()
                .get_mut::<Player>(player)
                .expect("player controller");
            assert_eq!(Gait::for_player(&controller, true), Gait::Idle);
            controller.grounded = false;
            assert_eq!(Gait::for_player(&controller, true), Gait::Jump);
        }
    }

    #[test]
    fn neutral_hop_is_backward_and_held_input_does_not_repeat() {
        let (mut app, player) = test_app();
        equip_spear(&mut app);
        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::FRAC_PI_2;
        let start = transform(&app, player).translation;
        let start_stamina = stamina(&app, player);
        let dodge_cost = app
            .world()
            .get::<MovementCosts>(player)
            .expect("Player must supply its MovementCosts component")
            .dodge;
        press(&mut app, &[DODGE_KEY, KeyCode::Space]);
        tick(&mut app, 1);
        assert!(active(&app, player), "dodge must take priority over jump");
        assert_eq!(stamina(&app, player), start_stamina - f64::from(dodge_cost));

        let mut max_rise = (transform(&app, player).translation.y - start.y).max(0.0);
        let mut settled = false;
        for _ in 0..128 {
            tick(&mut app, 1);
            let pos = transform(&app, player).translation;
            max_rise = max_rise.max(pos.y - start.y);
            if !active(&app, player) && is_grounded(&app, player) && (pos.y - start.y).abs() < 0.01
            {
                settled = true;
                break;
            }
        }
        assert!(settled, "neutral hop must finish and settle on the ground");
        assert!(
            max_rise > 0.05 && max_rise < 0.5,
            "dodge must take priority over the higher jump, peak rise {max_rise}"
        );
        let landed = transform(&app, player);
        assert!(
            landed.translation.x > start.x + 0.5,
            "neutral hop must move backward along +X, moved {}",
            landed.translation.x - start.x
        );
        assert!((landed.translation.z - start.z).abs() < 0.02);
        assert!((landed.rotation * Vec3::Z).abs_diff_eq(Vec3::NEG_X, 0.001));
        assert!(!active(&app, player));

        let mut ready = false;
        for _ in 0..128 {
            if dodge_ready(&app, player) {
                ready = true;
                break;
            }
            tick(&mut app, 1);
        }
        assert!(ready, "dodge cooldown must finish while input stays held");
        tick(&mut app, 10);
        assert!(!active(&app, player));
        assert!(
            transform(&app, player)
                .translation
                .distance(landed.translation)
                < 0.02
        );
    }

    #[test]
    fn diagonal_hop_locks_camera_relative_heading_and_stops_at_walls() {
        let (mut app, player) = test_app();
        equip_spear(&mut app);
        let world = app.world_mut();
        world.resource_mut::<Orbit>().yaw = std::f32::consts::FRAC_PI_2;
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(0.2, 3.0, 8.0),
            Transform::from_xyz(-1.0, 1.0, 0.0),
        ));
        tick(&mut app, 2);
        press(&mut app, &[DODGE_KEY, KeyCode::KeyW, KeyCode::KeyD]);
        tick(&mut app, 2);
        let first = transform(&app, player).translation;
        assert!((first.x - first.z).abs() < 0.01 && first.x < -0.1);
        app.world_mut().resource_mut::<Orbit>().yaw = 0.0;
        release(&mut app, KeyCode::KeyW);
        release(&mut app, KeyCode::KeyD);
        tick(&mut app, 1);
        assert!(active(&app, player));
        assert!((transform(&app, player).rotation * Vec3::Z).abs_diff_eq(Vec3::NEG_Z, 0.001));
        tick(&mut app, 23);
        let end = transform(&app, player);
        assert!(
            end.translation.z < -1.0,
            "the hop must keep its initial heading and slide along the wall"
        );
        assert!(
            end.translation.x > -0.63 && end.translation.x < -0.53,
            "wall must stop the player capsule at its face, got {:?}",
            end.translation
        );
    }

    #[test]
    fn airborne_dodge_is_discarded_and_cooldown_blocks_an_early_second_hop() {
        let (mut app, player) = test_app();
        press(&mut app, &[KeyCode::Space]);
        tick(&mut app, 3);
        assert!(!is_grounded(&app, player));
        release(&mut app, KeyCode::Space);
        press(&mut app, &[DODGE_KEY]);
        let mut landed_after_airborne = false;
        for _ in 0..200 {
            tick(&mut app, 1);
            assert!(!active(&app, player));
            if is_grounded(&app, player) {
                landed_after_airborne = true;
                break;
            }
        }
        assert!(landed_after_airborne, "player must land after jump");
        tick(&mut app, 2);
        assert!(!active(&app, player));
        assert!(transform(&app, player).translation.z.abs() < 0.02);

        release(&mut app, DODGE_KEY);
        press(&mut app, &[DODGE_KEY]);
        tick(&mut app, 1);
        assert!(active(&app, player));
        let mut dodge_landed = false;
        for _ in 0..128 {
            tick(&mut app, 1);
            if !active(&app, player) && is_grounded(&app, player) {
                dodge_landed = true;
                break;
            }
        }
        assert!(dodge_landed, "dodge hop must finish and land");
        assert!(
            !dodge_ready(&app, player),
            "dodge cooldown must still be active on landing"
        );
        let landed_xz = transform(&app, player).translation.xz();
        let stamina_on_landing = stamina(&app, player);
        release(&mut app, DODGE_KEY);
        press(&mut app, &[DODGE_KEY]);
        tick(&mut app, 1);
        assert!(!active(&app, player));
        assert!(transform(&app, player).translation.xz().distance(landed_xz) < 0.02);
        assert!(stamina(&app, player) >= stamina_on_landing);

        let mut ready = false;
        for _ in 0..128 {
            if dodge_ready(&app, player) {
                ready = true;
                break;
            }
            tick(&mut app, 1);
        }
        assert!(ready, "dodge cooldown must expire");
        release(&mut app, DODGE_KEY);
        press(&mut app, &[DODGE_KEY]);
        tick(&mut app, 1);
        assert!(active(&app, player));
    }

    #[test]
    fn pending_dodge_beats_a_new_thrust_and_an_active_thrust_blocks_dodge() {
        let (mut app, player) = test_app();
        equip_spear(&mut app);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        press(&mut app, &[DODGE_KEY]);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        tick(&mut app, 1);
        assert!(!active(&app, player), "no fixed step has run yet");
        assert!(
            !player_attack(&app, player).active(),
            "a pending dodge must reserve the player's action"
        );
        app.insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
        tick(&mut app, 1);
        assert!(active(&app, player));
        tick(&mut app, 40);
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release(MouseButton::Left);
        mouse.press(MouseButton::Left);
        tick(&mut app, 1);
        assert!(player_attack(&app, player).active());
        release(&mut app, DODGE_KEY);
        press(&mut app, &[DODGE_KEY]);
        tick(&mut app, 1);
        assert!(!active(&app, player));
    }

    #[test]
    fn unaffordable_dodge_allows_a_swing_that_holds_stamina_steady() {
        let (mut app, player) = test_app();
        equip_spear(&mut app);
        assert!(
            app.world_mut()
                .get_mut::<Stamina>(player)
                .expect("Player must supply its Stamina component")
                .try_spend(90.0)
        );
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        press(&mut app, &[DODGE_KEY]);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        tick(&mut app, 1);
        assert!(player_attack(&app, player).active());
        assert_eq!(stamina(&app, player), 10.0);

        app.insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
        tick(&mut app, 20);
        assert!(!active(&app, player));
        assert!(player_attack(&app, player).active());
        assert_eq!(stamina(&app, player), 10.0);
        tick(&mut app, 30);
        assert!(!player_attack(&app, player).active());
        assert!(stamina(&app, player) > 10.0);
    }

    #[test]
    fn a_hit_that_connects_during_a_dodge_still_damages_the_player() {
        let (mut app, player) = test_app();
        let attacker = app.world_mut().spawn_empty().id();
        press(&mut app, &[DODGE_KEY]);
        tick(&mut app, 1);
        app.world_mut().write_message(Hit {
            source: attacker,
            target: player,
            damage: 20,
            contact: None,
        });
        tick(&mut app, 1);
        assert!(active(&app, player));
        let health = app
            .world()
            .get::<Health>(player)
            .expect("Player must supply its Health component");
        assert_eq!(health.current(), health.maximum() - 20.0);
    }

    #[test]
    fn pause_preserves_a_hop_while_dialogue_and_respawn_cancel_it() {
        let (mut app, player) = test_app();
        press(&mut app, &[DODGE_KEY]);
        tick(&mut app, 4);
        let spent = stamina(&app, player);
        let position = transform(&app, player).translation;
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        tick(&mut app, 40);
        assert!(active(&app, player));
        assert_eq!(stamina(&app, player), spent);
        assert_eq!(transform(&app, player).translation, position);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Talking to Nemi");
        release(&mut app, DODGE_KEY);
        press(&mut app, &[DODGE_KEY]);
        tick(&mut app, 1);
        assert!(!active(&app, player));
        assert_eq!(stamina(&app, player), spent);
        assert!(
            transform(&app, player).translation.z > position.z,
            "dialogue cancels the hop but preserves the carried drift"
        );
        app.world_mut().resource_mut::<Dialogue>().clear();
        tick(&mut app, 40);
        release(&mut app, DODGE_KEY);
        press(&mut app, &[DODGE_KEY]);
        tick(&mut app, 2);
        assert!(active(&app, player));
        let spent = stamina(&app, player);

        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("the fixture must have a transform to fall below the map")
            .translation
            .y = -16.0;
        tick(&mut app, 1);
        assert_eq!(stamina(&app, player), spent);
        assert_eq!(
            transform(&app, player).translation,
            WorldLayout::SmokeArena.start()
        );
        let dodge = app
            .world()
            .get::<Dodge>(player)
            .expect("respawn must preserve the Dodge component");
        assert!(!dodge.active() && dodge.ready());
    }

    #[test]
    fn holstered_orbit_leaves_idle_facing_unchanged() {
        let (mut app, player) = test_app();
        equip_spear(&mut app);
        app.world_mut()
            .entity_mut(player)
            .insert(WeaponStance::Holstered);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        tick(&mut app, 1);
        let idle = transform(&app, player).rotation;
        for yaw in [
            0.5,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
            -std::f32::consts::FRAC_PI_2,
            0.0,
        ] {
            app.world_mut().resource_mut::<Orbit>().yaw = yaw;
            tick(&mut app, 1);
            assert_eq!(transform(&app, player).rotation, idle);
            assert_eq!(app.world().resource::<Orbit>().yaw, yaw);
        }
        app.world_mut()
            .entity_mut(player)
            .insert(WeaponStance::Drawn);
        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::FRAC_PI_2;
        tick(&mut app, 1);
        assert!(
            (transform(&app, player).rotation * Vec3::Z).abs_diff_eq(Vec3::NEG_X, 0.001),
            "drawing must restore the camera lock"
        );
    }

    #[test]
    fn holstered_movement_faces_travel_and_keeps_last_facing() {
        let (mut app, player) = test_app();
        app.world_mut()
            .entity_mut(player)
            .insert(WeaponStance::Holstered);
        app.world_mut().resource_mut::<Orbit>().yaw = 0.0;
        let start = transform(&app, player).translation;
        press(&mut app, &[KeyCode::KeyD]);
        tick(&mut app, 3);
        let strafing = transform(&app, player);
        assert!(strafing.translation.x > start.x + 0.05);
        assert!((strafing.rotation * Vec3::Z).abs_diff_eq(Vec3::X, 0.05));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        tick(&mut app, 2);
        assert!(
            (transform(&app, player).rotation * Vec3::Z)
                .abs_diff_eq(strafing.rotation * Vec3::Z, 0.001),
            "stopping must keep the last travel facing"
        );

        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        press(&mut app, &[KeyCode::KeyW]);
        let facing = transform(&app, player).translation;
        tick(&mut app, 3);
        let advanced = transform(&app, player);
        assert!(advanced.translation.z > facing.z + 0.05);
        assert!((advanced.rotation * Vec3::Z).abs_diff_eq(Vec3::Z, 0.05));
    }

    #[test]
    fn unarmed_drawn_locks_to_the_camera_and_holstered_frees_it() {
        let (mut app, player) = test_app();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        tick(&mut app, 1);
        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::FRAC_PI_2;
        tick(&mut app, 1);
        assert!(
            (transform(&app, player).rotation * Vec3::Z).abs_diff_eq(Vec3::NEG_X, 0.001),
            "empty hands with fists drawn must lock to the camera like a weapon"
        );
        let drawn = transform(&app, player).rotation;
        app.world_mut()
            .entity_mut(player)
            .insert(WeaponStance::Holstered);
        app.world_mut().resource_mut::<Orbit>().yaw = 0.5;
        tick(&mut app, 1);
        assert_eq!(
            transform(&app, player).rotation,
            drawn,
            "holstering fists must free the idle facing again"
        );
    }

    #[test]
    fn walk_jump_holding_shift_stays_at_walk_and_never_sprints_in_air() {
        let (mut app, player) = test_app();
        press(&mut app, &[KeyCode::KeyW]);
        tick(&mut app, 8);
        assert!(is_grounded(&app, player));
        assert_eq!(pace_of(&app, player), Pace::Walk);
        assert!((horizontal(&app, player).length() - WALK_SPEED).abs() < 0.01);
        press(&mut app, &[KeyCode::Space]);
        tick(&mut app, 1);
        assert!(!is_grounded(&app, player));
        release(&mut app, KeyCode::Space);
        press(&mut app, &[KeyCode::ShiftLeft]);
        let takeoff_stamina = stamina(&app, player);
        assert_eq!(takeoff_stamina, 80.0);
        let max_gain = AIR_CONTROL_ACCEL_MPS2 * STEP.as_secs_f32() + 0.02;
        let mut previous = horizontal(&app, player).length();
        for _ in 0..200 {
            tick(&mut app, 1);
            if is_grounded(&app, player) {
                break;
            }
            let controller = app
                .world()
                .get::<Player>(player)
                .expect("the movement fixture must have a controller");
            assert_ne!(controller.pace, Pace::Sprint);
            let speed = horizontal(&app, player).length();
            assert!(
                speed <= WALK_SPEED + 0.05,
                "airborne walk jump with Shift must stay at walk, got {speed}"
            );
            assert!(
                speed - previous <= max_gain,
                "a single air tick must not gain more than the air acceleration"
            );
            previous = speed;
            assert_eq!(stamina(&app, player), takeoff_stamina);
        }
        assert!(is_grounded(&app, player));
        tick(&mut app, 2);
        assert_eq!(pace_of(&app, player), Pace::Sprint);
    }

    #[test]
    fn established_sprint_carries_through_jump_and_steers_smoothly() {
        let (mut app, player) = test_app_big_floor();
        press(&mut app, &[KeyCode::KeyW, KeyCode::ShiftLeft]);
        tick(&mut app, 8);
        assert_eq!(pace_of(&app, player), Pace::Sprint);
        assert!((horizontal(&app, player).length() - SPRINT_SPEED).abs() < 0.01);
        press(&mut app, &[KeyCode::Space]);
        tick(&mut app, 1);
        assert!(!is_grounded(&app, player));
        release(&mut app, KeyCode::Space);
        let takeoff = horizontal(&app, player).length();
        assert!((takeoff - SPRINT_SPEED).abs() < 0.05);
        let takeoff_stamina = stamina(&app, player);
        let max_gain = AIR_CONTROL_ACCEL_MPS2 * STEP.as_secs_f32() + 0.02;
        let mut previous = takeoff;
        for _ in 0..10 {
            tick(&mut app, 1);
            assert!(!is_grounded(&app, player));
            assert_ne!(pace_of(&app, player), Pace::Sprint);
            let speed = horizontal(&app, player).length();
            assert!((speed - takeoff).abs() < 0.06);
            assert!(speed - previous <= max_gain);
            previous = speed;
            assert_eq!(stamina(&app, player), takeoff_stamina);
        }
        // Releasing all input must not brake airborne momentum.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        tick(&mut app, 1);
        assert!(!is_grounded(&app, player));
        assert!(
            (horizontal(&app, player).length() - takeoff).abs() < 0.06,
            "releasing input must not brake the air"
        );
        release(&mut app, KeyCode::KeyW);
        press(&mut app, &[KeyCode::KeyA]);
        tick(&mut app, 1);
        let steered = horizontal(&app, player);
        assert!(steered.length() <= takeoff + 0.05);
        assert!(
            steered.x.abs() > 0.05 && steered.x.abs() < 2.0,
            "air steering must bend heading gradually, got {steered:?}"
        );
        let mut previous = steered.length();
        for _ in 0..120 {
            tick(&mut app, 1);
            if is_grounded(&app, player) {
                break;
            }
            let speed = horizontal(&app, player).length();
            assert!(speed <= takeoff + 0.06);
            assert!(speed - previous <= max_gain);
            previous = speed;
        }
        assert!(is_grounded(&app, player));
    }

    #[test]
    fn airborne_wall_collision_cancels_forward_momentum_and_avoids_seam_wedge() {
        // Guards against the #840 bug class: leaving takeoff horizontal velocity unprojected
        // after airborne wall impact keeps pushing into wall seams/under-edges even after
        // input is released, collapsing vertical velocity to zero in midair.
        const WALL_FACE_Z: f32 = -10.5;
        const WALL_DEPTH: f32 = 1.0;
        const WALL_CENTER_Z: f32 = WALL_FACE_Z - WALL_DEPTH * 0.5;
        const SEAM_Y: f32 = 1.2;

        for release_input_on_impact in [true, false] {
            let (mut app, player) = test_app_big_floor();
            let world = app.world_mut();
            // Two stacked wall cuboids sharing a flush front seam, plus a recessed shelf slab
            // flush with that seam to reproduce the edge normal inside prediction distance.
            world.spawn((
                RigidBody::Static,
                Collider::cuboid(6.0, 2.8, WALL_DEPTH),
                Transform::from_xyz(0.0, SEAM_Y + 1.4, WALL_CENTER_Z),
            ));
            world.spawn((
                RigidBody::Static,
                Collider::cuboid(6.0, SEAM_Y, WALL_DEPTH),
                Transform::from_xyz(0.0, SEAM_Y * 0.5, WALL_CENTER_Z),
            ));
            world.spawn((
                RigidBody::Static,
                Collider::cuboid(6.0, 0.1, WALL_DEPTH),
                Transform::from_xyz(0.0, SEAM_Y - 0.05, WALL_CENTER_Z),
            ));
            tick(&mut app, 2);

            press(&mut app, &[KeyCode::KeyW, KeyCode::ShiftLeft]);
            tick(&mut app, 8);
            press(&mut app, &[KeyCode::Space]);
            tick(&mut app, 1);
            assert!(!is_grounded(&app, player));
            release(&mut app, KeyCode::Space);

            let mut hit_wall = false;
            for _ in 0..120 {
                tick(&mut app, 1);
                let z = transform(&app, player).translation.z;
                if z <= WALL_FACE_Z + PLUTONIAN_COLLIDER_RADIUS_M + 0.02 {
                    hit_wall = true;
                    break;
                }
            }
            assert!(
                hit_wall,
                "sprint jump must reach the stacked wall face (release={release_input_on_impact})"
            );
            assert!(
                !is_grounded(&app, player),
                "player must still be airborne on wall impact (release={release_input_on_impact})"
            );
            let forward_speed_after_hit = -horizontal(&app, player).z;
            assert!(
                forward_speed_after_hit < 1.0,
                "wall impact must cancel forward airborne momentum, got {forward_speed_after_hit} \
                 (release={release_input_on_impact})"
            );

            if release_input_on_impact {
                release(&mut app, KeyCode::KeyW);
                release(&mut app, KeyCode::ShiftLeft);
            }

            let mut landed = false;
            for _ in 0..200 {
                tick(&mut app, 1);
                if is_grounded(&app, player) {
                    landed = true;
                    break;
                }
            }
            let final_pos = transform(&app, player).translation;
            assert!(
                landed,
                "player must slide past the wall seam and land grounded instead of wedging \
                 (release={release_input_on_impact}, pos={final_pos})"
            );
            assert!(
                final_pos.y < SEAM_Y,
                "player must land on the floor below the seam, got {final_pos} \
                 (release={release_input_on_impact})"
            );
        }
    }

    #[test]
    fn landing_resumes_sprint_with_held_shift_and_walks_without_it() {
        let (mut app, player) = test_app_big_floor();
        // Same-tick sprint+jump leaves at sprint speed; the next tick is
        // airborne pace (not Sprint) at the same speed and stamina.
        press(
            &mut app,
            &[KeyCode::KeyW, KeyCode::ShiftLeft, KeyCode::Space],
        );
        tick(&mut app, 1);
        assert!(!is_grounded(&app, player));
        assert_eq!(pace_of(&app, player), Pace::Sprint);
        assert!((horizontal(&app, player).length() - SPRINT_SPEED).abs() < 0.06);
        let after_launch = stamina(&app, player);
        release(&mut app, KeyCode::Space);
        tick(&mut app, 1);
        assert!(!is_grounded(&app, player));
        assert_ne!(pace_of(&app, player), Pace::Sprint);
        assert!((horizontal(&app, player).length() - SPRINT_SPEED).abs() < 0.06);
        assert_eq!(stamina(&app, player), after_launch);
        for _ in 0..200 {
            tick(&mut app, 1);
            if is_grounded(&app, player) {
                break;
            }
        }
        assert!(is_grounded(&app, player));
        tick(&mut app, 2);
        assert_eq!(pace_of(&app, player), Pace::Sprint);
        assert!((horizontal(&app, player).length() - SPRINT_SPEED).abs() < 0.05);

        let (mut app, player) = test_app_big_floor();
        press(&mut app, &[KeyCode::KeyW, KeyCode::ShiftLeft]);
        tick(&mut app, 8);
        press(&mut app, &[KeyCode::Space]);
        tick(&mut app, 1);
        release(&mut app, KeyCode::Space);
        release(&mut app, KeyCode::ShiftLeft);
        for _ in 0..200 {
            tick(&mut app, 1);
            if is_grounded(&app, player) {
                break;
            }
            assert_ne!(pace_of(&app, player), Pace::Sprint);
        }
        assert!(is_grounded(&app, player));
        tick(&mut app, 2);
        assert_eq!(pace_of(&app, player), Pace::Walk);
    }

    #[test]
    fn exhausted_sprint_landing_needs_a_fresh_press() {
        let (mut app, player) = test_app_big_floor();
        press(&mut app, &[KeyCode::KeyW, KeyCode::ShiftLeft]);
        tick(&mut app, 8);
        press(&mut app, &[KeyCode::Space]);
        tick(&mut app, 1);
        assert!(!is_grounded(&app, player));
        release(&mut app, KeyCode::Space);
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("Player must supply its Stamina component")
            .set_current(0.0);
        app.world_mut()
            .get_mut::<Player>(player)
            .expect("the movement fixture must have a controller")
            .sprint_exhausted = true;
        for _ in 0..200 {
            tick(&mut app, 1);
            if is_grounded(&app, player) {
                break;
            }
            assert_ne!(pace_of(&app, player), Pace::Sprint);
        }
        assert!(is_grounded(&app, player));
        tick(&mut app, 2);
        assert_eq!(pace_of(&app, player), Pace::Walk);
    }

    #[test]
    fn tuned_reference_trial_reproduces_simulator_speeds_drain_and_recovery() {
        use crate::{
            attributes::{AttributeId, AttributeRanks},
            travel::TravelCandidate,
        };
        use az::CheckedAs;

        let (mut app, player) = test_app_big_floor();
        let candidate = TravelCandidate::reference_flat_drain();
        let case = candidate.case(50).expect("reference case builds");
        let step_seconds = STEP.as_secs_f64();
        let speed_of = |value: f64| value.checked_as::<f32>().expect("trial speeds fit in f32");
        app.world_mut()
            .insert_resource(MovementTuning::from_candidate(candidate));
        app.world_mut()
            .entity_mut(player)
            .insert(AttributeRanks::default().with_rank(AttributeId::Endurance, 50));
        tick(&mut app, 1);
        assert_eq!(
            app.world()
                .get::<Stamina>(player)
                .expect("stamina")
                .maximum(),
            case.stamina_pool,
            "movement must apply the trial pool at matching Endurance"
        );
        let set_stamina = |app: &mut App, value: f64| {
            app.world_mut()
                .get_mut::<Stamina>(player)
                .expect("stamina")
                .set_current(value);
        };

        press(&mut app, &[KeyCode::KeyW]);
        tick(&mut app, 3);
        assert_eq!(pace_of(&app, player), Pace::Walk);
        assert!(
            (horizontal(&app, player).length() - speed_of(candidate.walk_speed_mps)).abs() < 0.01,
            "steady walk speed must match the simulator trial"
        );

        app.world_mut().actor_data_mut::<Player>().run_enabled = true;
        tick(&mut app, 3);
        assert_eq!(pace_of(&app, player), Pace::Run);
        assert!(
            (horizontal(&app, player).length() - speed_of(candidate.run_speed_mps)).abs() < 0.01,
            "steady run speed must match the simulator trial"
        );

        set_stamina(&mut app, case.stamina_pool);
        press(&mut app, &[KeyCode::ShiftLeft]);
        tick(&mut app, 64);
        assert_eq!(pace_of(&app, player), Pace::Sprint);
        assert!(
            (horizontal(&app, player).length() - speed_of(candidate.sprint_speed_mps)).abs() < 0.01,
            "steady sprint speed must match the simulator trial"
        );
        let expected_after_sprint =
            case.stamina_pool - case.sprint_drain_per_second * (64.0 * step_seconds);
        assert!(
            (stamina(&app, player) - expected_after_sprint).abs()
                <= case.sprint_drain_per_second * step_seconds + f64::EPSILON,
            "one second of sprint drain {} vs measured {}",
            case.sprint_drain_per_second * (64.0 * step_seconds),
            case.stamina_pool - stamina(&app, player)
        );

        release(&mut app, KeyCode::ShiftLeft);
        app.world_mut().actor_data_mut::<Player>().run_enabled = false;
        set_stamina(&mut app, 0.0);
        tick(&mut app, 64);
        assert_eq!(pace_of(&app, player), Pace::Walk);
        assert!(
            (stamina(&app, player) - case.walking_recovery_per_second * (64.0 * step_seconds))
                .abs()
                <= case.walking_recovery_per_second * step_seconds + f64::EPSILON,
            "one second of walking recovery vs measured {}",
            stamina(&app, player)
        );

        release(&mut app, KeyCode::KeyW);
        set_stamina(&mut app, 0.0);
        tick(&mut app, 64);
        assert!(
            (stamina(&app, player) - case.standing_recovery_per_second * (64.0 * step_seconds))
                .abs()
                <= case.standing_recovery_per_second * step_seconds + f64::EPSILON,
            "one second of standing recovery vs measured {}",
            stamina(&app, player)
        );
    }
}

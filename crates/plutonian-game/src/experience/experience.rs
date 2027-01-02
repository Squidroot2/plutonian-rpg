use bevy::prelude::*;

use crate::{
    GameState,
    combat::{ActorDefeated, CombatSystems, ConfirmedHit, Dead, Health},
    content::{Areas, LocationId, Locations},
    interaction::InteractionSystems,
    level::Level,
    player::{CharacterProgress, Player},
    quest::QuestJournal,
    world::{AreaId, WorldLayout},
};
use std::collections::BTreeSet;

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredLocations(pub BTreeSet<LocationId>);

impl Default for DiscoveredLocations {
    fn default() -> Self {
        Self(BTreeSet::from([LocationId::new("nivalis")]))
    }
}

/// Every Area the player has entered, which decides the map sheets they know.
/// [`Self::enter`] is called wherever the player arrives in an Area.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct VisitedAreas(pub BTreeSet<AreaId>);

impl Default for VisitedAreas {
    fn default() -> Self {
        Self(BTreeSet::from([AreaId::default()]))
    }
}

impl VisitedAreas {
    pub(crate) fn enter(&mut self, area: AreaId) {
        self.0.insert(area);
    }

    pub fn contains(&self, area: AreaId) -> bool {
        self.0.contains(&area)
    }
}

/// An exploration anchor for the current outing. Bed sleeps clear it.
#[derive(Component, Default)]
pub struct LastDiscovery(pub Option<LocationId>);

const FIRST_LEVEL_XP: u64 = 70;
const XP_INCREASE_PER_LEVEL: u64 = 50;
const XP_NOTICE_SECONDS: f32 = 3.0;
const FALLOFF_LEVELS: u32 = 4;

/// The player's XP toward the next level, rather than a lifetime total.
///
/// Quest completions, disposable defeats, and location discoveries award XP.
/// Consequential actors with rewards, including Nemi and guards, award full XP
/// if the player damaged them.
/// Reaching a level's threshold advances `CharacterProgress` and carries surplus XP
/// toward subsequent levels. This component is saved with the player's progress.
#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub struct Experience(pub u64);

impl Experience {
    pub fn required(level: Level) -> Option<u64> {
        if !level.is_valid() || level == Level::MAX {
            return None;
        }

        Some(FIRST_LEVEL_XP + XP_INCREASE_PER_LEVEL * u64::from(level.get() - 1))
    }

    pub(crate) fn is_valid(self, level: Level) -> bool {
        self.0 < Self::required(level).unwrap_or(1)
    }

    pub fn gain(&mut self, amount: u64, progress: &mut CharacterProgress) -> u32 {
        let mut level = progress.level;
        let mut xp = self.0.saturating_add(amount);
        while let Some(required) = Self::required(level) {
            if xp < required {
                break;
            }
            xp -= required;
            if !level.advance() {
                break;
            }
        }
        self.0 = xp;
        progress.advance_to(level)
    }
}

/// Disposable rewards use level falloff; consequential rewards require player damage.
#[derive(Component)]
pub struct ExperienceReward {
    amount: u16,
    disposable_level: Option<Level>,
    pub(crate) player_contributed: bool,
}

impl ExperienceReward {
    pub const fn new(amount: u16) -> Self {
        Self {
            amount,
            disposable_level: None,
            player_contributed: false,
        }
    }

    pub const fn disposable(amount: u16, level: Level) -> Self {
        let mut reward = Self::new(amount);
        reward.disposable_level = Some(level);
        reward
    }

    /// The XP this reward produces for a player at `player_level`.
    ///
    /// This ignores `player_contributed`, so tests and smoke drivers can check
    /// the catalog-derived reward without duplicating the falloff rule.
    pub fn amount_at(&self, player_level: Level) -> u64 {
        match self.disposable_level {
            Some(level) => {
                let difference = player_level.get().saturating_sub(level.get());
                let remaining = FALLOFF_LEVELS.saturating_sub(difference);
                u64::from(self.amount) * u64::from(remaining) / u64::from(FALLOFF_LEVELS)
            }
            None => u64::from(self.amount),
        }
    }

    fn award(&mut self, player_level: Level) -> u64 {
        if self.disposable_level.is_some() {
            self.amount_at(player_level)
        } else if std::mem::take(&mut self.player_contributed) {
            u64::from(self.amount)
        } else {
            0
        }
    }
}

#[derive(Resource, Default)]
pub struct ExperienceNotice {
    pub text: Option<String>,
    remaining_seconds: f32,
}

impl ExperienceNotice {
    /// Show the usual award notice for XP committed outside
    /// `ExperienceUpdates`, such as a rest's projected completion XP
    /// committed by the sleep systems.
    pub(crate) fn show_award(&mut self, amount: u64) {
        *self = Self {
            text: Some(format!("+{amount} XP")),
            remaining_seconds: XP_NOTICE_SECONDS,
        };
    }
}

/// One celebration per XP award, even when it crosses several level thresholds.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelGained {
    pub player: Entity,
    pub level: Level,
    /// Attribute points newly earned by this award, distinct from the
    /// total banked balance the Character tab shows.
    pub points: u32,
    /// Skill points newly earned by this award: one per even level newly
    /// reached, so an award crossing only odd levels earns none.
    pub skill_points: u32,
    /// Whether a rest committed this gain. That night already offered
    /// allocation, so the celebration must not direct a second rest.
    pub from_rest: bool,
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExperienceUpdates;

pub struct ExperiencePlugin;

impl Plugin for ExperiencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ExperienceNotice>().add_systems(
            Update,
            (age_notice, award_experience)
                .chain()
                .in_set(ExperienceUpdates)
                .after(CombatSystems::React)
                .after(InteractionSystems)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

fn age_notice(time: Res<Time>, mut notice: ResMut<ExperienceNotice>) {
    if notice.text.is_some() {
        notice.remaining_seconds -= time.delta_secs();
        if notice.remaining_seconds <= 0.0 {
            *notice = ExperienceNotice::default();
        }
    }
}

fn award_experience(
    mut commands: Commands,
    mut hits: MessageReader<ConfirmedHit>,
    mut defeats: MessageReader<ActorDefeated>,
    mut players: Query<
        (
            Entity,
            &mut Experience,
            &mut CharacterProgress,
            Option<&Transform>,
            &Player,
            &mut DiscoveredLocations,
            &mut LastDiscovery,
        ),
        Without<Dead>,
    >,
    mut rewards: Query<&mut ExperienceReward, (With<Health>, Without<Player>)>,
    mut journal: ResMut<QuestJournal>,
    mut notice: ResMut<ExperienceNotice>,
    locations: Option<Res<Locations>>,
    areas: Option<Res<Areas>>,
    layout: Option<Res<WorldLayout>>,
) {
    // Draining the transient reward does not change journal progress or world effects.
    let quest_xp = journal.bypass_change_detection().take_completion_xp();
    let Ok((player, mut xp, mut progress, transform, controller, mut discovered, mut last)) =
        players.single_mut()
    else {
        hits.clear();
        defeats.clear();
        return;
    };
    // Record consequential-actor contributions before defeats, including hits from this update.
    for hit in hits.read().filter(|hit| hit.source == player) {
        if let Ok(mut reward) = rewards.get_mut(hit.target)
            && reward.disposable_level.is_none()
            && !reward.player_contributed
        {
            reward.player_contributed = true;
        }
    }
    let combat_xp: u64 = defeats
        .read()
        .filter_map(|defeat| {
            let mut reward = rewards.get_mut(defeat.0).ok()?;
            Some(reward.award(progress.level))
        })
        .sum();
    let mut discovery_xp = 0;
    let mut discoveries = Vec::new();
    let active_layout = layout.as_deref().copied().unwrap_or(WorldLayout::Campaign);
    if let (Some(locations), Some(transform)) = (locations, transform)
        && active_layout != WorldLayout::SmokeArena
    {
        // The overlook valley bypass is Basin-local; resolve the player's
        // world position once through the checked inverse. Location centres
        // and radii below stay in world space.
        let basin_local = (controller.area == AreaId::NivalisBasin)
            .then(|| {
                areas
                    .as_deref()
                    .and_then(|areas| crate::content::basin_local(areas, transform.translation))
            })
            .flatten();
        for location in &locations.locations {
            let Some(center) = areas
                .as_deref()
                .and_then(|areas| location.position_world(areas).ok())
            else {
                continue;
            };
            let delta = transform.translation - Vec3::from_array(center);
            if controller.area == location.area
                && !discovered.0.contains(&location.id)
                && (delta.x * delta.x + delta.z * delta.z <= location.radius_m * location.radius_m
                    || (location.id == crate::crossing::OVERLOOK_LOCATION_ID
                        && basin_local.is_some_and(crate::crossing::in_valley_local)))
            {
                discovered.0.insert(location.id);
                last.0 = Some(location.id);
                discovery_xp += u64::from(location.xp);
                discoveries.push(location.name.clone());
            }
        }
        // The sync mirrors only newly discovered locations, and bumps
        // the journal revision exactly then, so journal-gated refreshes
        // (quest log, dialogue) rerun only on a genuine discovery.
        // Gating on the component's change tick (initial spawn and
        // external writes included) keeps idle frames from retrying
        // every insertion. Syncing through the journal resource (not
        // bypassing change detection) also marks its change tick, so
        // reconcilers gated on `journal.is_changed()` (world rules,
        // the auditor door) wake the frame a location is discovered
        // live and a rule reading `LocationDiscovered` reacts at once.
        if discovered.is_changed() {
            journal.sync_discovered_locations(discovered.0.iter().copied());
        }
    }
    // Like quest XP, gains stop at the level cap; discoveries still get a notice.
    let earned = if Experience::required(progress.level).is_some() {
        combat_xp + quest_xp + discovery_xp
    } else {
        0
    };
    if earned == 0 && discoveries.is_empty() {
        return;
    }
    let mut text = discoveries
        .into_iter()
        .map(|name| format!("Discovered: {name}"))
        .collect::<Vec<_>>()
        .join(" | ");
    if earned > 0 {
        if !text.is_empty() {
            text.push_str(" | ");
        }
        text.push_str(&format!("+{earned} XP"));
        let previous_level = progress.level;
        let previous_skill_pool = progress.skill_unspent;
        let points = xp.gain(earned, &mut progress);
        if progress.level > previous_level {
            // `advance_to` granted the new skill points into the pool.
            let skill_points = progress.skill_unspent.saturating_sub(previous_skill_pool);
            commands.trigger(LevelGained {
                player,
                level: progress.level,
                points,
                skill_points,
                from_rest: false,
            });
        }
    }
    *notice = ExperienceNotice {
        text: Some(text),
        remaining_seconds: XP_NOTICE_SECONDS,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{CombatPlugin, Hit, TrainingTarget},
        dialogue::Dialogue,
        quest::{FactId, QuestAction, test_journal},
    };
    use bevy::state::app::StatesPlugin;

    #[test]
    fn disposable_experience_falls_off_and_can_be_awarded_again() {
        let mut reward = ExperienceReward::disposable(35, Level::FIRST);
        for (level, expected) in [(1, 35), (2, 26), (3, 17), (4, 8), (5, 0), (6, 0)] {
            assert_eq!(
                reward.award(Level::new(level).expect("test level is valid")),
                expected
            );
        }
        assert_eq!(reward.award(Level::FIRST), 35);
    }

    #[test]
    fn zero_experience_reward_grants_no_xp_and_shows_no_notice() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, ExperiencePlugin))
            .insert_state(GameState::Playing)
            .init_resource::<QuestJournal>()
            .init_resource::<Dialogue>();
        let world = app.world_mut();
        let player = world.spawn(Player::default()).id();
        let puff = world
            .spawn((
                Health::new(12.0),
                ExperienceReward::disposable(0, Level::FIRST),
            ))
            .id();

        hit(world, player, puff, 20);
        app.update();
        let world = app.world();
        assert!(world.get::<Dead>(puff).is_some());
        assert_eq!(world.get::<Experience>(player), Some(&Experience(0)));
        assert!(world.resource::<ExperienceNotice>().text.is_none());
    }

    #[test]
    fn thresholds_increase_and_surplus_can_grant_multiple_levels() {
        let mut xp = Experience::default();
        let mut progress = CharacterProgress::default();
        assert_eq!(xp.gain(69, &mut progress), 0);
        assert_eq!(xp, Experience(69));
        assert_eq!(xp.gain(1, &mut progress), 3);
        assert_eq!((progress.level.get(), xp), (2, Experience(0)));
        assert_eq!(xp.gain(300, &mut progress), 6);
        assert_eq!(
            (progress.level.get(), progress.unspent, xp),
            (4, 9, Experience(10))
        );
    }

    fn hit(world: &mut World, source: Entity, target: Entity, damage: u16) {
        world.write_message(Hit {
            source,
            target,
            damage,
            contact: None,
        });
    }

    #[test]
    fn awards_only_player_contributed_deaths_and_groups_same_update_gains() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, ExperiencePlugin))
            .insert_state(GameState::Playing)
            .init_resource::<QuestJournal>()
            .init_resource::<Dialogue>();
        let world = app.world_mut();
        let player = world.spawn(Player::default()).id();
        let other = world.spawn_empty().id();
        let worm_a = world
            .spawn((Health::new(30.0), ExperienceReward::new(35)))
            .id();
        let worm_b = world
            .spawn((Health::new(30.0), ExperienceReward::new(35)))
            .id();
        let roach = world
            .spawn((Health::new(20.0), ExperienceReward::new(25)))
            .id();
        let corpse = world
            .spawn((Health::new(0.0), ExperienceReward::new(25), Dead))
            .id();
        let dummy = world.spawn(TrainingTarget).id();

        hit(world, player, worm_a, 1);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.get::<Experience>(player), Some(&Experience(0)));
        assert!(world.resource::<ExperienceNotice>().text.is_none());

        hit(world, other, worm_a, 40);
        hit(world, player, worm_a, 40);
        hit(world, player, worm_b, 1);
        hit(world, other, worm_b, 40);
        hit(world, player, roach, 0);
        hit(world, other, roach, 40);
        hit(world, player, corpse, 40);
        hit(world, player, dummy, 40);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.get::<Experience>(player), Some(&Experience(0)));
        assert_eq!(
            world.get::<CharacterProgress>(player),
            Some(&CharacterProgress {
                level: Level::new(2).expect("valid test level"),
                unspent: 3,
                skill_unspent: 1,
                granted_skill_points: 0,
            }),
        );
        assert_eq!(
            world.resource::<ExperienceNotice>().text.as_deref(),
            Some("+70 XP"),
        );
        hit(world, player, worm_b, 40);
        app.update();
        assert_eq!(app.world().get::<Experience>(player), Some(&Experience(0)));
    }

    #[test]
    fn a_quest_and_kill_in_one_update_share_level_progress_and_one_notice() {
        let mut journal = test_journal();
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, ExperiencePlugin))
            .insert_state(GameState::Playing)
            .insert_resource(journal)
            .init_resource::<Dialogue>()
            .add_systems(
                Update,
                (|mut journal: ResMut<QuestJournal>| {
                    journal.record_fact(FactId::new("returned_beacon_core"))
                })
                .in_set(InteractionSystems),
            );
        let world = app.world_mut();
        let player = world.spawn(Player::default()).id();
        let worm = world
            .spawn((Health::new(30.0), ExperienceReward::new(35)))
            .id();
        hit(world, player, worm, 30);
        app.update();
        let world = app.world();
        assert_eq!(world.get::<Experience>(player), Some(&Experience(35)));
        assert_eq!(
            world.get::<CharacterProgress>(player),
            Some(&CharacterProgress {
                level: Level::new(2).expect("valid test level"),
                unspent: 3,
                skill_unspent: 1,
                granted_skill_points: 0,
            }),
        );
        assert_eq!(
            world.resource::<ExperienceNotice>().text.as_deref(),
            Some("+105 XP"),
        );
        app.update();
        assert_eq!(app.world().get::<Experience>(player), Some(&Experience(35)));
    }

    #[test]
    fn recording_a_discovery_bumps_the_journal_revision_once() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, ExperiencePlugin))
            .insert_state(GameState::Playing)
            .init_resource::<QuestJournal>()
            .init_resource::<Dialogue>()
            .insert_resource(crate::content::Locations {
                locations: Vec::new(),
                landmarks: Vec::new(),
                regions: Vec::new(),
            });
        #[derive(Resource, Default)]
        struct JournalChanged(Vec<bool>);

        app.init_resource::<JournalChanged>().add_systems(
            Update,
            |journal: Res<QuestJournal>, mut changed: ResMut<JournalChanged>| {
                changed.0.push(journal.is_changed());
            },
        );
        let world = app.world_mut();
        let player = world.spawn((Player::default(), Transform::default())).id();
        for _ in 0..3 {
            app.update();
        }
        app.world_mut().resource_mut::<JournalChanged>().0.clear();
        let before = app.world().resource::<QuestJournal>().revision();

        app.world_mut()
            .get_mut::<DiscoveredLocations>(player)
            .expect("player discoveries")
            .0
            .insert(crate::worm_nest::LOCATION_ID);
        app.update();
        assert_eq!(
            app.world().resource::<QuestJournal>().revision(),
            before.wrapping_add(1),
            "the frame that records a discovery must bump the revision"
        );
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_location_discovered(crate::worm_nest::LOCATION_ID),
            "the discovery sync must mirror into the journal"
        );
        app.update();
        assert_eq!(
            app.world().resource::<QuestJournal>().revision(),
            before.wrapping_add(1),
            "a sync pass with nothing new to record must not bump again"
        );
        let changed = &app.world().resource::<JournalChanged>().0;
        assert_eq!(
            changed.iter().filter(|&&seen| seen).count(),
            1,
            "the discovery frame must mark the journal changed exactly once so \
             is_changed-gated reconcilers (world rules, auditor door) wake live; \
             frames: {changed:?}"
        );
    }

    #[test]
    fn a_multi_level_award_celebrates_once_with_the_total_points() {
        #[derive(Resource, Default)]
        struct Gains(Vec<LevelGained>);

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, ExperiencePlugin))
            .insert_state(GameState::Playing)
            .init_resource::<QuestJournal>()
            .init_resource::<Dialogue>()
            .init_resource::<Gains>()
            .add_observer(|gain: On<LevelGained>, mut gains: ResMut<Gains>| gains.0.push(*gain));

        let next = Level::new(2).expect("valid intermediate level");
        let reached = Level::new(3).expect("valid final level");
        let award = Experience::required(Level::FIRST).expect("first level has a threshold")
            + Experience::required(next).expect("next level has a threshold");
        let award = u16::try_from(award).expect("two early thresholds fit in a combat reward");

        let world = app.world_mut();
        let player = world.spawn(Player::default()).id();
        let enemy = world
            .spawn((Health::new(1.0), ExperienceReward::new(award)))
            .id();
        hit(world, player, enemy, 1);
        app.update();
        app.update();

        let mut expected = CharacterProgress::default();
        let points = expected.advance_to(reached);
        assert_eq!(
            app.world().get::<CharacterProgress>(player),
            Some(&expected)
        );
        assert_eq!(
            app.world().resource::<Gains>().0,
            [LevelGained {
                player,
                level: reached,
                points,
                skill_points: expected.skill_unspent,
                from_rest: false,
            }],
        );

        // A second award from level 3 to level 6 crosses two even levels
        // in one award and still celebrates exactly once.
        let level6 = Level::new(6).expect("valid final level");
        let award = Experience::required(reached).expect("level three has a threshold")
            + Experience::required(Level::new(4).expect("valid level"))
                .expect("level four has a threshold")
            + Experience::required(Level::new(5).expect("valid level"))
                .expect("level five has a threshold");
        let award = u16::try_from(award).expect("three early thresholds fit in a combat reward");
        let world = app.world_mut();
        let enemy = world
            .spawn((Health::new(1.0), ExperienceReward::new(award)))
            .id();
        hit(world, player, enemy, 1);
        app.update();
        app.update();
        let mut expected6 = expected;
        let points6 = expected6.advance_to(level6);
        assert_eq!(
            app.world().get::<CharacterProgress>(player),
            Some(&expected6)
        );
        let gains = &app.world().resource::<Gains>().0;
        assert_eq!(gains.len(), 2, "one celebration per award, got {gains:?}");
        assert_eq!(
            gains[1],
            LevelGained {
                player,
                level: level6,
                points: points6,
                skill_points: expected6.skill_unspent - expected.skill_unspent,
                from_rest: false,
            }
        );
    }

    #[test]
    fn locations_award_once_at_any_level_and_do_nothing_outside() {
        let locations = crate::content::test_locations().clone();
        let location = locations
            .locations
            .iter()
            .find(|entry| entry.id == LocationId::new("worm_nest"))
            .expect("worm nest exists");
        let areas = crate::content::test_areas();
        let position = Vec3::from_array(location.position_world(&areas).expect("center"));
        let amount = u64::from(location.xp);
        let name = location.name.clone();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, ExperiencePlugin))
            .insert_state(GameState::Playing)
            .insert_resource(locations)
            .insert_resource(areas)
            .init_resource::<QuestJournal>()
            .init_resource::<Dialogue>();
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_xyz(1000.0, 0.0, 1000.0)))
            .id();
        app.world_mut()
            .get_mut::<CharacterProgress>(player)
            .expect("player progress")
            .level = Level::new(10).expect("valid level");
        app.update();
        assert_eq!(app.world().get::<Experience>(player), Some(&Experience(0)));
        assert_eq!(
            app.world()
                .get::<DiscoveredLocations>(player)
                .expect("discovered")
                .0
                .len(),
            1
        );
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = position;
        app.update();
        assert_eq!(
            app.world().get::<Experience>(player),
            Some(&Experience(amount))
        );
        assert!(
            app.world()
                .resource::<ExperienceNotice>()
                .text
                .as_ref()
                .expect("discovery notice")
                .contains(&format!("Discovered: {name}"))
        );
        assert!(
            app.world()
                .get::<DiscoveredLocations>(player)
                .expect("discovered")
                .0
                .contains(&LocationId::new("worm_nest"))
        );
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::splat(1000.0);
        app.update();
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = position;
        app.update();
        assert_eq!(
            app.world().get::<Experience>(player),
            Some(&Experience(amount))
        );
    }

    #[test]
    fn fresh_surface_has_only_nivalis_and_the_old_relay_is_discovered_on_entry() {
        let locations = crate::content::test_locations().clone();
        let relay = locations
            .locations
            .iter()
            .find(|location| location.area == crate::world::AreaId::OldRelay)
            .expect("the Relay is in the catalog");
        let id = relay.id;
        let amount = u64::from(relay.xp);
        // Move the Relay so a consumer reading local metres would miss it.
        let mut areas = crate::content::test_areas();
        crate::content::shift_area_origin(
            &mut areas,
            crate::world::AreaId::OldRelay,
            Vec3::new(500.0, 20.0, -300.0),
        );
        let point = Vec3::from_array(relay.position_world(&areas).expect("center"));
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, ExperiencePlugin))
            .insert_state(GameState::Playing)
            .insert_resource(locations)
            .insert_resource(areas)
            .init_resource::<QuestJournal>()
            .init_resource::<Dialogue>();
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Transform::from_translation(
                    WorldLayout::Campaign.initial_spawn(&crate::content::test_areas()),
                ),
            ))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<DiscoveredLocations>(player),
            Some(&DiscoveredLocations::default())
        );
        app.world_mut()
            .entity_mut(player)
            .insert(Transform::from_translation(point));
        app.update();
        assert_eq!(
            app.world().get::<DiscoveredLocations>(player),
            Some(&DiscoveredLocations::default()),
            "matching the interior coordinates on the surface does not discover it"
        );
        assert_eq!(app.world().get::<Experience>(player), Some(&Experience(0)));
        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player still exists")
            .area = crate::world::AreaId::OldRelay;
        app.update();
        let world = app.world();
        assert!(
            world
                .get::<DiscoveredLocations>(player)
                .expect("discovered set")
                .0
                .contains(&id)
        );
        assert_eq!(
            world.get::<LastDiscovery>(player).expect("anchor").0,
            Some(id)
        );
        app.update();
        assert_eq!(
            app.world().get::<Experience>(player),
            Some(&Experience(amount))
        );
    }

    #[test]
    fn overlook_valley_bypass_discovers_from_the_shifted_basin() {
        let delta = Vec3::new(120.0, 35.0, -240.0);
        let mut areas = crate::content::test_areas();
        crate::content::shift_area_origin(&mut areas, crate::world::AreaId::NivalisBasin, delta);
        // Deep in the Basin-local valley, far outside the
        // overlook discovery radius around (-117, 69.5), so only the
        // valley bypass can discover it.
        let valley_local = Vec3::new(-100.0, 0.0, 0.0);
        let discovers_at = |areas: crate::content::Areas, world: Vec3| {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, ExperiencePlugin))
                .insert_state(GameState::Playing)
                .insert_resource(crate::content::test_locations().clone())
                .insert_resource(areas)
                .init_resource::<QuestJournal>()
                .init_resource::<Dialogue>();
            let mut player = Player::default();
            player.area = crate::world::AreaId::NivalisBasin;
            let player = app
                .world_mut()
                .spawn((player, Transform::from_translation(world)))
                .id();
            app.update();
            app.world()
                .get::<DiscoveredLocations>(player)
                .expect("discovered")
                .0
                .contains(&crate::crossing::OVERLOOK_LOCATION_ID)
        };
        assert!(
            discovers_at(areas.clone(), valley_local + delta),
            "the shifted valley point still bypasses the discovery circle"
        );
        assert!(
            !discovers_at(areas, valley_local),
            "the unshifted coordinates are outside the valley once shifted"
        );
    }
}

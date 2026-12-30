use super::{
    backgrounds,
    composition::{ModularCatalog, compose_from_root},
    enemies, locations, npcs, placements,
    validation::{
        CatalogKey, CatalogSelection, StoryCatalogs, ValidationCatalogs, validate_catalogs,
        validate_selected, validate_story_catalogs,
    },
};

#[cfg(test)]
pub(crate) use super::shops::build_merchant;
pub use crate::world_rules::{WorldBehavior, WorldRuleId, WorldRules};
use crate::{
    GameState,
    dialogue::DialogueCatalog,
    loading::LoadStatus,
    quest::{FactCatalog, QuestCatalog},
};
pub use backgrounds::{StartingState, build_starting_state};
use bevy::{
    asset::{AssetLoader, LoadContext, LoadState, io::Reader},
    ecs::system::SystemParam,
    prelude::*,
};
pub use enemies::{clan_loadout, enemy_body, enemy_melee};
pub(crate) use enemies::{guard_role, natural_regeneration};
pub use locations::RegionCache;
#[cfg(any(test, feature = "test-support"))]
pub use locations::test_locations;
pub use npcs::npc_loadout;
pub(crate) use npcs::{npc_hit_behaviors, npc_merchant};
pub(crate) use placements::GuardPostPlacement;
#[cfg(test)]
pub(crate) use placements::PlacedEncounter;
pub use placements::{
    CollectedPickups, Footprint, NpcPlacement, NpcRouteDefinition, NpcRouteId,
    NpcRouteStopDefinition, PickupPlacement, PlacedPickup, Placements, SawjawChamber,
};
pub(crate) use placements::{clear_sleep_mask, renew_encounters};
pub(crate) use plutonian_content::catalog_id;
use plutonian_content::parse_ron;
pub use plutonian_content::{
    ActorCapability, ActorKind, ActorRanks, AreaBackdropDefinition, AreaDefinition, AreaId,
    AreaKind, AreaPointLightDefinition, AreaScene, AreaStationDefinition, AreaTransition, Areas,
    BedDefinition, CLAN_CASTER_POWERS, CROSSING_INN_BED, Catalog, CatalogDiagnostic,
    ClanCasterConfig, ClanHunterConfig, ContentId, DiagnosticSeverity, Enemies, EnemyArchetype,
    EnemyBehavior, EnemyDefinition, Landmark, LandmarkKind, LightingProfileId, LocationDefinition,
    LocationId, LocationKind, Locations, ModifierPolicy, MouthHook, MouthInteraction,
    MouthObstruction, MouthVisual, PointLightProfileDefinition, PowerDefinition, PowerTargeting,
    Powers, REQUIRED_MOUTH_HOOKS, REQUIRED_STORY_BINDINGS, RegionBounds, RegionDefinition,
    RequiredMouthHook, RequiredStoryBinding, ResolvedBed, ResolvedTransition, STARTING_TENT_BED,
    SheetBorder, SkillCondition, SkillDefinition, SkillEffect, SkillModifierTarget, SkillRank,
    Skills, StatusAttackKind, StatusCombinationPolicy, StatusDefinition, StatusDirection,
    StatusEventCondition, StatusGroupDefinition, StatusQuantity, StatusReapplicationPolicy,
    StatusRecipient, StatusStrength, StatusTriggerEvent, StatusUnit, Statuses, StoryEffect,
    TransitionEnd, TransitionMouth, catalog_relative_path, is_model_path, positive, read_catalog,
    read_ron,
};
pub use plutonian_content::{
    AppearanceChoices, AppearancePiece, BARE_MARKING_FIT, BodyBuild, GROWTH_FACET_MATERIAL,
    GrowthStyle, Height, MARKING_MATERIAL, MarkingStyle, PLAYER_HEIGHTS, PlutonianAppearance,
    ROBE_WEAVE_MATERIAL, SurfaceRole, Swatch, marking_fit,
};
pub use plutonian_content::{
    BackgroundId, Backgrounds, Recipe, RecipeStack, RecipeStation, Recipes, ShopDefinition, ShopId,
    Shops, StartingInputs, StartingRanks,
};
pub use plutonian_content::{ConsumableEffect, ItemKind, Items, NpcId};
pub use plutonian_content::{FlightProfile, HitQuestAction, NpcRole, Npcs};
pub use plutonian_content::{
    GearEntry, LoadoutPlan, LoadoutRanks, StackPolicy, plan_loadout, plan_stock_stacks,
};
pub(crate) use plutonian_content::{
    MIN_MODIFIER_PERCENT, ModifierGroupDefinition, weapon_attack_kind,
};
pub(crate) use plutonian_content::{RangedDetails, WeaponStats};
use std::{io, marker::PhantomData, time::Instant};

/// Maximum time allowed for the gameplay catalogs to finish loading during boot.
/// The timer starts when catalog handles are requested; if any catalog is still
/// unavailable after this duration, boot transitions to `GameState::Failed`.
const BOOT_TIMEOUT_SECONDS: u64 = 90;

#[derive(TypePath)]
struct CatalogLoader<T>(PhantomData<T>);

impl<T: Catalog + Asset> AssetLoader for CatalogLoader<T> {
    type Asset = T;
    type Settings = ();
    type Error = io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<T, io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        parse_ron(&bytes)
    }

    fn extensions(&self) -> &[&str] {
        &[T::EXTENSION]
    }
}

#[derive(Resource)]
struct CatalogHandles {
    areas: Handle<Areas>,
    items: Handle<Items>,
    shops: Handle<Shops>,
    enemies: Handle<Enemies>,
    placements: Handle<Placements>,
    npcs: Handle<Npcs>,
    powers: Handle<Powers>,
    recipes: Handle<Recipes>,
    locations: Handle<Locations>,
    backgrounds: Handle<Backgrounds>,
    skills: Handle<Skills>,
    statuses: Handle<Statuses>,
    quests: Handle<QuestCatalog>,
    facts: Handle<FactCatalog>,
    started: Instant,
}

pub struct ContentPlugin;

impl Plugin for ContentPlugin {
    fn build(&self, app: &mut App) {
        register::<Areas>(app);
        register::<Items>(app);
        register::<Shops>(app);
        register::<Enemies>(app);
        register::<Placements>(app);
        register::<Npcs>(app);
        register::<Powers>(app);
        register::<Recipes>(app);
        register::<Locations>(app);
        register::<Backgrounds>(app);
        register::<Skills>(app);
        register::<Statuses>(app);
        app.add_observer(placements::spawn_encounters)
            .add_systems(OnEnter(GameState::Boot), request_catalogs)
            .add_systems(Update, prepare_catalogs.run_if(in_state(GameState::Boot)));
    }
}

fn register<T: Catalog + Asset>(app: &mut App) {
    app.init_asset::<T>()
        .register_asset_loader(CatalogLoader::<T>(PhantomData));
}

pub struct LoadedCatalogs {
    pub items: Items,
    pub shops: Shops,
    pub enemies: Enemies,
    pub placements: Placements,
    pub npcs: Npcs,
    pub powers: Powers,
    pub recipes: Recipes,
    pub(crate) locations: Locations,
    pub areas: Areas,
    pub backgrounds: Backgrounds,
    pub(crate) skills: Option<Skills>,
    pub(crate) statuses: Option<Statuses>,
    pub(crate) dialogue: Option<DialogueCatalog>,
    pub quests: Option<QuestCatalog>,
    pub(crate) facts: Option<FactCatalog>,
    pub(crate) world_rules: Option<WorldRules>,
}

/// The catalogs a checkpoint restore validates against, borrowed rather
/// than owned so runtime callers pass the catalog resources directly.
#[derive(Clone, Copy)]
pub struct SaveCatalogs<'a> {
    pub areas: &'a Areas,
    pub items: &'a Items,
    pub shops: &'a Shops,
    pub npcs: &'a Npcs,
    pub placements: &'a Placements,
    pub powers: &'a Powers,
    pub recipes: &'a Recipes,
    pub skills: &'a Skills,
    pub quests: &'a QuestCatalog,
    pub facts: &'a FactCatalog,
}

impl LoadedCatalogs {
    /// Bundle the catalogs a checkpoint restore needs.
    /// Returns `None` when the selection that loaded these catalogs did
    /// not include the skill graph, quests and facts.
    pub fn save_catalogs(&self) -> Option<SaveCatalogs<'_>> {
        let skills = self.skills.as_ref()?;
        Some(SaveCatalogs {
            areas: &self.areas,
            items: &self.items,
            shops: &self.shops,
            npcs: &self.npcs,
            placements: &self.placements,
            powers: &self.powers,
            recipes: &self.recipes,
            skills,
            quests: self.quests.as_ref()?,
            facts: self.facts.as_ref()?,
        })
    }

    /// Bundle the catalogs whole-set validation checks.
    /// Returns `None` when the selection that loaded these catalogs did
    /// not include the skill graph or the status catalog.
    pub fn validation_catalogs(&self) -> Option<ValidationCatalogs<'_>> {
        let skills = self.skills.as_ref()?;
        let statuses = self.statuses.as_ref()?;
        Some(ValidationCatalogs {
            areas: &self.areas,
            items: &self.items,
            shops: &self.shops,
            enemies: &self.enemies,
            placements: &self.placements,
            npcs: &self.npcs,
            powers: &self.powers,
            recipes: &self.recipes,
            locations: &self.locations,
            backgrounds: &self.backgrounds,
            skills,
            statuses,
        })
    }
}

/// The save catalogs as Bevy resources, for systems that restore a
/// checkpoint without naming every catalog resource themselves.
#[derive(SystemParam)]
pub struct SaveCatalogResources<'w> {
    areas: Res<'w, Areas>,
    items: Res<'w, Items>,
    shops: Res<'w, Shops>,
    npcs: Res<'w, Npcs>,
    placements: Res<'w, Placements>,
    powers: Res<'w, Powers>,
    recipes: Res<'w, Recipes>,
    skills: Res<'w, Skills>,
    quests: Res<'w, QuestCatalog>,
    facts: Res<'w, FactCatalog>,
}

impl SaveCatalogResources<'_> {
    pub fn save_catalogs(&self) -> SaveCatalogs<'_> {
        SaveCatalogs {
            areas: &self.areas,
            items: &self.items,
            shops: &self.shops,
            npcs: &self.npcs,
            placements: &self.placements,
            powers: &self.powers,
            recipes: &self.recipes,
            skills: &self.skills,
            quests: &self.quests,
            facts: &self.facts,
        }
    }
}

fn load_modular_catalog<T: ModularCatalog>(root: &std::path::Path) -> Result<T, CatalogDiagnostic> {
    let catalog = compose_from_root(root).map_err(CatalogDiagnostic::error)?;
    Ok(catalog)
}

/// Read and validate the selected authored catalogs beneath `root`.
///
/// Every selected catalog is read and composed first, so the first read or
/// parse failure in [`VALIDATED_CATALOG_PATHS`] order is reported before any
/// cross-check. The selection's validation stages then run in order.
///
/// `on_validated` is invoked only once the complete request has succeeded,
/// once per loaded catalog, in [`VALIDATED_CATALOG_PATHS`] order filtered to
/// the loaded selection, so a failed request never invokes it.
/// `on_diagnostic` is invoked with each warning as it is found, before any
/// later failure is returned. Loading stops at the first error and no partial
/// catalogs are returned; warnings never interrupt loading.
///
/// No shipped rule emits a warning yet: the callback is the reporting contract
/// later progression checks will use, exercised today by a controlled test
/// diagnostic in the validator CLI.
pub fn load_catalogs_with_report(
    root: &std::path::Path,
    selection: CatalogSelection,
    mut on_validated: impl FnMut(&str),
    on_diagnostic: impl FnMut(&CatalogDiagnostic),
) -> Result<LoadedCatalogs, CatalogDiagnostic> {
    let _ = &on_diagnostic;
    // Fields are read in this order, which is the report order.
    let catalogs = LoadedCatalogs {
        areas: read_catalog(root)?,
        items: read_catalog(root)?,
        shops: read_catalog(root)?,
        enemies: read_catalog(root)?,
        placements: read_catalog(root)?,
        npcs: read_catalog(root)?,
        powers: read_catalog(root)?,
        recipes: read_catalog(root)?,
        locations: read_catalog(root)?,
        backgrounds: read_catalog(root)?,
        skills: selection
            .selects(CatalogKey::Skills)
            .then(|| read_catalog(root))
            .transpose()?,
        statuses: selection
            .selects(CatalogKey::Statuses)
            .then(|| read_catalog(root))
            .transpose()?,
        dialogue: selection
            .selects(CatalogKey::Dialogue)
            .then(|| load_modular_catalog(root))
            .transpose()?,
        quests: selection
            .selects(CatalogKey::Quests)
            .then(|| load_modular_catalog(root))
            .transpose()?,
        facts: selection
            .selects(CatalogKey::Facts)
            .then(|| load_modular_catalog(root))
            .transpose()?,
        world_rules: selection
            .selects(CatalogKey::WorldRules)
            .then(|| load_modular_catalog(root))
            .transpose()?,
    };
    validate_selected(&catalogs, selection)?;
    for path in selection.paths() {
        on_validated(path);
    }
    Ok(catalogs)
}

/// Read and validate the selected authored catalogs beneath `root` without booting Bevy.
pub fn load_catalogs(
    root: &std::path::Path,
    selection: CatalogSelection,
) -> Result<LoadedCatalogs, CatalogDiagnostic> {
    load_catalogs_with_report(root, selection, |_| {}, |_| {})
}

fn request_catalogs(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(CatalogHandles {
        areas: server.load(Areas::PATH),
        items: server.load(Items::PATH),
        shops: server.load(Shops::PATH),
        enemies: server.load(Enemies::PATH),
        placements: server.load(Placements::PATH),
        npcs: server.load(Npcs::PATH),
        powers: server.load(Powers::PATH),
        recipes: server.load(Recipes::PATH),
        locations: server.load(Locations::PATH),
        backgrounds: server.load(Backgrounds::PATH),
        skills: server.load(Skills::PATH),
        statuses: server.load(Statuses::PATH),
        quests: server.load(format!("data://{}", QuestCatalog::PATH)),
        facts: server.load(format!("data://{}", FactCatalog::PATH)),
        started: Instant::now(),
    });
}

#[derive(SystemParam)]
struct CatalogAssets<'w> {
    areas: Res<'w, Assets<Areas>>,
    items: Res<'w, Assets<Items>>,
    shops: Res<'w, Assets<Shops>>,
    enemies: Res<'w, Assets<Enemies>>,
    placements: Res<'w, Assets<Placements>>,
    npcs: Res<'w, Assets<Npcs>>,
    powers: Res<'w, Assets<Powers>>,
    recipes: Res<'w, Assets<Recipes>>,
    locations: Res<'w, Assets<Locations>>,
    backgrounds: Res<'w, Assets<Backgrounds>>,
    skills: Res<'w, Assets<Skills>>,
    statuses: Res<'w, Assets<Statuses>>,
    quests: Res<'w, Assets<QuestCatalog>>,
    facts: Res<'w, Assets<FactCatalog>>,
}

fn prepare_catalogs(
    mut commands: Commands,
    server: Res<AssetServer>,
    handles: Res<CatalogHandles>,
    catalogs: CatalogAssets,
    mut status: ResMut<LoadStatus>,
    mut next: ResMut<NextState<GameState>>,
) {
    let CatalogAssets {
        areas: areas_assets,
        items: items_assets,
        shops: shops_assets,
        enemies: enemies_assets,
        placements: placements_assets,
        npcs: npcs_assets,
        powers: powers_assets,
        recipes: recipes_assets,
        locations: locations_assets,
        backgrounds: backgrounds_assets,
        skills: skills_assets,
        statuses: statuses_assets,
        quests: quests_assets,
        facts: facts_assets,
    } = catalogs;
    for (id, path) in [
        (handles.areas.id().untyped(), Areas::PATH),
        (handles.items.id().untyped(), Items::PATH),
        (handles.shops.id().untyped(), Shops::PATH),
        (handles.enemies.id().untyped(), Enemies::PATH),
        (handles.placements.id().untyped(), Placements::PATH),
        (handles.npcs.id().untyped(), Npcs::PATH),
        (handles.powers.id().untyped(), Powers::PATH),
        (handles.recipes.id().untyped(), Recipes::PATH),
        (handles.locations.id().untyped(), Locations::PATH),
        (handles.backgrounds.id().untyped(), Backgrounds::PATH),
        (handles.skills.id().untyped(), Skills::PATH),
        (handles.statuses.id().untyped(), Statuses::PATH),
        (handles.quests.id().untyped(), QuestCatalog::PATH),
        (handles.facts.id().untyped(), FactCatalog::PATH),
    ] {
        if let Some(LoadState::Failed(error)) = server.get_load_state(id) {
            status.error = Some(format!("Could not load {path}: {error}"));
            next.set(GameState::Failed);
            return;
        }
    }
    if handles.started.elapsed().as_secs() > BOOT_TIMEOUT_SECONDS {
        status.error = Some("Timed out while loading gameplay catalogs".into());
        next.set(GameState::Failed);
        return;
    }
    let (
        Some(areas),
        Some(items),
        Some(shops),
        Some(enemies),
        Some(placements),
        Some(npcs),
        Some(powers),
        Some(recipes),
        Some(locations),
        Some(backgrounds),
        Some(skills),
        Some(statuses),
        Some(quests),
        Some(facts),
    ) = (
        areas_assets.get(&handles.areas),
        items_assets.get(&handles.items),
        shops_assets.get(&handles.shops),
        enemies_assets.get(&handles.enemies),
        placements_assets.get(&handles.placements),
        npcs_assets.get(&handles.npcs),
        powers_assets.get(&handles.powers),
        recipes_assets.get(&handles.recipes),
        locations_assets.get(&handles.locations),
        backgrounds_assets.get(&handles.backgrounds),
        skills_assets.get(&handles.skills),
        statuses_assets.get(&handles.statuses),
        quests_assets.get(&handles.quests),
        facts_assets.get(&handles.facts),
    )
    else {
        return;
    };
    if let Err(error) = validate_catalogs(ValidationCatalogs {
        areas,
        items,
        shops,
        enemies,
        placements,
        npcs,
        powers,
        recipes,
        locations,
        backgrounds,
        skills,
        statuses,
    })
    .and_then(|()| {
        validate_story_catalogs(StoryCatalogs {
            quests,
            facts,
            npcs,
            items,
            placements,
            locations,
            powers,
        })
    }) {
        status.error = Some(error.to_string());
        next.set(GameState::Failed);
        return;
    }
    commands.insert_resource(areas.clone());
    commands.insert_resource(items.clone());
    commands.insert_resource(shops.clone());
    commands.insert_resource(enemies.clone());
    commands.insert_resource(placements.clone());
    commands.insert_resource(npcs.clone());
    commands.insert_resource(powers.clone());
    commands.insert_resource(recipes.clone());
    commands.insert_resource(locations.clone());
    commands.insert_resource(backgrounds.clone());
    commands.insert_resource(skills.clone());
    commands.insert_resource(statuses.clone());
    commands.insert_resource(quests.clone());
    commands.insert_resource(facts.clone());
    commands.remove_resource::<CatalogHandles>();
    next.set(GameState::Title);
}

/// Resolve a local point in `area` to world space through the Area catalog.
pub fn world_point(areas: &Areas, area: AreaId, local: Vec3) -> Vec3 {
    let [x, y, z] = areas
        .local_to_world(area, local.to_array())
        .unwrap_or_else(|error| panic!("{error}"));
    Vec3::new(x, y, z)
}

/// Test-only: move `area`'s catalog origin by `delta` so tests can prove
/// interior fixtures resolve through the supplied catalog, not a constant.
#[cfg(any(test, feature = "test-support"))]
pub fn shift_area_origin(areas: &mut Areas, area: AreaId, delta: Vec3) {
    let definition = areas
        .areas
        .iter_mut()
        .find(|definition| definition.id == area)
        .expect("the shifted Area is a required Area");
    definition.origin = (Vec3::from_array(definition.origin) + delta).to_array();
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_areas() -> Areas {
    let mut areas: Areas = plutonian_content::test_support::read_shipped();
    add_test_worm_nest_bed(&mut areas);
    areas.validate().expect("Area catalog validates");
    areas
}

/// Test-only bed inside the Worm Nest, for checkpoint loading coverage
/// without exposing a new save point in the shipped world.
#[cfg(any(test, feature = "test-support"))]
pub const TEST_WORM_NEST_BED: ContentId = ContentId::new("test_worm_nest_bed");

/// Add [`TEST_WORM_NEST_BED`] to `areas`, waking the player on the Worm
/// Nest interior landing.
#[cfg(any(test, feature = "test-support"))]
pub fn add_test_worm_nest_bed(areas: &mut Areas) {
    if areas.bed(TEST_WORM_NEST_BED).is_some() {
        return;
    }
    let anchor = crate::worm_nest::INTERIOR_LANDING_LOCAL + bevy::math::Vec3::Y * 0.45;
    let probe = crate::worm_nest::interior_landing_probe(areas);
    let origin = world_point(areas, AreaId::WormNest, bevy::math::Vec3::ZERO);
    let arrival = probe - origin - anchor;
    areas
        .areas
        .iter_mut()
        .find(|definition| definition.id == AreaId::WormNest)
        .expect("the Worm Nest is a required Area")
        .beds
        .push(BedDefinition {
            id: TEST_WORM_NEST_BED,
            name: "Interior test bed".into(),
            anchor_local: anchor.to_array(),
            arrival_offset: arrival.to_array(),
        });
}
#[cfg(any(test, feature = "test-support"))]
pub use placements::{test_consequential_placements, test_placements, test_relocated_guard_post};
#[cfg(any(test, feature = "test-support"))]
pub use plutonian_content::test_support::{
    SkillBuilder, SkillsBuilder, test_backgrounds, test_conditional_modifier, test_enemies,
    test_items, test_modifier, test_npcs, test_powers, test_recipes, test_requirement, test_shops,
    test_skill_mut, test_skills, test_statuses,
};
/// The shipped quest catalog, composed once for read-only lookups.
#[cfg(any(test, feature = "test-support"))]
pub fn test_quests() -> &'static QuestCatalog {
    static QUESTS: std::sync::OnceLock<QuestCatalog> = std::sync::OnceLock::new();
    QUESTS.get_or_init(super::composition::shipped)
}

/// The shipped fact catalog, composed once for read-only lookups.
#[cfg(any(test, feature = "test-support"))]
pub fn test_facts() -> &'static FactCatalog {
    static FACTS: std::sync::OnceLock<FactCatalog> = std::sync::OnceLock::new();
    FACTS.get_or_init(super::composition::shipped)
}

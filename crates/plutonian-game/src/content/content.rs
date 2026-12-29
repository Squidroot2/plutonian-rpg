use super::{
    appearance_swatches, areas, backgrounds,
    composition::{ModularCatalog, compose_from_root},
    enemies, items, locations, npcs, placements, plutonian_appearance, powers, recipes, shops,
    skills, statuses,
};

pub(crate) use super::ids::catalog_id;
pub use crate::world_rules::{WorldBehavior, WorldRuleId, WorldRules};
pub use appearance_swatches::{Height, PLAYER_HEIGHTS, Swatch};
pub use areas::{
    AreaDefinition, AreaId, AreaKind, AreaScene, AreaTransition, Areas, SheetBorder, TransitionEnd,
};
pub use backgrounds::{BackgroundId, Backgrounds};
pub(crate) use enemies::CLAN_CASTER_POWERS;
pub use enemies::{ClanCasterConfig, ClanHunterConfig, Enemies, EnemyArchetype, EnemyDefinition};
pub use items::ConsumableEffect;
pub use items::is_model_path;
pub use items::{ItemKind, Items};
pub(crate) use items::{RangedDetails, WeaponStats};
#[cfg(any(test, feature = "test-support"))]
pub use locations::test_locations;
pub use locations::{
    LandmarkKind, LocationDefinition, LocationId, LocationKind, Locations, RegionCache,
};
#[cfg(any(test, feature = "test-support"))]
pub use locations::{RegionBounds, RegionDefinition};
#[cfg(any(test, feature = "test-support"))]
pub use npcs::test_npcs;
pub use npcs::{FlightProfile, NpcId, NpcRole, Npcs};
pub(crate) use placements::GuardPostPlacement;
#[cfg(test)]
pub(crate) use placements::PlacedEncounter;
pub use placements::{
    CollectedPickups, Footprint, NpcPlacement, NpcRouteDefinition, NpcRouteId,
    NpcRouteStopDefinition, PickupPlacement, PlacedPickup, Placements, SawjawChamber,
};
pub(crate) use placements::{clear_sleep_mask, renew_encounters};
pub use plutonian_appearance::{
    AppearanceChoices, AppearancePiece, BARE_MARKING_FIT, BodyBuild, GROWTH_FACET_MATERIAL,
    GrowthStyle, MARKING_MATERIAL, MarkingStyle, PlutonianAppearance, ROBE_WEAVE_MATERIAL,
    SurfaceRole, marking_fit,
};
pub use powers::{PowerDefinition, PowerTargeting, Powers};
pub use recipes::RecipeStack;
pub use recipes::{Recipe, RecipeStation, Recipes};
pub use shops::{ShopDefinition, ShopId, Shops};
pub(crate) use skills::{MIN_MODIFIER_PERCENT, ModifierGroupDefinition};
pub use skills::{
    ModifierPolicy, SkillCondition, SkillDefinition, SkillEffect, SkillModifierTarget, SkillRank,
    Skills,
};
pub(crate) use statuses::weapon_attack_kind;
#[allow(
    unused_imports,
    reason = "status catalog types are consumed by runtime status application in #900"
)]
pub use statuses::{
    ActorCapability, ActorKind, StatusAttackKind, StatusCombinationPolicy, StatusDefinition,
    StatusDirection, StatusEventCondition, StatusGroupDefinition, StatusQuantity,
    StatusReapplicationPolicy, StatusRecipient, StatusStrength, StatusTriggerEvent, StatusUnit,
    Statuses,
};

use crate::{
    GameState,
    dialogue::DialogueCatalog,
    loading::LoadStatus,
    quest::{FactCatalog, QuestCatalog},
};
use bevy::{
    asset::{AssetLoader, LoadContext, LoadState, io::Reader},
    ecs::system::SystemParam,
    prelude::*,
};
use serde::{Deserialize, Deserializer, de::Error as _};
use std::{fmt, io, marker::PhantomData, time::Instant};

/// Maximum byte length for authored IDs, which fits the fixed-size inline
/// representation of [`ContentId`] while keeping the accepted ID limit explicit.
/// IDs are ASCII, so this is also their maximum character count; checkpoints
/// serialize them as strings rather than storing the padded representation.
const MAX_ID_BYTES: usize = 48;
/// Maximum time allowed for the gameplay catalogs to finish loading during boot.
/// The timer starts when catalog handles are requested; if any catalog is still
/// unavailable after this duration, boot transitions to `GameState::Failed`.
const BOOT_TIMEOUT_SECONDS: u64 = 90;

/// A short authored ID. Its inline representation keeps inventory and encounter keys copyable.
/// Checkpoint schemas encode these IDs as strings.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, bitcode::Encode, bitcode::Decode)]
pub struct ContentId([u8; MAX_ID_BYTES]);

impl ContentId {
    pub const fn new(id: &str) -> Self {
        let bytes = id.as_bytes();
        assert!(
            bytes.len() <= MAX_ID_BYTES,
            "built-in content ID is too long"
        );
        let mut value = [0; MAX_ID_BYTES];
        let mut i = 0;
        while i < bytes.len() {
            value[i] = bytes[i];
            i += 1;
        }
        Self(value)
    }

    pub(crate) fn parse(id: &str) -> Result<Self, String> {
        if id.is_empty()
            || id.len() > MAX_ID_BYTES
            || !id.as_bytes()[0].is_ascii_lowercase()
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(format!(
                "Invalid content ID {id:?}. Use 1–{MAX_ID_BYTES} lowercase ASCII letters, digits or underscores, starting with a letter."
            ));
        }
        Ok(Self::new(id))
    }

    pub fn as_str(&self) -> &str {
        let end = self
            .0
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(MAX_ID_BYTES);
        std::str::from_utf8(&self.0[..end]).expect("content IDs contain only ASCII")
    }
}

impl fmt::Debug for ContentId {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(output)
    }
}

impl fmt::Display for ContentId {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ContentId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::parse(&String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

pub trait Catalog: Asset + for<'de> Deserialize<'de> {
    const PATH: &'static str;
    const EXTENSION: &'static str;
}

#[derive(TypePath)]
struct CatalogLoader<T>(PhantomData<T>);

impl<T: Catalog> AssetLoader for CatalogLoader<T> {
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
        ron::de::from_bytes(&bytes).map_err(io::Error::other)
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

fn register<T: Catalog>(app: &mut App) {
    app.init_asset::<T>()
        .register_asset_loader(CatalogLoader::<T>(PhantomData));
}

#[derive(Clone, Copy, Debug)]
pub struct CatalogSelection {
    pub(crate) locations: bool,
    pub(crate) dialogue: bool,
    pub(crate) quests: bool,
    pub(crate) skills: bool,
    pub(crate) statuses: bool,
    pub(crate) world_rules: bool,
}

impl CatalogSelection {
    pub const ALL: Self = Self {
        locations: true,
        dialogue: true,
        quests: true,
        skills: true,
        statuses: true,
        world_rules: true,
    };

    pub(crate) const SAVE: Self = Self {
        locations: true,
        dialogue: false,
        quests: false,
        skills: true,
        statuses: false,
        world_rules: false,
    };

    pub const SIM: Self = Self {
        // Shipped quests read discovered locations, so the sim
        // selection includes the location catalog they reference.
        locations: true,
        dialogue: false,
        quests: true,
        skills: false,
        statuses: false,
        world_rules: false,
    };
}

static EMPTY_LOCATIONS: Locations = Locations {
    locations: Vec::new(),
    landmarks: Vec::new(),
    regions: Vec::new(),
};

pub struct LoadedCatalogs {
    pub items: Items,
    pub shops: Shops,
    pub enemies: Enemies,
    pub placements: Placements,
    pub npcs: Npcs,
    pub powers: Powers,
    pub recipes: Recipes,
    pub(crate) locations: Option<Locations>,
    pub areas: Areas,
    pub backgrounds: Backgrounds,
    pub(crate) skills: Option<Skills>,
    pub(crate) statuses: Option<Statuses>,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Loaded and validated by the shared loader; read in tests and available for future tool callers"
        )
    )]
    pub(crate) dialogue: Option<DialogueCatalog>,
    pub quests: Option<QuestCatalog>,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Loaded and validated by the shared loader; read in tests and available for future tool callers"
        )
    )]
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
}

/// The catalogs whole-set validation checks against each other, borrowed
/// rather than owned so boot and tool callers pass catalogs by reference.
#[derive(Clone, Copy)]
pub struct ValidationCatalogs<'a> {
    pub areas: &'a Areas,
    pub items: &'a Items,
    pub shops: &'a Shops,
    pub enemies: &'a Enemies,
    pub placements: &'a Placements,
    pub npcs: &'a Npcs,
    pub powers: &'a Powers,
    pub recipes: &'a Recipes,
    pub backgrounds: &'a Backgrounds,
    pub skills: &'a Skills,
    pub statuses: &'a Statuses,
}

impl LoadedCatalogs {
    /// Bundle the catalogs a checkpoint restore needs.
    /// Returns `None` when the selection that loaded these catalogs did
    /// not include the skill graph.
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
        }
    }
}

/// How serious a catalog finding is.
///
/// Errors stop loading at the first failure; warnings are reported through
/// the diagnostic callback in [`load_catalogs_with_report`] and loading
/// continues, so a warning alone never rejects a catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Warning,
    Error,
}

/// One catalog validation finding, shared by boot validation, offline tools
/// and the `plutonian-validate` CLI so all of them format findings alike.
///
/// `path` is relative to the data root where the loading boundary knows it.
/// Owning-record and field context (for example
/// `entry sella field equipment[0].item`) is carried in `message` by the
/// validating catalog. Warnings render with a `warning: ` prefix so they
/// stay visible while loading continues; errors keep the established
/// `{path}: {message}` form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogDiagnostic {
    severity: DiagnosticSeverity,
    path: Option<String>,
    message: String,
}

impl CatalogDiagnostic {
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            severity: DiagnosticSeverity::Error,
            path: None,
            message: message.into(),
        }
    }

    pub fn warning(message: impl Into<String>) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            path: None,
            message: message.into(),
        }
    }

    pub fn severity(&self) -> DiagnosticSeverity {
        self.severity
    }

    /// Attach the data-root-relative catalog path this finding belongs to.
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }
}

impl fmt::Display for CatalogDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.severity == DiagnosticSeverity::Warning {
            write!(f, "warning: ")?;
        }
        if let Some(path) = &self.path {
            write!(f, "{path}: ")?;
        }
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for CatalogDiagnostic {}

pub const fn catalog_relative_path<T: Catalog>() -> &'static str {
    let bytes = T::PATH.as_bytes();
    let prefix = b"data://";
    if bytes.len() < prefix.len() {
        panic!("catalog uses the data asset source");
    }
    let mut index = 0;
    while index < prefix.len() {
        if bytes[index] != prefix[index] {
            panic!("catalog uses the data asset source");
        }
        index += 1;
    }
    let (_, relative) = bytes.split_at(prefix.len());
    match std::str::from_utf8(relative) {
        Ok(path) => path,
        Err(_) => panic!("catalog uses the data asset source"),
    }
}

/// Data-root-relative catalog paths in the order
/// [`load_catalogs_with_report`] reports them under
/// [`CatalogSelection::ALL`].
///
/// Reporting happens only after the complete selected request succeeds:
/// one report per loaded catalog, in this order, filtered to the loaded
/// selection (so other selections report the corresponding subsequence).
///
/// This is the single source of truth for that order: each entry is derived
/// from its catalog type's path, and the `plutonian-validate` CLI test
/// `reports_catalogs_in_order_only_after_complete_success` pins this list
/// against the `Validated ...` lines the loader reports, so adding a
/// catalog to the loader without updating this list (or vice versa) fails
/// that test.
pub const VALIDATED_CATALOG_PATHS: &[&str] = &[
    catalog_relative_path::<Areas>(),
    catalog_relative_path::<Items>(),
    catalog_relative_path::<Shops>(),
    catalog_relative_path::<Enemies>(),
    catalog_relative_path::<Placements>(),
    catalog_relative_path::<Npcs>(),
    catalog_relative_path::<Powers>(),
    catalog_relative_path::<Recipes>(),
    catalog_relative_path::<Locations>(),
    catalog_relative_path::<Backgrounds>(),
    catalog_relative_path::<Skills>(),
    catalog_relative_path::<Statuses>(),
    <DialogueCatalog as ModularCatalog>::PATH,
    <QuestCatalog as ModularCatalog>::PATH,
    <FactCatalog as ModularCatalog>::PATH,
    <WorldRules as ModularCatalog>::PATH,
];

fn load_asset_catalog<T: Catalog>(
    root: &std::path::Path,
    validate: impl FnOnce(&T) -> Result<(), String>,
) -> Result<T, CatalogDiagnostic> {
    let relative_path = catalog_relative_path::<T>();
    let catalog: T = read_ron(root.join(relative_path))
        .map_err(|error| CatalogDiagnostic::error(error.to_string()).with_path(relative_path))?;
    validate(&catalog).map_err(|error| CatalogDiagnostic::error(error).with_path(relative_path))?;
    Ok(catalog)
}

fn load_modular_catalog<T: ModularCatalog>(root: &std::path::Path) -> Result<T, CatalogDiagnostic> {
    let catalog = compose_from_root(root).map_err(CatalogDiagnostic::error)?;
    Ok(catalog)
}

/// Read and validate the selected authored catalogs beneath `root`.
///
/// `on_validated` is invoked only once the complete request has succeeded —
/// every selected catalog read, individually validated, and cross-checked
/// against the others — once per loaded catalog, in
/// [`VALIDATED_CATALOG_PATHS`] order filtered to the loaded selection, so a
/// failed request never invokes it. `on_diagnostic` is invoked with each
/// warning as it is found, before any later failure is returned. Loading
/// stops at the first error and no partial catalogs are returned; warnings
/// never interrupt loading.
/// Under [`CatalogSelection::ALL`] the reported paths, in order, are
/// [`VALIDATED_CATALOG_PATHS`].
///
/// No shipped rule emits a warning yet: the callback is the reporting contract
/// later progression checks will use, exercised today by a controlled test
/// diagnostic in the validator CLI.
#[expect(
    clippy::too_many_lines,
    reason = "the catalog load sequence mirrors validate_catalogs step for step"
)]
pub fn load_catalogs_with_report(
    root: &std::path::Path,
    selection: CatalogSelection,
    mut on_validated: impl FnMut(&str),
    on_diagnostic: impl FnMut(&CatalogDiagnostic),
) -> Result<LoadedCatalogs, CatalogDiagnostic> {
    let _ = &on_diagnostic;
    // Keep these checks in sync with `validate_catalogs`; this path buffers
    // each loaded catalog's path and reports them only after every check in
    // the complete request has passed.
    let mut validated: Vec<&'static str> = Vec::new();
    let areas: Areas = load_asset_catalog(root, Areas::validate)?;
    crate::dungeon::validate_transition_portals(&areas, &crate::dungeon::ShippedMouth::ALL)
        .map_err(|error| {
            CatalogDiagnostic::error(error).with_path(catalog_relative_path::<Areas>())
        })?;
    validated.push(catalog_relative_path::<Areas>());
    let items: Items = load_asset_catalog(root, Items::validate)?;
    validated.push(catalog_relative_path::<Items>());
    let shops: Shops = load_asset_catalog(root, |catalog: &Shops| catalog.validate(&items))?;
    validated.push(catalog_relative_path::<Shops>());
    let enemies: Enemies = load_asset_catalog(root, |catalog: &Enemies| catalog.validate(&items))?;
    validated.push(catalog_relative_path::<Enemies>());
    let npc_path = catalog_relative_path::<Npcs>();
    let npcs: Npcs = read_ron(root.join(npc_path))
        .map_err(|error| CatalogDiagnostic::error(error.to_string()).with_path(npc_path))?;
    let placements = load_asset_catalog(root, |catalog: &Placements| {
        catalog.validate(&items, &enemies, &npcs)
    })?;
    validated.push(catalog_relative_path::<Placements>());
    npcs.validate(&items)
        .and_then(|()| npcs.validate_references(&shops))
        .and_then(|()| npcs.validate_area_references(&areas))
        .map_err(|error| CatalogDiagnostic::error(error).with_path(npc_path))?;
    placements
        .validate_area_references(&areas)
        .map_err(|error| {
            CatalogDiagnostic::error(error).with_path(catalog_relative_path::<Placements>())
        })?;
    validated.push(npc_path);
    let powers: Powers = load_asset_catalog(root, Powers::validate)?;
    validated.push(catalog_relative_path::<Powers>());
    let recipes: Recipes = load_asset_catalog(root, |recipes: &Recipes| recipes.validate(&items))?;
    validated.push(catalog_relative_path::<Recipes>());
    items
        .validate_powers(&powers)
        .map_err(CatalogDiagnostic::error)?;
    enemies
        .validate_powers(&items, &powers)
        .map_err(CatalogDiagnostic::error)?;
    let locations = selection
        .locations
        .then(|| load_asset_catalog(root, Locations::validate))
        .transpose()?;
    if let Some(locations) = &locations {
        validated.push(catalog_relative_path::<Locations>());
        locations
            .validate_area_references(&areas)
            .map_err(|error| {
                CatalogDiagnostic::error(error).with_path(catalog_relative_path::<Locations>())
            })?;
    }
    let backgrounds: Backgrounds = load_asset_catalog(root, |catalog: &Backgrounds| {
        catalog.validate(&items, &powers, &recipes)
    })?;
    validated.push(catalog_relative_path::<Backgrounds>());
    let skills = selection
        .skills
        .then(|| load_asset_catalog(root, Skills::validate))
        .transpose()?;
    if skills.is_some() {
        validated.push(catalog_relative_path::<Skills>());
    }
    let statuses = selection
        .statuses
        .then(|| load_asset_catalog(root, |catalog: &Statuses| catalog.validate(&powers)))
        .transpose()?;
    if statuses.is_some() {
        validated.push(catalog_relative_path::<Statuses>());
    }
    if let Some(status_catalog) = &statuses {
        powers
            .validate_statuses(status_catalog)
            .map_err(CatalogDiagnostic::error)?;
        items
            .validate_statuses(status_catalog)
            .map_err(CatalogDiagnostic::error)?;
    }
    if let Some(skill_catalog) = &skills {
        recipes
            .validate_skill_requirements(skill_catalog)
            .map_err(|error| {
                CatalogDiagnostic::error(error).with_path(catalog_relative_path::<Recipes>())
            })?;
    }
    let dialogue = selection
        .dialogue
        .then(|| load_modular_catalog::<DialogueCatalog>(root))
        .transpose()?;
    if dialogue.is_some() {
        validated.push(<DialogueCatalog as ModularCatalog>::PATH);
    }
    if let Some(skill_catalog) = &skills {
        crate::dungeon::validate_skill_inspects(skill_catalog).map_err(CatalogDiagnostic::error)?;
    }
    let quests = selection
        .quests
        .then(|| load_modular_catalog::<QuestCatalog>(root))
        .transpose()?;
    if quests.is_some() {
        validated.push(<QuestCatalog as ModularCatalog>::PATH);
    }
    let facts = selection
        .quests
        .then(|| load_modular_catalog::<FactCatalog>(root))
        .transpose()?;
    if facts.is_some() {
        validated.push(<FactCatalog as ModularCatalog>::PATH);
    }
    let location_catalog = locations.as_ref().unwrap_or(&EMPTY_LOCATIONS);
    if let (Some(quests), Some(facts)) = (&quests, &facts) {
        quests
            .validate_references(&npcs, facts, &items, &placements, location_catalog, &powers)
            .map_err(CatalogDiagnostic::error)?;
    }
    if let (Some(dialogue), Some(skills), Some(quests), Some(facts)) =
        (&dialogue, &skills, &quests, &facts)
    {
        dialogue
            .validate_references(crate::dialogue::DialogueReferences {
                npcs: &npcs,
                shops: &shops,
                items: &items,
                recipes: &recipes,
                skills,
                powers: &powers,
                quests,
                facts,
                locations: location_catalog,
                placements: &placements,
            })
            .map_err(CatalogDiagnostic::error)?;
    }
    let world_rules = selection
        .world_rules
        .then(|| load_modular_catalog::<WorldRules>(root))
        .transpose()?;
    if world_rules.is_some() {
        validated.push(<WorldRules as ModularCatalog>::PATH);
    }
    if let (Some(world_rules), Some(quests), Some(facts)) = (&world_rules, &quests, &facts) {
        world_rules
            .validate_references(quests, &npcs, facts, location_catalog, &placements)
            .map_err(CatalogDiagnostic::error)?;
    }

    // Report in the shared order, failing loudly if a loaded catalog is
    // missing from it instead of silently dropping that catalog.
    validated.sort_by_key(|path| {
        VALIDATED_CATALOG_PATHS
            .iter()
            .position(|candidate| candidate == path)
            .expect("every loaded catalog is listed in VALIDATED_CATALOG_PATHS")
    });
    for path in validated {
        on_validated(path);
    }
    Ok(LoadedCatalogs {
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
        dialogue,
        quests,
        world_rules,
    })
}

/// Read and validate the selected authored catalogs beneath `root` without booting Bevy.
pub fn load_catalogs(
    root: &std::path::Path,
    selection: CatalogSelection,
) -> Result<LoadedCatalogs, CatalogDiagnostic> {
    load_catalogs_with_report(root, selection, |_| {}, |_| {})
}

/// Load and validate the catalogs a checkpoint needs, including the Orbit
/// skill graph used to check saved perk ranks.
pub(crate) fn read_save_catalogs(
    root: &std::path::Path,
) -> io::Result<(
    Areas,
    Items,
    Shops,
    Npcs,
    Placements,
    Powers,
    Recipes,
    Skills,
    Locations,
)> {
    let catalogs = load_catalogs(root, CatalogSelection::SAVE).map_err(io::Error::other)?;
    Ok((
        catalogs.areas,
        catalogs.items,
        catalogs.shops,
        catalogs.npcs,
        catalogs.placements,
        catalogs.powers,
        catalogs.recipes,
        catalogs
            .skills
            .expect("the SAVE selection always loads the skill graph"),
        catalogs
            .locations
            .expect("the SAVE selection always loads locations"),
    ))
}

pub fn read_ron<T: serde::de::DeserializeOwned>(path: std::path::PathBuf) -> io::Result<T> {
    let read = || ron::de::from_bytes(&std::fs::read(&path)?).map_err(io::Error::other);
    read().map_err(|error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("Could not read {}: {error}", path.display()),
        )
    })
}

pub fn validate_catalogs(catalogs: ValidationCatalogs<'_>) -> Result<(), CatalogDiagnostic> {
    let ValidationCatalogs {
        areas,
        items,
        shops,
        enemies,
        placements,
        npcs,
        powers,
        recipes,
        backgrounds,
        skills,
        statuses,
    } = catalogs;
    // Keep this list in sync with `load_catalogs_with_report`, which loads and validates each catalog.
    let error = CatalogDiagnostic::error;
    areas.validate().map_err(error)?;
    crate::dungeon::validate_transition_portals(areas, &crate::dungeon::ShippedMouth::ALL)
        .map_err(error)?;
    placements.validate_area_references(areas).map_err(error)?;
    npcs.validate_area_references(areas).map_err(error)?;
    items.validate().map_err(error)?;
    shops.validate(items).map_err(error)?;
    enemies.validate(items).map_err(error)?;
    placements.validate(items, enemies, npcs).map_err(error)?;
    npcs.validate(items).map_err(error)?;
    npcs.validate_references(shops).map_err(error)?;
    powers.validate().map_err(error)?;
    recipes.validate(items).map_err(error)?;
    recipes.validate_skill_requirements(skills).map_err(error)?;
    items.validate_powers(powers).map_err(error)?;
    enemies.validate_powers(items, powers).map_err(error)?;
    backgrounds
        .validate(items, powers, recipes)
        .map_err(error)?;
    skills.validate().map_err(error)?;
    statuses.validate(powers).map_err(error)?;
    powers.validate_statuses(statuses).map_err(error)?;
    items.validate_statuses(statuses).map_err(error)?;
    crate::dungeon::validate_skill_inspects(skills).map_err(error)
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
        backgrounds,
        skills,
        statuses,
    })
    .and_then(|()| locations.validate().map_err(CatalogDiagnostic::error))
    .and_then(|()| {
        locations
            .validate_area_references(areas)
            .map_err(CatalogDiagnostic::error)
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
    commands.remove_resource::<CatalogHandles>();
    next.set(GameState::Title);
}

pub fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

#[cfg(any(test, feature = "test-support"))]
pub use areas::test_areas;
#[cfg(any(test, feature = "test-support"))]
pub use backgrounds::test_backgrounds;
#[cfg(any(test, feature = "test-support"))]
pub use enemies::test_enemies;
#[cfg(any(test, feature = "test-support"))]
pub use items::test_items;

#[cfg(any(test, feature = "test-support"))]
pub use placements::{test_consequential_placements, test_placements, test_relocated_guard_post};
#[cfg(any(test, feature = "test-support"))]
pub use powers::test_powers;
#[cfg(any(test, feature = "test-support"))]
pub use recipes::test_recipes;
#[cfg(any(test, feature = "test-support"))]
pub use shops::test_shops;
#[cfg(any(test, feature = "test-support"))]
pub use skills::{
    SkillBuilder, SkillsBuilder, test_conditional_modifier, test_modifier, test_requirement,
    test_skill_mut, test_skills,
};
#[cfg(any(test, feature = "test-support"))]
pub use statuses::test_statuses;

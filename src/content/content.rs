use super::{
    backgrounds, enemies, items, locations, npcs, placements, powers, recipes, skills, statuses,
};

pub(crate) use backgrounds::{BackgroundId, Backgrounds};
pub(crate) use enemies::{Enemies, EnemyArchetype, EnemyDefinition};
pub(crate) use items::{ConsumableEffect, RangedDetails, WeaponStats, is_model_path};
pub use items::{ItemKind, Items};
pub(crate) use locations::{LandmarkKind, LocationDefinition, LocationId, Locations, RegionCache};
#[cfg(test)]
pub(crate) use locations::{RegionBounds, RegionDefinition};
#[cfg(test)]
pub(crate) use npcs::test_npcs;
pub(crate) use npcs::{NpcId, Npcs};
pub(crate) use placements::{CollectedPickups, PlacedPickup, Placements};
#[allow(
    unused_imports,
    reason = "consumed by the inn infestation quest in #674 and verified by placement tests"
)]
pub(crate) use placements::{EncounterGroup, InnInfestationRoster};
pub(crate) use placements::{clear_sleep_mask, renew_encounters};
pub(crate) use powers::{PowerDefinition, PowerTargeting, Powers};
#[cfg(any(test, feature = "smoke"))]
pub(crate) use recipes::RecipeStack;
pub(crate) use recipes::{Recipe, RecipeStation, Recipes};
pub(crate) use skills::{
    MIN_MODIFIER_PERCENT, ModifierGroupDefinition, ModifierPolicy, SkillCondition, SkillDefinition,
    SkillEffect, SkillModifierTarget, SkillRank, Skills,
};
#[allow(
    unused_imports,
    reason = "status catalog types are consumed by runtime status application in #900"
)]
pub(crate) use statuses::{
    ActorCapability, ActorKind, StatusAttackKind, StatusCombinationPolicy, StatusDefinition,
    StatusDirection, StatusEventCondition, StatusGroupDefinition, StatusQuantity,
    StatusReapplicationPolicy, StatusRecipient, StatusStrength, StatusTriggerEvent, StatusUnit,
    Statuses, weapon_attack_kind,
};

use crate::{GameState, loading::LoadStatus};
use bevy::{
    asset::{AssetLoader, LoadContext, LoadState, io::Reader},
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
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ContentId([u8; MAX_ID_BYTES]);

impl ContentId {
    pub(crate) const fn new(id: &str) -> Self {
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

    pub(crate) fn as_str(&self) -> &str {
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

pub(crate) trait Catalog: Asset + for<'de> Deserialize<'de> {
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
    items: Handle<Items>,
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

pub(crate) struct ContentPlugin;

impl Plugin for ContentPlugin {
    fn build(&self, app: &mut App) {
        register::<Items>(app);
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
pub(crate) struct CatalogSelection {
    pub(crate) locations: bool,
    pub(crate) dialogue: bool,
    pub(crate) quests: bool,
    pub(crate) skills: bool,
    pub(crate) statuses: bool,
}

impl CatalogSelection {
    pub(crate) const ALL: Self = Self {
        locations: true,
        dialogue: true,
        quests: true,
        skills: true,
        statuses: true,
    };

    pub(crate) const SAVE: Self = Self {
        locations: true,
        dialogue: false,
        quests: false,
        skills: true,
        statuses: false,
    };

    pub(crate) const SIM: Self = Self {
        locations: false,
        dialogue: false,
        quests: true,
        skills: false,
        statuses: false,
    };
}

pub(crate) struct LoadedCatalogs {
    pub(crate) items: Items,
    pub(crate) enemies: Enemies,
    pub(crate) placements: Placements,
    pub(crate) npcs: Npcs,
    pub(crate) powers: Powers,
    pub(crate) recipes: Recipes,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Loaded and validated by the shared loader; read in tests and available for future tool callers"
        )
    )]
    pub(crate) locations: Option<Locations>,
    pub(crate) backgrounds: Backgrounds,
    pub(crate) skills: Option<Skills>,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Loaded and validated by the shared loader; read in tests and consumed by runtime status application in #900"
        )
    )]
    pub(crate) statuses: Option<Statuses>,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Loaded and validated by the shared loader; read in tests and available for future tool callers"
        )
    )]
    pub(crate) dialogue: Option<crate::dialogue::DialogueCatalog>,
    pub(crate) quests: Option<crate::quest::QuestCatalog>,
}

pub(crate) fn catalog_relative_path<T: Catalog>() -> &'static str {
    T::PATH
        .strip_prefix("data://")
        .expect("catalog uses the data asset source")
}

fn load_one_catalog<T: serde::de::DeserializeOwned>(
    root: &std::path::Path,
    relative_path: &str,
    validate: impl FnOnce(&T) -> Result<(), String>,
    on_validated: &mut impl FnMut(&str),
) -> Result<T, String> {
    let catalog: T =
        read_ron(root.join(relative_path)).map_err(|error| format!("{relative_path}: {error}"))?;
    validate(&catalog).map_err(|error| format!("{relative_path}: {error}"))?;
    on_validated(relative_path);
    Ok(catalog)
}

fn load_asset_catalog<T: Catalog>(
    root: &std::path::Path,
    validate: impl FnOnce(&T) -> Result<(), String>,
    on_validated: &mut impl FnMut(&str),
) -> Result<T, String> {
    load_one_catalog(root, catalog_relative_path::<T>(), validate, on_validated)
}

/// Read and validate the selected authored catalogs beneath `root`, invoking `on_validated`
/// with each catalog's relative path as it passes validation.
pub(crate) fn load_catalogs_with_report(
    root: &std::path::Path,
    selection: CatalogSelection,
    mut on_validated: impl FnMut(&str),
) -> Result<LoadedCatalogs, String> {
    // Keep these checks in sync with `validate_catalogs`; this path adds per-file reporting.
    let items: Items = load_asset_catalog(root, Items::validate, &mut on_validated)?;
    let enemies: Enemies = load_asset_catalog(
        root,
        |catalog: &Enemies| catalog.validate(&items),
        &mut on_validated,
    )?;
    let npc_path = catalog_relative_path::<Npcs>();
    let npcs: Npcs =
        read_ron(root.join(npc_path)).map_err(|error| format!("{npc_path}: {error}"))?;
    let placements = load_asset_catalog(
        root,
        |catalog: &Placements| catalog.validate(&items, &enemies, &npcs),
        &mut on_validated,
    )?;
    npcs.validate(&items)
        .map_err(|error| format!("{npc_path}: {error}"))?;
    on_validated(npc_path);
    let powers: Powers = load_asset_catalog(root, Powers::validate, &mut on_validated)?;
    let recipes: Recipes = load_asset_catalog(
        root,
        |recipes: &Recipes| recipes.validate(&items),
        &mut on_validated,
    )?;
    items.validate_powers(&powers)?;
    let locations = selection
        .locations
        .then(|| load_asset_catalog(root, Locations::validate, &mut on_validated))
        .transpose()?;
    let backgrounds: Backgrounds = load_asset_catalog(
        root,
        |catalog: &Backgrounds| catalog.validate(&items, &powers, &recipes),
        &mut on_validated,
    )?;
    let skills = selection
        .skills
        .then(|| load_asset_catalog(root, Skills::validate, &mut on_validated))
        .transpose()?;
    let statuses = selection
        .statuses
        .then(|| {
            load_asset_catalog(
                root,
                |catalog: &Statuses| catalog.validate(&powers),
                &mut on_validated,
            )
        })
        .transpose()?;
    if let Some(skill_catalog) = &skills {
        recipes
            .validate_skill_requirements(skill_catalog)
            .map_err(|error| format!("{}: {error}", catalog_relative_path::<Recipes>()))?;
    }
    if let (Some(skill_catalog), Some(status_catalog)) = (&skills, &statuses) {
        skill_catalog
            .validate_status_triggers(status_catalog)
            .map_err(|error| format!("{}: {error}", catalog_relative_path::<Skills>()))?;
    }
    let dialogue = selection
        .dialogue
        .then(|| {
            load_one_catalog(
                root,
                crate::dialogue::DialogueCatalog::PATH,
                crate::dialogue::DialogueCatalog::validate_content,
                &mut on_validated,
            )
        })
        .transpose()?;
    if let (Some(dialogue_catalog), Some(skill_catalog)) = (&dialogue, &skills) {
        dialogue_catalog
            .validate_skill_requirements(skill_catalog)
            .map_err(|error| format!("{}: {error}", crate::dialogue::DialogueCatalog::PATH))?;
    }
    if let Some(skill_catalog) = &skills {
        crate::dungeon::validate_skill_inspects(skill_catalog)?;
    }
    let quests = selection
        .quests
        .then(|| {
            load_one_catalog(
                root,
                crate::quest::QuestCatalog::PATH,
                crate::quest::QuestCatalog::validate,
                &mut on_validated,
            )
        })
        .transpose()?;

    Ok(LoadedCatalogs {
        items,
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
    })
}

/// Read and validate the selected authored catalogs beneath `root` without booting Bevy.
pub(crate) fn load_catalogs(
    root: &std::path::Path,
    selection: CatalogSelection,
) -> Result<LoadedCatalogs, String> {
    load_catalogs_with_report(root, selection, |_| {})
}

/// Load and validate the catalogs a checkpoint needs, including the Orbit
/// skill graph used to check saved perk ranks.
pub(crate) fn read_save_catalogs(
    root: &std::path::Path,
) -> io::Result<(Items, Placements, Powers, Recipes, Skills)> {
    let catalogs = load_catalogs(root, CatalogSelection::SAVE).map_err(io::Error::other)?;
    Ok((
        catalogs.items,
        catalogs.placements,
        catalogs.powers,
        catalogs.recipes,
        catalogs
            .skills
            .expect("the SAVE selection always loads the skill graph"),
    ))
}

/// Read and validate every authored gameplay catalog beneath `root` without booting Bevy.
pub fn validate_data_root(root: &std::path::Path) -> Result<(), String> {
    load_catalogs_with_report(root, CatalogSelection::ALL, |path| {
        println!("Validated {path}");
    })?;
    Ok(())
}

pub(crate) fn read_ron<T: serde::de::DeserializeOwned>(path: std::path::PathBuf) -> io::Result<T> {
    let read = || ron::de::from_bytes(&std::fs::read(&path)?).map_err(io::Error::other);
    read().map_err(|error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("Could not read {}: {error}", path.display()),
        )
    })
}

pub(super) fn validate_catalogs(
    items: &Items,
    enemies: &Enemies,
    placements: &Placements,
    npcs: &Npcs,
    powers: &Powers,
    recipes: &Recipes,
    backgrounds: &Backgrounds,
    skills: &Skills,
    statuses: &Statuses,
) -> Result<(), String> {
    // Keep this list in sync with `load_catalogs_with_report`, which loads and validates each catalog.
    items.validate()?;
    enemies.validate(items)?;
    placements.validate(items, enemies, npcs)?;
    npcs.validate(items)?;
    powers.validate()?;
    recipes.validate(items)?;
    recipes.validate_skill_requirements(skills)?;
    items.validate_powers(powers)?;
    backgrounds.validate(items, powers, recipes)?;
    skills.validate()?;
    statuses.validate(powers)?;
    skills.validate_status_triggers(statuses)?;
    crate::dungeon::validate_skill_inspects(skills)
}

fn request_catalogs(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(CatalogHandles {
        items: server.load(Items::PATH),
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

fn prepare_catalogs(
    mut commands: Commands,
    server: Res<AssetServer>,
    handles: Res<CatalogHandles>,
    items: Res<Assets<Items>>,
    enemies: Res<Assets<Enemies>>,
    placements: Res<Assets<Placements>>,
    npcs: Res<Assets<Npcs>>,
    powers: Res<Assets<Powers>>,
    recipes: Res<Assets<Recipes>>,
    locations: Res<Assets<Locations>>,
    backgrounds: Res<Assets<Backgrounds>>,
    skills: Res<Assets<Skills>>,
    statuses: Res<Assets<Statuses>>,
    mut status: ResMut<LoadStatus>,
    mut next: ResMut<NextState<GameState>>,
) {
    for (id, path) in [
        (handles.items.id().untyped(), Items::PATH),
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
        Some(items),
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
        items.get(&handles.items),
        enemies.get(&handles.enemies),
        placements.get(&handles.placements),
        npcs.get(&handles.npcs),
        powers.get(&handles.powers),
        recipes.get(&handles.recipes),
        locations.get(&handles.locations),
        backgrounds.get(&handles.backgrounds),
        skills.get(&handles.skills),
        statuses.get(&handles.statuses),
    )
    else {
        return;
    };
    if let Err(error) = validate_catalogs(
        items,
        enemies,
        placements,
        npcs,
        powers,
        recipes,
        backgrounds,
        skills,
        statuses,
    )
    .and_then(|()| locations.validate())
    {
        status.error = Some(error);
        next.set(GameState::Failed);
        return;
    }
    commands.insert_resource(items.clone());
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

pub(crate) fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

#[cfg(test)]
pub(crate) use backgrounds::test_backgrounds;
#[cfg(test)]
pub(crate) use enemies::test_enemies;
#[cfg(test)]
pub(crate) use items::test_items;

#[cfg(test)]
pub(crate) use placements::{
    test_consequential_placements, test_placements, test_relocated_guard_post,
};
#[cfg(test)]
pub(crate) use powers::test_powers;
#[cfg(test)]
pub(crate) use recipes::test_recipes;
#[cfg(test)]
pub(crate) use skills::{
    SkillBuilder, SkillsBuilder, test_conditional_modifier, test_modifier, test_requirement,
    test_skill_mut, test_skills,
};
#[cfg(test)]
pub(crate) use statuses::test_statuses;

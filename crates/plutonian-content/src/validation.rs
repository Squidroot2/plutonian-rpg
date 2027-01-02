//! Cross-catalog validation, shared by the filesystem loader and Bevy loading.
//!
//! Rules are grouped into ordered [`Stage`]s whose borrowed inputs name every
//! catalog they read, so a stage cannot run without its dependencies.
//! [`CatalogSelection`] maps each profile to its stages once, and the
//! [`CATALOGS`] table derives which files a profile reads and reports.
//! Checks local to one assembled modular catalog stay in composition.

use crate::{
    Areas, Backgrounds, Catalog, CatalogDiagnostic, DialogueCatalog, DialogueReferences, Enemies,
    FactCatalog, Items, LoadedCatalogs, Locations, ModularCatalog, Npcs, Placements, Powers,
    QuestCatalog, Recipes, Shops, Skills, Statuses, WorldRules, catalog_relative_path,
    validate_skill_inspects,
};

/// One group of rules, declared in the order the groups run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Common,
    Skills,
    Statuses,
    Story,
    Dialogue,
    WorldRules,
}

#[derive(Clone, Copy, Debug)]
enum Profile {
    All,
    Save,
    Sim,
    Fixture,
}

/// Which catalogs a filesystem request reads and which rules it runs.
#[derive(Clone, Copy, Debug)]
pub struct CatalogSelection(Profile);

impl CatalogSelection {
    /// Every catalog and every rule.
    pub const ALL: Self = Self(Profile::All);
    /// What a checkpoint restore validates against.
    pub const SAVE: Self = Self(Profile::Save);
    /// What the balance simulation reads; quests read discovered locations,
    /// which the common catalogs include.
    pub const SIM: Self = Self(Profile::Sim);
    /// [`Self::SAVE`] plus the quests and facts a save fixture is checked against.
    pub const FIXTURE: Self = Self(Profile::Fixture);

    /// The stages this selection runs, in order.
    const fn stages(self) -> &'static [Stage] {
        match self.0 {
            Profile::All => &[
                Stage::Common,
                Stage::Skills,
                Stage::Statuses,
                Stage::Story,
                Stage::Dialogue,
                Stage::WorldRules,
            ],
            Profile::Save => &[Stage::Common, Stage::Skills],
            Profile::Sim => &[Stage::Common, Stage::Story],
            Profile::Fixture => &[Stage::Common, Stage::Skills, Stage::Story],
        }
    }

    /// Whether a request for this selection reads the catalog `key`.
    pub(crate) fn selects(self, key: CatalogKey) -> bool {
        CATALOGS
            .iter()
            .any(|entry| entry.key == key && self.stages().contains(&entry.stage))
    }

    /// The data-root-relative paths this selection reads, in report order.
    pub(crate) fn paths(self) -> impl Iterator<Item = &'static str> {
        CATALOGS
            .iter()
            .filter(move |entry| self.stages().contains(&entry.stage))
            .map(|entry| entry.path)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CatalogKey {
    Areas,
    Items,
    Shops,
    Enemies,
    Placements,
    Npcs,
    Powers,
    Recipes,
    Locations,
    Backgrounds,
    Skills,
    Statuses,
    Dialogue,
    Quests,
    Facts,
    WorldRules,
}

struct CatalogEntry {
    key: CatalogKey,
    /// The stage that brings this catalog in: a profile reads it exactly
    /// when it runs that stage.
    stage: Stage,
    path: &'static str,
}

const fn entry(key: CatalogKey, stage: Stage, path: &'static str) -> CatalogEntry {
    CatalogEntry { key, stage, path }
}

const CATALOG_COUNT: usize = 16;

/// Every authored catalog, in the order successful loads report them.
const CATALOGS: [CatalogEntry; CATALOG_COUNT] = {
    use CatalogKey as Key;
    [
        entry(Key::Areas, Stage::Common, catalog_relative_path::<Areas>()),
        entry(Key::Items, Stage::Common, catalog_relative_path::<Items>()),
        entry(Key::Shops, Stage::Common, catalog_relative_path::<Shops>()),
        entry(
            Key::Enemies,
            Stage::Common,
            catalog_relative_path::<Enemies>(),
        ),
        entry(
            Key::Placements,
            Stage::Common,
            catalog_relative_path::<Placements>(),
        ),
        entry(Key::Npcs, Stage::Common, catalog_relative_path::<Npcs>()),
        entry(
            Key::Powers,
            Stage::Common,
            catalog_relative_path::<Powers>(),
        ),
        entry(
            Key::Recipes,
            Stage::Common,
            catalog_relative_path::<Recipes>(),
        ),
        entry(
            Key::Locations,
            Stage::Common,
            catalog_relative_path::<Locations>(),
        ),
        entry(
            Key::Backgrounds,
            Stage::Common,
            catalog_relative_path::<Backgrounds>(),
        ),
        entry(
            Key::Skills,
            Stage::Skills,
            catalog_relative_path::<Skills>(),
        ),
        entry(
            Key::Statuses,
            Stage::Statuses,
            catalog_relative_path::<Statuses>(),
        ),
        entry(
            Key::Dialogue,
            Stage::Dialogue,
            <DialogueCatalog as ModularCatalog>::PATH,
        ),
        entry(
            Key::Quests,
            Stage::Story,
            <QuestCatalog as ModularCatalog>::PATH,
        ),
        entry(
            Key::Facts,
            Stage::Story,
            <FactCatalog as ModularCatalog>::PATH,
        ),
        entry(
            Key::WorldRules,
            Stage::WorldRules,
            <WorldRules as ModularCatalog>::PATH,
        ),
    ]
};

/// Data-root-relative catalog paths in the order
/// [`load_catalogs_with_report`](crate::load_catalogs_with_report) reports them
/// under [`CatalogSelection::ALL`]. Other selections report the corresponding
/// subsequence.
pub const VALIDATED_CATALOG_PATHS: &[&str] = &{
    let mut paths = [""; CATALOG_COUNT];
    let mut index = 0;
    while index < CATALOG_COUNT {
        paths[index] = CATALOGS[index].path;
        index += 1;
    }
    paths
};

/// Attach the catalog that owns a failed rule.
fn owned_by<T: Catalog>(result: Result<(), String>) -> Result<(), CatalogDiagnostic> {
    result.map_err(|error| CatalogDiagnostic::error(error).with_path(catalog_relative_path::<T>()))
}

/// Inputs of the common stage, which every selection runs first.
#[derive(Clone, Copy)]
struct CommonCatalogs<'a> {
    areas: &'a Areas,
    items: &'a Items,
    shops: &'a Shops,
    enemies: &'a Enemies,
    placements: &'a Placements,
    npcs: &'a Npcs,
    powers: &'a Powers,
    recipes: &'a Recipes,
    locations: &'a Locations,
    backgrounds: &'a Backgrounds,
}

impl CommonCatalogs<'_> {
    /// Each catalog's own rules run before any later rule indexes it or
    /// builds a loadout from it.
    fn validate(self) -> Result<(), CatalogDiagnostic> {
        let Self {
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
        } = self;
        owned_by::<Areas>(areas.validate())?;
        owned_by::<Items>(items.validate())?;
        owned_by::<Shops>(shops.validate(items))?;
        owned_by::<Enemies>(enemies.validate(items))?;
        owned_by::<Npcs>(
            npcs.validate(items)
                .and_then(|()| npcs.validate_references(shops))
                .and_then(|()| npcs.validate_area_references(areas)),
        )?;
        owned_by::<Placements>(
            placements
                .validate(items, enemies, npcs)
                .and_then(|()| placements.validate_area_references(areas)),
        )?;
        owned_by::<Powers>(powers.validate())?;
        owned_by::<Recipes>(recipes.validate(items))?;
        owned_by::<Items>(items.validate_powers(powers))?;
        owned_by::<Enemies>(enemies.validate_powers(items, powers))?;
        owned_by::<Locations>(
            locations
                .validate()
                .and_then(|()| locations.validate_area_references(areas)),
        )?;
        owned_by::<Backgrounds>(backgrounds.validate(items, powers, recipes))
    }
}

#[derive(Clone, Copy)]
struct SkillStage<'a> {
    skills: &'a Skills,
    recipes: &'a Recipes,
}

impl SkillStage<'_> {
    fn validate(self) -> Result<(), CatalogDiagnostic> {
        let Self { skills, recipes } = self;
        owned_by::<Skills>(skills.validate())?;
        owned_by::<Recipes>(recipes.validate_skill_requirements(skills))?;
        owned_by::<Skills>(validate_skill_inspects(skills))
    }
}

#[derive(Clone, Copy)]
struct StatusStage<'a> {
    statuses: &'a Statuses,
    powers: &'a Powers,
    items: &'a Items,
    enemies: &'a Enemies,
}

impl StatusStage<'_> {
    fn validate(self) -> Result<(), CatalogDiagnostic> {
        let Self {
            statuses,
            powers,
            items,
            enemies,
        } = self;
        owned_by::<Statuses>(statuses.validate(powers))?;
        owned_by::<Powers>(powers.validate_statuses(statuses))?;
        owned_by::<Statuses>(powers.validate_required_grants(statuses))?;
        owned_by::<Items>(items.validate_statuses(statuses))?;
        owned_by::<Enemies>(enemies.validate_caster_statuses(powers, statuses))
    }
}

/// Inputs of the story stage, which boot runs with the save catalogs. Its diagnostics name the defining module
/// themselves, so no entry path is attached; the same holds for the stages
/// built on it.
#[derive(Clone, Copy)]
pub struct StoryCatalogs<'a> {
    pub quests: &'a QuestCatalog,
    pub facts: &'a FactCatalog,
    pub npcs: &'a Npcs,
    pub items: &'a Items,
    pub placements: &'a Placements,
    pub locations: &'a Locations,
    pub powers: &'a Powers,
}

impl StoryCatalogs<'_> {
    fn validate(self) -> Result<(), CatalogDiagnostic> {
        self.quests
            .validate_references(
                self.npcs,
                self.facts,
                self.items,
                self.placements,
                self.locations,
                self.powers,
            )
            .map_err(CatalogDiagnostic::error)
    }
}

#[derive(Clone, Copy)]
struct DialogueStage<'a> {
    dialogue: &'a DialogueCatalog,
    references: DialogueReferences<'a>,
    areas: &'a Areas,
}

impl DialogueStage<'_> {
    fn validate(self) -> Result<(), CatalogDiagnostic> {
        self.dialogue
            .validate_references(self.references)
            .map_err(CatalogDiagnostic::error)?;
        owned_by::<Areas>(self.areas.validate_notice_references(self.dialogue))
    }
}

#[derive(Clone, Copy)]
struct WorldRuleStage<'a> {
    world_rules: &'a WorldRules,
    quests: &'a QuestCatalog,
    facts: &'a FactCatalog,
    npcs: &'a Npcs,
    placements: &'a Placements,
    locations: &'a Locations,
}

impl WorldRuleStage<'_> {
    fn validate(self) -> Result<(), CatalogDiagnostic> {
        self.world_rules
            .validate_references(
                self.quests,
                self.npcs,
                self.facts,
                self.locations,
                self.placements,
            )
            .map_err(CatalogDiagnostic::error)
    }
}

/// The catalogs boot loads together, borrowed rather than owned so boot and
/// tool callers pass catalogs by reference.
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
    pub locations: &'a Locations,
    pub backgrounds: &'a Backgrounds,
    pub skills: &'a Skills,
    pub statuses: &'a Statuses,
}

/// Run the common, skill and status stages over the boot catalogs.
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
        locations,
        backgrounds,
        skills,
        statuses,
    } = catalogs;
    CommonCatalogs {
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
    }
    .validate()?;
    SkillStage { skills, recipes }.validate()?;
    StatusStage {
        statuses,
        powers,
        items,
        enemies,
    }
    .validate()
}

/// The catalogs a session loads, with the boot catalogs they refer to.
#[derive(Clone, Copy)]
pub struct SessionCatalogs<'a> {
    pub dialogue: &'a DialogueCatalog,
    pub world_rules: &'a WorldRules,
    pub references: DialogueReferences<'a>,
    pub areas: &'a Areas,
}

/// Check every ID quests borrow from the other boot catalogs.
pub fn validate_story_catalogs(catalogs: StoryCatalogs<'_>) -> Result<(), CatalogDiagnostic> {
    catalogs.validate()
}

/// Run the dialogue and world rule stages over a session's catalogs.
pub fn validate_session_catalogs(catalogs: SessionCatalogs<'_>) -> Result<(), CatalogDiagnostic> {
    let SessionCatalogs {
        dialogue,
        world_rules,
        references,
        areas,
    } = catalogs;
    let DialogueReferences {
        npcs,
        quests,
        facts,
        locations,
        placements,
        ..
    } = references;
    DialogueStage {
        dialogue,
        references,
        areas,
    }
    .validate()?;
    WorldRuleStage {
        world_rules,
        quests,
        facts,
        npcs,
        placements,
        locations,
    }
    .validate()
}

/// Run the selection's stages over catalogs read for that same selection.
pub(crate) fn validate_selected(
    catalogs: &LoadedCatalogs,
    selection: CatalogSelection,
) -> Result<(), CatalogDiagnostic> {
    const SELECTED: &str = "a selection reads every catalog its stages need";
    let LoadedCatalogs {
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
        ..
    } = catalogs;
    let quests = || catalogs.quests.as_ref().expect(SELECTED);
    let facts = || catalogs.facts.as_ref().expect(SELECTED);
    let skills = || catalogs.skills.as_ref().expect(SELECTED);
    for stage in selection.stages() {
        match stage {
            Stage::Common => CommonCatalogs {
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
            }
            .validate()?,
            Stage::Skills => SkillStage {
                skills: skills(),
                recipes,
            }
            .validate()?,
            Stage::Statuses => StatusStage {
                statuses: catalogs.statuses.as_ref().expect(SELECTED),
                powers,
                items,
                enemies,
            }
            .validate()?,
            Stage::Story => StoryCatalogs {
                quests: quests(),
                facts: facts(),
                npcs,
                items,
                placements,
                locations,
                powers,
            }
            .validate()?,
            Stage::Dialogue => DialogueStage {
                dialogue: catalogs.dialogue.as_ref().expect(SELECTED),
                references: DialogueReferences {
                    npcs,
                    shops,
                    items,
                    recipes,
                    skills: skills(),
                    powers,
                    quests: quests(),
                    facts: facts(),
                    locations,
                    placements,
                },
                areas,
            }
            .validate()?,
            Stage::WorldRules => WorldRuleStage {
                world_rules: catalogs.world_rules.as_ref().expect(SELECTED),
                quests: quests(),
                facts: facts(),
                npcs,
                placements,
                locations,
            }
            .validate()?,
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "validation_tests.rs"]
mod tests;

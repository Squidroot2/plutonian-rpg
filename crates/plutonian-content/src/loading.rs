//! Reads the authored catalogs from a data root and returns what a selection
//! loaded, once every one of its validation stages has passed.

use crate::{
    Areas, Backgrounds, CatalogDiagnostic, CatalogSelection, DialogueCatalog, Enemies, FactCatalog,
    Items, Locations, ModularCatalog, Npcs, Placements, Powers, QuestCatalog, Recipes, Shops,
    Skills, Statuses, WorldRules, compose_from_root, read_catalog,
    validation::{CatalogKey, validate_selected},
};
use std::path::Path;

pub struct LoadedCatalogs {
    pub items: Items,
    pub shops: Shops,
    pub enemies: Enemies,
    pub placements: Placements,
    pub npcs: Npcs,
    pub powers: Powers,
    pub recipes: Recipes,
    pub locations: Locations,
    pub areas: Areas,
    pub backgrounds: Backgrounds,
    pub skills: Option<Skills>,
    pub statuses: Option<Statuses>,
    pub dialogue: Option<DialogueCatalog>,
    pub quests: Option<QuestCatalog>,
    pub facts: Option<FactCatalog>,
    pub world_rules: Option<WorldRules>,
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
}

fn load_modular_catalog<T: ModularCatalog>(root: &Path) -> Result<T, CatalogDiagnostic> {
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
    root: &Path,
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
    root: &Path,
    selection: CatalogSelection,
) -> Result<LoadedCatalogs, CatalogDiagnostic> {
    load_catalogs_with_report(root, selection, |_| {}, |_| {})
}

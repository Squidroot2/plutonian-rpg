//! Catalogs composed from several authored files.
//!
//! A catalog's entry file either holds the whole catalog or lists its modules:
//! `Modules(["campaign.quest.ron", "waystone_road.quest.ron"])`.
//! Modules are named beside the entry file and compose in the listed order,
//! so neither filesystem enumeration nor load completion can change the result.
//!
//! Callers supply the bytes: [`parse_entry`], then [`parse_module`] for each
//! listed module, then [`assemble`]. [`compose_from_root`] does so from disk.

use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::BTreeSet,
    fmt,
    path::{Component, Path},
    sync::Arc,
};

/// The data-root-relative file a definition was authored in.
/// A definition parsed outside composition reads as `<inline>`.
#[derive(Clone, Debug)]
pub struct SourcePath(Arc<str>);

impl SourcePath {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for SourcePath {
    fn default() -> Self {
        Self("<inline>".into())
    }
}

impl fmt::Display for SourcePath {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(&self.0)
    }
}

/// A catalog whose definitions may be split across modules.
/// A definition is never split: each one lives whole in a single file.
pub trait ModularCatalog: DeserializeOwned {
    /// The entry file, relative to the data root.
    const PATH: &'static str;
    const EXTENSION: &'static str;

    /// Record the file every definition here was authored in.
    fn set_source(&mut self, source: &SourcePath);

    /// Add a later module's definitions after these, keeping their order.
    fn append(&mut self, later: Self);

    /// Check the assembled catalog, naming the file that authored each fault.
    fn validate_assembled(&self) -> Result<(), String>;
}

#[derive(Deserialize)]
enum Manifest {
    Modules(Vec<String>),
}

/// What a catalog's entry file holds.
pub enum Entry<T> {
    Whole(T),
    /// Module paths relative to the data root, in composition order.
    Modules(Vec<String>),
}

/// Parse a catalog's entry file as a whole catalog or a module list.
pub fn parse_entry<T: ModularCatalog>(bytes: &[u8]) -> Result<Entry<T>, String> {
    match ron::de::from_bytes::<Manifest>(bytes) {
        Ok(Manifest::Modules(names)) => module_paths(T::PATH, &names).map(Entry::Modules),
        // A whole catalog opens with a bracket rather than a manifest name.
        Err(error) if error.code == ron::Error::ExpectedIdentifier => {
            parse_module(T::PATH, bytes).map(Entry::Whole)
        }
        Err(error) => Err(format!("{}: {error}", T::PATH)),
    }
}

/// Parse the definitions authored in the file at `path`.
pub fn parse_module<T: ModularCatalog>(path: &str, bytes: &[u8]) -> Result<T, String> {
    let mut module: T = ron::de::from_bytes(bytes).map_err(|error| format!("{path}: {error}"))?;
    module.set_source(&SourcePath(path.into()));
    Ok(module)
}

/// Add the manifest that listed a module to a failure to read it.
pub fn listed_in<T: ModularCatalog>(error: impl fmt::Display) -> String {
    format!("{error} (listed in {})", T::PATH)
}

/// Resolve manifest names beside `entry`, rejecting anything that leaves its folder.
fn module_paths(entry: &str, names: &[String]) -> Result<Vec<String>, String> {
    let (folder, entry_name) = entry
        .rsplit_once('/')
        .expect("modular catalogs live in a folder of the data root");
    if names.is_empty() {
        return Err(format!("{entry}: Modules lists no files"));
    }
    let mut listed = BTreeSet::new();
    names
        .iter()
        .map(|name| {
            let inside = !name.is_empty()
                && !name.contains('\\')
                && Path::new(name)
                    .components()
                    .all(|component| matches!(component, Component::Normal(_)));
            if !inside || name == entry_name {
                return Err(format!(
                    "{entry}: Invalid module {name:?}. Name another file relative to {folder}/."
                ));
            }
            if !listed.insert(name) {
                return Err(format!("{entry}: Module {name:?} is listed twice"));
            }
            Ok(format!("{folder}/{name}"))
        })
        .collect()
}

/// Join parsed modules in order, then validate references across all of them.
/// `modules` holds the whole catalog or every listed module, so it is never empty.
pub fn assemble<T: ModularCatalog>(modules: Vec<T>) -> Result<T, String> {
    let catalog = modules
        .into_iter()
        .reduce(|mut catalog, later| {
            catalog.append(later);
            catalog
        })
        .expect("an entry provides at least one module");
    catalog.validate_assembled()?;
    Ok(catalog)
}

/// Read, assemble and validate a catalog beneath `root`.
pub fn compose_from_root<T: ModularCatalog>(root: &Path) -> Result<T, String> {
    let read = |path: &str| {
        let file = root.join(path);
        std::fs::read(&file)
            .map_err(|error| format!("{path}: Could not read {}: {error}", file.display()))
    };
    let modules = match parse_entry::<T>(&read(T::PATH)?)? {
        Entry::Whole(catalog) => vec![catalog],
        Entry::Modules(paths) => paths
            .iter()
            .map(|path| parse_module(path, &read(path).map_err(listed_in::<T>)?))
            .collect::<Result<_, _>>()?,
    };
    assemble(modules)
}

#[cfg(test)]
#[path = "composition_tests.rs"]
mod tests;

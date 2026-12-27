//! Catalogs composed from several authored files.
//!
//! A catalog's entry file either holds the whole catalog or lists its modules:
//! `Modules(["campaign.quest.ron", "waystone_road.quest.ron"])`.
//! Modules are named beside the entry file and compose in the listed order,
//! so neither filesystem enumeration nor load completion can change the result.
//! The game's asset loader and the offline tools share this assembly and validation.

use bevy::{
    asset::{AssetLoader, AssetPath, LoadContext, io::Reader},
    prelude::*,
};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::BTreeSet,
    fmt, io,
    marker::PhantomData,
    path::{Component, Path},
    sync::Arc,
};

/// The data-root-relative file a definition was authored in.
/// A definition parsed outside composition reads as `<inline>`.
#[derive(Clone, Debug)]
pub(crate) struct SourcePath(Arc<str>);

impl SourcePath {
    pub(crate) fn as_str(&self) -> &str {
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
pub(crate) trait ModularCatalog: Asset + DeserializeOwned {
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

enum Entry<T> {
    Whole(T),
    /// Module paths relative to the data root, in composition order.
    Modules(Vec<String>),
}

fn parse_entry<T: ModularCatalog>(bytes: &[u8]) -> Result<Entry<T>, String> {
    match ron::de::from_bytes::<Manifest>(bytes) {
        Ok(Manifest::Modules(names)) => module_paths(T::PATH, &names).map(Entry::Modules),
        // A whole catalog opens with a bracket rather than a manifest name.
        Err(error) if error.code == ron::Error::ExpectedIdentifier => {
            parse_module(T::PATH, bytes).map(Entry::Whole)
        }
        Err(error) => Err(format!("{}: {error}", T::PATH)),
    }
}

fn parse_module<T: ModularCatalog>(path: &str, bytes: &[u8]) -> Result<T, String> {
    let mut module: T = ron::de::from_bytes(bytes).map_err(|error| format!("{path}: {error}"))?;
    module.set_source(&SourcePath(path.into()));
    Ok(module)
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
fn assemble<T: ModularCatalog>(modules: Vec<T>) -> Result<T, String> {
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

/// Read, assemble and validate a catalog beneath `root` without booting Bevy.
pub(crate) fn compose_from_root<T: ModularCatalog>(root: &Path) -> Result<T, String> {
    let read = |path: &str| {
        let file = root.join(path);
        std::fs::read(&file)
            .map_err(|error| format!("{path}: Could not read {}: {error}", file.display()))
    };
    let modules = match parse_entry::<T>(&read(T::PATH)?)? {
        Entry::Whole(catalog) => vec![catalog],
        Entry::Modules(paths) => paths
            .iter()
            .map(|path| {
                let bytes =
                    read(path).map_err(|error| format!("{error} (listed in {})", T::PATH))?;
                parse_module(path, &bytes)
            })
            .collect::<Result<_, _>>()?,
    };
    assemble(modules)
}

/// Loads the entry and its modules as one asset, so a missing or broken module
/// fails the whole catalog.
#[derive(TypePath)]
struct ModularLoader<T: TypePath>(PhantomData<T>);

impl<T: ModularCatalog> ModularLoader<T> {
    async fn compose(entry: &[u8], load_context: &mut LoadContext<'_>) -> Result<T, String> {
        let modules = match parse_entry::<T>(entry)? {
            Entry::Whole(catalog) => vec![catalog],
            Entry::Modules(paths) => {
                let source = load_context.path().source().clone_owned();
                let mut modules = Vec::with_capacity(paths.len());
                for path in paths {
                    let asset = AssetPath::from_path(Path::new(&path)).with_source(source.clone());
                    let bytes = load_context
                        .read_asset_bytes(asset)
                        .await
                        .map_err(|error| format!("{path}: {error} (listed in {})", T::PATH))?;
                    modules.push(parse_module(&path, &bytes)?);
                }
                modules
            }
        };
        assemble(modules)
    }
}

impl<T: ModularCatalog> AssetLoader for ModularLoader<T> {
    type Asset = T;
    type Settings = ();
    type Error = io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        load_context: &mut LoadContext<'_>,
    ) -> Result<T, io::Error> {
        let mut entry = Vec::new();
        reader.read_to_end(&mut entry).await?;
        Self::compose(&entry, load_context)
            .await
            .map_err(io::Error::other)
    }

    fn extensions(&self) -> &[&str] {
        &[T::EXTENSION]
    }
}

pub(crate) fn register_modular<T: ModularCatalog>(app: &mut App) -> &mut App {
    app.init_asset::<T>()
        .register_asset_loader(ModularLoader::<T>(PhantomData))
}

/// The shipped catalog, composed as the game composes it.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn shipped<T: ModularCatalog>() -> T {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    compose_from_root(&data).expect("shipped catalog composes")
}

#[cfg(test)]
#[path = "composition_tests.rs"]
mod tests;

//! The game's asset loader for catalogs composed from several authored files.
//!
//! Parsing and assembly live in `plutonian-content`, which the offline tools
//! share; this module only acquires the bytes through Bevy.

use bevy::{
    asset::{AssetLoader, AssetPath, LoadContext, io::Reader},
    prelude::*,
};
pub(crate) use plutonian_content::ModularCatalog;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use plutonian_content::compose_from_root;
use plutonian_content::{Entry, assemble, listed_in, parse_entry, parse_module};
use std::{io, marker::PhantomData, path::Path};

/// Loads the entry and its modules as one asset, so a missing or broken module
/// fails the whole catalog.
#[derive(TypePath)]
struct ModularLoader<T: TypePath>(PhantomData<T>);

impl<T: ModularCatalog + Asset> ModularLoader<T> {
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
                        .map_err(|error| listed_in::<T>(format_args!("{path}: {error}")))?;
                    modules.push(parse_module(&path, &bytes)?);
                }
                modules
            }
        };
        assemble(modules)
    }
}

impl<T: ModularCatalog + Asset> AssetLoader for ModularLoader<T> {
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

pub(crate) fn register_modular<T: ModularCatalog + Asset>(app: &mut App) -> &mut App {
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

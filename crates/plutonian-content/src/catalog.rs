use crate::CatalogDiagnostic;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    io,
    path::{Path, PathBuf},
};

/// A catalog authored as one file.
pub trait Catalog: for<'de> Deserialize<'de> {
    /// The file's path under the `data://` asset source.
    const PATH: &'static str;
    const EXTENSION: &'static str;
}

/// The catalog's path relative to the data root.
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

/// Parse authored RON already read into memory.
pub fn parse_ron<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    ron::de::from_bytes(bytes).map_err(io::Error::other)
}

/// Read and parse the RON file at `path`, naming it in any failure.
pub fn read_ron<T: DeserializeOwned>(path: PathBuf) -> io::Result<T> {
    std::fs::read(&path)
        .and_then(|bytes| parse_ron(&bytes))
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("Could not read {}: {error}", path.display()),
            )
        })
}

/// Read a one-file catalog beneath the data root.
pub fn read_catalog<T: Catalog>(root: &Path) -> Result<T, CatalogDiagnostic> {
    let relative_path = catalog_relative_path::<T>();
    read_ron(root.join(relative_path))
        .map_err(|error| CatalogDiagnostic::error(error.to_string()).with_path(relative_path))
}

/// Whether `path` is a safe relative `.glb` asset path under `models/`.
pub fn is_model_path(path: &str) -> bool {
    path.starts_with("models/")
        && path.ends_with(".glb")
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !path.contains(['\\', '#', ':'])
}

/// Whether a floating-point tuning value is finite and strictly greater than zero.
pub fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

pub(crate) fn is_finite_array<const N: usize>(values: [f32; N]) -> bool {
    values.into_iter().all(f32::is_finite)
}

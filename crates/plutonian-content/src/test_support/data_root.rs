use std::path::{Path, PathBuf};

/// Temporary data root for testing loader failures and subset isolation,
/// cleaned up automatically on drop.
pub struct TempDataRoot(PathBuf);

/// A complete minimal Locations catalog whose second record names an
/// unknown area: the failure is a cross-reference discovered after the
/// locations file itself validates, so no buffered path may be reported
/// and loading must fail rather than publish partial catalogs.
pub const UNKNOWN_AREA_LOCATIONS: &str = r#"(
    locations: [
        (id: "nivalis", name: "Nivalis", kind: Settlement, position_local: (0.0, 0.0, 5.0), radius_m: 45.0, xp: 0),
        (id: "nowhere_port", name: "Nowhere Port", kind: Facility, area: "nonexistent_area", position_local: (1.0, 0.0, 1.0), radius_m: 10.0, xp: 7),
    ],
    landmarks: [],
    regions: [],
)"#;

/// Copy a directory and everything beneath it.
pub fn copy_tree(source: &Path, destination: &Path) {
    std::fs::create_dir_all(destination).expect("temp catalog directory creates");
    for entry in std::fs::read_dir(source).expect("source directory lists") {
        let entry = entry.expect("source entry reads");
        let target = destination.join(entry.file_name());
        if entry.file_type().expect("source type reads").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("source file copies");
        }
    }
}

/// Add `entry` to the end of an authored RON list.
pub fn append_entry(file: &str, entry: &str) -> String {
    let list = file
        .trim_end()
        .strip_suffix(']')
        .expect("fixture list ends at its closing bracket");
    format!("{list}{entry}]")
}

/// Repository `data/` directory resolved from this crate's manifest path,
/// independent of the caller's working directory.
pub fn shipped_data_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// Read and parse a single-file shipped catalog at runtime using
/// [`crate::catalog_relative_path`], without compiling the RON into test builds.
pub fn read_shipped<T: crate::Catalog>() -> T {
    crate::read_catalog(&shipped_data_root())
        .unwrap_or_else(|error| panic!("shipped catalog reads: {error}"))
}

/// Read a single-file shipped catalog's raw RON text at runtime.
pub fn read_shipped_text<T: crate::Catalog>() -> String {
    let path = shipped_data_root().join(crate::catalog_relative_path::<T>());
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()))
}

impl TempDataRoot {
    /// An empty root; `name` must be unique among concurrently running tests.
    pub fn empty(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "plutonian-rpg-catalog-test-{name}-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("stale temp data root can be removed");
        }
        std::fs::create_dir_all(&dir).expect("temp data root creates");
        Self(dir)
    }

    /// A root holding a copy of the shipped catalogs.
    pub fn copy_shipped(name: &str) -> Self {
        let root = Self::empty(name);
        copy_tree(&shipped_data_root(), &root.0);
        root
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDataRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

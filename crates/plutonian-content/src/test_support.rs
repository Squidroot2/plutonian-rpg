//! Temporary data roots and file helpers for catalog tests.

use std::path::{Path, PathBuf};

/// Temporary data root for testing loader failures and subset isolation,
/// cleaned up automatically on drop.
pub struct TempDataRoot(PathBuf);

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
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        copy_tree(&source, &root.0);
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

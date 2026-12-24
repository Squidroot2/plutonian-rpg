use bevy::asset::io::file::FileAssetReader;
use std::path::{Path, PathBuf};

/// Preserve existing XDG and HOME locations, including on Windows systems
/// where a Unix-style shell has already created saves.
pub(crate) fn user_directory(xdg: &str, home_suffix: &str) -> Option<PathBuf> {
    let absolute = |key: &str| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute(xdg)
        .or_else(|| absolute("HOME").map(|home| home.join(home_suffix)))
        .or_else(|| cfg!(windows).then(|| absolute("LOCALAPPDATA")).flatten())
        .map(|base| base.join("plutonian-rpg"))
}

/// Relative roots by ancestor distance from the executable directory.
/// Four levels cover `target/<profile>`, `target/<triple>/<profile>`,
/// and a custom target directory inside the checkout,
/// without scanning an installed executable's whole ancestry.
const CHECKOUT_ROOTS: [(&str, &str); 4] = [
    ("../assets", "../data"),
    ("../../assets", "../../data"),
    ("../../../assets", "../../../data"),
    ("../../../../assets", "../../../../data"),
];

/// Cargo starts each workspace tool with its own package as the asset root.
/// Search above that package when it has no local content.
/// A directly launched binary can use the checkout above its build
/// directory without copying assets beside the executable.
pub(crate) fn desktop_roots() -> (&'static str, &'static str) {
    let base = FileAssetReader::get_base_path();
    if std::env::var_os("BEVY_ASSET_ROOT").is_none()
        && !base.join("assets").exists()
        && !base.join("data").exists()
        && let Some(roots) = checkout_roots(&base)
    {
        return roots;
    }
    ("assets", "data")
}

/// Return paths relative to `base` for the nearest ancestor holding
/// both `assets` and `data`, or `None` when no ancestor within
/// [`CHECKOUT_ROOTS`] levels is a checkout root.
fn checkout_roots(base: &Path) -> Option<(&'static str, &'static str)> {
    for (index, ancestor) in base
        .ancestors()
        .skip(1)
        .take(CHECKOUT_ROOTS.len())
        .enumerate()
    {
        if ancestor.join("assets").is_dir() && ancestor.join("data").is_dir() {
            return CHECKOUT_ROOTS.get(index).copied();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            let dir = std::env::temp_dir().join(format!(
                "plutonian-paths-test-{}-{}",
                std::process::id(),
                now.as_nanos()
            ));
            fs::create_dir_all(&dir).expect("create the test directory");
            Self(dir)
        }

        fn checkout(&self) -> PathBuf {
            for name in ["assets", "data"] {
                fs::create_dir_all(self.0.join(name)).expect("create a checkout directory");
            }
            self.0.clone()
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn checkout_roots_find_the_checkout_above_each_build_layout() {
        let dir = TestDirectory::new();
        let checkout = dir.checkout();
        for (base, expected) in [
            (
                checkout.join("crates/plutonian-art-preview"),
                ("../../assets", "../../data"),
            ),
            (
                checkout.join("target/debug"),
                ("../../assets", "../../data"),
            ),
            (
                checkout.join("target/x86_64-pc-windows-msvc/debug"),
                ("../../../assets", "../../../data"),
            ),
            (
                checkout.join("custom-target/debug"),
                ("../../assets", "../../data"),
            ),
        ] {
            assert_eq!(
                checkout_roots(&base),
                Some(expected),
                "build directory {}",
                base.display()
            );
        }
    }

    #[test]
    fn checkout_roots_return_none_without_a_checkout_ancestor() {
        let dir = TestDirectory::new();
        let base = dir.0.join("a/b/c/debug");
        assert_eq!(checkout_roots(&base), None);
    }
}

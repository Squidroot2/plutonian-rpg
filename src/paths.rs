use bevy::asset::io::file::FileAssetReader;
use std::path::PathBuf;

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

/// Cargo sets the asset root for `cargo run`. A directly launched binary
/// in `target/<profile>` can use the same checkout without copying assets.
pub(crate) fn desktop_roots() -> (&'static str, &'static str) {
    let base = FileAssetReader::get_base_path();
    if std::env::var_os("BEVY_ASSET_ROOT").is_none()
        && std::env::var_os("CARGO_MANIFEST_DIR").is_none()
        && !base.join("assets").exists()
        && !base.join("data").exists()
        && let Some(target) = base.parent()
        && target.ends_with("target")
        && let Some(root) = target.parent()
        && root.join("assets").is_dir()
        && root.join("data").is_dir()
    {
        return ("../../assets", "../../data");
    }
    ("assets", "data")
}

//! General configuration file shared by game settings.
//!
//! The file is TOML so players can edit it by hand.
//! Keybinds and top-level settings share the same document.
//! A missing file is a first run, not an error: loading falls back
//! to defaults, and saving recreates the file.
//! A malformed file stops the game at startup with a panic naming
//! the file, the specific problem, and the delete-to-reset remedy.

use crate::controls::{Binding, Control, KeybindSlot, Keybinds};
use az::CheckedAs;
use bevy::prelude::*;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use strum::VariantArray;

pub(crate) const CONFIG_FILE_NAME: &str = "config.toml";
const KEYBINDS_TABLE: &str = "keybinds";
const MASTER_VOLUME: &str = "master_volume";
pub(crate) const DEFAULT_MASTER_VOLUME: f32 = 1.0;
const MUSIC_VOLUME: &str = "music_volume";
pub(crate) const DEFAULT_MUSIC_VOLUME: f32 = 1.0;
const EFFECTS_VOLUME: &str = "effects_volume";
pub(crate) const DEFAULT_EFFECTS_VOLUME: f32 = 1.0;
const MOUSE_SENSITIVITY: &str = "mouse_sensitivity";
pub(crate) const DEFAULT_MOUSE_SENSITIVITY: f32 = 1.0;
pub(crate) const MIN_MOUSE_SENSITIVITY: f32 = 0.1;
pub(crate) const MAX_MOUSE_SENSITIVITY: f32 = 3.0;
pub(crate) const MOUSE_SENSITIVITY_STEP: f32 = 0.05;
const VSYNC: &str = "vsync";
const DEFAULT_VSYNC: bool = true;
const ANTI_ALIASING: &str = "anti_aliasing";
const AUTO_TRACK_NEW_QUESTS: &str = "auto_track_new_quests";
pub(crate) const DEFAULT_AUTO_TRACK_NEW_QUESTS: bool = true;
const TUTORIALS: &str = "tutorials";
pub(crate) const DEFAULT_TUTORIALS: bool = true;
const SSAO: &str = "ssao";
const BLOOM: &str = "bloom";
const DIRECTIONAL_SHADOWS: &str = "directional_shadows";

/// Player-selected directional shadow quality persisted in `config.toml`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum DirectionalShadowQuality {
    Off,
    Low,
    #[default]
    High,
}

impl DirectionalShadowQuality {
    pub(crate) const fn config_value(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
        }
    }

    pub(crate) fn from_config_value(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "low" => Some(Self::Low),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::High => "High",
        }
    }

    /// Next selectable quality in the Settings cycle.
    pub(crate) const fn next(self) -> Self {
        match self {
            Self::Off => Self::Low,
            Self::Low => Self::High,
            Self::High => Self::Off,
        }
    }
}

/// Player-selected bloom quality persisted in `config.toml`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum BloomQuality {
    Off,
    Low,
    #[default]
    High,
}

impl BloomQuality {
    pub(crate) const fn config_value(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
        }
    }

    pub(crate) fn from_config_value(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "low" => Some(Self::Low),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::High => "High",
        }
    }

    /// Next selectable quality in the Settings cycle.
    pub(crate) const fn next(self) -> Self {
        match self {
            Self::Off => Self::Low,
            Self::Low => Self::High,
            Self::High => Self::Off,
        }
    }
}

/// Player-selected anti-aliasing preference persisted in `config.toml`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum AntiAliasing {
    Off,
    #[default]
    Msaa4,
    Smaa,
    Taa,
}

impl AntiAliasing {
    pub(crate) const fn config_value(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Msaa4 => "msaa_4x",
            Self::Smaa => "smaa",
            Self::Taa => "taa",
        }
    }

    pub(crate) fn from_config_value(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "msaa_4x" => Some(Self::Msaa4),
            "smaa" => Some(Self::Smaa),
            "taa" => Some(Self::Taa),
            _ => None,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Msaa4 => "MSAA 4×",
            Self::Smaa => "SMAA",
            Self::Taa => "TAA",
        }
    }

    /// Next selectable mode in the Settings cycle.
    /// When `allow_msaa` is false (SSAO is active), MSAA 4× is skipped.
    pub(crate) const fn next(self, allow_msaa: bool) -> Self {
        match self {
            Self::Off if allow_msaa => Self::Msaa4,
            Self::Off | Self::Msaa4 => Self::Smaa,
            Self::Smaa => Self::Taa,
            Self::Taa => Self::Off,
        }
    }
}

const CONFIG_HEADER: &str = "# Plutonian configuration. Safe to edit by hand.\n# Deleting this file resets everything to defaults.\n# An invalid file stops the game at startup with an error naming the problem.\n";

/// The resolved config file, if configuration is available on this machine.
#[derive(Resource, Clone)]
pub(crate) struct ConfigFile(pub(crate) Option<PathBuf>);

impl ConfigFile {
    pub(crate) fn save(&self, bindings: &Keybinds) {
        save_keybinds(self.0.as_deref(), bindings);
    }

    pub(crate) fn save_master_volume(&self, volume: f32) {
        save_value(
            self.0.as_deref(),
            MASTER_VOLUME,
            toml::Value::Float(f64::from(volume)),
        );
    }

    // Saved by the Music and Effects sliders when they land (#926);
    // exercised by the config tests until then.
    #[allow(
        dead_code,
        reason = "the #926 Sound sliders save these levels; config tests exercise them meanwhile"
    )]
    pub(crate) fn save_music_volume(&self, volume: f32) {
        save_value(
            self.0.as_deref(),
            MUSIC_VOLUME,
            toml::Value::Float(f64::from(volume)),
        );
    }

    #[allow(
        dead_code,
        reason = "the #926 Sound sliders save these levels; config tests exercise them meanwhile"
    )]
    pub(crate) fn save_effects_volume(&self, volume: f32) {
        save_value(
            self.0.as_deref(),
            EFFECTS_VOLUME,
            toml::Value::Float(f64::from(volume)),
        );
    }

    pub(crate) fn save_mouse_sensitivity(&self, multiplier: f32) {
        save_value(
            self.0.as_deref(),
            MOUSE_SENSITIVITY,
            toml::Value::Float(f64::from(multiplier)),
        );
    }

    pub(crate) fn save_vsync(&self, enabled: bool) {
        save_value(self.0.as_deref(), VSYNC, toml::Value::Boolean(enabled));
    }

    pub(crate) fn save_anti_aliasing(&self, mode: AntiAliasing) {
        save_value(
            self.0.as_deref(),
            ANTI_ALIASING,
            toml::Value::String(mode.config_value().to_owned()),
        );
    }

    pub(crate) fn save_auto_track_new_quests(&self, enabled: bool) {
        save_value(
            self.0.as_deref(),
            AUTO_TRACK_NEW_QUESTS,
            toml::Value::Boolean(enabled),
        );
    }

    pub(crate) fn save_tutorials(&self, enabled: bool) {
        save_value(self.0.as_deref(), TUTORIALS, toml::Value::Boolean(enabled));
    }

    pub(crate) fn save_ssao(&self, enabled: bool) {
        save_value(self.0.as_deref(), SSAO, toml::Value::Boolean(enabled));
    }

    pub(crate) fn save_bloom(&self, quality: BloomQuality) {
        save_value(
            self.0.as_deref(),
            BLOOM,
            toml::Value::String(quality.config_value().to_owned()),
        );
    }

    pub(crate) fn save_directional_shadows(&self, quality: DirectionalShadowQuality) {
        save_value(
            self.0.as_deref(),
            DIRECTIONAL_SHADOWS,
            toml::Value::String(quality.config_value().to_owned()),
        );
    }
}

pub(crate) fn load_master_volume(path: Option<&Path>) -> f32 {
    load_volume(path, MASTER_VOLUME, DEFAULT_MASTER_VOLUME)
}

pub(crate) fn load_music_volume(path: Option<&Path>) -> f32 {
    load_volume(path, MUSIC_VOLUME, DEFAULT_MUSIC_VOLUME)
}

pub(crate) fn load_effects_volume(path: Option<&Path>) -> f32 {
    load_volume(path, EFFECTS_VOLUME, DEFAULT_EFFECTS_VOLUME)
}

pub(crate) fn load_mouse_sensitivity(path: Option<&Path>) -> f32 {
    load_number(
        path,
        MOUSE_SENSITIVITY,
        DEFAULT_MOUSE_SENSITIVITY,
        (MIN_MOUSE_SENSITIVITY, MAX_MOUSE_SENSITIVITY),
    )
}

/// Every volume level shares Master's rules,
/// so a mix saved by an older build loads unchanged.
fn load_volume(path: Option<&Path>, key: &str, default: f32) -> f32 {
    load_number(path, key, default, (0.0, 1.0))
}

/// Load one bounded number: a missing file or key takes the default,
/// out-of-range numbers clamp, and anything else (`nan` included) is a
/// broken config.
fn load_number(path: Option<&Path>, key: &str, default: f32, (min, max): (f32, f32)) -> f32 {
    let Some(path) = path.filter(|path| path.exists()) else {
        return default;
    };
    let result: Result<f32, String> = (|| {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("could not read the file: {error}"))?;
        let document: toml::Table = text
            .parse()
            .map_err(|error| format!("TOML parse error: {error}"))?;
        let Some(value) = document.get(key) else {
            return Ok(default);
        };
        let number = value
            .as_float()
            .or_else(|| {
                value
                    .as_integer()
                    .map(|value| value.checked_as::<f64>().expect("TOML integers fit in f64"))
            })
            .filter(|number| !number.is_nan())
            .ok_or_else(|| format!("{key} must be a number"))?;
        Ok(number
            .clamp(f64::from(min), f64::from(max))
            .checked_as::<f32>()
            .expect("clamped setting fits in f32"))
    })();
    result.unwrap_or_else(|problem| broken_config(path, problem))
}

pub(crate) fn load_vsync(path: Option<&Path>) -> bool {
    load_boolean(path, VSYNC, DEFAULT_VSYNC)
}

pub(crate) fn load_anti_aliasing(path: Option<&Path>) -> AntiAliasing {
    let Some(path) = path.filter(|path| path.exists()) else {
        return AntiAliasing::default();
    };
    let result: Result<AntiAliasing, String> = (|| {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("could not read the file: {error}"))?;
        let document: toml::Table = text
            .parse()
            .map_err(|error| format!("TOML parse error: {error}"))?;
        let Some(value) = document.get(ANTI_ALIASING) else {
            return Ok(AntiAliasing::default());
        };
        let raw = value.as_str().ok_or_else(|| {
            format!("{ANTI_ALIASING} must be a string ('off', 'msaa_4x', 'smaa', or 'taa')")
        })?;
        AntiAliasing::from_config_value(raw).ok_or_else(|| {
            format!("unknown {ANTI_ALIASING} '{raw}': expected 'off', 'msaa_4x', 'smaa', or 'taa'")
        })
    })();
    result.unwrap_or_else(|problem| broken_config(path, problem))
}

pub(crate) fn load_auto_track_new_quests(path: Option<&Path>) -> bool {
    load_boolean(path, AUTO_TRACK_NEW_QUESTS, DEFAULT_AUTO_TRACK_NEW_QUESTS)
}

pub(crate) fn load_tutorials(path: Option<&Path>) -> bool {
    load_boolean(path, TUTORIALS, DEFAULT_TUTORIALS)
}

/// Load the SSAO preference, defaulting to the renderer's default state
/// when the key is absent.
pub(crate) fn load_ssao(path: Option<&Path>) -> bool {
    load_boolean(path, SSAO, crate::camera::DEFAULT_SSAO_ENABLED)
}

pub(crate) fn load_bloom(path: Option<&Path>) -> BloomQuality {
    let Some(path) = path.filter(|path| path.exists()) else {
        return BloomQuality::default();
    };
    let result: Result<BloomQuality, String> = (|| {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("could not read the file: {error}"))?;
        let document: toml::Table = text
            .parse()
            .map_err(|error| format!("TOML parse error: {error}"))?;
        let Some(value) = document.get(BLOOM) else {
            return Ok(BloomQuality::default());
        };
        let raw = value
            .as_str()
            .ok_or_else(|| format!("{BLOOM} must be a string ('off', 'low', or 'high')"))?;
        BloomQuality::from_config_value(raw)
            .ok_or_else(|| format!("unknown {BLOOM} '{raw}': expected 'off', 'low', or 'high'"))
    })();
    result.unwrap_or_else(|problem| broken_config(path, problem))
}

pub(crate) fn load_directional_shadows(path: Option<&Path>) -> DirectionalShadowQuality {
    let Some(path) = path.filter(|path| path.exists()) else {
        return DirectionalShadowQuality::default();
    };
    let result: Result<DirectionalShadowQuality, String> = (|| {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("could not read the file: {error}"))?;
        let document: toml::Table = text
            .parse()
            .map_err(|error| format!("TOML parse error: {error}"))?;
        let Some(value) = document.get(DIRECTIONAL_SHADOWS) else {
            return Ok(DirectionalShadowQuality::default());
        };
        let raw = value.as_str().ok_or_else(|| {
            format!("{DIRECTIONAL_SHADOWS} must be a string ('off', 'low', or 'high')")
        })?;
        DirectionalShadowQuality::from_config_value(raw).ok_or_else(|| {
            format!("unknown {DIRECTIONAL_SHADOWS} '{raw}': expected 'off', 'low', or 'high'")
        })
    })();
    result.unwrap_or_else(|problem| broken_config(path, problem))
}

fn load_boolean(path: Option<&Path>, key: &str, default: bool) -> bool {
    let Some(path) = path.filter(|path| path.exists()) else {
        return default;
    };
    let result: Result<bool, String> = (|| {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("could not read the file: {error}"))?;
        let document: toml::Table = text
            .parse()
            .map_err(|error| format!("TOML parse error: {error}"))?;
        let Some(value) = document.get(key) else {
            return Ok(default);
        };
        value
            .as_bool()
            .ok_or_else(|| format!("{key} must be a boolean"))
    })();
    result.unwrap_or_else(|problem| broken_config(path, problem))
}

pub(crate) fn config_path() -> Option<PathBuf> {
    crate::paths::user_directory("XDG_CONFIG_HOME", ".config")
        .map(|directory| directory.join(CONFIG_FILE_NAME))
}

/// Pick the config file for this run: a unique temporary file for smoke
/// runs, the override directory when one is given, else the normal path.
/// Smoke runs stay isolated from the player's real configuration.
pub(crate) fn select_config_file(
    smoke: bool,
    override_directory: Option<PathBuf>,
) -> Option<PathBuf> {
    if smoke {
        return Some(
            std::env::temp_dir()
                .join(format!("plutonian-config-smoke-{}", unique_suffix()))
                .join(CONFIG_FILE_NAME),
        );
    }
    if let Some(directory) = override_directory {
        return Some(directory.join(CONFIG_FILE_NAME));
    }
    config_path()
}

/// Load the configured keybinds, falling back to defaults when no file
/// exists or configuration is unavailable.
/// A broken file panics with the file path, the specific problem,
/// and the delete-to-reset remedy.
pub(crate) fn load_keybinds(path: Option<&Path>) -> Keybinds {
    let Some(path) = path else {
        return Keybinds::default();
    };
    if !path.exists() {
        return Keybinds::default();
    }
    match try_load_keybinds(path) {
        Ok(bindings) => bindings,
        Err(problem) => broken_config(path, problem),
    }
}

fn broken_config(path: &Path, problem: impl std::fmt::Display) -> ! {
    panic!(
        "Broken config {}: {problem}. Fix the entry, or delete the file to reset to defaults.",
        path.display()
    )
}

fn try_load_keybinds(path: &Path) -> Result<Keybinds, String> {
    let text =
        fs::read_to_string(path).map_err(|error| format!("could not read the file: {error}"))?;
    parse_keybinds(&text)
}

/// Parse a config document, ignoring every top-level table except
/// `[keybinds]`. Missing controls normally keep their defaults.
fn parse_keybinds(text: &str) -> Result<Keybinds, String> {
    let document: toml::Table = text
        .parse()
        .map_err(|error| format!("TOML parse error: {error}"))?;
    let mut bindings = Keybinds::default();
    let Some(table) = document.get(KEYBINDS_TABLE) else {
        return Ok(bindings);
    };
    let table = table
        .as_table()
        .ok_or_else(|| format!("[{KEYBINDS_TABLE}] must be a table"))?;
    for (name, value) in table {
        let (control, primary, secondary) = parse_keybinds_entry(name, value)?;
        bindings.apply_config(control, primary, secondary);
    }
    // Preserve older bindings when a newly introduced default would conflict.
    for control in [
        Control::MenuAction,
        Control::Equipment,
        Control::Character,
        Control::Powers,
        Control::UseConsumable,
    ] {
        if !table.contains_key(control.config_key())
            && let Some(default) = bindings.get(control)
            && bindings
                .assign(control, KeybindSlot::Primary, default)
                .is_err()
        {
            bindings.clear_slot(control, KeybindSlot::Primary);
        }
    }
    // The Enter secondary default for Menu Action yields the same way:
    // an older config that already holds Enter keeps it.
    if !table.contains_key(Control::MenuAction.config_key())
        && let Some(default) = bindings.get_secondary(Control::MenuAction)
        && bindings
            .assign(Control::MenuAction, KeybindSlot::Secondary, default)
            .is_err()
    {
        bindings.clear_slot(Control::MenuAction, KeybindSlot::Secondary);
    }
    Ok(bindings)
}

fn parse_keybinds_entry(
    name: &str,
    value: &toml::Value,
) -> Result<(Control, Option<Binding>, Option<Binding>), String> {
    let control =
        Control::from_config_key(name).ok_or_else(|| format!("unknown control '{name}'"))?;
    match value {
        toml::Value::String(name) => Ok((control, parse_binding(control, name)?, None)),
        toml::Value::Array(names) => parse_binding_list(control, names),
        _ => Err(format!(
            "invalid binding for control '{}': expected a string or an array of binding strings",
            control.config_key()
        )),
    }
}

fn parse_binding_list(
    control: Control,
    names: &[toml::Value],
) -> Result<(Control, Option<Binding>, Option<Binding>), String> {
    let mut parsed = Vec::with_capacity(names.len());
    for name in names {
        let Some(name) = name.as_str() else {
            return Err(format!(
                "invalid binding for control '{}': expected a string or an array of binding strings",
                control.config_key()
            ));
        };
        parsed.push(parse_binding(control, name)?);
    }
    match parsed.as_slice() {
        [primary] => Ok((control, *primary, None)),
        [primary, secondary] => Ok((control, *primary, *secondary)),
        _ => Err(format!(
            "invalid binding for control '{}': expected one or two binding strings",
            control.config_key()
        )),
    }
}

fn parse_binding(control: Control, name: &str) -> Result<Option<Binding>, String> {
    if name == "none" {
        return Ok(None);
    }
    Binding::from_config_name(name).map(Some).ok_or_else(|| {
        format!(
            "unrecognized binding '{name}' for control '{}'",
            control.config_key()
        )
    })
}

/// Rewrite the file with the full current `[keybinds]` table,
/// preserving any other top-level tables already in the file.
/// Does nothing when configuration is unavailable.
/// Writes through a temporary file beside the destination so a crash
/// during a rebind cannot leave a half-written file.
pub(crate) fn save_keybinds(path: Option<&Path>, bindings: &Keybinds) {
    let Some(path) = path else {
        return;
    };
    if let Err(error) = try_save_keybinds(path, bindings) {
        warn!("Could not save config {}: {error}", path.display());
    }
}

fn try_save_keybinds(path: &Path, bindings: &Keybinds) -> std::io::Result<()> {
    let mut document = fs::read_to_string(path)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .unwrap_or_default();
    document.insert(
        KEYBINDS_TABLE.to_owned(),
        toml::Value::Table(keybinds_table(bindings)),
    );
    write_document(path, document)
}

fn save_value(path: Option<&Path>, key: &str, value: toml::Value) {
    let Some(path) = path else {
        return;
    };
    let mut document = fs::read_to_string(path)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .unwrap_or_default();
    document.insert(key.to_owned(), value);
    if let Err(error) = write_document(path, document) {
        warn!("Could not save config {}: {error}", path.display());
    }
}

fn write_document(path: &Path, document: toml::Table) -> std::io::Result<()> {
    let mut text = String::from(CONFIG_HEADER);
    text.push_str(&toml::to_string(&document).map_err(std::io::Error::other)?);
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("Config path has no parent directory"))?;
    fs::create_dir_all(parent)?;
    let temp = path.with_extension(format!("{}.tmp", unique_suffix()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn keybinds_table(bindings: &Keybinds) -> toml::Table {
    let mut table = toml::Table::new();
    for control in Control::VARIANTS {
        let primary = bindings
            .get(*control)
            .map_or_else(|| "none".into(), Binding::config_name);
        let value = match bindings.get_secondary(*control) {
            Some(secondary) => toml::Value::Array(vec![
                toml::Value::String(primary),
                toml::Value::String(secondary.config_name()),
            ]),
            None => toml::Value::String(primary),
        };
        table.insert(control.config_key().to_owned(), value);
    }
    table
}

fn unique_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{}", std::process::id(), now.as_nanos(), count)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("plutonian-config-test-{}", unique_suffix()));
            fs::create_dir_all(&dir).expect("create the test config directory");
            Self(dir)
        }

        fn file(&self) -> PathBuf {
            self.0.join(CONFIG_FILE_NAME)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn panic_message(path: &Path, loader: impl FnOnce() + std::panic::UnwindSafe) -> String {
        match std::panic::catch_unwind(loader) {
            Ok(()) => panic!("expected {} to panic", path.display()),
            Err(payload) => {
                if let Some(message) = payload.downcast_ref::<String>() {
                    message.clone()
                } else if let Some(message) = payload.downcast_ref::<&str>() {
                    (*message).to_owned()
                } else {
                    panic!("panic payload is not a message");
                }
            }
        }
    }

    #[test]
    fn missing_file_and_unavailable_configuration_load_defaults() {
        let dir = TestDirectory::new();
        assert_eq!(
            load_keybinds(Some(&dir.file())),
            Keybinds::default(),
            "a first run without a file must load defaults"
        );
        assert_eq!(load_keybinds(None), Keybinds::default());
    }

    #[test]
    fn menu_action_defaults_independently_and_respects_older_menu_bindings() {
        let defaults = Keybinds::default();
        for control in [Control::Interact, Control::MenuAction] {
            assert_eq!(defaults.get(control), Some(Binding::Key(KeyCode::KeyE)));
        }
        assert_eq!(
            defaults.get_secondary(Control::MenuAction),
            Some(Binding::Key(KeyCode::Enter))
        );
        assert_eq!(defaults.get_secondary(Control::Interact), None);
        let bindings = parse_keybinds("[keybinds]\ninteract = 'MouseMiddle'")
            .expect("existing gameplay bindings still load");
        assert_eq!(
            bindings.get(Control::MenuAction),
            defaults.get(Control::MenuAction)
        );
        let bindings = parse_keybinds("[keybinds]\nmenu_up = 'KeyE'")
            .expect("an existing menu binding takes priority over a new default");
        assert_eq!(
            bindings.get(Control::MenuUp),
            Some(Binding::Key(KeyCode::KeyE))
        );
        assert_eq!(bindings.get(Control::MenuAction), None);
        // Only the conflicting slot is cleared; the Enter secondary survives.
        assert_eq!(
            bindings.get_secondary(Control::MenuAction),
            Some(Binding::Key(KeyCode::Enter))
        );
        let bindings = parse_keybinds("[keybinds]\nmenu_up = 'KeyE'\nmenu_action = 'KeyF'")
            .expect("a separately configured Menu Action loads");
        assert_eq!(
            bindings.get(Control::MenuAction),
            Some(Binding::Key(KeyCode::KeyF))
        );

        // A stored Menu Action without a secondary does not gain Enter.
        let bindings = parse_keybinds("[keybinds]\nmenu_action = 'KeyF'")
            .expect("a stored Menu Action binding loads");
        assert_eq!(
            bindings.get(Control::MenuAction),
            Some(Binding::Key(KeyCode::KeyF))
        );
        assert_eq!(bindings.get_secondary(Control::MenuAction), None);

        // The Enter secondary yields to an existing Enter binding.
        let bindings = parse_keybinds("[keybinds]\ninventory = 'Enter'")
            .expect("an existing Enter binding still loads");
        assert_eq!(
            bindings.get(Control::MenuAction),
            Some(Binding::Key(KeyCode::KeyE))
        );
        assert_eq!(bindings.get_secondary(Control::MenuAction), None);

        // The Use Consumable default yields to a gameplay F, but not a menu F.
        let bindings = parse_keybinds("[keybinds]\nforward = 'KeyF'")
            .expect("an existing forward binding loads");
        assert_eq!(
            bindings.get(Control::Forward),
            Some(Binding::Key(KeyCode::KeyF))
        );
        assert_eq!(bindings.get(Control::UseConsumable), None);
        let bindings =
            parse_keybinds("[keybinds]\nmenu_up = 'KeyF'").expect("an existing menu binding loads");
        assert_eq!(
            bindings.get(Control::UseConsumable),
            Some(Binding::Key(KeyCode::KeyF)),
            "a menu-context F does not conflict with the gameplay default"
        );
    }

    #[test]
    fn new_menu_shortcuts_yield_to_existing_primary_and_secondary_bindings() {
        let dir = TestDirectory::new();
        fs::write(
            dir.file(),
            "[keybinds]\nmenu_up = ['KeyW', 'KeyU']\nholster = 'KeyH'\ncast = 'KeyP'\n",
        )
        .expect("write bindings from before the new shortcuts existed");
        let loaded = load_keybinds(Some(&dir.file()));
        assert_eq!(
            loaded.get_secondary(Control::MenuUp),
            Some(Binding::Key(KeyCode::KeyU))
        );
        assert_eq!(
            loaded.get(Control::Holster),
            Some(Binding::Key(KeyCode::KeyH))
        );
        assert_eq!(loaded.get(Control::Cast), Some(Binding::Key(KeyCode::KeyP)));
        for control in [Control::Equipment, Control::Character, Control::Powers] {
            assert_eq!(loaded.get(control), None);
            assert_eq!(loaded.get_secondary(control), None);
        }
        save_keybinds(Some(&dir.file()), &loaded);
        assert_eq!(load_keybinds(Some(&dir.file())), loaded);
    }

    #[test]
    fn volume_and_bool_settings_load_defaults_clamp_and_reject_bad_values() {
        let dir = TestDirectory::new();
        assert_eq!(load_master_volume(Some(&dir.file())), DEFAULT_MASTER_VOLUME);
        assert_eq!(load_music_volume(Some(&dir.file())), DEFAULT_MUSIC_VOLUME);
        assert_eq!(
            load_effects_volume(Some(&dir.file())),
            DEFAULT_EFFECTS_VOLUME
        );
        assert_eq!(load_music_volume(None), DEFAULT_MUSIC_VOLUME);
        assert_eq!(load_effects_volume(None), DEFAULT_EFFECTS_VOLUME);
        assert_eq!(load_vsync(Some(&dir.file())), DEFAULT_VSYNC);
        assert_eq!(
            load_auto_track_new_quests(Some(&dir.file())),
            DEFAULT_AUTO_TRACK_NEW_QUESTS
        );
        assert_eq!(load_tutorials(Some(&dir.file())), DEFAULT_TUTORIALS);
        assert_eq!(load_tutorials(None), DEFAULT_TUTORIALS);
        assert_eq!(
            load_ssao(Some(&dir.file())),
            crate::camera::DEFAULT_SSAO_ENABLED
        );
        assert_eq!(load_ssao(None), crate::camera::DEFAULT_SSAO_ENABLED);

        fs::write(dir.file(), "master_volume = 1.4\n").expect("write out-of-range value");
        assert_eq!(load_master_volume(Some(&dir.file())), 1.0);
        category_volume_cases(&dir);
        assert_eq!(
            load_tutorials(Some(&dir.file())),
            DEFAULT_TUTORIALS,
            "an existing config missing tutorials keeps the default"
        );
        fs::write(dir.file(), "vsync = false\n").expect("write vsync off");
        assert!(!load_vsync(Some(&dir.file())));
        fs::write(dir.file(), "vsync = true\n").expect("write vsync on");
        assert!(load_vsync(Some(&dir.file())));
        fs::write(dir.file(), "auto_track_new_quests = false\n").expect("write auto-track off");
        assert!(!load_auto_track_new_quests(Some(&dir.file())));
        fs::write(dir.file(), "auto_track_new_quests = true\n").expect("write auto-track on");
        assert!(load_auto_track_new_quests(Some(&dir.file())));
        fs::write(dir.file(), "tutorials = false\n").expect("write tutorials off");
        assert!(!load_tutorials(Some(&dir.file())));
        fs::write(dir.file(), "tutorials = true\n").expect("write tutorials on");
        assert!(load_tutorials(Some(&dir.file())));
        fs::write(dir.file(), "vsync = false\n").expect("write config without ssao");
        assert_eq!(
            load_ssao(Some(&dir.file())),
            crate::camera::DEFAULT_SSAO_ENABLED,
            "an existing config missing ssao keeps the renderer default"
        );
        fs::write(dir.file(), "ssao = false\n").expect("write ssao off");
        assert!(!load_ssao(Some(&dir.file())));
        fs::write(dir.file(), "ssao = true\n").expect("write ssao on");
        assert!(load_ssao(Some(&dir.file())));

        fs::write(dir.file(), "master_volume = \"loud\"\n").expect("write invalid value");
        let message = panic_message(&dir.file(), || {
            load_master_volume(Some(&dir.file()));
        });
        assert!(
            message.contains(&dir.file().display().to_string()),
            "{message}"
        );
        assert!(
            message.contains("master_volume must be a number"),
            "{message}"
        );
        assert!(message.contains("delete the file"), "{message}");

        category_volume_rejects(&dir);

        for written in ["vsync = \"off\"\n", "vsync = 1\n"] {
            fs::write(dir.file(), written).expect("write broken vsync value");
            let message = panic_message(&dir.file(), || {
                load_vsync(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(message.contains("vsync must be a boolean"), "{message}");
            assert!(message.contains("delete the file"), "{message}");
        }

        for written in [
            "auto_track_new_quests = \"off\"\n",
            "auto_track_new_quests = 1\n",
        ] {
            fs::write(dir.file(), written).expect("write broken auto-track value");
            let message = panic_message(&dir.file(), || {
                load_auto_track_new_quests(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(
                message.contains("auto_track_new_quests must be a boolean"),
                "{message}"
            );
            assert!(message.contains("delete the file"), "{message}");
        }

        for written in ["tutorials = \"off\"\n", "tutorials = 1\n"] {
            fs::write(dir.file(), written).expect("write broken tutorials value");
            let message = panic_message(&dir.file(), || {
                load_tutorials(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(message.contains("tutorials must be a boolean"), "{message}");
            assert!(message.contains("delete the file"), "{message}");
        }

        for written in ["ssao = \"off\"\n", "ssao = 1\n"] {
            fs::write(dir.file(), written).expect("write broken ssao value");
            let message = panic_message(&dir.file(), || {
                load_ssao(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(message.contains("ssao must be a boolean"), "{message}");
            assert!(message.contains("delete the file"), "{message}");
        }
    }

    /// Music and Effects share Master's clamp and integer rules, and load
    /// independently of each other and of Master.
    fn category_volume_cases(dir: &TestDirectory) {
        let cases: [(&str, fn(Option<&Path>) -> f32, f32, &str); 6] = [
            (
                "music_volume = 1.4\n",
                load_music_volume,
                1.0,
                "music above range clamps to full",
            ),
            (
                "music_volume = -0.5\n",
                load_music_volume,
                0.0,
                "music below range clamps to mute",
            ),
            (
                "music_volume = 0\n",
                load_music_volume,
                0.0,
                "an integer music level loads as a number",
            ),
            (
                "effects_volume = 2\n",
                load_effects_volume,
                1.0,
                "effects above range clamps to full",
            ),
            (
                "effects_volume = -1.25\n",
                load_effects_volume,
                0.0,
                "effects below range clamps to mute",
            ),
            (
                "effects_volume = 0.25\nmusic_volume = 0.75\n",
                load_effects_volume,
                0.25,
                "effects loads independently of music",
            ),
        ];
        for (written, load, expected, label) in cases {
            fs::write(dir.file(), written).expect("write volume value");
            assert_eq!(load(Some(&dir.file())), expected, "{label}");
        }
        fs::write(
            dir.file(),
            "master_volume = 0.5\nmusic_volume = 0.75\neffects_volume = 0.25\n",
        )
        .expect("write all three levels");
        assert_eq!(load_master_volume(Some(&dir.file())), 0.5);
        assert_eq!(load_music_volume(Some(&dir.file())), 0.75);
        assert_eq!(load_effects_volume(Some(&dir.file())), 0.25);
    }

    /// Non-numeric Music and Effects levels are broken configs, like Master.
    fn category_volume_rejects(dir: &TestDirectory) {
        let cases: [(&str, fn(Option<&Path>) -> f32, &str); 4] = [
            (
                "music_volume = \"loud\"\n",
                load_music_volume,
                "music_volume",
            ),
            ("music_volume = true\n", load_music_volume, "music_volume"),
            (
                "effects_volume = \"loud\"\n",
                load_effects_volume,
                "effects_volume",
            ),
            (
                "effects_volume = true\n",
                load_effects_volume,
                "effects_volume",
            ),
        ];
        for (written, load, key) in cases {
            fs::write(dir.file(), written).expect("write invalid volume value");
            let message = panic_message(&dir.file(), || {
                load(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(
                message.contains(&format!("{key} must be a number")),
                "{message}"
            );
            assert!(message.contains("delete the file"), "{message}");
        }
    }

    #[test]
    fn mouse_sensitivity_loads_defaults_clamps_and_rejects_bad_values() {
        let dir = TestDirectory::new();
        for path in [None, Some(dir.file())] {
            assert_eq!(
                load_mouse_sensitivity(path.as_deref()),
                DEFAULT_MOUSE_SENSITIVITY
            );
        }
        for (written, expected) in [
            ("vsync = false\n", DEFAULT_MOUSE_SENSITIVITY),
            ("mouse_sensitivity = 1.5\n", 1.5),
            ("mouse_sensitivity = 2\n", 2.0),
            ("mouse_sensitivity = 0\n", MIN_MOUSE_SENSITIVITY),
            ("mouse_sensitivity = -4.0\n", MIN_MOUSE_SENSITIVITY),
            ("mouse_sensitivity = 40\n", MAX_MOUSE_SENSITIVITY),
            ("mouse_sensitivity = inf\n", MAX_MOUSE_SENSITIVITY),
        ] {
            fs::write(dir.file(), written).expect("write sensitivity value");
            assert_eq!(
                load_mouse_sensitivity(Some(&dir.file())),
                expected,
                "{written}"
            );
        }
        for written in [
            "mouse_sensitivity = \"fast\"\n",
            "mouse_sensitivity = true\n",
            "mouse_sensitivity = nan\n",
        ] {
            fs::write(dir.file(), written).expect("write broken sensitivity");
            let message = panic_message(&dir.file(), || {
                load_mouse_sensitivity(Some(&dir.file()));
            });
            assert!(
                message.contains("mouse_sensitivity must be a number"),
                "{message}"
            );
            assert!(message.contains("delete the file"), "{message}");
        }
    }

    #[test]
    fn anti_aliasing_setting_loads_defaults_round_trips_and_rejects_bad_values() {
        let dir = TestDirectory::new();
        assert_eq!(load_anti_aliasing(Some(&dir.file())), AntiAliasing::Msaa4);
        assert_eq!(load_anti_aliasing(None), AntiAliasing::Msaa4);

        fs::write(dir.file(), "vsync = false\n[other]\nfuture = true\n")
            .expect("write config without anti_aliasing");
        assert_eq!(
            load_anti_aliasing(Some(&dir.file())),
            AntiAliasing::Msaa4,
            "an existing config missing anti_aliasing keeps the MSAA 4x default"
        );

        let config = ConfigFile(Some(dir.file()));
        for mode in [
            AntiAliasing::Off,
            AntiAliasing::Msaa4,
            AntiAliasing::Smaa,
            AntiAliasing::Taa,
        ] {
            config.save_anti_aliasing(mode);
            assert_eq!(load_anti_aliasing(Some(&dir.file())), mode);
            let text = fs::read_to_string(dir.file()).expect("read saved config");
            assert!(
                text.contains(&format!("anti_aliasing = \"{}\"", mode.config_value())),
                "{text}"
            );
            assert!(text.contains("vsync = false"), "{text}");
            assert!(text.contains("[other]"), "other sections survive: {text}");
            assert!(text.contains("future = true"), "{text}");
        }

        for (written, expected_problem) in [
            ("anti_aliasing = \"fxaa\"\n", "unknown anti_aliasing 'fxaa'"),
            ("anti_aliasing = \"\"\n", "unknown anti_aliasing ''"),
            ("anti_aliasing = 4\n", "anti_aliasing must be a string"),
            ("anti_aliasing = true\n", "anti_aliasing must be a string"),
        ] {
            fs::write(dir.file(), written).expect("write broken anti_aliasing value");
            let message = panic_message(&dir.file(), || {
                load_anti_aliasing(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(message.contains(expected_problem), "{message}");
            assert!(message.contains("delete the file"), "{message}");
        }
    }

    #[test]
    fn bloom_setting_loads_defaults_round_trips_and_rejects_bad_values() {
        let dir = TestDirectory::new();
        assert_eq!(load_bloom(Some(&dir.file())), BloomQuality::High);
        assert_eq!(load_bloom(None), BloomQuality::High);

        fs::write(dir.file(), "vsync = false\n[other]\nfuture = true\n")
            .expect("write config without bloom");
        assert_eq!(
            load_bloom(Some(&dir.file())),
            BloomQuality::High,
            "an existing config missing bloom keeps the High default"
        );

        let config = ConfigFile(Some(dir.file()));
        for quality in [BloomQuality::Off, BloomQuality::Low, BloomQuality::High] {
            config.save_bloom(quality);
            assert_eq!(load_bloom(Some(&dir.file())), quality);
            let text = fs::read_to_string(dir.file()).expect("read saved config");
            assert!(
                text.contains(&format!("bloom = \"{}\"", quality.config_value())),
                "{text}"
            );
            assert!(text.contains("vsync = false"), "{text}");
            assert!(text.contains("[other]"), "other sections survive: {text}");
            assert!(text.contains("future = true"), "{text}");
        }

        for (written, expected_problem) in [
            ("bloom = \"medium\"\n", "unknown bloom 'medium'"),
            ("bloom = \"\"\n", "unknown bloom ''"),
            ("bloom = 256\n", "bloom must be a string"),
            ("bloom = true\n", "bloom must be a string"),
        ] {
            fs::write(dir.file(), written).expect("write broken bloom value");
            let message = panic_message(&dir.file(), || {
                load_bloom(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(message.contains(expected_problem), "{message}");
            assert!(message.contains("delete the file"), "{message}");
        }
    }

    #[test]
    fn directional_shadows_setting_loads_defaults_round_trips_and_rejects_bad_values() {
        let dir = TestDirectory::new();
        assert_eq!(
            load_directional_shadows(Some(&dir.file())),
            DirectionalShadowQuality::High
        );
        assert_eq!(
            load_directional_shadows(None),
            DirectionalShadowQuality::High
        );

        fs::write(dir.file(), "vsync = false\n[other]\nfuture = true\n")
            .expect("write config without directional_shadows");
        assert_eq!(
            load_directional_shadows(Some(&dir.file())),
            DirectionalShadowQuality::High,
            "an existing config missing directional_shadows keeps the High default"
        );

        let config = ConfigFile(Some(dir.file()));
        for quality in [
            DirectionalShadowQuality::Off,
            DirectionalShadowQuality::Low,
            DirectionalShadowQuality::High,
        ] {
            config.save_directional_shadows(quality);
            assert_eq!(load_directional_shadows(Some(&dir.file())), quality);
            let text = fs::read_to_string(dir.file()).expect("read saved config");
            assert!(
                text.contains(&format!(
                    "directional_shadows = \"{}\"",
                    quality.config_value()
                )),
                "{text}"
            );
            assert!(text.contains("vsync = false"), "{text}");
            assert!(text.contains("[other]"), "other sections survive: {text}");
            assert!(text.contains("future = true"), "{text}");
        }

        for (written, expected_problem) in [
            (
                "directional_shadows = \"medium\"\n",
                "unknown directional_shadows 'medium'",
            ),
            (
                "directional_shadows = \"\"\n",
                "unknown directional_shadows ''",
            ),
            (
                "directional_shadows = 90\n",
                "directional_shadows must be a string",
            ),
            (
                "directional_shadows = true\n",
                "directional_shadows must be a string",
            ),
        ] {
            fs::write(dir.file(), written).expect("write broken directional_shadows value");
            let message = panic_message(&dir.file(), || {
                load_directional_shadows(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(message.contains(expected_problem), "{message}");
            assert!(message.contains("delete the file"), "{message}");
        }
    }

    #[test]
    fn saving_tutorials_preserves_unknown_sections() {
        let dir = TestDirectory::new();
        fs::write(dir.file(), "tutorials = false\n[other]\nfuture = true\n")
            .expect("write the hand-edited config");
        assert!(!load_tutorials(Some(&dir.file())));
        let config = ConfigFile(Some(dir.file()));
        config.save_tutorials(true);
        assert!(load_tutorials(Some(&dir.file())));
        let text = fs::read_to_string(dir.file()).expect("read saved config");
        assert!(text.contains("tutorials = true"), "{text}");
        assert!(text.contains("[other]"), "other sections survive: {text}");
        assert!(text.contains("future = true"), "{text}");
    }

    #[test]
    fn saving_auto_track_preserves_unknown_sections() {
        let dir = TestDirectory::new();
        fs::write(
            dir.file(),
            "auto_track_new_quests = false\n[other]\nfuture = true\n",
        )
        .expect("write the hand-edited config");
        assert!(!load_auto_track_new_quests(Some(&dir.file())));
        let config = ConfigFile(Some(dir.file()));
        config.save_auto_track_new_quests(true);
        assert!(load_auto_track_new_quests(Some(&dir.file())));
        let text = fs::read_to_string(dir.file()).expect("read saved config");
        assert!(text.contains("auto_track_new_quests = true"), "{text}");
        assert!(text.contains("[other]"), "other sections survive: {text}");
        assert!(text.contains("future = true"), "{text}");
    }

    #[test]
    fn saving_settings_preserves_each_other() {
        let dir = TestDirectory::new();
        let config = ConfigFile(Some(dir.file()));
        config.save_master_volume(0.4);
        let mut bindings = Keybinds::default();
        bindings.apply_config(Control::Jump, Some(Binding::Key(KeyCode::KeyJ)), None);
        config.save(&bindings);
        assert_eq!(load_master_volume(config.0.as_deref()), 0.4);
        config.save_vsync(false);
        assert!(!load_vsync(config.0.as_deref()));
        assert_eq!(load_master_volume(config.0.as_deref()), 0.4);
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        config.save_master_volume(0.6);
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        assert_eq!(load_master_volume(config.0.as_deref()), 0.6);
        assert!(!load_vsync(config.0.as_deref()));
        config.save(&bindings);
        assert!(!load_vsync(config.0.as_deref()));
        config.save_vsync(true);
        assert!(load_vsync(config.0.as_deref()));
        assert_eq!(load_master_volume(config.0.as_deref()), 0.6);
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        config.save_auto_track_new_quests(false);
        assert!(!load_auto_track_new_quests(config.0.as_deref()));
        assert_eq!(load_master_volume(config.0.as_deref()), 0.6);
        assert!(load_vsync(config.0.as_deref()));
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        config.save_master_volume(0.2);
        config.save(&bindings);
        config.save_vsync(false);
        assert!(!load_auto_track_new_quests(config.0.as_deref()));
        assert_eq!(load_master_volume(config.0.as_deref()), 0.2);
        assert!(!load_vsync(config.0.as_deref()));
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        config.save_auto_track_new_quests(true);
        assert!(load_auto_track_new_quests(config.0.as_deref()));
        config.save_tutorials(false);
        assert!(!load_tutorials(config.0.as_deref()));
        assert!(load_auto_track_new_quests(config.0.as_deref()));
        assert_eq!(load_master_volume(config.0.as_deref()), 0.2);
        assert!(!load_vsync(config.0.as_deref()));
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        config.save_auto_track_new_quests(false);
        assert!(!load_tutorials(config.0.as_deref()));
        config.save_tutorials(true);
        assert!(load_tutorials(config.0.as_deref()));
        assert!(!load_auto_track_new_quests(config.0.as_deref()));
        config.save_anti_aliasing(AntiAliasing::Taa);
        assert_eq!(load_anti_aliasing(config.0.as_deref()), AntiAliasing::Taa);
        assert!(load_tutorials(config.0.as_deref()));
        assert!(!load_auto_track_new_quests(config.0.as_deref()));
        assert_eq!(load_master_volume(config.0.as_deref()), 0.2);
        assert!(!load_vsync(config.0.as_deref()));
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        config.save_vsync(true);
        assert_eq!(load_anti_aliasing(config.0.as_deref()), AntiAliasing::Taa);
        config.save_ssao(false);
        assert!(!load_ssao(config.0.as_deref()));
        assert_eq!(load_anti_aliasing(config.0.as_deref()), AntiAliasing::Taa);
        assert!(load_tutorials(config.0.as_deref()));
        assert!(!load_auto_track_new_quests(config.0.as_deref()));
        assert_eq!(load_master_volume(config.0.as_deref()), 0.2);
        assert!(load_vsync(config.0.as_deref()));
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        config.save_ssao(true);
        assert!(load_ssao(config.0.as_deref()));
        assert_eq!(load_anti_aliasing(config.0.as_deref()), AntiAliasing::Taa);
        config.save_vsync(false);
        assert!(load_ssao(config.0.as_deref()));
        config.save_bloom(BloomQuality::Low);
        assert_eq!(load_bloom(config.0.as_deref()), BloomQuality::Low);
        assert!(!load_vsync(config.0.as_deref()));
        assert_eq!(load_anti_aliasing(config.0.as_deref()), AntiAliasing::Taa);
        config.save_vsync(true);
        assert!(load_vsync(config.0.as_deref()));
        assert_eq!(
            load_bloom(config.0.as_deref()),
            BloomQuality::Low,
            "changing another setting preserves the bloom choice"
        );
        config.save_directional_shadows(DirectionalShadowQuality::Low);
        assert_eq!(
            load_directional_shadows(config.0.as_deref()),
            DirectionalShadowQuality::Low
        );
        assert_eq!(
            load_bloom(config.0.as_deref()),
            BloomQuality::Low,
            "changing directional shadows preserves the bloom choice"
        );
        config.save_vsync(false);
        assert!(!load_vsync(config.0.as_deref()));
        assert_eq!(
            load_directional_shadows(config.0.as_deref()),
            DirectionalShadowQuality::Low,
            "changing another setting preserves the directional shadows choice"
        );
        config.save_music_volume(0.3);
        assert_eq!(load_music_volume(config.0.as_deref()), 0.3);
        assert_eq!(load_master_volume(config.0.as_deref()), 0.2);
        assert_eq!(
            load_effects_volume(config.0.as_deref()),
            DEFAULT_EFFECTS_VOLUME
        );
        config.save_effects_volume(0.8);
        assert_eq!(load_effects_volume(config.0.as_deref()), 0.8);
        assert_eq!(load_music_volume(config.0.as_deref()), 0.3);
        assert_eq!(load_master_volume(config.0.as_deref()), 0.2);
        config.save_vsync(false);
        assert!(!load_vsync(config.0.as_deref()));
        assert_eq!(load_music_volume(config.0.as_deref()), 0.3);
        assert_eq!(load_effects_volume(config.0.as_deref()), 0.8);
        config.save(&bindings);
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        assert_eq!(load_music_volume(config.0.as_deref()), 0.3);
        assert_eq!(load_effects_volume(config.0.as_deref()), 0.8);
        config.save_master_volume(0.9);
        assert_eq!(load_master_volume(config.0.as_deref()), 0.9);
        assert_eq!(load_music_volume(config.0.as_deref()), 0.3);
        assert_eq!(load_effects_volume(config.0.as_deref()), 0.8);
        assert_eq!(load_keybinds(config.0.as_deref()), bindings);
        let text = fs::read_to_string(dir.file()).expect("read saved config");
        assert!(text.contains("auto_track_new_quests = false"), "{text}");
        assert!(text.contains("tutorials = true"), "{text}");
        assert!(text.contains("anti_aliasing = \"taa\""), "{text}");
        assert!(text.contains("ssao = true"), "{text}");
        assert!(text.contains("bloom = \"low\""), "{text}");
        assert!(text.contains("directional_shadows = \"low\""), "{text}");
        assert!(text.contains("music_volume = 0.3"), "{text}");
        assert!(text.contains("effects_volume = 0.8"), "{text}");
    }

    #[test]
    fn empty_primary_round_trips_with_and_without_secondary() {
        let dir = TestDirectory::new();
        let mut bindings = Keybinds::default();
        bindings.clear_slot(Control::Jump, KeybindSlot::Primary);
        bindings.clear_slot(Control::MenuUp, KeybindSlot::Primary);
        save_keybinds(Some(&dir.file()), &bindings);
        let text = fs::read_to_string(dir.file()).expect("read saved config");
        assert!(text.contains("jump = \"none\""), "{text}");
        assert!(text.contains("menu_up = [\"none\", \"ArrowUp\"]"), "{text}");
        assert_eq!(load_keybinds(Some(&dir.file())), bindings);
        let parsed = parse_keybinds("[keybinds]\njump = [\"Space\", \"none\"]")
            .expect("explicit empty secondary parses");
        assert_eq!(parsed.get_secondary(Control::Jump), None);
    }

    const REBIND_KEYS: [KeyCode; Control::VARIANTS.len()] = [
        KeyCode::KeyZ,
        KeyCode::KeyO,
        KeyCode::F1,
        KeyCode::F2,
        KeyCode::F3,
        KeyCode::F4,
        KeyCode::F5,
        KeyCode::F6,
        KeyCode::F7,
        KeyCode::F8,
        KeyCode::F9,
        KeyCode::F10,
        KeyCode::F11,
        KeyCode::F12,
        KeyCode::F13,
        KeyCode::F14,
        KeyCode::F15,
        KeyCode::F16,
        KeyCode::F17,
        KeyCode::F18,
        KeyCode::F19,
        KeyCode::F20,
        KeyCode::F21,
        KeyCode::F22,
        KeyCode::F23,
        KeyCode::F24,
        KeyCode::F25,
    ];

    #[test]
    fn every_control_round_trips_through_save_and_load() {
        let dir = TestDirectory::new();
        let mut bindings = Keybinds::default();
        // Give every control a distinct primary, with mouse bindings on the
        // attack controls and secondaries on a few others.
        for (control, key) in Control::VARIANTS.iter().zip(REBIND_KEYS) {
            if *control == Control::Attack || *control == Control::OffHandAttack {
                continue;
            }
            bindings.apply_config(*control, Some(Binding::Key(key)), None);
        }
        bindings.apply_config(
            Control::Attack,
            Some(Binding::Mouse(MouseButton::Middle)),
            Some(Binding::Mouse(MouseButton::Other(7))),
        );
        bindings.apply_config(
            Control::OffHandAttack,
            Some(Binding::Mouse(MouseButton::Back)),
            None,
        );
        bindings.apply_config(
            Control::Jump,
            Some(Binding::Key(KeyCode::KeyJ)),
            Some(Binding::Key(KeyCode::Numpad0)),
        );

        save_keybinds(Some(&dir.file()), &bindings);
        let text = fs::read_to_string(dir.file()).expect("config file is written");
        assert!(text.starts_with(CONFIG_HEADER), "header comment: {text}");
        assert!(text.contains("[keybinds]"), "keybinds table: {text}");

        let loaded = load_keybinds(Some(&dir.file()));
        for control in Control::VARIANTS {
            assert_eq!(
                loaded.get(*control),
                bindings.get(*control),
                "primary for {}",
                control.config_key()
            );
            assert_eq!(
                loaded.get_secondary(*control),
                bindings.get_secondary(*control),
                "secondary for {}",
                control.config_key()
            );
        }
    }

    #[test]
    fn missing_controls_keep_defaults_and_unknown_tables_are_ignored() {
        let dir = TestDirectory::new();
        fs::write(
            dir.file(),
            "[keybinds]\njump = \"KeyJ\"\n[other]\nfuture = true\n",
        )
        .expect("write the hand-edited config");
        let loaded = load_keybinds(Some(&dir.file()));
        let mut expected = Keybinds::default();
        expected.apply_config(Control::Jump, Some(Binding::Key(KeyCode::KeyJ)), None);
        assert_eq!(loaded, expected);

        // Rewriting preserves the unknown section for future settings.
        save_keybinds(Some(&dir.file()), &loaded);
        assert_eq!(load_keybinds(Some(&dir.file())), expected);
        let text = fs::read_to_string(dir.file()).expect("reread the config");
        assert!(text.contains("[other]"), "other sections survive: {text}");
        assert!(
            text.contains("future = true"),
            "other values survive: {text}"
        );
    }

    #[test]
    fn malformed_configs_stop_startup_with_path_problem_and_remedy() {
        let dir = TestDirectory::new();
        for (written, needle) in [
            ("[keybinds\njump = ", "TOML parse error"),
            ("[keybinds]\nfly = \"KeyF\"\n", "unknown control 'fly'"),
            (
                "[keybinds]\njump = \"NotAKey\"\n",
                "unrecognized binding 'NotAKey' for control 'jump'",
            ),
            (
                "[keybinds]\njump = 42\n",
                "invalid binding for control 'jump'",
            ),
        ] {
            fs::write(dir.file(), written).expect("write the broken config");
            let message = panic_message(&dir.file(), || {
                load_keybinds(Some(&dir.file()));
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(message.contains(needle), "{message}");
            assert!(message.contains("delete the file"), "{message}");
        }

        // A broken override config names the override path.
        let selected =
            select_config_file(false, Some(dir.0.clone())).expect("override selects a file");
        fs::write(&selected, "[keybinds]\njump = \"NotAKey\"\n")
            .expect("write the broken override config");
        let message = panic_message(&selected, || {
            load_keybinds(Some(&selected));
        });
        assert!(
            message.contains(&selected.display().to_string()),
            "{message}"
        );
        assert!(
            message.contains("unrecognized binding 'NotAKey' for control 'jump'"),
            "{message}"
        );
        assert!(message.contains("delete the file"), "{message}");
    }

    #[test]
    fn config_directory_selection_prefers_smoke_isolation_over_override() {
        let dir = TestDirectory::new();
        assert_eq!(
            select_config_file(false, Some(dir.0.clone())),
            Some(dir.file())
        );
        let smoke = select_config_file(true, Some(dir.0.clone())).expect("smoke selects a file");
        assert!(smoke.ends_with(CONFIG_FILE_NAME));
        assert!(
            !smoke.starts_with(&dir.0),
            "smoke runs must not write into the override: {}",
            smoke.display()
        );
        assert_ne!(
            select_config_file(true, None),
            select_config_file(true, None),
            "parallel smoke runs must not share a file"
        );
    }
}

//! General configuration file shared by game settings.
//!
//! The file is TOML so players can edit it by hand.
//! Keybinds and top-level settings share the same document.
//! A missing file is a first run, not an error: loading falls back
//! to defaults, and saving recreates the file.
//! A malformed file stops the game at startup with a panic naming
//! the file, the specific problem, and the delete-to-reset remedy.

use crate::{
    controls::{Binding, Control, KeybindSlot, Keybinds},
    paths::unique_suffix,
};
use az::CheckedAs;
use bevy::prelude::*;
use serde::{Deserialize, Deserializer, de, de::value::StringDeserializer};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use strum::VariantArray;

pub const CONFIG_FILE_NAME: &str = "config.toml";
const KEYBINDS_TABLE: &str = "keybinds";
const MASTER_VOLUME: &str = "master_volume";
pub(crate) const DEFAULT_MASTER_VOLUME: f32 = 1.0;
const MUSIC_VOLUME: &str = "music_volume";
pub(crate) const DEFAULT_MUSIC_VOLUME: f32 = 1.0;
const EFFECTS_VOLUME: &str = "effects_volume";
pub(crate) const DEFAULT_EFFECTS_VOLUME: f32 = 1.0;
const MOUSE_SENSITIVITY: &str = "mouse_sensitivity";
pub const DEFAULT_MOUSE_SENSITIVITY: f32 = 1.0;
pub const MIN_MOUSE_SENSITIVITY: f32 = 0.1;
pub const MAX_MOUSE_SENSITIVITY: f32 = 3.0;
pub const MOUSE_SENSITIVITY_STEP: f32 = 0.05;
const VSYNC: &str = "vsync";
const DEFAULT_VSYNC: bool = true;
const WINDOW_SIZE: &str = "window_size";
const ANTI_ALIASING: &str = "anti_aliasing";
const AUTO_TRACK_NEW_QUESTS: &str = "auto_track_new_quests";
pub(crate) const DEFAULT_AUTO_TRACK_NEW_QUESTS: bool = true;
const TUTORIALS: &str = "tutorials";
pub(crate) const DEFAULT_TUTORIALS: bool = true;
const SSAO: &str = "ssao";
const BLOOM: &str = "bloom";
const DIRECTIONAL_SHADOWS: &str = "directional_shadows";

/// Player-selected directional shadow quality persisted in `config.toml`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum DirectionalShadowQuality {
    Off,
    Low,
    #[default]
    High,
}

impl DirectionalShadowQuality {
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
        }
    }

    pub fn from_config_value(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "low" => Some(Self::Low),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::High => "High",
        }
    }

    /// Next selectable quality in the Settings cycle.
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Low,
            Self::Low => Self::High,
            Self::High => Self::Off,
        }
    }
}

/// Player-selected bloom quality persisted in `config.toml`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum BloomQuality {
    Off,
    Low,
    #[default]
    High,
}

impl BloomQuality {
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::High => "High",
        }
    }

    /// Next selectable quality in the Settings cycle.
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Low,
            Self::Low => Self::High,
            Self::High => Self::Off,
        }
    }
}

/// Player-selected size of the window in windowed mode, persisted in `config.toml`.
/// Declared from smallest to largest.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Hash, VariantArray)]
pub enum WindowSize {
    #[serde(rename = "1280x720")]
    W1280H720,
    #[default]
    #[serde(rename = "1280x800")]
    W1280H800,
    #[serde(rename = "1600x900")]
    W1600H900,
    #[serde(rename = "1920x1080")]
    W1920H1080,
    #[serde(rename = "2560x1440")]
    W2560H1440,
}

impl WindowSize {
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::W1280H720 => "1280x720",
            Self::W1280H800 => "1280x800",
            Self::W1600H900 => "1600x900",
            Self::W1920H1080 => "1920x1080",
            Self::W2560H1440 => "2560x1440",
        }
    }

    /// The window's client area in logical pixels.
    pub const fn size(self) -> UVec2 {
        match self {
            Self::W1280H720 => UVec2::new(1280, 720),
            Self::W1280H800 => UVec2::new(1280, 800),
            Self::W1600H900 => UVec2::new(1600, 900),
            Self::W1920H1080 => UVec2::new(1920, 1080),
            Self::W2560H1440 => UVec2::new(2560, 1440),
        }
    }
}

/// Player-selected anti-aliasing preference persisted in `config.toml`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AntiAliasing {
    Off,
    #[default]
    #[serde(rename = "msaa_4x")]
    Msaa4,
    Smaa,
    Taa,
}

impl AntiAliasing {
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Msaa4 => "msaa_4x",
            Self::Smaa => "smaa",
            Self::Taa => "taa",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Msaa4 => "MSAA 4×",
            Self::Smaa => "SMAA",
            Self::Taa => "TAA",
        }
    }

    /// Next selectable mode in the Settings cycle.
    /// When `allow_msaa` is false (SSAO is active), MSAA 4× is skipped.
    pub const fn next(self, allow_msaa: bool) -> Self {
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
pub struct ConfigFile(pub Option<PathBuf>);

/// All player preferences decoded from one `config.toml` document.
///
/// This value contains only configuration data; it has no Bevy lifecycle or
/// presentation state.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct UserConfig {
    #[serde(deserialize_with = "deserialize_keybinds")]
    pub keybinds: Keybinds,
    #[serde(deserialize_with = "deserialize_master_volume")]
    pub master_volume: f32,
    #[serde(deserialize_with = "deserialize_music_volume")]
    pub music_volume: f32,
    #[serde(deserialize_with = "deserialize_effects_volume")]
    pub effects_volume: f32,
    #[serde(deserialize_with = "deserialize_mouse_sensitivity")]
    pub mouse_sensitivity: f32,
    #[serde(deserialize_with = "deserialize_vsync")]
    pub vsync: bool,
    #[serde(deserialize_with = "deserialize_window_size")]
    pub window_size: WindowSize,
    #[serde(deserialize_with = "deserialize_anti_aliasing")]
    pub anti_aliasing: AntiAliasing,
    #[serde(deserialize_with = "deserialize_auto_track_new_quests")]
    pub auto_track_new_quests: bool,
    #[serde(deserialize_with = "deserialize_tutorials")]
    pub tutorials: bool,
    #[serde(deserialize_with = "deserialize_ssao")]
    pub ssao: bool,
    #[serde(deserialize_with = "deserialize_bloom")]
    pub bloom: BloomQuality,
    #[serde(deserialize_with = "deserialize_directional_shadows")]
    pub directional_shadows: DirectionalShadowQuality,
}

fn deserialize_keybinds<'de, D>(deserializer: D) -> Result<Keybinds, D::Error>
where
    D: Deserializer<'de>,
{
    let table = toml::Table::deserialize(deserializer).map_err(|_| {
        <D::Error as de::Error>::custom(format!("[{KEYBINDS_TABLE}] must be a table"))
    })?;
    parse_keybinds(&table).map_err(<D::Error as de::Error>::custom)
}

fn deserialize_string_enum<'de, D, T>(deserializer: D, field: &str) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let raw = String::deserialize(deserializer)
        .map_err(|_| <D::Error as de::Error>::custom(format!("{field} must be a string")))?;
    T::deserialize(StringDeserializer::<D::Error>::new(raw))
        .map_err(|error| <D::Error as de::Error>::custom(format!("invalid {field}: {error}")))
}

fn deserialize_window_size<'de, D>(deserializer: D) -> Result<WindowSize, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_string_enum(deserializer, WINDOW_SIZE)
}

fn deserialize_anti_aliasing<'de, D>(deserializer: D) -> Result<AntiAliasing, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_string_enum(deserializer, ANTI_ALIASING)
}

fn deserialize_bloom<'de, D>(deserializer: D) -> Result<BloomQuality, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_string_enum(deserializer, BLOOM)
}

fn deserialize_directional_shadows<'de, D>(
    deserializer: D,
) -> Result<DirectionalShadowQuality, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_string_enum(deserializer, DIRECTIONAL_SHADOWS)
}

fn deserialize_boolean<'de, D>(deserializer: D, field: &str) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    bool::deserialize(deserializer)
        .map_err(|_| <D::Error as de::Error>::custom(format!("{field} must be a boolean")))
}

fn deserialize_vsync<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_boolean(deserializer, VSYNC)
}

fn deserialize_auto_track_new_quests<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_boolean(deserializer, AUTO_TRACK_NEW_QUESTS)
}

fn deserialize_tutorials<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_boolean(deserializer, TUTORIALS)
}

fn deserialize_ssao<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_boolean(deserializer, SSAO)
}

struct BoundedNumberVisitor {
    field: &'static str,
    min: f32,
    max: f32,
}

impl BoundedNumberVisitor {
    fn clamp(self, number: f64) -> f32 {
        number
            .clamp(f64::from(self.min), f64::from(self.max))
            .checked_as::<f32>()
            .expect("clamped setting fits in f32")
    }
}

impl<'de> de::Visitor<'de> for BoundedNumberVisitor {
    type Value = f32;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} must be a number", self.field)
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(self.clamp(value.checked_as::<f64>().expect("TOML integers fit in f64")))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(self.clamp(value.checked_as::<f64>().expect("TOML integers fit in f64")))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        if value.is_nan() {
            return Err(E::custom(format!(
                "{} must be a number (NaN is not allowed)",
                self.field
            )));
        }
        Ok(self.clamp(value))
    }
}

fn deserialize_bounded_number<'de, D>(
    deserializer: D,
    field: &'static str,
    min: f32,
    max: f32,
) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_any(BoundedNumberVisitor { field, min, max })
}

fn deserialize_master_volume<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_volume(deserializer, MASTER_VOLUME)
}

fn deserialize_music_volume<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_volume(deserializer, MUSIC_VOLUME)
}

fn deserialize_effects_volume<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_volume(deserializer, EFFECTS_VOLUME)
}

fn deserialize_volume<'de, D>(deserializer: D, field: &'static str) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded_number(deserializer, field, 0.0, 1.0)
}

fn deserialize_mouse_sensitivity<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded_number(
        deserializer,
        MOUSE_SENSITIVITY,
        MIN_MOUSE_SENSITIVITY,
        MAX_MOUSE_SENSITIVITY,
    )
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            keybinds: Keybinds::default(),
            master_volume: DEFAULT_MASTER_VOLUME,
            music_volume: DEFAULT_MUSIC_VOLUME,
            effects_volume: DEFAULT_EFFECTS_VOLUME,
            mouse_sensitivity: DEFAULT_MOUSE_SENSITIVITY,
            vsync: DEFAULT_VSYNC,
            window_size: WindowSize::default(),
            anti_aliasing: AntiAliasing::default(),
            auto_track_new_quests: DEFAULT_AUTO_TRACK_NEW_QUESTS,
            tutorials: DEFAULT_TUTORIALS,
            ssao: crate::camera::DEFAULT_SSAO_ENABLED,
            bloom: BloomQuality::default(),
            directional_shadows: DirectionalShadowQuality::default(),
        }
    }
}

impl ConfigFile {
    /// Decode the complete config document once, using defaults when no file
    /// is configured or the selected file has not been created yet.
    pub fn load(&self) -> UserConfig {
        let Some(path) = self.0.as_deref() else {
            return UserConfig::default();
        };
        read_document(path)
            .and_then(|document| {
                document
                    .try_into::<UserConfig>()
                    .map_err(|error| format!("TOML decode error: {error}"))
            })
            .unwrap_or_else(|problem| broken_config(path, problem))
    }

    pub fn save(&self, bindings: &Keybinds) {
        save_keybinds(self.0.as_deref(), bindings);
    }

    pub fn save_master_volume(&self, volume: f32) {
        save_value(
            self.0.as_deref(),
            MASTER_VOLUME,
            toml::Value::Float(f64::from(volume)),
        );
    }

    pub fn save_music_volume(&self, volume: f32) {
        save_value(
            self.0.as_deref(),
            MUSIC_VOLUME,
            toml::Value::Float(f64::from(volume)),
        );
    }

    pub fn save_effects_volume(&self, volume: f32) {
        save_value(
            self.0.as_deref(),
            EFFECTS_VOLUME,
            toml::Value::Float(f64::from(volume)),
        );
    }

    pub fn save_mouse_sensitivity(&self, multiplier: f32) {
        save_value(
            self.0.as_deref(),
            MOUSE_SENSITIVITY,
            toml::Value::Float(f64::from(multiplier)),
        );
    }

    pub fn save_vsync(&self, enabled: bool) {
        save_value(self.0.as_deref(), VSYNC, toml::Value::Boolean(enabled));
    }

    pub fn save_window_size(&self, size: WindowSize) {
        save_value(
            self.0.as_deref(),
            WINDOW_SIZE,
            toml::Value::String(size.config_value().to_owned()),
        );
    }

    pub fn save_anti_aliasing(&self, mode: AntiAliasing) {
        save_value(
            self.0.as_deref(),
            ANTI_ALIASING,
            toml::Value::String(mode.config_value().to_owned()),
        );
    }

    pub fn save_auto_track_new_quests(&self, enabled: bool) {
        save_value(
            self.0.as_deref(),
            AUTO_TRACK_NEW_QUESTS,
            toml::Value::Boolean(enabled),
        );
    }

    pub fn save_tutorials(&self, enabled: bool) {
        save_value(self.0.as_deref(), TUTORIALS, toml::Value::Boolean(enabled));
    }

    pub fn save_ssao(&self, enabled: bool) {
        save_value(self.0.as_deref(), SSAO, toml::Value::Boolean(enabled));
    }

    pub fn save_bloom(&self, quality: BloomQuality) {
        save_value(
            self.0.as_deref(),
            BLOOM,
            toml::Value::String(quality.config_value().to_owned()),
        );
    }

    pub fn save_directional_shadows(&self, quality: DirectionalShadowQuality) {
        save_value(
            self.0.as_deref(),
            DIRECTIONAL_SHADOWS,
            toml::Value::String(quality.config_value().to_owned()),
        );
    }
}

fn read_document(path: &Path) -> Result<toml::Table, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(toml::Table::new());
        }
        Err(error) => return Err(format!("could not read the file: {error}")),
    };
    text.parse()
        .map_err(|error| format!("TOML parse error: {error}"))
}

pub(crate) fn config_path() -> Option<PathBuf> {
    crate::paths::user_directory("XDG_CONFIG_HOME", ".config")
        .map(|directory| directory.join(CONFIG_FILE_NAME))
}

/// Pick the config file for this run: a unique temporary file for smoke
/// runs, the override directory when one is given, else the normal path.
/// Smoke runs stay isolated from the player's real configuration.
pub fn select_config_file(smoke: bool, override_directory: Option<PathBuf>) -> Option<PathBuf> {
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

fn broken_config(path: &Path, problem: impl std::fmt::Display) -> ! {
    panic!(
        "Broken config {}: {problem}. Fix the entry, or delete the file to reset to defaults.",
        path.display()
    )
}

/// Decode bindings from the `[keybinds]` subtable.
/// Missing controls normally keep their defaults.
fn parse_keybinds(table: &toml::Table) -> Result<Keybinds, String> {
    let mut bindings = Keybinds::default();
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
        Control::Lantern,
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

/// Replace the complete bindings table while preserving other current values.
pub(crate) fn save_keybinds(path: Option<&Path>, bindings: &Keybinds) {
    save_value(
        path,
        KEYBINDS_TABLE,
        toml::Value::Table(keybinds_table(bindings)),
    );
}

/// Replace one top-level setting in the latest on-disk document.
/// Does nothing when configuration is unavailable.
/// A read or parse failure leaves the file untouched and is reported to the
/// player; successful edits use the same atomic replacement as startup writes.
fn save_value(path: Option<&Path>, key: &str, value: toml::Value) {
    let Some(path) = path else {
        return;
    };
    let result = read_document(path).and_then(|mut document| {
        document.insert(key.to_owned(), value);
        write_document(path, document).map_err(|error| format!("could not write the file: {error}"))
    });
    if let Err(error) = result {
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

    fn load_config(path: Option<&Path>) -> UserConfig {
        ConfigFile(path.map(Path::to_path_buf)).load()
    }

    fn load_text(path: &Path, text: &str) -> UserConfig {
        fs::write(path, text).expect("write config document");
        ConfigFile(Some(path.to_path_buf())).load()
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
            load_config(Some(&dir.file())),
            UserConfig::default(),
            "a first run without a file must load defaults"
        );
        assert!(
            !dir.file().exists(),
            "loading defaults must not create a file"
        );
        assert_eq!(load_config(None), UserConfig::default());
    }

    #[test]
    fn one_document_loads_preferences_together_and_preserves_old_shortcut_precedence() {
        let dir = TestDirectory::new();
        fs::write(
            dir.file(),
            "master_volume = 1.4\nanti_aliasing = 'taa'\n[keybinds]\nmenu_up = 'KeyE'\njump = 'KeyJ'\n",
        )
        .expect("write a mixed config document");

        let config = load_config(Some(&dir.file()));
        assert_eq!(
            config.keybinds.get(Control::Jump),
            Some(Binding::Key(KeyCode::KeyJ))
        );
        assert_eq!(
            config.keybinds.get(Control::MenuUp),
            Some(Binding::Key(KeyCode::KeyE))
        );
        assert_eq!(config.keybinds.get(Control::MenuAction), None);
        assert_eq!(
            config.keybinds.get_secondary(Control::MenuAction),
            Some(Binding::Key(KeyCode::Enter))
        );
        assert_eq!(config.master_volume, 1.0);
        assert_eq!(config.anti_aliasing, AntiAliasing::Taa);
        assert_eq!(config.music_volume, DEFAULT_MUSIC_VOLUME);
        assert_eq!(config.effects_volume, DEFAULT_EFFECTS_VOLUME);
        assert_eq!(config.mouse_sensitivity, DEFAULT_MOUSE_SENSITIVITY);
        assert_eq!(config.vsync, DEFAULT_VSYNC);
        assert_eq!(config.auto_track_new_quests, DEFAULT_AUTO_TRACK_NEW_QUESTS);
        assert_eq!(config.tutorials, DEFAULT_TUTORIALS);
        assert_eq!(config.ssao, crate::camera::DEFAULT_SSAO_ENABLED);
        assert_eq!(config.bloom, BloomQuality::default());
        assert_eq!(
            config.directional_shadows,
            DirectionalShadowQuality::default()
        );
    }

    #[test]
    fn menu_action_defaults_independently_and_respects_older_menu_bindings() {
        let dir = TestDirectory::new();
        let defaults = Keybinds::default();
        for control in [Control::Interact, Control::MenuAction] {
            assert_eq!(defaults.get(control), Some(Binding::Key(KeyCode::KeyE)));
        }
        assert_eq!(
            defaults.get_secondary(Control::MenuAction),
            Some(Binding::Key(KeyCode::Enter))
        );
        assert_eq!(defaults.get_secondary(Control::Interact), None);
        let bindings = load_text(&dir.file(), "[keybinds]\ninteract = 'MouseMiddle'").keybinds;
        assert_eq!(
            bindings.get(Control::MenuAction),
            defaults.get(Control::MenuAction)
        );
        let bindings = load_text(&dir.file(), "[keybinds]\nmenu_up = 'KeyE'").keybinds;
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
        let bindings = load_text(
            &dir.file(),
            "[keybinds]\nmenu_up = 'KeyE'\nmenu_action = 'KeyF'",
        )
        .keybinds;
        assert_eq!(
            bindings.get(Control::MenuAction),
            Some(Binding::Key(KeyCode::KeyF))
        );

        // A stored Menu Action without a secondary does not gain Enter.
        let bindings = load_text(&dir.file(), "[keybinds]\nmenu_action = 'KeyF'").keybinds;
        assert_eq!(
            bindings.get(Control::MenuAction),
            Some(Binding::Key(KeyCode::KeyF))
        );
        assert_eq!(bindings.get_secondary(Control::MenuAction), None);

        // The Enter secondary yields to an existing Enter binding.
        let bindings = load_text(&dir.file(), "[keybinds]\ninventory = 'Enter'").keybinds;
        assert_eq!(
            bindings.get(Control::MenuAction),
            Some(Binding::Key(KeyCode::KeyE))
        );
        assert_eq!(bindings.get_secondary(Control::MenuAction), None);

        // The Use Consumable default yields to a gameplay F, but not a menu F.
        let bindings = load_text(&dir.file(), "[keybinds]\nforward = 'KeyF'").keybinds;
        assert_eq!(
            bindings.get(Control::Forward),
            Some(Binding::Key(KeyCode::KeyF))
        );
        assert_eq!(bindings.get(Control::UseConsumable), None);
        let bindings = load_text(&dir.file(), "[keybinds]\nmenu_up = 'KeyF'").keybinds;
        assert_eq!(
            bindings.get(Control::UseConsumable),
            Some(Binding::Key(KeyCode::KeyF)),
            "a menu-context F does not conflict with the gameplay default"
        );

        // The Lantern default yields to an existing gameplay T, but not a menu T.
        let bindings = load_text(&dir.file(), "[keybinds]\nforward = 'KeyT'").keybinds;
        assert_eq!(
            bindings.get(Control::Forward),
            Some(Binding::Key(KeyCode::KeyT))
        );
        assert_eq!(bindings.get(Control::Lantern), None);
        let bindings = load_text(&dir.file(), "[keybinds]\nmenu_up = 'KeyT'").keybinds;
        assert_eq!(
            bindings.get(Control::Lantern),
            Some(Binding::Key(KeyCode::KeyT)),
            "a menu-context T does not conflict with the gameplay default"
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
        let loaded = load_config(Some(&dir.file())).keybinds;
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
        assert_eq!(load_config(Some(&dir.file())).keybinds, loaded);
    }

    #[allow(
        clippy::unnecessary_operation,
        reason = "field access triggers parsing panic in tests"
    )]
    #[test]
    fn volume_and_bool_settings_load_defaults_clamp_and_reject_bad_values() {
        let dir = TestDirectory::new();
        assert_eq!(
            load_config(Some(&dir.file())).master_volume,
            DEFAULT_MASTER_VOLUME
        );
        assert_eq!(
            load_config(Some(&dir.file())).music_volume,
            DEFAULT_MUSIC_VOLUME
        );
        assert_eq!(
            load_config(Some(&dir.file())).effects_volume,
            DEFAULT_EFFECTS_VOLUME
        );
        assert_eq!(load_config(None).music_volume, DEFAULT_MUSIC_VOLUME);
        assert_eq!(load_config(None).effects_volume, DEFAULT_EFFECTS_VOLUME);
        assert_eq!(load_config(Some(&dir.file())).vsync, DEFAULT_VSYNC);
        assert_eq!(
            load_config(Some(&dir.file())).auto_track_new_quests,
            DEFAULT_AUTO_TRACK_NEW_QUESTS
        );
        assert_eq!(load_config(Some(&dir.file())).tutorials, DEFAULT_TUTORIALS);
        assert_eq!(load_config(None).tutorials, DEFAULT_TUTORIALS);
        assert_eq!(
            load_config(Some(&dir.file())).ssao,
            crate::camera::DEFAULT_SSAO_ENABLED
        );
        assert_eq!(load_config(None).ssao, crate::camera::DEFAULT_SSAO_ENABLED);

        fs::write(dir.file(), "master_volume = 1.4\n").expect("write out-of-range value");
        assert_eq!(load_config(Some(&dir.file())).master_volume, 1.0);
        category_volume_cases(&dir);
        assert_eq!(
            load_config(Some(&dir.file())).tutorials,
            DEFAULT_TUTORIALS,
            "an existing config missing tutorials keeps the default"
        );
        fs::write(dir.file(), "vsync = false\n").expect("write vsync off");
        assert!(!load_config(Some(&dir.file())).vsync);
        fs::write(dir.file(), "vsync = true\n").expect("write vsync on");
        assert!(load_config(Some(&dir.file())).vsync);
        fs::write(dir.file(), "auto_track_new_quests = false\n").expect("write auto-track off");
        assert!(!load_config(Some(&dir.file())).auto_track_new_quests);
        fs::write(dir.file(), "auto_track_new_quests = true\n").expect("write auto-track on");
        assert!(load_config(Some(&dir.file())).auto_track_new_quests);
        fs::write(dir.file(), "tutorials = false\n").expect("write tutorials off");
        assert!(!load_config(Some(&dir.file())).tutorials);
        fs::write(dir.file(), "tutorials = true\n").expect("write tutorials on");
        assert!(load_config(Some(&dir.file())).tutorials);
        fs::write(dir.file(), "vsync = false\n").expect("write config without ssao");
        assert_eq!(
            load_config(Some(&dir.file())).ssao,
            crate::camera::DEFAULT_SSAO_ENABLED,
            "an existing config missing ssao keeps the renderer default"
        );
        fs::write(dir.file(), "ssao = false\n").expect("write ssao off");
        assert!(!load_config(Some(&dir.file())).ssao);
        fs::write(dir.file(), "ssao = true\n").expect("write ssao on");
        assert!(load_config(Some(&dir.file())).ssao);

        fs::write(dir.file(), "master_volume = \"loud\"\n").expect("write invalid value");
        let message = panic_message(&dir.file(), || {
            load_config(Some(&dir.file())).master_volume;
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
                load_config(Some(&dir.file())).vsync;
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
                load_config(Some(&dir.file())).auto_track_new_quests;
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
                load_config(Some(&dir.file())).tutorials;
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
                load_config(Some(&dir.file())).ssao;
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
        let cases: [(&str, fn(&UserConfig) -> f32, f32, &str); 6] = [
            (
                "music_volume = 1.4\n",
                |config| config.music_volume,
                1.0,
                "music above range clamps to full",
            ),
            (
                "music_volume = -0.5\n",
                |config| config.music_volume,
                0.0,
                "music below range clamps to mute",
            ),
            (
                "music_volume = 0\n",
                |config| config.music_volume,
                0.0,
                "an integer music level loads as a number",
            ),
            (
                "effects_volume = 2\n",
                |config| config.effects_volume,
                1.0,
                "effects above range clamps to full",
            ),
            (
                "effects_volume = -1.25\n",
                |config| config.effects_volume,
                0.0,
                "effects below range clamps to mute",
            ),
            (
                "effects_volume = 0.25\nmusic_volume = 0.75\n",
                |config| config.effects_volume,
                0.25,
                "effects loads independently of music",
            ),
        ];
        for (written, load, expected, label) in cases {
            fs::write(dir.file(), written).expect("write volume value");
            assert_eq!(load(&load_config(Some(&dir.file()))), expected, "{label}");
        }
        fs::write(
            dir.file(),
            "master_volume = 0.5\nmusic_volume = 0.75\neffects_volume = 0.25\n",
        )
        .expect("write all three levels");
        assert_eq!(load_config(Some(&dir.file())).master_volume, 0.5);
        assert_eq!(load_config(Some(&dir.file())).music_volume, 0.75);
        assert_eq!(load_config(Some(&dir.file())).effects_volume, 0.25);
    }

    /// Non-numeric Music and Effects levels are broken configs, like Master.
    fn category_volume_rejects(dir: &TestDirectory) {
        let cases: [(&str, fn(&UserConfig) -> f32, &str); 4] = [
            (
                "music_volume = \"loud\"\n",
                |config| config.music_volume,
                "music_volume",
            ),
            (
                "music_volume = true\n",
                |config| config.music_volume,
                "music_volume",
            ),
            (
                "effects_volume = \"loud\"\n",
                |config| config.effects_volume,
                "effects_volume",
            ),
            (
                "effects_volume = true\n",
                |config| config.effects_volume,
                "effects_volume",
            ),
        ];
        for (written, load, key) in cases {
            fs::write(dir.file(), written).expect("write invalid volume value");
            let message = panic_message(&dir.file(), || {
                load(&load_config(Some(&dir.file())));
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

    #[allow(
        clippy::unnecessary_operation,
        reason = "field access triggers parsing panic in tests"
    )]
    #[test]
    fn mouse_sensitivity_loads_defaults_clamps_and_rejects_bad_values() {
        let dir = TestDirectory::new();
        for path in [None, Some(dir.file())] {
            assert_eq!(
                load_config(path.as_deref()).mouse_sensitivity,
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
                load_config(Some(&dir.file())).mouse_sensitivity,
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
                load_config(Some(&dir.file())).mouse_sensitivity;
            });
            assert!(
                message.contains("mouse_sensitivity must be a number"),
                "{message}"
            );
            assert!(message.contains("delete the file"), "{message}");
        }
    }

    #[test]
    fn render_settings_load_defaults_round_trip_and_reject_bad_values() {
        fn check<T>(
            default: T,
            values: &[T],
            get: fn(&UserConfig) -> T,
            save: fn(&ConfigFile, T),
            config_value: fn(T) -> &'static str,
            key: &str,
            unknown: &str,
            bad_number_line: &str,
        ) where
            T: Copy + Eq + std::fmt::Debug,
        {
            let dir = TestDirectory::new();
            assert_eq!(get(&load_config(Some(&dir.file()))), default);
            assert_eq!(get(&load_config(None)), default);

            fs::write(dir.file(), "vsync = false\n[other]\nfuture = true\n")
                .expect("write config without the setting");
            assert_eq!(
                get(&load_config(Some(&dir.file()))),
                default,
                "an existing config missing {key} keeps the default"
            );

            let config = ConfigFile(Some(dir.file()));
            for value in values {
                save(&config, *value);
                assert_eq!(get(&load_config(Some(&dir.file()))), *value);
                let text = fs::read_to_string(dir.file()).expect("read saved config");
                assert!(
                    text.contains(&format!("{key} = \"{}\"", config_value(*value))),
                    "{text}"
                );
                assert!(text.contains("vsync = false"), "{text}");
                assert!(text.contains("[other]"), "other sections survive: {text}");
                assert!(text.contains("future = true"), "{text}");
            }

            for (written, expected_problems) in [
                (
                    format!("{key} = \"{unknown}\"\n"),
                    vec![key.to_owned(), unknown.to_owned()],
                ),
                (
                    format!("{key} = \"\"\n"),
                    vec![key.to_owned(), "unknown variant".to_owned()],
                ),
                (
                    bad_number_line.to_owned(),
                    vec![key.to_owned(), "must be a string".to_owned()],
                ),
                (
                    format!("{key} = true\n"),
                    vec![key.to_owned(), "must be a string".to_owned()],
                ),
                (
                    format!("{key} = {{ arbitrary = true }}\n"),
                    vec![key.to_owned(), "must be a string".to_owned()],
                ),
            ] {
                fs::write(dir.file(), written).expect("write broken setting value");
                let message = panic_message(&dir.file(), || {
                    get(&load_config(Some(&dir.file())));
                });
                assert!(
                    message.contains(&dir.file().display().to_string()),
                    "{message}"
                );
                for expected_problem in expected_problems {
                    assert!(message.contains(&expected_problem), "{message}");
                }
                assert!(message.contains("delete the file"), "{message}");
            }
        }

        check(
            AntiAliasing::default(),
            &[
                AntiAliasing::Off,
                AntiAliasing::Msaa4,
                AntiAliasing::Smaa,
                AntiAliasing::Taa,
            ],
            |config| config.anti_aliasing,
            ConfigFile::save_anti_aliasing,
            AntiAliasing::config_value,
            "anti_aliasing",
            "fxaa",
            "anti_aliasing = 4\n",
        );
        check(
            BloomQuality::default(),
            &[BloomQuality::Off, BloomQuality::Low, BloomQuality::High],
            |config| config.bloom,
            ConfigFile::save_bloom,
            BloomQuality::config_value,
            "bloom",
            "medium",
            "bloom = 256\n",
        );
        check(
            DirectionalShadowQuality::default(),
            &[
                DirectionalShadowQuality::Off,
                DirectionalShadowQuality::Low,
                DirectionalShadowQuality::High,
            ],
            |config| config.directional_shadows,
            ConfigFile::save_directional_shadows,
            DirectionalShadowQuality::config_value,
            "directional_shadows",
            "medium",
            "directional_shadows = 90\n",
        );
        check(
            WindowSize::default(),
            WindowSize::VARIANTS,
            |config| config.window_size,
            ConfigFile::save_window_size,
            WindowSize::config_value,
            "window_size",
            "800x600",
            "window_size = 1280\n",
        );
    }

    #[test]
    fn saving_bool_settings_preserves_unknown_sections() {
        let cases: [(&str, fn(&UserConfig) -> bool, fn(&ConfigFile, bool)); 2] = [
            (
                "tutorials",
                |config| config.tutorials,
                ConfigFile::save_tutorials,
            ),
            (
                "auto_track_new_quests",
                |config| config.auto_track_new_quests,
                ConfigFile::save_auto_track_new_quests,
            ),
        ];
        for (key, load, save) in cases {
            let dir = TestDirectory::new();
            fs::write(
                dir.file(),
                format!("{key} = false\n[other]\nfuture = true\n"),
            )
            .expect("write the hand-edited config");
            assert!(!load(&load_config(Some(&dir.file()))));
            let config = ConfigFile(Some(dir.file()));
            save(&config, true);
            assert!(load(&load_config(Some(&dir.file()))));
            let text = fs::read_to_string(dir.file()).expect("read saved config");
            assert!(text.contains(&format!("{key} = true")), "{text}");
            assert!(text.contains("[other]"), "other sections survive: {text}");
            assert!(text.contains("future = true"), "{text}");
        }
    }

    #[test]
    fn saving_settings_preserves_each_other() {
        let dir = TestDirectory::new();
        let config = ConfigFile(Some(dir.file()));
        config.save_master_volume(0.4);
        let mut bindings = Keybinds::default();
        bindings.apply_config(Control::Jump, Some(Binding::Key(KeyCode::KeyJ)), None);
        config.save(&bindings);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.4);
        config.save_vsync(false);
        assert!(!load_config(config.0.as_deref()).vsync);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.4);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        config.save_master_volume(0.6);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.6);
        assert!(!load_config(config.0.as_deref()).vsync);
        config.save(&bindings);
        assert!(!load_config(config.0.as_deref()).vsync);
        config.save_vsync(true);
        assert!(load_config(config.0.as_deref()).vsync);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.6);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        config.save_auto_track_new_quests(false);
        assert!(!load_config(config.0.as_deref()).auto_track_new_quests);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.6);
        assert!(load_config(config.0.as_deref()).vsync);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        config.save_master_volume(0.2);
        config.save(&bindings);
        config.save_vsync(false);
        assert!(!load_config(config.0.as_deref()).auto_track_new_quests);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.2);
        assert!(!load_config(config.0.as_deref()).vsync);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        config.save_auto_track_new_quests(true);
        assert!(load_config(config.0.as_deref()).auto_track_new_quests);
        config.save_tutorials(false);
        assert!(!load_config(config.0.as_deref()).tutorials);
        assert!(load_config(config.0.as_deref()).auto_track_new_quests);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.2);
        assert!(!load_config(config.0.as_deref()).vsync);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        config.save_auto_track_new_quests(false);
        assert!(!load_config(config.0.as_deref()).tutorials);
        config.save_tutorials(true);
        assert!(load_config(config.0.as_deref()).tutorials);
        assert!(!load_config(config.0.as_deref()).auto_track_new_quests);
        config.save_anti_aliasing(AntiAliasing::Taa);
        assert_eq!(
            load_config(config.0.as_deref()).anti_aliasing,
            AntiAliasing::Taa
        );
        assert!(load_config(config.0.as_deref()).tutorials);
        assert!(!load_config(config.0.as_deref()).auto_track_new_quests);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.2);
        assert!(!load_config(config.0.as_deref()).vsync);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        config.save_vsync(true);
        assert_eq!(
            load_config(config.0.as_deref()).anti_aliasing,
            AntiAliasing::Taa
        );
        config.save_ssao(false);
        assert!(!load_config(config.0.as_deref()).ssao);
        assert_eq!(
            load_config(config.0.as_deref()).anti_aliasing,
            AntiAliasing::Taa
        );
        assert!(load_config(config.0.as_deref()).tutorials);
        assert!(!load_config(config.0.as_deref()).auto_track_new_quests);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.2);
        assert!(load_config(config.0.as_deref()).vsync);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        config.save_ssao(true);
        assert!(load_config(config.0.as_deref()).ssao);
        assert_eq!(
            load_config(config.0.as_deref()).anti_aliasing,
            AntiAliasing::Taa
        );
        config.save_vsync(false);
        assert!(load_config(config.0.as_deref()).ssao);
        config.save_bloom(BloomQuality::Low);
        assert_eq!(load_config(config.0.as_deref()).bloom, BloomQuality::Low);
        assert!(!load_config(config.0.as_deref()).vsync);
        assert_eq!(
            load_config(config.0.as_deref()).anti_aliasing,
            AntiAliasing::Taa
        );
        config.save_vsync(true);
        assert!(load_config(config.0.as_deref()).vsync);
        assert_eq!(
            load_config(config.0.as_deref()).bloom,
            BloomQuality::Low,
            "changing another setting preserves the bloom choice"
        );
        config.save_directional_shadows(DirectionalShadowQuality::Low);
        assert_eq!(
            load_config(config.0.as_deref()).directional_shadows,
            DirectionalShadowQuality::Low
        );
        assert_eq!(
            load_config(config.0.as_deref()).bloom,
            BloomQuality::Low,
            "changing directional shadows preserves the bloom choice"
        );
        config.save_vsync(false);
        assert!(!load_config(config.0.as_deref()).vsync);
        assert_eq!(
            load_config(config.0.as_deref()).directional_shadows,
            DirectionalShadowQuality::Low,
            "changing another setting preserves the directional shadows choice"
        );
        config.save_music_volume(0.3);
        assert_eq!(load_config(config.0.as_deref()).music_volume, 0.3);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.2);
        assert_eq!(
            load_config(config.0.as_deref()).effects_volume,
            DEFAULT_EFFECTS_VOLUME
        );
        config.save_effects_volume(0.8);
        assert_eq!(load_config(config.0.as_deref()).effects_volume, 0.8);
        assert_eq!(load_config(config.0.as_deref()).music_volume, 0.3);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.2);
        config.save_vsync(false);
        assert!(!load_config(config.0.as_deref()).vsync);
        assert_eq!(load_config(config.0.as_deref()).music_volume, 0.3);
        assert_eq!(load_config(config.0.as_deref()).effects_volume, 0.8);
        config.save(&bindings);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
        assert_eq!(load_config(config.0.as_deref()).music_volume, 0.3);
        assert_eq!(load_config(config.0.as_deref()).effects_volume, 0.8);
        config.save_master_volume(0.9);
        assert_eq!(load_config(config.0.as_deref()).master_volume, 0.9);
        assert_eq!(load_config(config.0.as_deref()).music_volume, 0.3);
        assert_eq!(load_config(config.0.as_deref()).effects_volume, 0.8);
        assert_eq!(load_config(config.0.as_deref()).keybinds, bindings);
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
    fn saving_settings_preserves_external_document_edits() {
        let dir = TestDirectory::new();
        let config = ConfigFile(Some(dir.file()));
        fs::write(dir.file(), "master_volume = 0.4\n").expect("write the initial config");
        assert_eq!(config.load().master_volume, 0.4);

        fs::write(
            dir.file(),
            "master_volume = 0.8\nvsync = false\n[other]\nfuture = \"external\"\n",
        )
        .expect("add external config edits after load");
        let mut bindings = Keybinds::default();
        bindings.apply_config(Control::Jump, Some(Binding::Key(KeyCode::KeyJ)), None);

        config.save_music_volume(0.35);
        config.save(&bindings);

        let reloaded = config.load();
        assert_eq!(reloaded.master_volume, 0.8);
        assert_eq!(reloaded.music_volume, 0.35);
        assert!(!reloaded.vsync);
        assert_eq!(reloaded.keybinds, bindings);
        let document: toml::Table = fs::read_to_string(dir.file())
            .expect("read saved config")
            .parse()
            .expect("saved config remains valid TOML");
        assert_eq!(document["other"]["future"].as_str(), Some("external"));
    }

    #[test]
    fn failed_settings_commits_leave_broken_document_untouched() {
        let dir = TestDirectory::new();
        let config = ConfigFile(Some(dir.file()));
        fs::write(dir.file(), "master_volume = 0.4\n").expect("write the initial config");
        assert_eq!(config.load().master_volume, 0.4);

        let broken = b"master_volume = [";
        fs::write(dir.file(), broken).expect("replace the config with malformed TOML");
        config.save_master_volume(0.9);
        assert_eq!(
            fs::read(dir.file()).expect("read config after failed scalar commit"),
            broken
        );

        let mut attempted_bindings = Keybinds::default();
        attempted_bindings.apply_config(Control::Jump, Some(Binding::Key(KeyCode::KeyJ)), None);
        config.save(&attempted_bindings);
        assert_eq!(
            fs::read(dir.file()).expect("read config after failed binding commit"),
            broken
        );

        fs::write(
            dir.file(),
            "master_volume = 0.6\nvsync = false\n[keybinds]\njump = \"KeyK\"\n",
        )
        .expect("repair the config");
        config.save_vsync(true);
        let reloaded = config.load();
        assert_eq!(reloaded.master_volume, 0.6);
        assert!(reloaded.vsync);
        assert_eq!(
            reloaded.keybinds.get(Control::Jump),
            Some(Binding::Key(KeyCode::KeyK))
        );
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
        assert_eq!(load_config(Some(&dir.file())).keybinds, bindings);
        let parsed = load_text(&dir.file(), "[keybinds]\njump = [\"Space\", \"none\"]").keybinds;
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
        KeyCode::F26,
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

        let loaded = load_config(Some(&dir.file())).keybinds;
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
        let loaded = load_config(Some(&dir.file())).keybinds;
        let mut expected = Keybinds::default();
        expected.apply_config(Control::Jump, Some(Binding::Key(KeyCode::KeyJ)), None);
        assert_eq!(loaded, expected);

        // Rewriting preserves the unknown section for future settings.
        save_keybinds(Some(&dir.file()), &loaded);
        assert_eq!(load_config(Some(&dir.file())).keybinds, expected);
        let text = fs::read_to_string(dir.file()).expect("reread the config");
        assert!(text.contains("[other]"), "other sections survive: {text}");
        assert!(
            text.contains("future = true"),
            "other values survive: {text}"
        );
    }

    #[allow(
        clippy::unnecessary_operation,
        reason = "field access triggers parsing panic in tests"
    )]
    #[test]
    fn malformed_configs_stop_startup_with_path_problem_and_remedy() {
        let dir = TestDirectory::new();
        for (written, needle) in [
            ("[keybinds\njump = ", "TOML parse error"),
            ("keybinds = 42\n", "[keybinds] must be a table"),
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
                load_config(Some(&dir.file())).keybinds;
            });
            assert!(
                message.contains(&dir.file().display().to_string()),
                "{message}"
            );
            assert!(message.contains(needle), "{message}");
            assert!(message.contains("delete the file"), "{message}");
        }

        let message = panic_message(&dir.0, || {
            ConfigFile(Some(dir.0.clone())).load();
        });
        assert!(message.contains(&dir.0.display().to_string()), "{message}");
        assert!(message.contains("could not read the file"), "{message}");
        assert!(message.contains("delete the file"), "{message}");

        // A broken override config names the override path.
        let selected =
            select_config_file(false, Some(dir.0.clone())).expect("override selects a file");
        fs::write(&selected, "[keybinds]\njump = \"NotAKey\"\n")
            .expect("write the broken override config");
        let message = panic_message(&selected, || {
            load_config(Some(&selected)).keybinds;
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

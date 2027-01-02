use super::{Failures, Model, expectations::*, gear::GearExpectations, geometry::world_bounds};
use glam::Vec3;
use plutonian_asset_contracts::enemy::ENEMY_MODELS;
use plutonian_content::{Areas, Catalog, Items, read_ron};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

type Paths = BTreeSet<String>;

pub(super) fn load_items(root: &Path, failures: &mut Failures) -> Option<Items> {
    let path = Path::new("data").join(Items::PATH.trim_start_matches("data://"));
    let result = fs::read(root.join(&path))
        .map_err(|error| error.to_string())
        .and_then(|bytes| ron::de::from_bytes::<Items>(&bytes).map_err(|error| error.to_string()));
    match result {
        Ok(items) => {
            if let Err(error) = items.validate() {
                failures.add(path.display(), error);
            }
            Some(items)
        }
        Err(error) => {
            failures.add(path.display(), error);
            None
        }
    }
}

pub(super) fn model_paths(
    root: &Path,
    items: Option<&Items>,
    gear: Option<&GearExpectations>,
    failures: &mut Failures,
) -> Paths {
    let mut paths = Paths::new();
    // Some effects are checked before gameplay starts loading them.
    // Include those contracts without counting parser fixtures as shipped assets.
    let sources = [
        "src",
        "crates/plutonian-content/src",
        "crates/plutonian-asset-contracts/src",
        "crates/plutonian-game/src",
        "crates/plutonian-ui/src",
        "crates/plutonian-assets/src/asset_check",
    ];
    for dir in sources {
        for source in files_with_extension(&root.join(dir), "rs", failures) {
            let found = fs::read_to_string(&source)
                .map_err(|error| error.to_string())
                .and_then(|code| crate::references::rust_model_paths(&code));
            match found {
                Ok(found) => paths.extend(found),
                Err(error) => failures.add(source.display(), error),
            }
        }
    }
    if let Some(items) = items {
        for id in items.ids() {
            let item = &items[id];
            paths.insert(item.pickup_model.clone());
            paths.extend(item.outcrop_model().map(str::to_owned));
            paths.extend(item.worn_model().map(str::to_owned));
        }
    }
    if let Some(gear) = gear {
        paths.extend(gear.model_paths().map(str::to_owned));
    }
    paths.extend(ENEMY_MODELS.iter().map(|model| model.path.to_owned()));
    // Area terrain scenes and backdrops are catalog references, like item models.
    let areas_path = Path::new("data").join(Areas::PATH.trim_start_matches("data://"));
    match read_ron::<Areas>(root.join(&areas_path)) {
        Ok(areas) => {
            for definition in &areas.areas {
                for scene in &definition.scenes {
                    paths.insert(scene.visual.clone());
                    paths.insert(scene.collision.clone());
                }
                if let Some(backdrop) = &definition.backdrop {
                    paths.insert(backdrop.model.clone());
                }
            }
        }
        Err(error) => failures.add(areas_path.display(), error),
    }
    let assets = root.join("assets");
    for file in files_with_extension(&assets, "glb", failures) {
        let relative = file
            .strip_prefix(&assets)
            .expect("asset walk yields paths under the asset directory");
        // Asset references use forward slashes on every platform.
        let asset_path = relative
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        if !paths.contains(&asset_path) {
            failures.add(
                relative.display(),
                "GLB has no code or item catalog reference",
            );
        }
    }
    paths
}

fn files_with_extension(dir: &Path, extension: &str, failures: &mut Failures) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            failures.add(dir.display(), error);
            return files;
        }
    };
    for entry in entries {
        match entry.and_then(|entry| Ok((entry.path(), entry.file_type()?))) {
            Ok((path, kind)) if kind.is_dir() => {
                files.extend(files_with_extension(&path, extension, failures))
            }
            Ok((path, _)) if path.extension() == Some(OsStr::new(extension)) => files.push(path),
            Ok(_) => (),
            Err(error) => failures.add(dir.display(), error),
        }
    }
    files.sort_unstable();
    files
}

pub(super) fn load_models(
    root: &Path,
    paths: &Paths,
    failures: &mut Failures,
) -> BTreeMap<String, Model> {
    let mut models = BTreeMap::new();
    for path in paths {
        let Some(source) = blender_path(path) else {
            failures.add(path, "expected an asset-relative GLB path under models/");
            continue;
        };
        if !root.join(&source).is_file() {
            failures.add(path, format!("missing Blender source {}", source.display()));
        }
        let result = fs::read(root.join("assets").join(path))
            .map_err(|error| format!("could not read referenced GLB ({error})"))
            .and_then(|bytes| crate::decode::parse(&bytes));
        match result {
            Ok(model) => {
                models.insert(path.clone(), model);
            }
            Err(error) => failures.add(path, error),
        }
    }
    models
}

fn blender_path(path: &str) -> Option<PathBuf> {
    let relative = Path::new(path.strip_prefix("models/")?);
    if relative.extension()? != "glb"
        || !relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let stem = relative.file_stem()?.to_str()?;
    let filename = format!("{}.blend", stem.strip_suffix("_worn").unwrap_or(stem));
    Some(Path::new("art").join(relative.with_file_name(filename)))
}

pub(super) fn check_pickups(
    items: &Items,
    models: &BTreeMap<String, Model>,
    failures: &mut Failures,
) {
    for id in items.ids() {
        let item = &items[id];
        let worn = item.worn_model();
        let (center_tolerance, clearance_tolerance) = if worn.is_some() {
            (POSITION_TOLERANCE_M, POSITION_TOLERANCE_M)
        } else if let Some((_, tolerance)) = LOOSE_PICKUP_CENTER_TOLERANCES
            .iter()
            .find(|(loot, _)| *loot == id)
        {
            (*tolerance, 0.0)
        } else {
            continue;
        };
        let path = &item.pickup_model;
        let Some(model) = models.get(path) else {
            continue;
        };
        check_pickup_bounds(
            path,
            model,
            Vec3::from(item.pickup_size_m()) + Vec3::splat(clearance_tolerance),
            center_tolerance,
            failures,
        );
        if let Some((worn_path, worn)) = worn.and_then(|path| Some((path, models.get(path)?))) {
            check_equipment_pair((path, model), (worn_path, worn), failures);
        }
    }
    for id in items.ids() {
        let Some(outcrop_path) = items[id].outcrop_model() else {
            continue;
        };
        let Some(outcrop_model) = models.get(outcrop_path) else {
            continue;
        };
        check_pickup_bounds(
            outcrop_path,
            outcrop_model,
            OUTCROP_MAX_SIZE_M,
            POSITION_TOLERANCE_M,
            failures,
        );
    }
}

pub(super) fn check_trap_fixtures(models: &BTreeMap<String, Model>, failures: &mut Failures) {
    for path in TRAP_FIXTURE_MODELS {
        if let Some(model) = models.get(path) {
            check_pickup_bounds(
                path,
                model,
                TRAP_FIXTURE_MAX_SIZE_M,
                POSITION_TOLERANCE_M,
                failures,
            );
        }
    }
}

pub(super) fn check_pickup_bounds(
    path: &str,
    model: &Model,
    limit: Vec3,
    center_tolerance: f32,
    failures: &mut Failures,
) {
    if let Ok(bounds) = world_bounds(model).inspect_err(|error| failures.add(path, error)) {
        let min = Vec3::from_array(bounds.min);
        let max = Vec3::from_array(bounds.max);
        failures.require(
            min.y.abs() < POSITION_TOLERANCE_M,
            path,
            "pickup must have a base origin",
        );
        let horizontal = min + max;
        failures.require(
            horizontal.x.abs() < center_tolerance && horizontal.z.abs() < center_tolerance,
            path,
            "pickup must be centered horizontally",
        );
        failures.require(
            (max - min).cmple(limit).all(),
            path,
            format!("pickup exceeds drop clearance {limit:?} (bounds {min:?} to {max:?})"),
        );
    }
}

pub(super) fn check_equipment_pair(
    (path, pickup): (&str, &Model),
    (worn_path, worn): (&str, &Model),
    failures: &mut Failures,
) {
    failures.require(
        pickup.meshes.len() == worn.meshes.len(),
        path,
        format!("worn and pickup mesh counts differ ({worn_path})"),
    );
}

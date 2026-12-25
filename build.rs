use std::{fs, path::Path, process::Command};

/// Crates whose version changes can alter generated navigation meshes.
const NAVMESH_GENERATOR_CRATES: [&str; 6] = [
    "avian3d",
    "avian_rerecast",
    "bevy_rerecast",
    "bevy_rerecast_core",
    "parry3d",
    "rerecast",
];

fn main() {
    for path in ["scripts/build_music.py", "art/music", "assets/music"] {
        println!("cargo::rerun-if-changed={path}");
    }
    emit_navmesh_generator_versions();
    let python = if cfg!(windows) { "python" } else { "python3" };
    let status = Command::new(python)
        .arg("scripts/build_music.py")
        .status()
        .expect("Install Python 3.12+ on PATH to build the soundtrack");
    assert!(status.success(), "Music generation failed");
}

fn emit_navmesh_generator_versions() {
    println!("cargo::rerun-if-changed=Cargo.lock");
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR");
    let lock_path = Path::new(&manifest_dir).join("Cargo.lock");
    let lock_text = fs::read_to_string(&lock_path).expect("Cargo.lock must be readable");
    let versions = parse_package_versions(&lock_text, &NAVMESH_GENERATOR_CRATES);
    for crate_name in NAVMESH_GENERATOR_CRATES {
        assert!(
            versions.iter().any(|(name, _)| name == crate_name),
            "Cargo.lock is missing navmesh generator crate {crate_name}"
        );
    }
    let encoded = versions
        .iter()
        .map(|(name, version)| format!("{name}={version}"))
        .collect::<Vec<_>>()
        .join(";");
    println!("cargo::rustc-env=PLUTONIAN_NAVMESH_GENERATOR_VERSIONS={encoded}");
}

fn parse_package_versions(lock_text: &str, tracked: &[&str]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut in_package = false;
    let mut current_name: Option<String> = None;
    let mut current_version: Option<String> = None;
    let flush = |found: &mut Vec<(String, String)>,
                 name: &mut Option<String>,
                 version: &mut Option<String>| {
        if let (Some(pkg_name), Some(pkg_version)) = (name.take(), version.take())
            && tracked.contains(&pkg_name.as_str())
        {
            found.push((pkg_name, pkg_version));
        }
    };
    for raw_line in lock_text.lines() {
        let line = raw_line.trim();
        if line == "[[package]]" {
            flush(&mut found, &mut current_name, &mut current_version);
            in_package = true;
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(value) = parse_quoted_field(line, "name") {
            current_name = Some(value.to_owned());
        } else if let Some(value) = parse_quoted_field(line, "version") {
            current_version = Some(value.to_owned());
        }
    }
    flush(&mut found, &mut current_name, &mut current_version);
    found.sort();
    found.dedup();
    found
}

fn parse_quoted_field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    rest.strip_prefix('"')?.strip_suffix('"')
}

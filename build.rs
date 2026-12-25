use std::process::Command;

fn main() {
    for path in ["scripts/build_music.py", "art/music", "assets/music"] {
        println!("cargo::rerun-if-changed={path}");
    }
    let python = if cfg!(windows) { "python" } else { "python3" };
    let status = Command::new(python)
        .arg("scripts/build_music.py")
        .status()
        .expect("Install Python 3.12+ on PATH to build the soundtrack");
    assert!(status.success(), "Music generation failed");
}

# The Plutonian

![The Plutonian title screen](docs/images/title.png)

A third-person exploration RPG set on a fictional Pluto.
You wake in a tent in Nivalis, a small settlement whose crossing beacon has gone dark.
Speak to Nemi, follow the blue waystones to the cavern, and bring its power core home.
The story follows the beacon's return, an abandoned relay, and a crossing caravan facing a strange threat.

## Playtest Downloads

Players do not need Rust, Git, or a checkout.
Download a packaged Windows or Linux build from the **Releases** page
and follow [Playtest Builds](docs/guide/playtest-builds.md) to verify, extract, launch, and update it.
Maintainers preparing a release follow [releasing.md](docs/contributing/releasing.md).

## Run

Install Git LFS (`git-lfs`) and run `git lfs install` before cloning.
To repair an existing clone containing pointer files, run `git lfs install && git lfs pull` from the repository root.
GitHub's automatic source archives keep LFS pointers to avoid LFS download costs;
source builders must clone with Git LFS, and players should use the packaged downloads.

Use stable Rust 1.100 or newer and an up-to-date graphics driver.
Install Python 3.12+ and FFmpeg with `libvorbis` on your `PATH`;
Cargo automatically converts changed Git LFS masters in `art/music/` to Vorbis files in `assets/music/`
(run `python3 scripts/build_music.py` to regenerate music independently).
Players using a packaged build need neither tool.

- **Windows**: install the Rust MSVC toolchain and Visual Studio Build Tools (**Desktop development with C++** and Windows SDK).
  Close any running copy of the game before rebuilding so the linker can replace the executable.
- **Linux**: use X11 or Wayland with a Vulkan-capable driver and install your distribution's window-backend and ALSA development packages
  (see the Ubuntu 24.04 list in [ci.yml](.github/workflows/ci.yml) or [Bevy's Linux setup guide](https://bevy.org/learn/quick-start/getting-started/setup/#installing-os-dependencies)).

From the repository root, run:

```sh
cargo run --locked
```

The game opens in borderless fullscreen; pass `-- --windowed` to open it in a window.
The first build compiles Bevy and its renderer and can take several minutes.
If running a compiled binary from outside the checkout, set `BEVY_ASSET_ROOT` to the repository root (or place `assets/` and `data/` beside the executable).

## How to Play

See the [Guide](docs/guide/guide.md).

## License

Licensed under the [MIT License](LICENSE).

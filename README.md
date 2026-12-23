# The Plutonian

![The Plutonian title screen](docs/images/title.png)

A third-person exploration RPG set on a fictional Pluto.
You wake in a tent in Nivalis, a small settlement whose crossing beacon has gone dark.
Speak to Nemi, follow the blue waystones to the cavern, and bring its power core home.
The story follows the beacon's return, an abandoned relay, and a crossing caravan facing a strange threat.

## Run

Install Git LFS (`git-lfs`) and run `git lfs install` before cloning.
Without Git LFS, the working tree contains pointer files in place of binary assets.
To repair an existing clone after installing Git LFS, run `git lfs install` and then `git lfs pull` from the repository root.

Use stable Rust 1.100 or newer and an up-to-date graphics driver.
Install Python 3.12+ and FFmpeg with the `libvorbis` encoder on your PATH.
Cargo automatically converts changed Git LFS masters in `art/music/`
to ignored Vorbis quality 6 files in `assets/music/`.
Run `python3 scripts/build_music.py` to regenerate music independently
(use `python` on Windows).
Players using a packaged build need neither tool.

On Windows, install the Rust MSVC toolchain and Visual Studio Build Tools
with the **Desktop development with C++** workload and Windows SDK.
Close any running copy of the game before rebuilding so the linker can replace the executable.

On Linux, use X11 or Wayland with a Vulkan-capable driver.
Install your distribution's development packages for the window backends and ALSA audio.
For the package list used on Ubuntu 24.04, see the [CI workflow](.github/workflows/ci.yml).
For other distributions, see [Bevy's Linux setup guide](https://bevy.org/learn/quick-start/getting-started/setup/#installing-os-dependencies).

From the repository root, run:

```sh
cargo run --locked
```

The game opens in borderless fullscreen.
Run `cargo run --locked -- --windowed` to open it in a window.
The first build compiles Bevy and its renderer and can take several minutes.

On Windows, you can also run `cargo build --locked`
and open `target\debug\plutonian-rpg.exe` directly in the checkout.
This also covers a `--target` build under `target\<triple>\debug`
and a custom target directory inside the checkout.
For a target directory outside the checkout or a moved executable,
set `BEVY_ASSET_ROOT` to the checkout root
or copy the `assets` and `data` directories beside it.
Saves and `config.toml` default to `%LOCALAPPDATA%\plutonian-rpg`
unless you have set an absolute XDG or `HOME` directory.

## How to Play

See the [Guide](docs/guide/guide.md)

## License

Licensed under the [MIT License](LICENSE).

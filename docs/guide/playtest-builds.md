# Playtest Builds

Download a packaged playtest build from the repository's **Releases** page on GitHub.
No Rust toolchain, Git, Python, FFmpeg, or repository checkout is required.

Every `0.x` playtest build is published as a GitHub **pre-release**,
so it may not appear under the default **Latest** release badge.
Open the full **Releases** list and pick the newest `v0.x.y` entry.

Do **not** download GitHub's automatic **Source code (zip)** or **Source code (tar.gz)** archives to play the game.
Those archives keep Git LFS pointers instead of binary assets to avoid LFS download costs;
they contain no runnable game executable or usable models.
If you want to build from source, clone the repository with Git LFS as described in [README.md](../../README.md#run).

## Download and verify

Choose the archive matching your system, along with its matching `.sha256` file:

- **Windows (x86_64):** `the-plutonian-<version>-windows-x86_64.zip`
  and `the-plutonian-<version>-windows-x86_64.zip.sha256`
- **Linux (x86_64):** `the-plutonian-<version>-linux-x86_64.tar.gz`
  and `the-plutonian-<version>-linux-x86_64.tar.gz.sha256`

Verify the SHA-256 checksum before extracting:

- **Windows (PowerShell):**
  ```powershell
  Get-FileHash .\the-plutonian-<version>-windows-x86_64.zip -Algorithm SHA256
  Get-Content .\the-plutonian-<version>-windows-x86_64.zip.sha256
  ```
  Confirm the two hex strings match (case-insensitive).
- **Linux:**
  ```sh
  sha256sum -c the-plutonian-<version>-linux-x86_64.tar.gz.sha256
  ```
  Confirm it prints `OK`.

## Extract and launch

Extract the **entire** archive into a clean folder.
Keep `assets/`, `data/`, `LICENSE`, `CREDITS.md`, `assets/fonts/OFL.txt`, and `README.txt`
right beside the game executable inside that folder.

- **Windows:** open the extracted `the-plutonian-<version>-windows-x86_64` folder
  and run `plutonian-rpg.exe`.
- **Linux:** extract with `tar -xzf the-plutonian-<version>-linux-x86_64.tar.gz`,
  enter `the-plutonian-<version>-linux-x86_64`, and run `./plutonian-rpg`.

The game opens in borderless fullscreen;
pass `--windowed` to open it in a window,
at the size chosen under **Settings → Display → Window size**.

### Runtime requirements

- **Windows:** 64-bit Windows with an up-to-date graphics driver (Vulkan or DX12 capable GPU).
- **Linux:** 64-bit Linux with X11 or Wayland, a Vulkan-capable driver,
  and ALSA runtime audio support (for example `libasound2` on Debian/Ubuntu).

## Saves and configuration

Your saves and settings live outside the extracted game folder so updating does not erase them:

| Data | Location |
| --- | --- |
| Saves | `$XDG_DATA_HOME/plutonian-rpg/` (defaults to `~/.local/share/plutonian-rpg/`, or `%LOCALAPPDATA%\plutonian-rpg\` on Windows when `XDG_DATA_HOME` and `HOME` are unset) |
| Config (`config.toml`) | `$XDG_CONFIG_HOME/plutonian-rpg/config.toml` (defaults to `~/.config/plutonian-rpg/config.toml`, or `%LOCALAPPDATA%\plutonian-rpg\config.toml` on Windows when `XDG_CONFIG_HOME` and `HOME` are unset) |

## Updating and save compatibility

Always extract a new release into a **clean** directory rather than overwriting an older folder,
so removed assets or data files cannot linger beside the new binary.
Once the new build launches, you can delete the old extracted folder.

Read the **Save Compatibility** section of the release notes before updating:

- The game only loads the current save format.
- If the notes state that the **save format changed**,
  older saves from the previous release cannot load and you need to start a new game.
- If the notes state that the **save format is unchanged**,
  compatibility is determined by the save format version rather than the release number alone.

## Reporting bugs

The bottom-left corner of the title screen displays both versions in the format:

```text
Version <game_version> · Save format <save_format_version>
```

Include both values when reporting a bug so maintainers know the exact build and save format you are running.

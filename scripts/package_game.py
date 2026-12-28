"""Build and verify a native player download with Python 3.12+."""

import argparse
import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import build_music

ROOT = Path(__file__).resolve().parents[1]
MODEL = 'assets/models/battery.glb'
WINDOWS = sys.platform == 'win32'
PLAYER = 'plutonian-rpg.exe' if WINDOWS else 'plutonian-rpg'
NAVMESH_TOOL = 'plutonian-navmesh.exe' if WINDOWS else 'plutonian-navmesh'
NAVMESH_MAGIC = b'PLUTNAV\x00'
LAUNCH = PLAYER if WINDOWS else './' + PLAYER
README = f'Extract the entire folder, then run {LAUNCH} from inside it.\n'.encode()


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding='utf8')


def digest(path):
    with path.open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def navmesh_env(asset_root: Path, cache_dir: Path | None = None) -> dict[str, str]:
    env = os.environ.copy()
    env.pop('CARGO_MANIFEST_DIR', None)
    env['BEVY_ASSET_ROOT'] = str(asset_root)
    if cache_dir is not None:
        env['XDG_CACHE_HOME'] = str(cache_dir)
    return env


def build_navmeshes(tool: Path, out_dir: Path, root: Path) -> None:
    subprocess.run(
        [tool, 'build', '--out', out_dir],
        cwd=root,
        env=navmesh_env(root),
        check=True,
    )


def verify_navmeshes(
    tool: Path,
    navmesh_dir: Path,
    asset_root: Path,
    cache_dir: Path,
    cwd: Path | None = None,
) -> None:
    cache_dir.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [tool, 'verify', '--dir', navmesh_dir],
        cwd=cwd or asset_root,
        env=navmesh_env(asset_root, cache_dir),
        check=True,
    )
    leaked = [p for p in cache_dir.rglob('*') if p.is_file()]
    if leaked:
        raise ValueError(f'Navigation mesh verification wrote to cache: {leaked}')


def navmesh_files(navmesh_dir: Path) -> dict[str, Path]:
    if not navmesh_dir.is_dir():
        raise ValueError(f'Missing navigation mesh directory: {navmesh_dir}')
    entries = sorted(navmesh_dir.iterdir())
    if not entries:
        raise ValueError(f'Navigation mesh directory is empty: {navmesh_dir}')
    files: dict[str, Path] = {}
    for path in entries:
        if not path.is_file() or path.suffix != '.nav':
            raise ValueError(f'Unexpected entry in navigation mesh directory: {path}')
        with path.open('rb') as source:
            header = source.read(128)
        if header.startswith(b'version https://git-lfs.github.com/spec/'):
            raise ValueError(f'Git LFS pointer in assets/navmesh/{path.name}')
        if not header.startswith(NAVMESH_MAGIC):
            raise ValueError(f'Invalid navigation mesh header in {path}')
        files[f'assets/navmesh/{path.name}'] = path
    return files


def runtime_files(root: Path, binary: Path, navmesh_dir: Path) -> dict[str, Path]:
    # A filesystem walk alone would silently accept a deleted catalog.
    tracked = (
        subprocess.check_output(
            ['git', 'ls-files', '-z', '--', 'assets', 'data', 'art/music/*.wav'], cwd=root
        )
        .decode()
        .split('\0')
    )
    files = {}
    for name in filter(None, tracked):
        path = root / name
        if name.startswith('art/music/'):
            path = build_music.export(path, root)
        files[path.relative_to(root).as_posix()] = path
    for name in ('LICENSE', 'CREDITS.md', 'assets/fonts/OFL.txt', MODEL):
        files[name] = root / name
    files.update(navmesh_files(navmesh_dir))
    files[PLAYER] = binary
    for name, path in files.items():
        with path.open('rb') as source:
            header = source.read(128)
        if header.startswith(b'version https://git-lfs.github.com/spec/'):
            raise ValueError(f'Git LFS pointer in {name}')
        if name == MODEL and (
            len(header) <= 12
            or struct.unpack('<4sII', header[:12]) != (b'glTF', 2, path.stat().st_size)
        ):
            raise ValueError(f'Invalid GLB in {name}')
    return files


def stage(folder, files):
    folder.mkdir()
    for name, source in files.items():
        target = folder / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
    (folder / 'README.txt').write_bytes(README)


def launch(binary, cwd):
    env = os.environ.copy()
    for key in ('BEVY_ASSET_ROOT', 'CARGO_MANIFEST_DIR'):
        env.pop(key, None)
    cache_dir = cwd / 'cache'
    cache_dir.mkdir(parents=True, exist_ok=True)
    env['XDG_CACHE_HOME'] = str(cache_dir)
    env['RUST_LOG'] = 'warn,plutonian_rpg=info,plutonian_game=info,plutonian_ui=info'
    args = [binary, '--windowed', '--save-dir', cwd / 'saves', '--config-dir', cwd / 'config']
    log = cwd / 'player.log'
    with (
        log.open('wb') as stream,
        subprocess.Popen(
            args, cwd=cwd, env=env, stdout=stream, stderr=subprocess.STDOUT
        ) as process,
    ):
        try:
            deadline = time.monotonic() + 90
            while time.monotonic() < deadline and process.poll() is None:
                if b'Plutonian title screen ready' in log.read_bytes():
                    return
                time.sleep(0.2)
            raise RuntimeError(
                f'Player failed to reach title screen\n{log.read_text(errors="replace")}'
            )
        finally:
            process.kill()


def checksum(archive):
    return f'{digest(archive)}  {archive.name}\n'


def verify(archive, folder_name, files, navmesh_tool):
    if Path(f'{archive}.sha256').read_text() != checksum(archive):
        raise ValueError(f'Checksum mismatch for {archive}')
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp).resolve()
        if base.is_relative_to(ROOT):
            raise ValueError('Set the system temporary directory outside the repository')
        extracted = base / 'extracted'
        if archive.suffix == '.zip':
            shutil.unpack_archive(archive, extracted)
        else:
            shutil.unpack_archive(archive, extracted, filter='data')
        folder = extracted / folder_name
        expected = {folder / name: digest(path) for name, path in files.items()}
        expected[folder / 'README.txt'] = hashlib.sha256(README).hexdigest()
        actual = {p: digest(p) for p in extracted.rglob('*') if p.is_file()}
        if actual != expected:
            raise ValueError(f'Unexpected archive contents: {actual.items() ^ expected.items()}')
        binary = folder / PLAYER
        if not WINDOWS and not binary.stat().st_mode & 0o100:
            raise ValueError(f'Missing execute permission on {binary}')
        cwd = base / 'working'
        cwd.mkdir()
        verify_navmeshes(
            navmesh_tool,
            folder / 'assets/navmesh',
            folder,
            cwd / 'nav-verify-cache',
            cwd=cwd,
        )
        launch(binary, cwd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--verify-only', action='store_true')
    args = parser.parse_args()
    host = next(
        line.split()[1] for line in output('rustc', '-vV').splitlines() if line.startswith('host:')
    )
    if (sys.platform, host) not in {
        ('win32', 'x86_64-pc-windows-msvc'),
        ('linux', 'x86_64-unknown-linux-gnu'),
    }:
        parser.error(f'Unsupported native toolchain: {host}')
    metadata = json.loads(
        output('cargo', 'metadata', '--locked', '--no-deps', '--format-version=1')
    )
    target = Path(metadata['target_directory'])
    version = next(
        p['version']
        for p in metadata['packages']
        if Path(p['manifest_path']) == ROOT / 'Cargo.toml'
    )
    platform = 'windows' if WINDOWS else 'linux'
    name = f'the-plutonian-{version}-{platform}-x86_64'
    dist = target / 'dist'
    archive = dist / (name + ('.zip' if WINDOWS else '.tar.gz'))
    navmesh_tool = target / 'release' / NAVMESH_TOOL
    navmesh_dir = target / 'navmesh'
    if not args.verify_only:
        subprocess.run(
            ['cargo', 'build', '--locked', '--release', '--bin', 'plutonian-rpg'],
            cwd=ROOT,
            check=True,
        )
        subprocess.run(
            [
                'cargo',
                'build',
                '--locked',
                '--release',
                '--features',
                'headless',
                '--bin',
                'plutonian-navmesh',
            ],
            cwd=ROOT,
            check=True,
        )
        build_navmeshes(navmesh_tool, navmesh_dir, ROOT)
    if not navmesh_tool.is_file():
        raise FileNotFoundError(f'Missing {navmesh_tool}; run without --verify-only to build it')
    with tempfile.TemporaryDirectory() as cache_tmp:
        verify_navmeshes(navmesh_tool, navmesh_dir, ROOT, Path(cache_tmp) / 'cache')
    files = runtime_files(ROOT, target / 'release' / PLAYER, navmesh_dir)
    if not args.verify_only:
        dist.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=dist) as tmp:
            stage(Path(tmp) / name, files)
            shutil.make_archive(str(dist / name), 'zip' if WINDOWS else 'gztar', tmp, name)
        Path(f'{archive}.sha256').write_text(checksum(archive), newline='\n')
    verify(archive, name, files, navmesh_tool)
    print(f'Verified {archive}')


if __name__ == '__main__':
    main()

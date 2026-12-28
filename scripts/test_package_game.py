"""Failure cases for the portable player package."""

import shutil
import subprocess
import tempfile
import unittest
import wave
from pathlib import Path
from unittest.mock import patch

import package_game as game


class PackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.binary = self.root / game.PLAYER
        self.binary.write_bytes(b'not executable')
        self.binary.chmod(0o755)
        self.catalog = self.root / 'data/items/catalog.item.ron'
        self.asset = self.root / 'assets/other.bin'
        for path in (
            self.catalog,
            self.asset,
            self.root / 'assets/fonts/OFL.txt',
            self.root / 'LICENSE',
            self.root / 'CREDITS.md',
        ):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b'fixture')
        model = self.root / game.MODEL
        model.parent.mkdir()
        shutil.copyfile(game.ROOT / game.MODEL, model)
        self.navmesh_dir = self.root / 'navmesh'
        self.navmesh_dir.mkdir()
        self.navmesh_file = self.navmesh_dir / 'campaign-nivalis-basin-humanoid.nav'
        self.navmesh_file.write_bytes(game.NAVMESH_MAGIC + b'\x01\x00\x00\x00' + bytes(64))
        self.navmesh_tool = self.root / game.NAVMESH_TOOL
        self.navmesh_tool.write_bytes(b'stub')
        subprocess.run(['git', 'init', '-q'], cwd=self.root, check=True)
        subprocess.run(['git', 'add', 'assets', 'data'], cwd=self.root, check=True)
        self.files = game.runtime_files(self.root, self.binary, self.navmesh_dir)

    def test_music_is_generated_from_tracked_masters_only(self):
        master = self.root / 'art/music/theme.wav'
        master.parent.mkdir(parents=True)
        with wave.open(str(master), 'wb') as audio:
            audio.setparams((2, 2, 48000, 0, 'NONE', ''))
            audio.writeframes(bytes(48000))
        subprocess.run(['git', 'add', 'art/music'], cwd=self.root, check=True)
        files = game.runtime_files(self.root, self.binary, self.navmesh_dir)
        track = files['assets/music/theme.ogg']
        self.assertTrue(track.read_bytes().startswith(b'OggS'))
        self.assertNotIn('art/music/theme.wav', files)
        (track.parent / 'obsolete.ogg').touch()
        with patch('build_music.tempfile.TemporaryDirectory', side_effect=AssertionError):
            self.assertEqual(files, game.runtime_files(self.root, self.binary, self.navmesh_dir))
        track.write_bytes(b'corrupt')
        game.runtime_files(self.root, self.binary, self.navmesh_dir)
        self.assertTrue(track.read_bytes().startswith(b'OggS'))
        master.write_bytes(b'version https://git-lfs.github.com/spec/v1')
        with self.assertRaisesRegex(ValueError, 'git lfs pull'):
            game.runtime_files(self.root, self.binary, self.navmesh_dir)

    def test_missing_inputs(self):
        for path in (self.catalog, self.asset):
            with self.subTest(path=path):
                path.unlink()
                with self.assertRaises(FileNotFoundError):
                    game.runtime_files(self.root, self.binary, self.navmesh_dir)
                path.write_bytes(b'fixture')

    def test_pointer_reports_path(self):
        self.asset.write_bytes(b'version https://git-lfs.github.com/spec/v1\n')
        with self.assertRaisesRegex(ValueError, 'assets/other.bin'):
            game.runtime_files(self.root, self.binary, self.navmesh_dir)

    def test_invalid_model(self):
        (self.root / game.MODEL).write_bytes(b'glTF')
        with self.assertRaisesRegex(ValueError, game.MODEL):
            game.runtime_files(self.root, self.binary, self.navmesh_dir)

    def test_navmesh_packaging_validation(self):
        self.assertEqual(
            self.files['assets/navmesh/campaign-nivalis-basin-humanoid.nav'],
            self.navmesh_file,
        )
        valid_bytes = self.navmesh_file.read_bytes()

        with self.assertRaisesRegex(ValueError, 'Missing navigation mesh directory'):
            game.runtime_files(self.root, self.binary, self.root / 'missing-navmesh')

        empty_dir = self.root / 'empty-navmesh'
        empty_dir.mkdir()
        with self.assertRaisesRegex(ValueError, 'empty'):
            game.runtime_files(self.root, self.binary, empty_dir)

        extra = self.navmesh_dir / 'stray.txt'
        extra.write_bytes(b'stray')
        with self.assertRaisesRegex(ValueError, 'Unexpected entry'):
            game.runtime_files(self.root, self.binary, self.navmesh_dir)
        extra.unlink()

        self.navmesh_file.write_bytes(b'version https://git-lfs.github.com/spec/v1\n')
        with self.assertRaisesRegex(ValueError, 'Git LFS pointer'):
            game.runtime_files(self.root, self.binary, self.navmesh_dir)

        self.navmesh_file.write_bytes(b'NOTNAV\x00\x00')
        with self.assertRaisesRegex(ValueError, 'Invalid navigation mesh header'):
            game.runtime_files(self.root, self.binary, self.navmesh_dir)
        self.navmesh_file.write_bytes(valid_bytes)

    def test_stale_folder_rejected(self):
        folder = self.root / 'game'
        folder.mkdir()
        (folder / 'save').touch()
        with self.assertRaises(FileExistsError):
            game.stage(folder, self.files)

    def archive(self, fmt='zip'):
        game.stage(self.root / 'game', self.files)
        archive = Path(shutil.make_archive(str(self.root / 'download'), fmt, self.root, 'game'))
        Path(f'{archive}.sha256').write_text(game.checksum(archive))
        return archive

    @patch.object(game, 'verify_navmeshes')
    def test_invalid_player_cannot_launch(self, verify_navmeshes):
        with self.assertRaises(OSError):
            game.verify(
                self.archive('zip' if game.WINDOWS else 'gztar'),
                'game',
                self.files,
                self.navmesh_tool,
            )
        verify_navmeshes.assert_called_once()

    @patch.object(game, 'verify_navmeshes')
    @patch.object(game, 'launch')
    def test_tarball_round_trip(self, launch, verify_navmeshes):
        game.verify(self.archive('gztar'), 'game', self.files, self.navmesh_tool)
        verify_navmeshes.assert_called_once()
        launch.assert_called_once()

    @unittest.skipIf(game.WINDOWS, 'Windows does not preserve POSIX modes')
    @patch.object(game, 'verify_navmeshes')
    @patch.object(game, 'launch')
    def test_missing_execute_permission(self, launch, verify_navmeshes):
        self.binary.chmod(0o644)
        with self.assertRaisesRegex(ValueError, 'Missing execute permission'):
            game.verify(self.archive('gztar'), 'game', self.files, self.navmesh_tool)
        verify_navmeshes.assert_not_called()
        launch.assert_not_called()

    def test_damaged_download(self):
        archive = self.archive()
        archive.write_bytes(archive.read_bytes()[:-8])
        with self.assertRaisesRegex(ValueError, 'Checksum mismatch'):
            game.verify(archive, 'game', self.files, self.navmesh_tool)

    @patch.object(game, 'verify_navmeshes')
    @patch.object(game, 'launch')
    def test_recomputed_checksum_cannot_hide_missing_catalog(self, launch, verify_navmeshes):
        del self.files['data/items/catalog.item.ron']
        archive = self.archive()
        self.files['data/items/catalog.item.ron'] = self.catalog
        with self.assertRaisesRegex(ValueError, 'catalog.item.ron'):
            game.verify(archive, 'game', self.files, self.navmesh_tool)
        verify_navmeshes.assert_not_called()
        launch.assert_not_called()

    @patch.object(game, 'verify_navmeshes')
    @patch.object(game, 'launch')
    def test_recomputed_checksum_cannot_hide_missing_navmesh(self, launch, verify_navmeshes):
        del self.files['assets/navmesh/campaign-nivalis-basin-humanoid.nav']
        archive = self.archive()
        self.files['assets/navmesh/campaign-nivalis-basin-humanoid.nav'] = self.navmesh_file
        with self.assertRaisesRegex(ValueError, 'campaign-nivalis-basin-humanoid.nav'):
            game.verify(archive, 'game', self.files, self.navmesh_tool)
        verify_navmeshes.assert_not_called()
        launch.assert_not_called()

    @patch.object(game, 'verify_navmeshes', side_effect=subprocess.CalledProcessError(1, 'verify'))
    @patch.object(game, 'launch')
    def test_navmesh_verify_failure_blocks_launch(self, launch, verify_navmeshes):
        with self.assertRaises(subprocess.CalledProcessError):
            game.verify(
                self.archive('zip' if game.WINDOWS else 'gztar'),
                'game',
                self.files,
                self.navmesh_tool,
            )
        verify_navmeshes.assert_called_once()
        launch.assert_not_called()

    def test_verify_navmeshes_rejects_cache_writes(self):
        cache_dir = self.root / 'cache'

        def write_cache(*_args, **_kwargs):
            (cache_dir / 'generated.nav').write_bytes(b'x')

        with (
            patch.object(game.subprocess, 'run', side_effect=write_cache),
            self.assertRaisesRegex(ValueError, 'wrote to cache'),
        ):
            game.verify_navmeshes(self.navmesh_tool, self.navmesh_dir, self.root, cache_dir)

    def test_launch_isolates_cache_and_strips_checkout_env(self):
        cwd = self.root / 'run'
        cwd.mkdir()
        captured = {}

        class FakeProcess:
            def __enter__(self):
                return self

            def __exit__(self, *_args):
                return False

            def poll(self):
                return None

            def kill(self):
                pass

        def fake_popen(args, **kwargs):
            captured['env'] = kwargs['env']
            (cwd / 'player.log').write_bytes(b'Plutonian title screen ready')
            return FakeProcess()

        with (
            patch.dict(
                game.os.environ,
                {'BEVY_ASSET_ROOT': '/repo', 'CARGO_MANIFEST_DIR': '/repo/crate'},
            ),
            patch.object(game.subprocess, 'Popen', side_effect=fake_popen),
        ):
            game.launch(self.binary, cwd)

        self.assertNotIn('BEVY_ASSET_ROOT', captured['env'])
        self.assertNotIn('CARGO_MANIFEST_DIR', captured['env'])
        self.assertEqual(captured['env']['XDG_CACHE_HOME'], str(cwd / 'cache'))


if __name__ == '__main__':
    unittest.main()

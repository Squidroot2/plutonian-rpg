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
        subprocess.run(['git', 'init', '-q'], cwd=self.root, check=True)
        subprocess.run(['git', 'add', 'assets', 'data'], cwd=self.root, check=True)
        self.files = game.runtime_files(self.root, self.binary)

    def test_music_is_generated_from_tracked_masters_only(self):
        master = self.root / 'art/music/theme.wav'
        master.parent.mkdir(parents=True)
        with wave.open(str(master), 'wb') as audio:
            audio.setparams((2, 2, 48000, 0, 'NONE', ''))
            audio.writeframes(bytes(48000))
        subprocess.run(['git', 'add', 'art/music'], cwd=self.root, check=True)
        files = game.runtime_files(self.root, self.binary)
        track = files['assets/music/theme.ogg']
        self.assertTrue(track.read_bytes().startswith(b'OggS'))
        self.assertNotIn('art/music/theme.wav', files)
        (track.parent / 'obsolete.ogg').touch()
        with patch('build_music.tempfile.TemporaryDirectory', side_effect=AssertionError):
            self.assertEqual(files, game.runtime_files(self.root, self.binary))
        track.write_bytes(b'corrupt')
        game.runtime_files(self.root, self.binary)
        self.assertTrue(track.read_bytes().startswith(b'OggS'))
        master.write_bytes(b'version https://git-lfs.github.com/spec/v1')
        with self.assertRaisesRegex(ValueError, 'git lfs pull'):
            game.runtime_files(self.root, self.binary)

    def test_missing_inputs(self):
        for path in (self.catalog, self.asset):
            with self.subTest(path=path):
                path.unlink()
                with self.assertRaises(FileNotFoundError):
                    game.runtime_files(self.root, self.binary)
                path.write_bytes(b'fixture')

    def test_pointer_reports_path(self):
        self.asset.write_bytes(b'version https://git-lfs.github.com/spec/v1\n')
        with self.assertRaisesRegex(ValueError, 'assets/other.bin'):
            game.runtime_files(self.root, self.binary)

    def test_invalid_model(self):
        (self.root / game.MODEL).write_bytes(b'glTF')
        with self.assertRaisesRegex(ValueError, game.MODEL):
            game.runtime_files(self.root, self.binary)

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

    def test_invalid_player_cannot_launch(self):
        with self.assertRaises(OSError):
            game.verify(self.archive('zip' if game.WINDOWS else 'gztar'), 'game', self.files)

    @patch.object(game, 'launch')
    def test_tarball_round_trip(self, launch):
        game.verify(self.archive('gztar'), 'game', self.files)
        launch.assert_called_once()

    @unittest.skipIf(game.WINDOWS, 'Windows does not preserve POSIX modes')
    @patch.object(game, 'launch')
    def test_missing_execute_permission(self, launch):
        self.binary.chmod(0o644)
        with self.assertRaisesRegex(ValueError, 'Missing execute permission'):
            game.verify(self.archive('gztar'), 'game', self.files)
        launch.assert_not_called()

    def test_damaged_download(self):
        archive = self.archive()
        archive.write_bytes(archive.read_bytes()[:-8])
        with self.assertRaisesRegex(ValueError, 'Checksum mismatch'):
            game.verify(archive, 'game', self.files)

    @patch.object(game, 'launch')
    def test_recomputed_checksum_cannot_hide_missing_catalog(self, launch):
        del self.files['data/items/catalog.item.ron']
        archive = self.archive()
        self.files['data/items/catalog.item.ron'] = self.catalog
        with self.assertRaisesRegex(ValueError, 'catalog.item.ron'):
            game.verify(archive, 'game', self.files)
        launch.assert_not_called()


if __name__ == '__main__':
    unittest.main()

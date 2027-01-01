"""Batch recapture publishes nothing unless every staged fixture validates."""

import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import golden_saves


class RecaptureAllTests(unittest.TestCase):
    def test_publishes_only_after_the_whole_batch_validates(self):
        broken = {'second'}

        def run(command, **_):
            output = Path(command[-1])
            if 'create' in command:
                output.write_bytes(Path(command[-3]).read_bytes())
            else:
                output.parent.mkdir(parents=True)
                output.write_text(json.dumps({'player_name': 'New'}), encoding='utf-8')

        def check_output(command, **_):
            if '--list' in command:
                return 'second\nfirst\n'
            save = Path(command[-1])
            return b'{}' if save.stem in broken else save.read_bytes()

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            fixtures = root / 'golden-saves'
            first = fixtures / 'first' / 'first.json'
            second = fixtures / 'second' / 'second.json'
            for fixture in (first, second):
                fixture.parent.mkdir(parents=True)
                fixture.write_text('old', encoding='utf-8')

            def recapture_all():
                names = golden_saves.registered_scenarios()
                golden_saves.recapture(names, ['stub-save'])

            with (
                mock.patch.multiple(golden_saves, ROOT=root, FIXTURES=fixtures),
                mock.patch.object(golden_saves.subprocess, 'run', run),
                mock.patch.object(golden_saves.subprocess, 'check_output', check_output),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                with self.assertRaisesRegex(ValueError, 'second: validation failed'):
                    recapture_all()
                self.assertEqual(first.read_text(encoding='utf-8'), 'old')
                self.assertEqual(second.read_text(encoding='utf-8'), 'old')

                broken.clear()
                second.unlink()
                recapture_all()
                for fixture in (first, second):
                    data = json.loads(fixture.read_text(encoding='utf-8'))
                    self.assertEqual(data, {'player_name': 'New'})


if __name__ == '__main__':
    unittest.main()

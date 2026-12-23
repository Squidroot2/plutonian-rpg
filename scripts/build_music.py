"""Generate runtime music from lossless masters, caching each track independently."""

import hashlib
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OPTIONS = ['-map_metadata', '-1', '-c:a', 'libvorbis', '-q:a', '6', '-fflags', '+bitexact']


def digest(path):
    with path.open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def export(master, root):
    target = root / 'assets/music' / master.with_suffix('.ogg').name
    target.parent.mkdir(parents=True, exist_ok=True)
    stamp = target.with_suffix('.sha256')
    key = digest(master) + ' ' + ' '.join(OPTIONS)
    if target.is_file() and stamp.is_file() and stamp.read_text() == key + ' ' + digest(target):
        return target

    with master.open('rb') as source:
        if source.read(4) != b'RIFF':
            raise ValueError(f'Expected WAV at {master}. Run git lfs pull to fetch masters.')
    with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
        encoded = Path(tmp) / target.name
        try:
            subprocess.run(
                ['ffmpeg', '-nostdin', '-v', 'error', '-i', master, *OPTIONS, encoded],
                check=True,
            )
        except FileNotFoundError:
            raise SystemExit('Install FFmpeg with libvorbis on PATH to generate music.') from None
        checksum = Path(tmp) / stamp.name
        checksum.write_text(key + ' ' + digest(encoded))
        encoded.replace(target)
        checksum.replace(stamp)
    return target


if __name__ == '__main__':
    for master in (ROOT / 'art/music').glob('*.wav'):
        export(master, ROOT)

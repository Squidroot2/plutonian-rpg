#!/usr/bin/env bash
# Build and launch all golden saves in the game's Load Game picker.
set -euo pipefail

cd "$(dirname -- "$0")/.."

python3 scripts/saves/golden_saves.py

python3 - target/golden-saves <<'PY'
import sys
from pathlib import Path

directory = Path(sys.argv[1])
saves = sorted(
    (path for path in directory.glob("*.save") if path.is_file()),
    key=lambda path: (path.stat().st_mtime_ns, str(path)),
    reverse=True,
)
print("Golden saves (match the number to the Load Game row):")
for index, path in enumerate(saves, start=1):
    print(f"  {index}. {path.stem}")
PY

exec cargo run --locked -- --save-dir target/golden-saves

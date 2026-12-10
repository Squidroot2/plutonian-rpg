"""Automate the mechanical steps of a save-format version bump.

Runs in checklist order:
1. Regenerate `golden-saves/save.schema.json`.
2. Update `format_version` in `tests/fixtures/inspector.json` and
   every `golden-saves/<scenario>/<scenario>.json` fixture without altering other fields.
3. Run the save-inspector tests, golden-save round trip, and schema check,
   reporting any remaining manual fixture work.
"""

import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SAVE_RS = ROOT / "src" / "save" / "save.rs"
INSPECTOR_JSON = ROOT / "tests" / "fixtures" / "inspector.json"
SCHEMA_JSON = ROOT / "golden-saves" / "save.schema.json"


def golden_fixtures() -> list[Path]:
    """Every tracked golden-save fixture: golden-saves/<scenario>/<scenario>.json."""
    return sorted((ROOT / "golden-saves").glob("*/*.json"))


def parse_header_version(save_rs_text: str) -> int:
    match = re.search(
        r'const HEADER:\s*&\[u8;\s*6\]\s*=\s*b"PLUT\\x([0-9a-fA-F]{2})\\x([0-9a-fA-F]{2})";',
        save_rs_text,
    )
    if not match:
        raise RuntimeError("Could not parse HEADER version from src/save/save.rs")
    lo = int(match.group(1), 16)
    hi = int(match.group(2), 16)
    return lo | (hi << 8)


def rewrite_format_version(path: Path, version: int) -> bool:
    text = path.read_text(encoding="utf-8")
    updated, count = re.subn(
        r'("format_version":\s*)\d+',
        rf"\g<1>{version}",
        text,
        count=1,
    )
    if count != 1:
        raise RuntimeError(f"Could not find format_version field in {path}")
    if updated == text:
        return False
    path.write_text(updated, encoding="utf-8")
    return True


def regenerate_schema() -> Path:
    print("Building plutonian-save and regenerating golden-saves/save.schema.json...")
    subprocess.run(
        ["cargo", "build", "--locked", "--bin", "plutonian-save"],
        cwd=ROOT,
        check=True,
    )
    binary = ROOT / "target" / "debug" / "plutonian-save"
    schema = subprocess.run(
        [str(binary), "schema"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    SCHEMA_JSON.write_text(schema.stdout, encoding="utf-8")
    return binary


def run_checks(binary: Path) -> list[str]:
    checks = [
        ("plutonian-save tests", ["cargo", "test", "--locked", "-p", "plutonian-save"]),
        ("golden save round trip", ["python3", "scripts/saves/golden_saves.py"]),
        (
            "save schema validation",
            ["python3", "scripts/saves/check_save_schema.py", "--binary", str(binary)],
        ),
    ]
    failures: list[str] = []
    for label, cmd in checks:
        print(f"Running {label}...")
        result = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
        if result.returncode != 0:
            failures.append(label)
            print(f"FAILED: {label}")
            if result.stdout:
                print(result.stdout.rstrip())
            if result.stderr:
                print(result.stderr.rstrip())
        else:
            print(f"PASSED: {label}")
    return failures


def main() -> int:
    target_version = parse_header_version(SAVE_RS.read_text(encoding="utf-8"))
    print(f"Current save format version in src/save/save.rs: v{target_version}")

    binary = regenerate_schema()

    for fixture in (INSPECTOR_JSON, *golden_fixtures()):
        if rewrite_format_version(fixture, target_version):
            print(f"Updated format_version to {target_version} in {fixture.relative_to(ROOT)}.")
        else:
            print(f"{fixture.relative_to(ROOT)} already has format_version {target_version}.")

    failures = run_checks(binary)
    if failures:
        print("\nRemaining manual work:")
        print(
            "  Update new or changed fields with representative content in "
            "tests/fixtures/inspector.json and every golden-saves/<scenario>/<scenario>.json fixture, "
            "then re-run `cargo test --locked`, `python3 scripts/saves/golden_saves.py`, "
            "and `python3 scripts/saves/check_save_schema.py --binary target/debug/plutonian-save`."
        )
        return 1

    print("\nAll save version bump checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

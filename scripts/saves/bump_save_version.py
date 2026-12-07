"""Automate the mechanical steps of a save-format version bump.

Runs in checklist order:
1. Roll `tests/fixtures/inspector-previous.save` forward from the outgoing save tool.
2. Regenerate `golden-saves/save.schema.json`.
3. Update `format_version` in `tests/fixtures/inspector.json` and
   every `golden-saves/<scenario>/<scenario>.json` fixture without altering other fields.
4. Run the save-inspector tests, golden-save round trip, and schema check,
   reporting any remaining manual fixture work.
"""

import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SAVE_RS = ROOT / "src" / "save.rs"
INSPECTOR_JSON = ROOT / "tests" / "fixtures" / "inspector.json"
PROBE_SAVE = ROOT / "tests" / "fixtures" / "inspector-previous.save"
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
        raise RuntimeError("Could not parse HEADER version from src/save.rs")
    lo = int(match.group(1), 16)
    hi = int(match.group(2), 16)
    return lo | (hi << 8)


def read_probe_version(path: Path) -> int:
    header = path.read_bytes()[:6]
    if len(header) < 6 or header[:4] != b"PLUT":
        raise RuntimeError(f"Invalid save header in {path}")
    return int.from_bytes(header[4:6], "little")


def read_json_version(path: Path) -> int:
    data = json.loads(path.read_text(encoding="utf-8"))
    version = data.get("format_version")
    if not isinstance(version, int):
        raise RuntimeError(f"Expected integer format_version in {path}")
    return version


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


def roll_probe_forward(target_version: int) -> None:
    expected_prev = target_version - 1
    probe_version = read_probe_version(PROBE_SAVE)
    if probe_version == expected_prev:
        print(f"Probe {PROBE_SAVE.relative_to(ROOT)} is already at v{expected_prev}.")
        return

    head_save_rs = subprocess.run(
        ["git", "show", "HEAD:src/save.rs"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    head_version = parse_header_version(head_save_rs)
    if head_version != expected_prev:
        raise RuntimeError(
            f"Cannot roll probe forward automatically: probe is v{probe_version}, "
            f"target is v{target_version}, and HEAD is v{head_version} (expected v{expected_prev})."
        )

    print(f"Rolling probe forward from v{probe_version} to v{expected_prev} using HEAD worktree...")
    with tempfile.TemporaryDirectory(prefix="plutonian-probe-") as tmp:
        worktree = Path(tmp) / "tree"
        target_dir = Path(tmp) / "target"
        subprocess.run(
            ["git", "worktree", "add", "--detach", str(worktree), "HEAD"],
            cwd=ROOT,
            check=True,
        )
        try:
            subprocess.run(
                [
                    "cargo",
                    "run",
                    "--locked",
                    "--bin",
                    "plutonian-save",
                    "--",
                    "create",
                    str(worktree / "tests" / "fixtures" / "inspector.json"),
                    "--output",
                    str(PROBE_SAVE),
                ],
                cwd=worktree,
                env={
                    **os.environ,
                    "BEVY_ASSET_ROOT": str(worktree),
                    "CARGO_TARGET_DIR": str(target_dir),
                },
                check=True,
            )
        finally:
            subprocess.run(
                ["git", "worktree", "remove", "--force", str(worktree)],
                cwd=ROOT,
                check=True,
            )
    print(f"Updated {PROBE_SAVE.relative_to(ROOT)} to v{read_probe_version(PROBE_SAVE)}.")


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
    print(f"Current save format version in src/save.rs: v{target_version}")

    roll_probe_forward(target_version)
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

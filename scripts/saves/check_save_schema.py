"""Validate committed golden save fixtures against their JSON Schema."""

import argparse
import json
import os
import subprocess
import tempfile
from pathlib import Path

from jsonschema.validators import validator_for

ROOT = Path(__file__).resolve().parents[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve()

    fixtures_dir = ROOT / "tests" / "fixtures"
    expected = {"inspector.json"}
    actual = {path.name for path in fixtures_dir.iterdir()}
    if actual != expected:
        raise ValueError(
            f"tests/fixtures must hold exactly {sorted(expected)}, found {sorted(actual)}"
        )
    print("tests/fixtures/ holds only inspector.json")

    generated = subprocess.run(
        [str(binary), "schema"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    schema = json.loads(generated.stdout)
    validator_type = validator_for(schema)
    validator_type.check_schema(schema)
    validator = validator_type(schema)
    fixtures = sorted(
        path
        for path in (ROOT / "golden-saves").glob("*/*.json")
    )

    for fixture in fixtures:
        if fixture.parent.name != fixture.stem:
            raise ValueError(f"{fixture.name} must be stored in its matching scenario directory")
        document = json.loads(fixture.read_text(encoding="utf-8"))
        errors = sorted(validator.iter_errors(document), key=lambda error: list(error.path))
        if errors:
            details = "\n".join(f"  {error.message}" for error in errors)
            raise ValueError(f"{fixture.name} does not match the generated save schema:\n{details}")
        print(f"Schema validation passed for {fixture.name}")

    if fixtures:
        document = json.loads(fixtures[0].read_text(encoding="utf-8"))
        misspelled = {**document, "format_vesion": document["format_version"]}
        if validator.is_valid(misspelled):
            raise ValueError("schema accepted a misspelled top-level property")

        wrong_type = {**document, "format_version": str(document["format_version"])}
        if validator.is_valid(wrong_type):
            raise ValueError("schema accepted a string format_version")

        nemi_with_unknown_field = {
            **document,
            "npcs": {**document["npcs"], "nemi": {**document["npcs"]["nemi"], "unexpected": True}},
        }
        if validator.is_valid(nemi_with_unknown_field):
            raise ValueError("schema accepted an unknown nested actor property")
        progress_with_unknown_field = {
            **document,
            "progression": {
                **document["progression"],
                "progress": {**document["progression"]["progress"], "unexpected": True},
            },
        }
        if validator.is_valid(progress_with_unknown_field):
            raise ValueError("schema accepted an unknown nested progression property")
        print("Schema rejects unknown top-level and nested properties and incorrect field types")

        inspector_json = ROOT / "tests" / "fixtures" / "inspector.json"
        with tempfile.TemporaryDirectory() as tmp:
            saved_game = Path(tmp) / "inspector.save"
            created = subprocess.run(
                [
                    str(binary),
                    "create",
                    str(inspector_json),
                    "--output",
                    str(saved_game),
                ],
                capture_output=True,
                text=True,
                check=False,
                env={**os.environ, "BEVY_ASSET_ROOT": str(ROOT)},
            )
            if created.returncode != 0:
                raise ValueError(
                    f"could not create a save from inspector.json:\n{created.stderr}"
                )
            inspected = subprocess.run(
                [str(binary), "inspect", "--json", str(saved_game)],
                check=True,
                capture_output=True,
                text=True,
            )
        validator.validate(json.loads(inspected.stdout))
        print("Schema validation passed for inspect --json output")
    else:
        print("No golden save fixtures are present")


if __name__ == "__main__":
    main()

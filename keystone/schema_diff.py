"""Machine-diffable schema history for consumers that pin a version.

The editor schema is the one that changes often; this module turns its git
history into a table of ``(version, actions, commit, date)`` records so a
downstream pin can be updated from data rather than by re-reading schema.py.
"""

from __future__ import annotations

import ast
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = "keystone/schema.py"
SCHEMA_NAME = "editor"
VERSION_KEY = "EDITOR_SCHEMA_VERSION"
ACTIONS_KEY = "EDITOR_ACTIONS"
TIMEOUT = 30


def _git(*args: str) -> str:
    result = subprocess.run(
        ["git", "-C", str(ROOT), *args],
        capture_output=True,
        text=True,
        timeout=TIMEOUT,
        check=True,
    )
    return result.stdout


def _source(commit: str) -> str:
    return _git("show", f"{commit}:{SOURCE}")


def _assignments(source: str) -> dict[str, object]:
    """Read literal module-level assignments without executing the source."""
    values: dict[str, object] = {}
    for node in ast.parse(source).body:
        if (
            isinstance(node, ast.Assign)
            and len(node.targets) == 1
            and isinstance(node.targets[0], ast.Name)
        ):
            try:
                values[node.targets[0].id] = ast.literal_eval(node.value)
            except (ValueError, TypeError):
                continue
    return values


def current_versions() -> dict[str, int]:
    """Return the versions exported by the current source tree."""
    from keystone import schema

    return {
        "web_api": schema.WEB_API_VERSION,
        "scene": schema.SCENE_SCHEMA_VERSION,
        "editor": schema.EDITOR_SCHEMA_VERSION,
        "prefab": schema.PREFAB_SCHEMA_VERSION,
    }


def history() -> list[dict[str, object]]:
    """Return every recorded editor-schema bump, oldest last."""
    lines = _git(
        "log",
        "--format=%H%x09%ad%x09%s",
        "--date=short",
        "--",
        SOURCE,
    ).splitlines()
    records: list[dict[str, object]] = []
    for line in lines:
        commit, date, subject = line.split("\t", 2)
        current = _assignments(_source(commit))
        version = current.get(VERSION_KEY)
        if not isinstance(version, int):
            continue
        try:
            parent = _assignments(_source(f"{commit}^"))
        except subprocess.CalledProcessError:
            continue
        previous = parent.get(VERSION_KEY)
        if not isinstance(previous, int) or version == previous:
            continue
        old_actions = set(parent.get(ACTIONS_KEY, ()))  # type: ignore[arg-type]
        new_actions = set(current.get(ACTIONS_KEY, ()))  # type: ignore[arg-type]
        records.append(
            {
                "schema": SCHEMA_NAME,
                "version": version,
                "previous": previous,
                "commit": commit,
                "date": date,
                "subject": subject,
                "added_actions": sorted(new_actions - old_actions),
                "removed_actions": sorted(old_actions - new_actions),
            }
        )
    return records


def diff(from_version: int, to_version: int) -> dict[str, object]:
    """Aggregate the schema bumps in ``(from_version, to_version]``."""
    if from_version >= to_version:
        raise ValueError("schema --diff needs an increasing version range")
    versions = [
        record
        for record in history()
        if from_version < int(record["version"]) <= to_version
    ]
    added = sorted(
        {action for record in versions for action in record["added_actions"]}  # type: ignore[union-attr]
    )
    removed = sorted(
        {action for record in versions for action in record["removed_actions"]}  # type: ignore[union-attr]
    )
    return {
        "schema": SCHEMA_NAME,
        "from": from_version,
        "to": to_version,
        "versions": versions,
        "added_actions": added,
        "removed_actions": removed,
        "contract_impact": "breaking" if removed else "additive",
    }


def main(from_text: str, to_text: str) -> int:
    """CLI entry point for ``schema --diff FROM TO``; prints JSON."""
    try:
        first, second = int(from_text), int(to_text)
    except ValueError:
        print("Why: schema versions must be integers.", file=sys.stderr)
        print("Fix: pass two version numbers, e.g. schema --diff 63 66.", file=sys.stderr)
        return 1
    print(json.dumps(diff(first, second), indent=2, sort_keys=True))
    return 0


__all__ = ["current_versions", "diff", "history", "main"]

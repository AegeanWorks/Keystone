"""Test wiring for the Foundry tooling merged into Keystone.

Foundry's modules live in ``<keystone>/foundry`` and import each other as
top-level packages (``adapters``, ``generators``, ``validators``). Put that
root on ``sys.path`` so the merged tests run from the Keystone project root.

The Shooter source project is no longer part of this workspace, so the modules
that read its authored files cannot run here. They are excluded explicitly
rather than silently: restore ``projects/shooter`` and remove the entries below
to re-enable them.
"""

from __future__ import annotations

import sys
from pathlib import Path

FOUNDRY_ROOT = Path(__file__).resolve().parent.parent
if str(FOUNDRY_ROOT) not in sys.path:
    sys.path.insert(0, str(FOUNDRY_ROOT))

collect_ignore = [
    "test_game_assets.py",
    "test_layout.py",
    "test_shooter_surfaces.py",
    "test_targets.py",
]

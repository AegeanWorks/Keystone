"""Bounded scene-edit history for the local web console.

The class owns undo/redo stacks; the snapshot helpers it needs are injected by
keystone.web.editor after import so this module does not import it back.
"""

from __future__ import annotations

from collections.abc import Callable, Mapping
from typing import NamedTuple, TypeVar

from keystone.scene import Scene

T = TypeVar("T")

scene_snapshot = None
restore_scene_state = None
history_label = None
history_steps = None
rebind_snapshot_nodes = None
clear_snapshot_payloads = None
count_snapshot_payloads = None


class _HistoryEntry(NamedTuple):
    label: str
    snapshot: dict[str, object]


class EditorHistory:
    """Bounded, named in-memory undo/redo for scene and environment edits."""

    def __init__(self, limit: int = 50) -> None:
        if isinstance(limit, bool) or not isinstance(limit, int) or limit < 1:
            raise ValueError("history limit must be a positive integer")
        self._limit = limit
        self._undo: list[_HistoryEntry] = []
        self._redo: list[_HistoryEntry] = []

    def describe(self) -> dict[str, object]:
        return {
            "undo": len(self._undo),
            "redo": len(self._redo),
            "limit": self._limit,
            "undo_stack": [entry.label for entry in reversed(self._undo)],
            "redo_stack": [entry.label for entry in reversed(self._redo)],
        }

    def apply(
        self,
        scene: Scene,
        operation: Callable[[], T],
        label: str = "edit",
    ) -> T:
        """Run one scene mutation and push its labeled pre-edit snapshot."""
        before = scene_snapshot(scene)
        try:
            result = operation()
        except Exception:
            restore_scene_state(scene, before)
            raise
        self._push(_HistoryEntry(history_label(label), before))
        return result

    def undo(self, scene: Scene, steps: int = 1) -> int:
        """Restore up to `steps` earlier states and return how many were undone."""
        count = min(history_steps(steps), len(self._undo))
        current = scene_snapshot(scene)
        for _ in range(count):
            entry = self._undo.pop()
            self._redo.append(_HistoryEntry(entry.label, current))
            restore_scene_state(scene, entry.snapshot)
            current = entry.snapshot
        return count

    def redo(self, scene: Scene, steps: int = 1) -> int:
        """Restore up to `steps` redone states and return how many were redone."""
        count = min(history_steps(steps), len(self._redo))
        current = scene_snapshot(scene)
        for _ in range(count):
            entry = self._redo.pop()
            self._append_undo(_HistoryEntry(entry.label, current))
            restore_scene_state(scene, entry.snapshot)
            current = entry.snapshot
        return count

    def clear(self) -> None:
        self._undo.clear()
        self._redo.clear()

    def rebind_assets(self, replacements: Mapping[int, object]) -> int:
        """Swap reloaded asset payloads in every undo and redo snapshot."""
        if not isinstance(replacements, Mapping):
            raise TypeError("asset replacements must be a mapping")
        rebound = 0
        for entry in (*self._undo, *self._redo):
            nodes = entry.snapshot.get("nodes")
            if isinstance(nodes, list):
                rebound += rebind_snapshot_nodes(nodes, replacements)
        return rebound

    def clear_payloads(self, payload_ids: set[int]) -> int:
        """Remove forgotten payloads from every undo and redo snapshot."""
        if not isinstance(payload_ids, (set, frozenset)):
            raise TypeError("payload ids must be a set")
        cleared = 0
        for entry in (*self._undo, *self._redo):
            nodes = entry.snapshot.get("nodes")
            if isinstance(nodes, list):
                cleared += clear_snapshot_payloads(nodes, set(payload_ids))
        return cleared

    def count_payloads(self, payload_ids: set[int]) -> int:
        """Count payload references held by undo and redo snapshots."""
        if not isinstance(payload_ids, (set, frozenset)):
            raise TypeError("payload ids must be a set")
        count = 0
        for entry in (*self._undo, *self._redo):
            nodes = entry.snapshot.get("nodes")
            if isinstance(nodes, list):
                count += count_snapshot_payloads(nodes, set(payload_ids))
        return count

    def _push(self, entry: _HistoryEntry) -> None:
        self._append_undo(entry)
        self._redo.clear()

    def _append_undo(self, entry: _HistoryEntry) -> None:
        self._undo.append(entry)
        if len(self._undo) > self._limit:
            self._undo.pop(0)

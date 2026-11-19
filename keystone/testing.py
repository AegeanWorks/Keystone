"""Deterministic scenario helpers for AI and CI tests."""

from __future__ import annotations

import hashlib
import json
import math
import os
import subprocess
import sys
from collections.abc import Callable, Iterable, Mapping, Sequence
from pathlib import Path

from keystone.headless import run_simulation
from keystone.input import ActionState
from keystone.plugin import GameModule
from keystone.replay import FIXED_STEP
from keystone.scene import Scene

SceneLoader = Callable[[GameModule, Scene], None]

#: Hidden simulation fields the public snapshot deliberately leaves out.
STATE_SECTIONS = ("rng", "spawn_queue", "velocity", "cooldowns")


def run_script(
    game: GameModule,
    actions: Iterable[ActionState],
    frames: int | None = None,
    step: float = FIXED_STEP,
    trace: bool = False,
    scene_loader: SceneLoader | None = None,
) -> dict:
    script = list(actions)
    count = len(script) if frames is None else frames
    scene = None
    if scene_loader is not None:
        if not callable(scene_loader):
            raise TypeError("scene_loader must be callable or None")
        scene = game.build_scene()
        if not isinstance(scene, Scene):
            raise TypeError("game build_scene() must return a Scene")
        scene_loader(game, scene)
    return run_simulation(
        game,
        frames=count or 1,
        actions=script,
        step=step,
        trace=trace,
        scene=scene,
    )


def verify_determinism(
    factory: Callable[[], GameModule],
    actions: Iterable[ActionState],
    frames: int | None = None,
    step: float = FIXED_STEP,
    scene_loader: SceneLoader | None = None,
) -> dict:
    """Run one scenario twice from a factory and compare final hashes.

    Both passes share one interpreter and therefore one ``PYTHONHASHSEED``.
    Ordering derived from set or dict-of-strings iteration is identical in the
    two passes, so this gate cannot detect a replay that diverges between
    sessions. Use :func:`verify_determinism_across_processes` when that matters.
    """
    script = list(actions)
    first = run_script(factory(), script, frames, step, scene_loader=scene_loader)
    second = run_script(factory(), script, frames, step, scene_loader=scene_loader)
    return {
        "ok": first["hash"] == second["hash"],
        "hash": first["hash"],
        "first": first["final"],
        "second": second["final"],
    }


def assert_deterministic(
    factory: Callable[[], GameModule],
    actions: Iterable[ActionState],
    frames: int | None = None,
    step: float = FIXED_STEP,
    scene_loader: SceneLoader | None = None,
) -> dict:
    result = verify_determinism(
        factory, actions, frames, step, scene_loader=scene_loader
    )
    if not result["ok"]:
        raise AssertionError("the scenario produced different hashes on two runs")
    return result


def verify_determinism_across_processes(
    target: str | Path | Sequence[str],
    args: Sequence[str] = (),
    *,
    seeds: Sequence[str] = ("0", "1", "424242"),
    timeout: float = 60.0,
    cwd: str | Path | None = None,
) -> dict:
    """Run a JSON-hash-producing entry point under several hash seeds.

    ``target`` is either a script path (a ``str`` or ``Path``) or a sequence of
    interpreter arguments such as ``("-m", "keystone")``; ``args`` are appended
    to it. Each pass runs in a fresh interpreter with ``PYTHONHASHSEED`` set in
    a copied environment, so ordering derived from string hashing is exercised
    the way a replay in a new session would exercise it. The command must print
    a JSON object with a ``hash`` field.

    This is the cross-process complement to the fast in-process
    :func:`verify_determinism`; it is deliberately not part of the unit tier.
    """
    if isinstance(target, (str, Path)):
        prefix = [str(target)]
    else:
        prefix = [str(token) for token in target]
    command = [sys.executable, *prefix, *[str(arg) for arg in args]]
    if not seeds:
        raise ValueError("at least one hash seed is required")
    hashes: dict[str, str] = {}
    for seed in seeds:
        env = dict(os.environ)
        env["PYTHONHASHSEED"] = seed
        result = subprocess.run(
            command,
            cwd=str(cwd) if cwd is not None else None,
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
        if result.returncode != 0:
            raise RuntimeError(
                f"determinism probe failed with seed {seed!r}: "
                f"{result.stdout}{result.stderr}"
            )
        try:
            payload = json.loads(result.stdout)
        except json.JSONDecodeError as exc:
            raise ValueError(
                f"determinism probe did not emit JSON with seed {seed!r}"
            ) from exc
        hashes[seed] = payload["hash"]
    return {
        "ok": len(set(hashes.values())) == 1,
        "hashes": hashes,
        "seeds": list(seeds),
    }


def _canonical_state(value: object) -> object:
    """Convert a state fragment to deterministic, JSON-safe data."""
    if value is None or isinstance(value, (bool, int, str)):
        return value
    if isinstance(value, float):
        if not math.isfinite(value):
            raise ValueError("full state cannot contain a non-finite float")
        return value
    if isinstance(value, bytes):
        return value.hex()
    if isinstance(value, Mapping):
        return {str(key): _canonical_state(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [_canonical_state(item) for item in value]
    if isinstance(value, (set, frozenset)):
        encoded = [repr(_canonical_state(item)) for item in value]
        return sorted(encoded)
    to_dict = getattr(value, "to_dict", None)
    if callable(to_dict):
        return _canonical_state(to_dict())
    raise TypeError(
        f"full state cannot encode {type(value).__name__}; expose JSON-safe data"
    )


def state_hash(state: Mapping[str, object]) -> str:
    """Hash the four hidden state sections, ignoring presentation-only fields.

    This is opt-in and deliberately separate from ``snapshot()``: the public
    snapshot is a progress record for consumers, while this digest is a replay
    proof over the state that actually drives the simulation.
    """
    if not isinstance(state, Mapping):
        raise TypeError("state_hash needs a mapping")
    missing = [section for section in STATE_SECTIONS if section not in state]
    if missing:
        raise ValueError(
            "full state is missing "
            + ", ".join(missing)
            + ".\nWhy: a replay proof must cover every hidden simulation field.\n"
            + "Fix: include all four STATE_SECTIONS keys in the game's full_state()."
        )
    payload = {section: state[section] for section in STATE_SECTIONS}
    encoded = json.dumps(
        _canonical_state(payload),
        sort_keys=True,
        separators=(",", ":"),
        ensure_ascii=True,
        allow_nan=False,
    )
    return hashlib.sha256(encoded.encode("utf-8")).hexdigest()


def full_state_hash(game: GameModule) -> str:
    """Hash a game's optional ``full_state()`` hook without touching snapshot()."""
    hook = getattr(game, "full_state", None)
    if not callable(hook):
        raise TypeError(
            "the game has no full_state() hook.\n"
            "Why: full-state hashing is opt-in and the public snapshot omits hidden state.\n"
            "Fix: add full_state() returning the four STATE_SECTIONS, or do not assert on it."
        )
    return state_hash(hook())


def assert_full_state_deterministic(
    factory: Callable[[], GameModule],
    actions: Iterable[ActionState],
    frames: int | None = None,
    step: float = FIXED_STEP,
    scene_loader: SceneLoader | None = None,
) -> dict:
    """Run a scenario twice and compare the games' full-state hashes."""
    script = list(actions)
    games = (factory(), factory())
    hashes: list[str] = []
    for game in games:
        run_script(game, script, frames, step, scene_loader=scene_loader)
        hashes.append(full_state_hash(game))
    result = {
        "ok": hashes[0] == hashes[1],
        "hashes": tuple(hashes),
        "first": games[0].snapshot(),
        "second": games[1].snapshot(),
    }
    if not result["ok"]:
        raise AssertionError(f"full state diverged: {hashes[0]} != {hashes[1]}")
    return result


def scene_fingerprint(scene: Scene) -> str:
    """Return a stable digest of a scene's structure for snapshot assertions.

    Encodes each node's id, name, layer, tags, visibility, transform channels
    and mesh/material triangle counts. Node order is normalized, so the digest
    identifies content rather than traversal order. Use it to detect an
    *intentional* scene change and update the pinned value deliberately,
    instead of pinning exact node counts that churn on every presentation edit.
    """
    if not isinstance(scene, Scene):
        raise TypeError("scene_fingerprint needs a Scene")
    digest = hashlib.sha256()
    entries = []
    for node in scene.traverse():
        if node is scene.root:
            continue
        mesh = node.mesh
        entries.append(
            (
                node.id or "",
                node.name,
                node.layer,
                tuple(sorted(node.tags)),
                bool(node.visible),
                tuple(round(value, 6) for value in _vec(node.transform.position)),
                tuple(round(value, 6) for value in _quat(node.transform.rotation)),
                tuple(round(value, 6) for value in _vec(node.transform.scale)),
                mesh.triangle_count() if mesh is not None else -1,
                node.material is not None,
            )
        )
    for entry in sorted(entries):
        digest.update(repr(entry).encode("utf-8"))
        digest.update(b"\n")
    return digest.hexdigest()


def assert_scene_budget(
    scene: Scene,
    max_nodes: int | None = None,
    max_triangles: int | None = None,
    max_draw_calls: int | None = None,
) -> dict:
    """Assert a scene stays within coarse budgets and return what was measured.

    Budgets are invariants (a scene should not silently grow without bound),
    unlike exact snapshot pins that fail on every unrelated addition.
    """
    if not isinstance(scene, Scene):
        raise TypeError("assert_scene_budget needs a Scene")
    limits = {}
    for label, value in (
        ("max_nodes", max_nodes),
        ("max_triangles", max_triangles),
        ("max_draw_calls", max_draw_calls),
    ):
        if value is None:
            continue
        if isinstance(value, bool) or not isinstance(value, int) or value < 0:
            raise ValueError(f"{label} must be a non-negative integer or None")
        limits[label] = value

    nodes = 0
    triangles = 0
    for node in scene.traverse():
        if node is scene.root or not node.world_visible():
            continue
        nodes += 1
        mesh = node.mesh
        if mesh is not None:
            triangles += mesh.triangle_count()

    measured = {"nodes": nodes, "triangles": triangles, "draw_calls": nodes}
    for label, limit in limits.items():
        key = {
            "max_nodes": "nodes",
            "max_triangles": "triangles",
            "max_draw_calls": "draw_calls",
        }[label]
        actual = measured[key]
        if actual > limit:
            raise AssertionError(
                f"scene {key} budget exceeded: {actual} > {limit}"
            )
    return measured


def _vec(value: object) -> tuple[float, float, float]:
    return (float(value.x), float(value.y), float(value.z))  # type: ignore[attr-defined]


def _quat(value: object) -> tuple[float, float, float, float]:
    return (  # type: ignore[attr-defined]
        float(value.w),
        float(value.x),
        float(value.y),
        float(value.z),
    )

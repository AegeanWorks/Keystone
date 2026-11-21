"""Target registry: the two consumers Foundry serves — Shooter and Keystone."""

from __future__ import annotations

from adapters import keystone
from adapters.base import TargetFacts

try:
    from adapters import shooter
except (FileNotFoundError, OSError):
    # Shooter is an optional consumer; its authored source is not in every
    # workspace. Keystone-only installs still get a valid target registry.
    shooter = None

TARGETS: tuple[TargetFacts, ...] = tuple(
    target
    for target in (shooter.TARGET if shooter is not None else None, keystone.TARGET)
    if target is not None
)

_BY_ID: dict[str, TargetFacts] = {target.game_id: target for target in TARGETS}


def all_targets() -> tuple[TargetFacts, ...]:
    """Registered targets in stable order."""
    return TARGETS


def target_ids() -> tuple[str, ...]:
    """Registered target ids in stable order."""
    return tuple(target.game_id for target in TARGETS)


def get_target(game_id: str) -> TargetFacts:
    """Return one target or fail loud with the known ids."""
    try:
        return _BY_ID[game_id]
    except KeyError:
        raise KeyError(
            f"unknown target {game_id!r}; known targets: {', '.join(target_ids())}"
        ) from None

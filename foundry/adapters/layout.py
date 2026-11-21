"""Filesystem boundaries shared by the target adapters (read-only)."""

from __future__ import annotations

from pathlib import Path

FOUNDRY_ROOT = Path(__file__).resolve().parent.parent


def _portfolio_root() -> Path:
    """Find the workspace root holding ``projects/keystone``.

    Foundry used to live at ``<portfolio>/projects/foundry`` and now lives at
    ``<portfolio>/projects/keystone/foundry`` after the merge. Walking upward
    keeps both layouts resolvable without hard-coding a depth.
    """
    for candidate in (FOUNDRY_ROOT, *FOUNDRY_ROOT.parents):
        if (candidate / "projects" / "keystone").is_dir():
            return candidate
    return FOUNDRY_ROOT.parent.parent.parent


PORTFOLIO_ROOT = _portfolio_root()


def project_root(*parts: str) -> Path:
    """Resolve a consumer project below the portfolio's projects/ directory.

    An archived consumer is moved to ``projects/archive/<name>`` but stays a
    read-only source for Foundry's adapters and pack generator. Prefer the
    active checkout when it exists, fall back to the archived one, and return
    the active path otherwise so error messages keep naming the canonical
    location.
    """
    active = PORTFOLIO_ROOT.joinpath("projects", *parts)
    if active.exists():
        return active
    archived = PORTFOLIO_ROOT.joinpath("projects", "archive", *parts)
    if archived.exists():
        return archived
    return active

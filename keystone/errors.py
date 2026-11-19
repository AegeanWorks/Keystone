"""Structured, actionable errors for games and adapters.

A loader that knows what went wrong raises ``KeystoneError`` so the CLI can
print the right ``Fix:`` instead of guessing that the game factory is at fault.
The message intentionally carries only ``why``; the structured ``fix`` is
rendered by the CLI's error handler.
"""

from __future__ import annotations


class KeystoneError(ValueError):
    """An error carrying a cause and an action the caller can actually take."""

    def __init__(self, why: str, fix: str) -> None:
        if not isinstance(why, str) or not why.strip():
            raise ValueError("KeystoneError needs a non-empty why")
        if not isinstance(fix, str) or not fix.strip():
            raise ValueError("KeystoneError needs a non-empty fix")
        self.why = why
        self.fix = fix
        super().__init__(why)


__all__ = ["KeystoneError"]

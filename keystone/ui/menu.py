"""Game-agnostic pause menu state: items, selection and activation."""

from __future__ import annotations

from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True, slots=True)
class MenuItem:
    """One labelled action the human can choose.

    ``handler`` is optional: built-in items are dispatched by the engine, while
    a game-supplied item can carry its own zero-argument callback.
    """

    label: str
    action: str
    handler: Callable[[], Any] | None = None


DEFAULT_ITEMS = (
    MenuItem("RESUME", "resume"),
    MenuItem("HIDE HUD", "toggle_ui"),
    MenuItem("QUIT", "quit"),
)


def coerce_menu_items(values: Iterable[object]) -> tuple[MenuItem, ...]:
    """Normalise a game's optional ``ui_actions()`` result to ``MenuItem``s.

    Games may return ``MenuItem`` instances, ``(label, action)`` pairs or
    ``(label, action, handler)`` triples. Anything else is a contract error,
    reported at construction rather than at the first keypress.
    """
    items: list[MenuItem] = []
    for value in values:
        if isinstance(value, MenuItem):
            item = value
        elif isinstance(value, (tuple, list)) and len(value) in (2, 3):
            label, action = value[0], value[1]
            handler = value[2] if len(value) == 3 else None
            item = MenuItem(label, action, handler)  # type: ignore[arg-type]
        else:
            raise TypeError(
                "ui_actions() must yield MenuItem, (label, action) or "
                "(label, action, handler) entries"
            )
        if not isinstance(item.label, str) or not item.label.strip():
            raise ValueError("a menu item needs a non-empty label")
        if not isinstance(item.action, str) or not item.action.strip():
            raise ValueError("a menu item needs a non-empty action")
        if item.handler is not None and not callable(item.handler):
            raise TypeError("a menu item handler must be callable")
        items.append(item)
    return tuple(items)


class PauseMenu:
    """Wraps selection over a fixed item list; contains no rendering or input."""

    def __init__(self, items: tuple[MenuItem, ...] = DEFAULT_ITEMS) -> None:
        if not items:
            raise ValueError("pause menu needs at least one item")
        self.items = items
        self.index = 0

    def move(self, delta: int) -> int:
        """Move the selection by delta, wrapping at both ends."""
        if isinstance(delta, bool) or not isinstance(delta, int):
            raise TypeError("menu move delta must be an integer")
        self.index = (self.index + delta) % len(self.items)
        return self.index

    def action(self) -> str:
        """Return the action of the selected item."""
        return self.items[self.index].action

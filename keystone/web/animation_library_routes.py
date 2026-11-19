"""Animation-library editor actions for the local web console.

The HTTP session owns the library; this mixin owns the animation actions.
``WebProblem`` is injected by the caller.
"""

from __future__ import annotations

import math
from collections.abc import Mapping

from keystone.animation import AnimationClip
from keystone.scene import Scene

find_node = None
from keystone.web.animation_routes import clip_key_count, remove_clip_key, set_clip_key

ANIMATION_ACTIONS = frozenset(
    {
        "save_animation", "delete_animation", "restore_animation",
        "set_animation_key", "remove_animation_key",
    }
)


class AnimationLibraryRoutesMixin:
    """Handles animation-library editor actions for a GameSession."""

    def animation_library_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "save_animation":
            if self.animation_library is None:
                raise ValueError("no animation library is configured")
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "animation name must be a non-blank string"
                )
            clip_payload = payload.get("clip")
            if not isinstance(clip_payload, dict):
                raise TypeError("save_animation clip must be a JSON object")
            data = dict(clip_payload)
            data["name"] = name
            clip = AnimationClip.from_dict(data)
            self.animation_library.save(name, clip)
        elif action == "delete_animation":
            if self.animation_library is None:
                raise ValueError("no animation library is configured")
            self.animation_library.delete(payload.get("name"))
        elif action == "restore_animation":
            if self.animation_library is None:
                raise ValueError("no animation library is configured")
            self.animation_library.restore(payload.get("trash"))
        elif action in ("set_animation_key", "remove_animation_key"):
            if self.animation_library is None:
                raise ValueError("no animation library is configured")
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "animation name must be a non-blank string"
                )
            node_id = payload.get("id") or self.selected_id
            if node_id is None:
                raise ValueError(
                    "select a node before editing animation keys"
                )
            node = find_node(scene, node_id)
            channel = payload.get("channel")
            if channel not in ("position", "rotation", "scale"):
                raise ValueError(
                    "animation channel must be position, rotation or scale"
                )
            time = payload.get("time")
            if (
                isinstance(time, bool)
                or not isinstance(time, (int, float))
                or not math.isfinite(time)
                or time < 0.0
            ):
                raise ValueError(
                    "animation key time must be a finite non-negative number"
                )
            clip = self.animation_library.load(name)
            if action == "set_animation_key":
                value = payload.get("value")
                if value is None:
                    value = getattr(node.transform, channel)
                updated = set_clip_key(
                    clip, node.id, channel, float(time), value
                )
                removed = 0
            else:
                updated, removed = remove_clip_key(
                    clip, node.id, channel, float(time)
                )
            self.animation_library.save(name, updated)
            self.last_animation_key = {
                "action": action,
                "name": name,
                "node": node.id,
                "channel": channel,
                "time": round(float(time), 6),
                "keys": clip_key_count(updated, node.id, channel),
                "removed": removed,
            }
        return action in ANIMATION_ACTIONS

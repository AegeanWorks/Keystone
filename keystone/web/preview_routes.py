"""Animation and blend-space preview actions for the local web console.

The HTTP session owns the preview state; this mixin owns the preview actions.
``WebProblem`` and ``scene`` are passed by the caller.
"""

from __future__ import annotations

import math
from collections.abc import Mapping

from keystone.animation import AnimationClip, apply_pose
from keystone.animation_blend import BlendSpace1D, BlendSpace2D
from keystone.scene import Scene

PREVIEW_ACTIONS = frozenset(
    {"preview_animation", "preview_blend_space", "preview_blend_space2d"}
)


class PreviewRoutesMixin:
    """Handles preview editor actions for a GameSession."""

    def preview_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "preview_animation":
            name = payload.get("name")
            clip_payload = payload.get("clip")
            if name is not None and clip_payload is not None:
                raise ValueError(
                    "preview_animation needs name or clip, not both"
                )
            if name is not None:
                if self.animation_library is None:
                    raise ValueError(
                        "no animation library is configured"
                    )
                clip = self.animation_library.load(name)
                source = "library"
            else:
                if not isinstance(clip_payload, dict):
                    raise TypeError(
                        "preview_animation clip must be a JSON object"
                    )
                clip = AnimationClip.from_dict(clip_payload)
                source = "inline"
            time = payload.get("time", 0.0)
            if (
                isinstance(time, bool)
                or not isinstance(time, (int, float))
                or not math.isfinite(time)
            ):
                raise ValueError(
                    "preview_animation time must be a finite number"
                )
            if time < 0.0:
                raise ValueError(
                    "preview_animation time must be non-negative"
                )
            record = payload.get("record", True)
            if not isinstance(record, bool):
                raise TypeError(
                    "preview_animation record must be a boolean"
                )
            if record:
                updated = self._apply_history(
                    scene,
                    lambda: apply_pose(
                        scene, clip.sample(float(time))
                    ),
                )
            else:
                updated = apply_pose(scene, clip.sample(float(time)))
                self.last_diff = None
            self.last_animation_preview = {
                "name": clip.name,
                "time": round(float(time), 6),
                "updated": list(updated),
                "track_count": len(clip.position_tracks)
                + len(clip.rotation_tracks)
                + len(clip.scale_tracks),
                "source": source,
                "record": record,
            }
        elif action == "preview_blend_space":
            data = payload.get("blend_space")
            if not isinstance(data, dict):
                raise TypeError(
                    "preview_blend_space blend_space must be a JSON object"
                )
            space = BlendSpace1D.from_dict(data)
            parameter = payload.get("parameter", 0.0)
            if (
                isinstance(parameter, bool)
                or not isinstance(parameter, (int, float))
                or not math.isfinite(parameter)
            ):
                raise ValueError(
                    "preview_blend_space parameter must be a finite number"
                )
            time = payload.get("time", 0.0)
            if (
                isinstance(time, bool)
                or not isinstance(time, (int, float))
                or not math.isfinite(time)
            ):
                raise ValueError(
                    "preview_blend_space time must be a finite number"
                )
            if time < 0.0:
                raise ValueError(
                    "preview_blend_space time must be non-negative"
                )
            record = payload.get("record", True)
            if not isinstance(record, bool):
                raise TypeError(
                    "preview_blend_space record must be a boolean"
                )
            pose = space.sample(float(parameter), float(time))
            if record:
                updated = self._apply_history(
                    scene, lambda: apply_pose(scene, pose)
                )
            else:
                updated = apply_pose(scene, pose)
                self.last_diff = None
            self.last_blend_space_preview = {
                "parameter": round(float(parameter), 6),
                "time": round(float(time), 6),
                "updated": list(updated),
                "record": record,
                "report": space.report(),
            }
        elif action == "preview_blend_space2d":
            data = payload.get("blend_space")
            if not isinstance(data, dict):
                raise TypeError(
                    "preview_blend_space2d blend_space must be a JSON object"
                )
            space2d = BlendSpace2D.from_dict(data)
            coordinates = {}
            for name, default in (("x", 0.0), ("y", 0.0)):
                value = payload.get(name, default)
                if (
                    isinstance(value, bool)
                    or not isinstance(value, (int, float))
                    or not math.isfinite(value)
                ):
                    raise ValueError(
                        f"preview_blend_space2d {name} must be a finite number"
                    )
                coordinates[name] = float(value)
            time = payload.get("time", 0.0)
            if (
                isinstance(time, bool)
                or not isinstance(time, (int, float))
                or not math.isfinite(time)
            ):
                raise ValueError(
                    "preview_blend_space2d time must be a finite number"
                )
            if time < 0.0:
                raise ValueError(
                    "preview_blend_space2d time must be non-negative"
                )
            record = payload.get("record", True)
            if not isinstance(record, bool):
                raise TypeError(
                    "preview_blend_space2d record must be a boolean"
                )
            pose = space2d.sample(coordinates["x"], coordinates["y"], float(time))
            if record:
                updated = self._apply_history(
                    scene, lambda: apply_pose(scene, pose)
                )
            else:
                updated = apply_pose(scene, pose)
                self.last_diff = None
            self.last_blend_space2d_preview = {
                "x": round(coordinates["x"], 6),
                "y": round(coordinates["y"], 6),
                "time": round(float(time), 6),
                "updated": list(updated),
                "record": record,
                "report": space2d.report(),
            }
        return action in PREVIEW_ACTIONS

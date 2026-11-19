"""Scene-settings validation and document helpers for the web console.

These helpers parse and serialise camera, lighting and post-processing
settings. They are kept separate from the large scene-edit module.
"""

from __future__ import annotations

import math
from collections.abc import Mapping

from keystone.math3d import Quat, Vec3
from keystone.scene import Scene, Transform


def _finite_array(value: object, length: int, label: str) -> tuple[float, ...]:
    if isinstance(value, (str, bytes)) or not isinstance(value, (list, tuple)) or len(value) != length:
        raise ValueError(f"{label} must contain {length} numbers")
    result: list[float] = []
    for component in value:
        if isinstance(component, bool) or not isinstance(component, (int, float)):
            raise TypeError(f"{label} must contain numbers")
        number = float(component)
        if not math.isfinite(number):
            raise ValueError(f"{label} must contain finite numbers")
        result.append(number)
    return tuple(result)


def _node_name(value: object, default: str) -> str:
    if value is None:
        return default
    if not isinstance(value, str) or not value.strip():
        raise ValueError("node name must be a non-blank string")
    return value


def _node_id(value: object) -> str:
    if value is None or value == "":
        return ""
    if not isinstance(value, str):
        raise TypeError("node id must be a string or null")
    if not value.strip():
        raise ValueError("node id must be non-blank or null")
    return value


def _node_tags(value: object) -> set[str]:
    if value is None:
        return set()
    if isinstance(value, str) or not isinstance(value, (list, tuple)):
        raise TypeError("node tags must be a list of strings")
    tags: set[str] = set()
    for tag in value:
        if not isinstance(tag, str) or not tag.strip():
            raise ValueError("node tags must be non-empty strings")
        tags.add(tag)
    return tags


def _transform_from_payload(payload: Mapping[str, object], current: Transform | None) -> Transform:
    fields = [name for name in ("position", "rotation", "scale") if name in payload]
    if not fields:
        if current is None:
            return Transform()
        raise ValueError("transform needs position, rotation or scale")
    base = current or Transform()
    position = (
        Vec3(*_finite_array(payload["position"], 3, "position"))
        if "position" in payload
        else base.position
    )
    scale = (
        Vec3(*_finite_array(payload["scale"], 3, "scale"))
        if "scale" in payload
        else base.scale
    )
    if "rotation" in payload:
        x, y, z, w = _finite_array(payload["rotation"], 4, "rotation")
        rotation = Quat(w, x, y, z)
    else:
        rotation = base.rotation
    return Transform(position=position, rotation=rotation, scale=scale)


def _finite_number(value: object, label: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise TypeError(f"{label} must be a number")
    number = float(value)
    if not math.isfinite(number):
        raise ValueError(f"{label} must be finite")
    return number


def _payload_vec3(value: object, label: str) -> Vec3:
    x, y, z = _finite_array(value, 3, label)
    return Vec3(x, y, z)


def _unknown_keys(
    payload: Mapping[str, object], allowed: set[str], label: str
) -> None:
    unknown = sorted(set(payload) - allowed)
    if unknown:
        raise ValueError(f"{label} has unknown keys: {unknown}")


def _vec3_list(value: Vec3) -> list[float]:
    return [value.x, value.y, value.z]


def scene_settings_document(scene: Scene) -> dict[str, object]:
    """Return JSON-safe camera and environment settings for the editor."""
    camera = scene.camera
    light = scene.light
    point = scene.point_light
    return {
        "camera": {
            "position": _vec3_list(camera.position),
            "yaw": camera.yaw,
            "pitch": camera.pitch,
            "fov_y": camera.fov_y,
            "near": camera.near,
            "far": camera.far,
        },
        "environment": {
            "ambient": _vec3_list(scene.ambient),
            "background": _vec3_list(scene.background),
            "sky": _vec3_list(scene.sky),
            "fog_density": scene.fog_density,
            "light": {
                "direction": _vec3_list(light.direction),
                "color": _vec3_list(light.color),
                "intensity": light.intensity,
            },
            "point_light": (
                {
                    "position": _vec3_list(point.position),
                    "color": _vec3_list(point.color),
                    "intensity": point.intensity,
                    "radius": point.radius,
                }
                if point is not None
                else None
            ),
            "point_lights": [
                {
                    "position": _vec3_list(light_item.position),
                    "color": _vec3_list(light_item.color),
                    "intensity": light_item.intensity,
                    "radius": light_item.radius,
                }
                for light_item in scene.point_lights
            ],
            "shadow": bool(scene.shadow.enabled),
            "color": bool(scene.color.enabled),
            "post": bool(scene.post.enabled),
            "tone": scene.post.tone,
            "exposure": scene.post.exposure,
            "vignette": scene.post.vignette,
            "anti_alias": scene.post.anti_alias,
            "bloom": bool(scene.bloom.enabled),
            "sprites": bool(scene.sprite.enabled),
            "culling": bool(scene.culling.enabled),
        },
    }

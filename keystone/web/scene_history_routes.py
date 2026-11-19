"""Scene snapshot/restore and history label helpers for the web console.

These helpers are kept separate from the large scene-edit module; the node
snapshot primitives come from component_snapshot_routes.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.scene import Scene
from keystone.web.component_snapshot_routes import _restore_nodes, _snapshot_nodes


def _scene_snapshot(scene: Scene) -> dict[str, object]:
    return {
        "nodes": _snapshot_nodes(scene),
        "camera": {
            "position": scene.camera.position,
            "yaw": scene.camera.yaw,
            "pitch": scene.camera.pitch,
            "fov_y": scene.camera.fov_y,
            "near": scene.camera.near,
            "far": scene.camera.far,
        },
        "light": scene.light,
        "point_light": scene.point_light,
        "point_lights": list(scene.point_lights),
        "shadow": scene.shadow,
        "color": scene.color,
        "post": scene.post,
        "bloom": scene.bloom,
        "sprite": scene.sprite,
        "culling": scene.culling,
        "ambient": scene.ambient,
        "background": scene.background,
        "sky": scene.sky,
        "fog_density": scene.fog_density,
    }


def _restore_scene_state(scene: Scene, snapshot: dict[str, object]) -> None:
    _restore_nodes(scene, snapshot["nodes"])  # type: ignore[arg-type]
    camera = snapshot["camera"]
    if not isinstance(camera, Mapping):
        raise TypeError("editor camera snapshot must be a mapping")
    scene.camera.position = camera["position"]  # type: ignore[assignment]
    scene.camera.yaw = camera["yaw"]  # type: ignore[assignment]
    scene.camera.pitch = camera["pitch"]  # type: ignore[assignment]
    scene.camera.fov_y = camera["fov_y"]  # type: ignore[assignment]
    scene.camera.near = camera["near"]  # type: ignore[assignment]
    scene.camera.far = camera["far"]  # type: ignore[assignment]
    scene.light = snapshot["light"]  # type: ignore[assignment]
    scene.point_lights = list(snapshot["point_lights"])  # type: ignore[arg-type]
    scene.shadow = snapshot["shadow"]  # type: ignore[assignment]
    scene.color = snapshot["color"]  # type: ignore[assignment]
    scene.post = snapshot["post"]  # type: ignore[assignment]
    scene.bloom = snapshot["bloom"]  # type: ignore[assignment]
    scene.sprite = snapshot["sprite"]  # type: ignore[assignment]
    scene.culling = snapshot["culling"]  # type: ignore[assignment]
    scene.ambient = snapshot["ambient"]  # type: ignore[assignment]
    scene.background = snapshot["background"]  # type: ignore[assignment]
    scene.sky = snapshot["sky"]  # type: ignore[assignment]
    scene.fog_density = snapshot["fog_density"]  # type: ignore[assignment]


def _history_label(label: object) -> str:
    if not isinstance(label, str) or not label.strip():
        return "edit"
    return label.strip()[:120]


def _history_steps(steps: object) -> int:
    if isinstance(steps, bool) or not isinstance(steps, int) or steps < 1:
        raise ValueError("history steps must be a positive integer")
    return steps

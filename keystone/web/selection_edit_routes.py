"""Selection edit actions for the local web console.

These functions transform, toggle and delete selected nodes. Lookup and math
helpers are injected by keystone.web.editor to avoid an import cycle.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.math3d import Quat, Vec3
from keystone.scene import Node, PrefabLink, Scene, Transform
from keystone.web.scene_settings_routes import _finite_number

find_node = None
delete_node = None
apply_group_transform = None
finite_array = None
parent_linear_inverse = None


def _top_level_selected(scene: Scene, ids: list[str]) -> list[Node]:
    wanted = set(ids)
    selected_nodes: list[Node] = []
    seen: set[str] = set()
    for node_id in ids:
        if node_id in seen:
            continue
        seen.add(node_id)
        node = scene.find_by_id(node_id)
        if node is None:
            raise KeyError(f"no node {node_id!r}")
        if node is scene.root:
            raise ValueError("cannot edit the scene root")
        selected_ancestor = False
        ancestor = node.parent
        while ancestor is not None and ancestor is not scene.root:
            if ancestor.id in wanted:
                selected_ancestor = True
                break
            ancestor = ancestor.parent
        if not selected_ancestor:
            selected_nodes.append(node)
    return selected_nodes


def transform_selection(
    scene: Scene,
    ids: list[str],
    payload: Mapping[str, object],
) -> list[Node]:
    """Apply world position delta, local deltas, or a centroid group transform."""
    if not isinstance(scene, Scene):
        raise TypeError("transform_selection target must be a Scene")
    if not ids:
        raise ValueError("select at least one node")
    if not isinstance(payload, Mapping):
        raise TypeError("transform_selection payload must be a mapping")
    unknown = sorted(
        set(payload)
        - {
            "action",
            "position",
            "rotation",
            "scale",
            "pivot",
            "group_rotation",
            "group_scale",
        }
    )
    if unknown:
        raise ValueError(
            f"transform_selection has unknown fields: {', '.join(unknown)}"
        )
    if {"pivot", "group_rotation", "group_scale"} & set(payload):
        if "pivot" not in payload:
            raise ValueError("group transform_selection needs pivot")
        if any(name in payload for name in ("position", "rotation", "scale")):
            raise ValueError(
                "group transform_selection cannot mix position/rotation/scale"
            )
        pivot = Vec3(*finite_array(payload["pivot"], 3, "group pivot"))
        group_rotation = None
        if "group_rotation" in payload:
            x, y, z, w = finite_array(
                payload["group_rotation"], 4, "group rotation"
            )
            group_rotation = Quat(w, x, y, z).normalized()
        group_scale: tuple[float, float, float] | None = None
        if "group_scale" in payload:
            raw_scale = payload["group_scale"]
            if isinstance(raw_scale, bool) or not isinstance(
                raw_scale, (int, float, list, tuple)
            ):
                raise TypeError(
                    "group scale must be a number or three positive values"
                )
            if isinstance(raw_scale, (int, float)):
                value = _finite_number(raw_scale, "group scale")
                if value <= 0.0:
                    raise ValueError("group scale must be positive")
                group_scale = (value, value, value)
            else:
                values = finite_array(raw_scale, 3, "group scale")
                if any(value <= 0.0 for value in values):
                    raise ValueError("group scale values must be positive")
                group_scale = (values[0], values[1], values[2])
        if group_rotation is None and group_scale is None:
            raise ValueError(
                "group transform_selection needs group_rotation or group_scale"
            )
        nodes = _top_level_selected(scene, ids)
        for node in nodes:
            apply_group_transform(node, pivot, group_rotation, group_scale)
        return nodes
    fields = [name for name in ("position", "rotation", "scale") if name in payload]
    if not fields:
        raise ValueError("transform_selection needs position, rotation or scale")
    position = (
        finite_array(payload["position"], 3, "selection position")
        if "position" in payload
        else None
    )
    rotation = (
        finite_array(payload["rotation"], 4, "selection rotation")
        if "rotation" in payload
        else None
    )
    scale = (
        finite_array(payload["scale"], 3, "selection scale")
        if "scale" in payload
        else None
    )
    rotation_delta = (
        Quat(rotation[3], rotation[0], rotation[1], rotation[2]).normalized()
        if rotation is not None
        else None
    )
    nodes = _top_level_selected(scene, ids)
    for node in nodes:
        transform = node.transform
        position_value = transform.position
        rotation_value = transform.rotation
        scale_value = transform.scale
        if position is not None:
            inverse = parent_linear_inverse(node)
            local = [
                inverse[0][0] * position[0]
                + inverse[0][1] * position[1]
                + inverse[0][2] * position[2],
                inverse[1][0] * position[0]
                + inverse[1][1] * position[1]
                + inverse[1][2] * position[2],
                inverse[2][0] * position[0]
                + inverse[2][1] * position[1]
                + inverse[2][2] * position[2],
            ]
            position_value = Vec3(
                position_value.x + local[0],
                position_value.y + local[1],
                position_value.z + local[2],
            )
        if rotation_delta is not None:
            rotation_value = (rotation_value * rotation_delta).normalized()
        if scale is not None:
            scale_value = Vec3(
                scale_value.x * scale[0],
                scale_value.y * scale[1],
                scale_value.z * scale[2],
            )
        node.transform = Transform(position_value, rotation_value, scale_value)
    return nodes


def toggle_selection_visible(scene: Scene, ids: list[str]) -> list[Node]:
    """Flip the visibility of every selected node in one operation."""
    if not isinstance(scene, Scene):
        raise TypeError("toggle_selection_visible target must be a Scene")
    if not ids:
        raise ValueError("select at least one node")
    nodes: list[Node] = []
    seen: set[str] = set()
    for node_id in ids:
        if node_id in seen:
            continue
        seen.add(node_id)
        node = scene.find_by_id(node_id)
        if node is None:
            raise KeyError(f"no node {node_id!r}")
        if node is scene.root:
            raise ValueError("cannot edit the scene root")
        nodes.append(node)
    for node in nodes:
        node.visible = not node.visible
    return nodes


def delete_selection(scene: Scene, ids: list[str]) -> Node:
    """Delete all top-level selected nodes and return a surviving parent."""
    if not isinstance(scene, Scene):
        raise TypeError("delete_selection target must be a Scene")
    if not ids:
        raise ValueError("select at least one node")
    roots = _top_level_selected(scene, ids)
    deleted_parent: Node | None = None
    seen_links: set[PrefabLink] = set()
    for node in roots:
        if node.parent is None:
            continue
        link = node.prefab_link
        if link is not None:
            if link in seen_links:
                continue
            seen_links.add(link)
        deleted_parent = delete_node(scene, node)
    return deleted_parent if deleted_parent is not None else scene.root

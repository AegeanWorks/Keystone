"""Component schema and node-snapshot helpers for the local web console.

These functions describe component schemas and capture/restore node payloads.
They are kept separate from the large scene-edit module.
"""

from __future__ import annotations

import copy
from collections.abc import Mapping
from dataclasses import MISSING, fields, is_dataclass, replace

from keystone.asset_io import rebind_payload
from keystone.component_codec import ComponentTypes
from keystone.geometry import Material
from keystone.lifecycle import lifecycle_hooks
from keystone.prefab import Prefab
from keystone.scene import Node, Scene


def _type_name(value: object) -> str:
    return value.__name__ if isinstance(value, type) else str(value)


def component_schemas(
    component_types: ComponentTypes | None,
) -> dict[str, dict[str, object]]:
    """Return JSON-safe field hints for every game component type."""
    if not component_types:
        return {}
    schemas: dict[str, dict[str, object]] = {}
    for name in sorted(component_types):
        component_type = component_types[name]
        if not is_dataclass(component_type):
            schemas[name] = {
                "fields": [],
                "note": "custom to_dict/from_dict codec",
                "lifecycle": list(lifecycle_hooks(component_type)),
            }
            continue
        fields_list: list[dict[str, object]] = []
        for item in fields(component_type):
            required = item.default is MISSING and item.default_factory is MISSING
            default: object = None
            if item.default is not MISSING:
                default = (
                    item.default
                    if isinstance(item.default, (str, int, float, bool, type(None)))
                    else repr(item.default)
                )
            elif item.default_factory is not MISSING:
                default = "<factory>"
            fields_list.append(
                {
                    "name": item.name,
                    "type": _type_name(item.type),
                    "required": required,
                    "default": default if not required else None,
                }
            )
        schemas[name] = {
            "fields": fields_list,
            "lifecycle": list(lifecycle_hooks(component_type)),
        }
    return schemas


def _node_snapshot(node: Node) -> dict[str, object]:
    return {
        "name": node.name,
        "transform": node.transform,
        "mesh": node.mesh,
        "material": node.material,
        "sprite": node.sprite,
        "visible": node.visible,
        "id": node.id,
        "tags": set(node.tags),
        "layer": node.layer,
        "components": copy.deepcopy(node.components),
        "prefab_link": node.prefab_link,
        "prefab_base": copy.deepcopy(node.prefab_base),
        "scene_group": node.scene_group,
        "children": [_node_snapshot(child) for child in node.children],
    }


def _snapshot_nodes(scene: Scene) -> list[dict[str, object]]:
    list(scene.traverse())
    return [_node_snapshot(child) for child in scene.root.children]


def _node_from_snapshot(data: Mapping[str, object]) -> Node:
    children = data["children"]
    if not isinstance(children, list):
        raise TypeError("editor snapshot children must be a list")
    node = Node(
        data["name"],
        transform=data["transform"],
        mesh=data["mesh"],
        material=data["material"],
        sprite=data.get("sprite"),
        visible=data["visible"],
        id=data["id"],
        tags=set(data["tags"]),
        layer=data["layer"],
        components=copy.deepcopy(data["components"]),
        prefab_link=data.get("prefab_link"),
        prefab_base=data.get("prefab_base"),
        scene_group=data.get("scene_group"),
    )
    for child in children:
        node.add_child(_node_from_snapshot(child))
    return node


def _restore_nodes(scene: Scene, snapshot: list[dict[str, object]]) -> None:
    for child in list(scene.root.children):
        scene.root.remove_child(child)
    for item in snapshot:
        scene.root.add_child(_node_from_snapshot(item))
    list(scene.traverse())


def _clear_node_payloads(node: Node, payload_ids: set[int]) -> int:
    cleared = 0
    if node.mesh is not None and id(node.mesh) in payload_ids:
        node.mesh = None
        cleared += 1
    material = node.material
    if material is not None and id(material) in payload_ids:
        node.material = None
        cleared += 1
    elif (
        isinstance(material, Material)
        and material.texture is not None
        and id(material.texture) in payload_ids
    ):
        node.material = replace(material, texture=None)
        cleared += 1
    for child in node.children:
        cleared += _clear_node_payloads(child, payload_ids)
    return cleared


def clear_clipboard_payloads(
    clipboard: Prefab | None, payload_ids: set[int]
) -> int:
    """Remove forgotten payloads from the selection clipboard."""
    if clipboard is None:
        return 0
    if not isinstance(payload_ids, (set, frozenset)):
        raise TypeError("payload ids must be a set")
    return sum(
        _clear_node_payloads(root, set(payload_ids))
        for root in clipboard.roots
    )


def _count_node_payloads(node: Node, payload_ids: set[int]) -> int:
    count = 0
    if node.mesh is not None and id(node.mesh) in payload_ids:
        count += 1
    material = node.material
    if material is not None and id(material) in payload_ids or (
        isinstance(material, Material)
        and material.texture is not None
        and id(material.texture) in payload_ids
    ):
        count += 1
    for child in node.children:
        count += _count_node_payloads(child, payload_ids)
    return count


def count_prefab_payloads(
    prefab: Prefab | None, payload_ids: set[int]
) -> int:
    """Count matching payload references in one detached prefab or clipboard."""
    if prefab is None:
        return 0
    if not isinstance(payload_ids, (set, frozenset)):
        raise TypeError("payload ids must be a set")
    return sum(
        _count_node_payloads(root, set(payload_ids))
        for root in prefab.roots
    )


def _rebind_snapshot_nodes(
    nodes: list[object], replacements: Mapping[int, object]
) -> int:
    rebound = 0
    for data in nodes:
        if not isinstance(data, dict):
            continue
        mesh, changed = rebind_payload(data.get("mesh"), replacements)
        if changed:
            data["mesh"] = mesh
            rebound += 1
        material, changed = rebind_payload(data.get("material"), replacements)
        if changed:
            data["material"] = material
            rebound += 1
        children = data.get("children")
        if isinstance(children, list):
            rebound += _rebind_snapshot_nodes(children, replacements)
    return rebound


def _count_snapshot_payloads(
    nodes: list[object], payload_ids: set[int]
) -> int:
    count = 0
    for data in nodes:
        if not isinstance(data, dict):
            continue
        if data.get("mesh") is not None and id(data["mesh"]) in payload_ids:
            count += 1
        material = data.get("material")
        if material is not None and id(material) in payload_ids or (
            isinstance(material, Material)
            and material.texture is not None
            and id(material.texture) in payload_ids
        ):
            count += 1
        children = data.get("children")
        if isinstance(children, list):
            count += _count_snapshot_payloads(children, payload_ids)
    return count


def _clear_snapshot_payloads(
    nodes: list[object], payload_ids: set[int]
) -> int:
    cleared = 0
    for data in nodes:
        if not isinstance(data, dict):
            continue
        if data.get("mesh") is not None and id(data["mesh"]) in payload_ids:
            data["mesh"] = None
            cleared += 1
        material = data.get("material")
        if material is not None and id(material) in payload_ids:
            data["material"] = None
            cleared += 1
        elif (
            isinstance(material, Material)
            and material.texture is not None
            and id(material.texture) in payload_ids
        ):
            data["material"] = replace(material, texture=None)
            cleared += 1
        children = data.get("children")
        if isinstance(children, list):
            cleared += _clear_snapshot_payloads(children, payload_ids)
    return cleared

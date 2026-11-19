"""Prefab-override path and field-copy helpers for the local web console.

These helpers resolve a node's path inside a prefab and copy individual fields
between a template and an instance. They are kept separate from the large
scene-edit module so the override resource can be reviewed on its own.
"""

from __future__ import annotations

import copy

from keystone.scene import Node, Transform


def _node_path(
    roots: tuple[Node, ...], target: Node
) -> tuple[int, ...] | None:
    def find(node: Node, path: tuple[int, ...]) -> tuple[int, ...] | None:
        if node is target:
            return path
        for index, child in enumerate(node.children):
            found = find(child, path + (index,))
            if found is not None:
                return found
        return None

    for root_index, root in enumerate(roots):
        found = find(root, (root_index,))
        if found is not None:
            return found
    return None


def _follow_path(roots: tuple[Node, ...], path: tuple[int, ...]) -> Node:
    node = roots[path[0]]
    for index in path[1:]:
        node = node.children[index]
    return node


def _copy_node_field(source: Node, target: Node, field: str) -> None:
    if field == "name":
        target.name = source.name
    elif field == "visible":
        target.visible = source.visible
    elif field == "tags":
        target.tags = set(source.tags)
    elif field == "layer":
        target.layer = source.layer
    elif field == "transform.position":
        target.transform = Transform(
            position=source.transform.position,
            rotation=target.transform.rotation,
            scale=target.transform.scale,
        )
    elif field == "transform.rotation":
        target.transform = Transform(
            position=target.transform.position,
            rotation=source.transform.rotation,
            scale=target.transform.scale,
        )
    elif field == "transform.scale":
        target.transform = Transform(
            position=target.transform.position,
            rotation=target.transform.rotation,
            scale=source.transform.scale,
        )
    elif field == "mesh":
        target.mesh = source.mesh
    elif field == "material":
        target.material = source.material
    elif field.startswith("components."):
        type_name = field.split(".", 1)[1]
        found = False
        source_component: object | None = None
        for component_type, component in source.components.items():
            if component_type.__name__ == type_name:
                found = True
                source_component = component
                break
        for existing_type in list(target.components):
            if existing_type.__name__ == type_name:
                target.components.pop(existing_type)
        if found:
            target.components[type(source_component)] = copy.deepcopy(
                source_component
            )
    else:
        raise ValueError(f"unknown override field {field!r}")

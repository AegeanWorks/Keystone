"""Node-authoring helpers for the local web console.

These functions create, edit and remove scene nodes and their components.
They are kept separate from the large scene-edit module.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.component_codec import ComponentTypes, component_from_dict
from keystone.prefab import Prefab
from keystone.scene import Node, Scene, Sprite, Transform
from keystone.web.asset_routes import _asset_payload
from keystone.web.scene_settings_routes import (
    _finite_number,
    _node_id,
    _node_name,
    _node_tags,
    _payload_vec3,
    _transform_from_payload,
    _unknown_keys,
)

prefab_instance_roots = None


def find_node(scene: Scene, node_id: str) -> Node:
    if not isinstance(node_id, str) or not node_id.strip():
        raise ValueError("node id must be a non-blank string")
    node = scene.find_by_id(node_id)
    if node is None:
        raise KeyError(f"no scene node {node_id!r}")
    return node


def create_node(
    scene: Scene,
    payload: Mapping[str, object],
    parent: Node | None = None,
    registry: object | None = None,
) -> Node:
    """Create, validate and attach one node from an editor payload."""
    if not isinstance(scene, Scene):
        raise TypeError("create_node target must be a Scene")
    if not isinstance(payload, Mapping):
        raise TypeError("create_node payload must be a mapping")
    if parent is not None and not isinstance(parent, Node):
        raise TypeError("create_node parent must be a Node or None")
    visible = payload.get("visible", True)
    if not isinstance(visible, bool):
        raise TypeError("node visible must be a boolean")
    layer = payload.get("layer", "default")
    if not isinstance(layer, str) or not layer:
        raise ValueError("node layer must be a non-empty string")
    node = Node(
        _node_name(payload.get("name"), "node"),
        transform=_transform_from_payload(payload, None),
        mesh=_asset_payload(registry, payload.get("mesh"), "mesh", "node mesh"),
        material=_asset_payload(registry, payload.get("material"), "material", "node material"),
        visible=visible,
        id=_node_id(payload.get("id")),
        tags=_node_tags(payload.get("tags")),
        layer=layer,
    )
    if parent is None:
        scene.add(node)
    else:
        parent.add_child(node)
    list(scene.traverse())
    return node


def delete_node(scene: Scene, node: Node) -> Node:
    """Detach one node subtree or its whole prefab instance and return the parent."""
    if not isinstance(scene, Scene):
        raise TypeError("delete_node target must be a Scene")
    if node is scene.root:
        raise ValueError("cannot delete the scene root")
    if node.parent is None:
        raise ValueError("node is not attached to this scene")
    link = node.prefab_link
    if link is not None:
        roots = prefab_instance_roots(scene, link)
        parent = roots[0].parent
        if parent is None:
            raise ValueError("prefab instance root is detached")
        for root in roots:
            parent.remove_child(root)
        return parent
    parent = node.parent
    parent.remove_child(node)
    return parent


def duplicate_node(scene: Scene, node: Node, name: str | None = None) -> Node:
    """Clone one node subtree as a sibling with fresh scene-allocated ids."""
    if not isinstance(scene, Scene):
        raise TypeError("duplicate_node target must be a Scene")
    if node is scene.root or node.parent is None:
        raise ValueError("cannot duplicate a detached node")
    if name is not None and (not isinstance(name, str) or not name.strip()):
        raise ValueError("duplicate name must be a non-blank string or null")
    roots = Prefab.from_node(node, name="duplicate").instantiate(scene, parent=node.parent)
    list(scene.traverse())
    clone = roots[0]
    clone.name = name if name is not None else (f"{node.name} copy" if node.name else "copy")
    return clone


def reparent_node(scene: Scene, node: Node, parent: Node | None) -> Node:
    """Move one node subtree or its whole prefab instance below a new parent."""
    if not isinstance(scene, Scene):
        raise TypeError("reparent_node target must be a Scene")
    if node is scene.root or node.parent is None:
        raise ValueError("cannot reparent a detached node")
    if parent is not None and not isinstance(parent, Node):
        raise TypeError("reparent parent must be a Node or None")
    target = scene.root if parent is None else parent
    link = node.prefab_link
    roots = prefab_instance_roots(scene, link) if link is not None else [node]
    for root in roots:
        if target is root or root.is_ancestor_of(target):
            raise ValueError("cannot move a prefab instance into itself")
    for root in roots:
        target.add_child(root)
    list(scene.traverse())
    return node


def transform_from_payload(node: Node, payload: dict) -> Transform:
    if not isinstance(payload, Mapping):
        raise TypeError("transform payload must be a mapping")
    return _transform_from_payload(payload, node.transform)


def _sprite_from_payload(value: object, base: object) -> object:
    """Build a Sprite from an editor payload, or None to clear it.

    Partial payloads update the fields they name, so an editor can change the
    colour of an existing sprite without restating its size.
    """
    if value is None:
        return None
    if not isinstance(value, Mapping):
        raise TypeError("node sprite must be a mapping or null")
    _unknown_keys(value, {"size", "color", "alpha"}, "node sprite")
    current = base if isinstance(base, Sprite) else Sprite()
    size = current.size
    color = current.color
    alpha = current.alpha
    if "size" in value:
        size = _finite_number(value.get("size"), "sprite size")
    if "color" in value:
        color = _payload_vec3(value.get("color"), "sprite color")
    if "alpha" in value:
        alpha = _finite_number(value.get("alpha"), "sprite alpha")
    return Sprite(size=size, color=color, alpha=alpha)


def set_node_properties(node: Node, payload: Mapping[str, object]) -> Node:
    """Update a node's name, visibility, tags, layer or sprite atomically."""
    if not isinstance(node, Node):
        raise TypeError("set_node target must be a Node")
    if not isinstance(payload, Mapping):
        raise TypeError("set_node payload must be a mapping")
    fields = [
        name
        for name in ("name", "visible", "tags", "layer", "sprite")
        if name in payload
    ]
    if not fields:
        raise ValueError("set_node needs name, visible, tags, layer or sprite")
    name = node.name
    visible = node.visible
    tags = set(node.tags)
    layer = node.layer
    sprite = node.sprite
    if "name" in payload:
        value = payload.get("name")
        if not isinstance(value, str) or not value.strip():
            raise ValueError("node name must be a non-blank string")
        name = value
    if "visible" in payload:
        value = payload.get("visible")
        if not isinstance(value, bool):
            raise TypeError("node visible must be a boolean")
        visible = value
    if "tags" in payload:
        tags = _node_tags(payload.get("tags"))
    if "layer" in payload:
        value = payload.get("layer")
        if not isinstance(value, str) or not value:
            raise ValueError("node layer must be a non-empty string")
        layer = value
    if "sprite" in payload:
        sprite = _sprite_from_payload(payload.get("sprite"), node.sprite)
    node.name = name
    node.visible = visible
    node.tags = tags
    node.layer = layer
    node.sprite = sprite
    return node


def set_component(
    node: Node,
    type_name: object,
    data: object,
    component_types: ComponentTypes | None,
) -> object:
    """Decode and add/replace one component on a node."""
    if not isinstance(node, Node):
        raise TypeError("set_component target must be a Node")
    if not isinstance(type_name, str) or not type_name.strip():
        raise ValueError("component type must be a non-blank string")
    if component_types is None:
        raise ValueError("the game does not expose component_types")
    if type_name not in component_types:
        raise ValueError(f"unknown component type {type_name!r}")
    component = component_from_dict(
        {"type": type_name, "data": data}, component_types
    )
    node.components[type(component)] = component
    return component


def remove_component(
    node: Node,
    type_name: object,
    component_types: ComponentTypes | None,
) -> object:
    """Remove one named component from a node."""
    if not isinstance(node, Node):
        raise TypeError("remove_component target must be a Node")
    if not isinstance(type_name, str) or not type_name.strip():
        raise ValueError("component type must be a non-blank string")
    if component_types is None or type_name not in component_types:
        raise ValueError(f"unknown component type {type_name!r}")
    component_type = component_types[type_name]
    component = node.components.pop(component_type, None)
    if component is None:
        raise ValueError(f"node {node.id or node.name!r} has no {type_name} component")
    return component


def assign_assets(
    node: Node,
    payload: Mapping[str, object],
    registry: object | None,
) -> Node:
    """Assign or clear a node's mesh/material through registry asset ids."""
    if not isinstance(node, Node):
        raise TypeError("assign_assets target must be a Node")
    if not isinstance(payload, Mapping):
        raise TypeError("assign_assets payload must be a mapping")
    fields = [name for name in ("mesh", "material") if name in payload]
    if not fields:
        raise ValueError("assign_assets needs a mesh or material field")
    if "mesh" in payload:
        node.mesh = _asset_payload(registry, payload.get("mesh"), "mesh", "node mesh")
    if "material" in payload:
        node.material = _asset_payload(
            registry, payload.get("material"), "material", "node material"
        )
    return node

"""Scene-group authoring helpers for the local web console.

These functions clone, add, unload and save scene groups. They are kept
separate from the large scene-edit module so the scene-group resource can be
reviewed on its own.
"""

from __future__ import annotations

import copy
from collections.abc import Mapping

from keystone.scene import Node, Scene, SceneGroup
from keystone.scene_library import SceneLibrary
from keystone.scene_snapshot import SCENE_SNAPSHOT_VERSION, scene_from_dict


def _clone_scene_node(node: Node) -> Node:
    clone = Node(
        node.name,
        transform=node.transform,
        mesh=node.mesh,
        material=node.material,
        visible=node.visible,
        id=node.id,
        tags=set(node.tags),
        layer=node.layer,
        components=copy.deepcopy(node.components),
        prefab_link=node.prefab_link,
        prefab_base=(
            copy.deepcopy(node.prefab_base)
            if node.prefab_base is not None
            else None
        ),
        scene_group=node.scene_group,
    )
    for child in node.children:
        clone.add_child(_clone_scene_node(child))
    return clone


def scene_group_document(scene: Scene) -> list[dict[str, object]]:
    """Return one JSON-safe entry for every additive scene group container."""
    groups: list[dict[str, object]] = []
    for node in scene.traverse():
        group = node.scene_group
        if group is None:
            continue
        parent = node.parent
        groups.append(
            {
                "id": node.id,
                "name": group.name,
                "parent_id": (
                    parent.id
                    if parent is not None and parent is not scene.root
                    else None
                ),
                "node_count": max(0, sum(1 for _ in node.traverse()) - 1),
                "roots": [child.id for child in node.children],
                "camera": copy.deepcopy(group.camera),
                "environment": copy.deepcopy(group.environment),
            }
        )
    return groups


def _rename_colliding_ids(node: Node, used: set[str]) -> None:
    if node.id:
        base = node.id
        candidate = base
        counter = 2
        while candidate in used:
            candidate = f"{base}-{counter}"
            counter += 1
        node.id = candidate
        used.add(candidate)
    for child in node.children:
        _rename_colliding_ids(child, used)


def add_scene(
    scene: Scene,
    name: str,
    library: SceneLibrary,
    parent: Node | None = None,
) -> Node:
    """Add one saved scene as a named child group of the current scene."""
    if not isinstance(scene, Scene):
        raise TypeError("add_scene target must be a Scene")
    if not isinstance(name, str) or not name.strip():
        raise ValueError("scene name must be a non-blank string")
    if not isinstance(library, SceneLibrary):
        raise TypeError("add_scene needs a SceneLibrary")
    if parent is not None and not isinstance(parent, Node):
        raise TypeError("scene group parent must be a Node or None")
    loaded = library.load(name)
    data = library.document(name)
    camera = data.get("camera")
    environment = data.get("environment")
    container = Node(
        name,
        transform=loaded.root.transform,
        visible=loaded.root.visible,
        scene_group=SceneGroup(
            name,
            copy.deepcopy(dict(camera))
            if isinstance(camera, Mapping)
            else None,
            copy.deepcopy(dict(environment))
            if isinstance(environment, Mapping)
            else None,
        ),
    )
    used = {node.id for node in scene.traverse() if node.id}
    for root in loaded.root.children:
        clone = _clone_scene_node(root)
        _rename_colliding_ids(clone, used)
        container.add_child(clone)
    target = scene.root if parent is None else parent
    if target is scene.root:
        scene.add(container)
    else:
        target.add_child(container)
    list(scene.traverse())
    return container


def unload_scene(scene: Scene, node: Node) -> Node:
    """Remove one scene group container and return its former parent."""
    if not isinstance(scene, Scene):
        raise TypeError("unload_scene target must be a Scene")
    if node is scene.root or node.parent is None:
        raise ValueError("cannot unload a detached node")
    if node.scene_group is None:
        raise ValueError("node is not a scene group")
    parent = node.parent
    parent.remove_child(node)
    return parent


def _copy_scene_settings(source: Scene, target: Scene) -> None:
    target.camera.position = source.camera.position
    target.camera.yaw = source.camera.yaw
    target.camera.pitch = source.camera.pitch
    target.camera.fov_y = source.camera.fov_y
    target.camera.near = source.camera.near
    target.camera.far = source.camera.far
    target.light = source.light
    target.point_lights = list(source.point_lights)
    target.shadow = source.shadow
    target.color = source.color
    target.post = source.post
    target.bloom = source.bloom
    target.sprite = source.sprite
    target.culling = source.culling
    target.ambient = source.ambient
    target.background = source.background
    target.sky = source.sky
    target.fog_density = source.fog_density


def save_scene_group(
    scene: Scene,
    node: Node,
    library: SceneLibrary,
    name: str | None = None,
) -> str:
    """Write one scene group's children, settings and transform back to a library scene."""
    if not isinstance(scene, Scene):
        raise TypeError("save_scene_group target must be a Scene")
    if not isinstance(library, SceneLibrary):
        raise TypeError("save_scene_group needs a SceneLibrary")
    group = node.scene_group
    if group is None:
        raise ValueError("node is not a scene group")
    target_name = name if name is not None else group.name
    if not isinstance(target_name, str) or not target_name.strip():
        raise ValueError("scene name must be a non-blank string")
    library.path_for(target_name)
    temp = Scene()
    if group.camera is not None or group.environment is not None:
        source = scene_from_dict(
            {
                "schema": SCENE_SNAPSHOT_VERSION,
                "nodes": [],
                "camera": group.camera or {},
                "environment": group.environment or {},
            },
            library.registry,
            library.component_types,
        )
        _copy_scene_settings(source, temp)
    else:
        _copy_scene_settings(scene, temp)
    temp.root.transform = node.transform
    temp.root.visible = node.visible
    for child in node.children:
        temp.add(_clone_scene_node(child))
    library.save(target_name, temp)
    if target_name != group.name:
        node.scene_group = SceneGroup(
            target_name,
            camera=group.camera,
            environment=group.environment,
        )
        node.name = target_name
    return target_name

"""Prefab save and instance authoring helpers for the web console.

These functions save prefabs and insert/revert/apply instances in a Scene.
They are kept separate from the large scene-edit module.
"""

from __future__ import annotations

from keystone.prefab import Prefab
from keystone.scene import Node, PrefabLink, Scene

seed_instance_baselines = None


def save_prefab(scene: Scene, node: Node, name: str, prefabs: dict[str, Prefab]) -> Prefab:
    if not isinstance(name, str) or not name.strip():
        raise ValueError("prefab name must be a non-blank string")
    prefab = Prefab.from_node(node, name=name)
    prefabs[name] = prefab
    return prefab


def save_prefab_nodes(
    nodes: list[Node] | tuple[Node, ...],
    name: str,
    prefabs: dict[str, Prefab],
) -> tuple[Prefab, list[Node]]:
    """Capture top-level selected roots as one multi-root prefab."""
    if not isinstance(name, str) or not name.strip():
        raise ValueError("prefab name must be a non-blank string")
    if not isinstance(nodes, (list, tuple)) or not nodes:
        raise ValueError("prefab needs at least one source node")
    ordered: list[Node] = []
    seen: set[int] = set()
    for node in nodes:
        if not isinstance(node, Node):
            raise TypeError("prefab sources must be Node instances")
        marker = id(node)
        if marker not in seen:
            seen.add(marker)
            ordered.append(node)
    node_ids = {id(node) for node in ordered}
    roots: list[Node] = []
    for node in ordered:
        current = node.parent
        nested = False
        while current is not None:
            if id(current) in node_ids:
                nested = True
                break
            current = current.parent
        if not nested:
            roots.append(node)
    if not roots:
        raise ValueError("prefab needs at least one top-level source node")
    parent = roots[0].parent
    if any(root.parent is not parent for root in roots):
        raise ValueError("multi-root prefab sources must share a parent")
    prefab = Prefab.from_nodes(roots, name=name)
    prefabs[name] = prefab
    return prefab, roots


def _next_instance_prefix(scene: Scene, name: str) -> str:
    used = {
        node.prefab_link.instance
        for node in scene.traverse()
        if node.prefab_link is not None
    }
    candidate = name
    counter = 2
    while candidate in used:
        candidate = f"{name}-{counter}"
        counter += 1
    return candidate


def _prefab_instance_roots(scene: Scene, link: PrefabLink) -> list[Node]:
    roots = [node for node in scene.traverse() if node.prefab_link == link]
    if not roots:
        raise KeyError(f"no prefab instance {link.instance!r} in the scene")
    parent = roots[0].parent
    if parent is None:
        raise ValueError("prefab instance root is detached")
    if any(node.parent is not parent for node in roots):
        raise ValueError("prefab instance roots must share a parent")
    return [node for node in parent.children if node in roots]


def insert_prefab(
    scene: Scene,
    prefabs: dict[str, Prefab],
    name: str,
    parent: Node | None,
    instance: str | None,
    registry: object | None = None,
) -> list[Node]:
    if not isinstance(name, str) or not name.strip():
        raise ValueError("prefab name must be a non-blank string")
    if name not in prefabs:
        raise KeyError(f"no saved prefab {name!r}")
    prefab = prefabs[name]
    prefix = instance if instance is not None else _next_instance_prefix(scene, name)
    roots = prefab.instantiate(scene, parent=parent, instance=prefix)
    link = PrefabLink(name, prefix)
    for root in roots:
        root.prefab_link = link
    # Materialize IDs for instances attached below a non-root parent.
    list(scene.traverse())
    seed_instance_baselines(roots, registry)
    return roots


def revert_prefab_instance(
    scene: Scene,
    node: Node,
    prefabs: dict[str, Prefab],
    registry: object | None = None,
) -> list[Node]:
    """Replace the linked instance group with a fresh prefab template."""
    link = node.prefab_link
    if link is None:
        raise ValueError("node is not a prefab instance")
    prefab = prefabs.get(link.name)
    if prefab is None:
        raise KeyError(f"no saved prefab {link.name!r}")
    roots = _prefab_instance_roots(scene, link)
    parent = roots[0].parent
    if parent is None:
        raise ValueError("prefab instance root is detached")
    index = min(parent.children.index(root) for root in roots)
    for root in roots:
        parent.remove_child(root)
    created = prefab.instantiate(scene, parent=parent, instance=link.instance)
    for root in created:
        root.prefab_link = link
    for offset, root in enumerate(created):
        parent.children.remove(root)
        parent.children.insert(index + offset, root)
        root.parent = parent
    list(scene.traverse())
    seed_instance_baselines(created, registry)
    return created


def apply_prefab_instance(
    scene: Scene,
    node: Node,
    prefabs: dict[str, Prefab],
    registry: object | None = None,
) -> Prefab:
    """Capture the linked instance group as the new prefab definition."""
    link = node.prefab_link
    if link is None:
        raise ValueError("node is not a prefab instance")
    roots = _prefab_instance_roots(scene, link)
    prefab = Prefab.from_nodes(roots, name=link.name)
    prefabs[link.name] = prefab
    return prefab

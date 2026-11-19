"""Prefab baseline and override-id helpers for the web console.

These functions seed baselines, map templates and normalise override ids.
They are kept separate from the large scene-edit module.
"""

from __future__ import annotations

from keystone.component_codec import component_to_dict
from keystone.prefab import Prefab
from keystone.scene import Node, PrefabLink, Scene
from keystone.web.asset_routes import _payload_id

prefab_instance_roots = None


def seed_prefab_instance_baselines(
    scene: Scene,
    node: Node,
    registry: object | None = None,
) -> int:
    """Rebase one applied group after its prefab write succeeds.

    Nested groups keep their own baselines; only the applied group is rebased.
    """
    link = node.prefab_link
    if link is None:
        raise ValueError("node is not a prefab instance")
    roots = prefab_instance_roots(scene, link)
    return _seed_node_baselines(_instance_nodes(roots), registry)


def rename_prefab_links(scene: Scene, old: str, new: str) -> int:
    """Point every instance link at a renamed prefab; return the updates made."""
    updated = 0
    for node in scene.traverse():
        link = node.prefab_link
        if link is not None and link.name == old:
            node.prefab_link = PrefabLink(new, link.instance)
            updated += 1
    return updated


def _instance_groups(scene: Scene) -> dict[PrefabLink, list[Node]]:
    groups: dict[PrefabLink, list[Node]] = {}
    for node in scene.traverse():
        link = node.prefab_link
        if link is not None:
            groups.setdefault(link, []).append(node)
    ordered: dict[PrefabLink, list[Node]] = {}
    for link, roots in groups.items():
        parent = roots[0].parent
        if parent is not None and all(root.parent is parent for root in roots):
            ordered[link] = [node for node in parent.children if node in roots]
        else:
            ordered[link] = roots
    return ordered


def _containing_instance_link(node: Node) -> PrefabLink | None:
    current: Node | None = node
    while current is not None:
        if current.prefab_link is not None:
            return current.prefab_link
        current = current.parent
    return None


def _node_override_values(
    node: Node, registry: object | None
) -> dict[str, object]:
    transform = node.transform
    values: dict[str, object] = {
        "name": node.name,
        "visible": node.visible,
        "tags": sorted(node.tags),
        "layer": node.layer,
        "transform.position": [
            transform.position.x,
            transform.position.y,
            transform.position.z,
        ],
        "transform.rotation": [
            transform.rotation.x,
            transform.rotation.y,
            transform.rotation.z,
            transform.rotation.w,
        ],
        "transform.scale": [
            transform.scale.x,
            transform.scale.y,
            transform.scale.z,
        ],
    }
    if registry is not None:
        values["mesh"] = _payload_id(registry, node.mesh, "mesh")
        values["material"] = _payload_id(registry, node.material, "material")
    values["sprite"] = node.sprite.to_dict() if node.sprite is not None else None
    for component_type, component in sorted(
        node.components.items(),
        key=lambda item: (item[0].__module__, item[0].__qualname__),
    ):
        name = component_type.__name__
        try:
            values[f"components.{name}"] = component_to_dict(component)["data"]
        except (TypeError, ValueError) as exc:
            values[f"components.{name}"] = {"error": str(exc)}
    return values


def _seed_node_baselines(nodes: list[Node], registry: object | None) -> int:
    """Record each supplied node's current values as its override baseline."""
    seeded = 0
    for node in nodes:
        node.prefab_base = _node_override_values(node, registry)
        seeded += 1
    return seeded


def _seed_instance_baselines(roots: list[Node], registry: object | None) -> int:
    """Record a fresh instance subtree, including nested groups, as its baseline."""
    return _seed_node_baselines(
        [node for root in roots for node in root.traverse()], registry
    )


def _instance_nodes(roots: list[Node]) -> list[Node]:
    """Return instance nodes without descending into nested prefab groups."""
    nodes: list[Node] = []
    stack = list(roots)
    while stack:
        node = stack.pop()
        nodes.append(node)
        for child in node.children:
            if child.prefab_link is not None:
                continue
            stack.append(child)
    return nodes


def _map_prefab_templates(
    prefab: Prefab, roots: list[Node], link: PrefabLink
) -> list[tuple[Node, Node]]:
    """Map template and instance nodes by their stable id suffix."""
    templates = {
        node.id: node
        for root in prefab.roots
        for node in root.traverse()
        if node.id
    }
    prefix = f"{link.instance}:"
    pairs: list[tuple[Node, Node]] = []
    for node in _instance_nodes(roots):
        if not node.id.startswith(prefix):
            continue
        template = templates.get(node.id[len(prefix):])
        if template is not None:
            pairs.append((template, node))
    return pairs


def normalize_prefab_edit_ids(scene: Scene, link: PrefabLink) -> int:
    """Give edit-mode nodes unique ids that survive template normalization."""
    roots = prefab_instance_roots(scene, link)
    nodes = _instance_nodes(roots)
    used = {item.id for item in scene.traverse() if item.id}
    prefix = f"{link.instance}:"
    changed = 0
    for node in nodes:
        if node.id.startswith(prefix):
            continue
        base = node.id or "node"
        candidate = f"{prefix}{base}"
        counter = 2
        while candidate in used:
            candidate = f"{prefix}{base}-{counter}"
            counter += 1
        if node.id:
            used.discard(node.id)
        node.id = candidate
        used.add(candidate)
        changed += 1
    return changed

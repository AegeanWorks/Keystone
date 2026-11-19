"""Capture and apply prefab overrides for the local web console.

These helpers compare an instance with its template and apply field-level
overrides. ``node_override_values`` is injected by keystone.web.editor after
import to keep this module free of an editor import cycle.
"""

from __future__ import annotations

import copy
from collections.abc import Mapping

from keystone.math3d import Quat, Vec3
from keystone.scene import Node, Scene, Sprite, Transform

_MISSING = object()

node_override_values = None
finite_array = None
instance_groups = None


def _capture_instance_overrides(
    roots: list[Node], registry: object | None
) -> dict[str, tuple[dict[str, object], dict[str, object]]]:
    """Capture field values that differ from each node's stored baseline."""
    captured: dict[str, tuple[dict[str, object], dict[str, object]]] = {}
    for root in roots:
        for node in root.traverse():
            base = node.prefab_base
            if base is None:
                continue
            current = node_override_values(node, registry)
            fields: dict[str, object] = {}
            for field in sorted(set(base) | set(current)):
                if registry is None and field in ("mesh", "material"):
                    continue
                if (
                    field in base
                    and field in current
                    and base[field] == current[field]
                ):
                    continue
                fields[field] = current.get(field, _MISSING)
            if not fields:
                continue
            components: dict[str, object] = {}
            for field in fields:
                if not field.startswith("components.") or field not in current:
                    continue
                type_name = field.split(".", 1)[1]
                for component_type, component in node.components.items():
                    if component_type.__name__ == type_name:
                        components[field] = copy.deepcopy(component)
                        break
            captured[node.id] = (fields, components)
    return captured


def _apply_override_value(
    node: Node,
    field: str,
    value: object,
    component: object | None,
    registry: object | None,
) -> bool:
    """Apply one captured override field to a freshly instantiated node."""
    if value is _MISSING:
        if not field.startswith("components."):
            return False
        type_name = field.split(".", 1)[1]
        for component_type in list(node.components):
            if component_type.__name__ == type_name:
                node.components.pop(component_type)
        return True
    if field == "name":
        if not isinstance(value, str) or not value.strip():
            return False
        node.name = value
        return True
    if field == "visible":
        if not isinstance(value, bool):
            return False
        node.visible = value
        return True
    if field == "tags":
        if not isinstance(value, (list, tuple)) or any(
            not isinstance(tag, str) or not tag for tag in value
        ):
            return False
        node.tags = set(value)
        return True
    if field == "layer":
        if not isinstance(value, str) or not value:
            return False
        node.layer = value
        return True
    if field == "sprite":
        if value is None:
            node.sprite = None
            return True
        try:
            node.sprite = Sprite.from_dict(value)
        except (TypeError, ValueError):
            return False
        return True
    if field == "transform.position":
        position = finite_array(value, 3, "override position")
        node.transform = Transform(
            Vec3(*position),
            node.transform.rotation,
            node.transform.scale,
        )
        return True
    if field == "transform.rotation":
        x, y, z, w = finite_array(value, 4, "override rotation")
        node.transform = Transform(
            node.transform.position,
            Quat(w, x, y, z),
            node.transform.scale,
        )
        return True
    if field == "transform.scale":
        scale = finite_array(value, 3, "override scale")
        node.transform = Transform(
            node.transform.position,
            node.transform.rotation,
            Vec3(*scale),
        )
        return True
    if field in ("mesh", "material"):
        if value is None:
            setattr(node, field, None)
            return True
        if registry is None or not isinstance(value, str):
            return False
        record = registry.require(value)  # type: ignore[union-attr]
        if getattr(record, "kind", None) != field:
            return False
        setattr(node, field, getattr(record, "payload", None))
        return True
    if field.startswith("components."):
        if component is None:
            return False
        type_name = field.split(".", 1)[1]
        for component_type in list(node.components):
            if component_type.__name__ == type_name:
                node.components.pop(component_type)
        node.components[type(component)] = copy.deepcopy(component)
        return True
    return False


def _apply_instance_overrides(
    nodes_by_id: Mapping[str, Node],
    captured: Mapping[str, tuple[dict[str, object], dict[str, object]]],
    registry: object | None,
) -> tuple[int, int]:
    """Reapply captured overrides after a refresh; return preserved/dropped."""
    preserved = 0
    dropped = 0
    for node_id, (override_fields, components) in captured.items():
        node = nodes_by_id.get(node_id)
        if node is None:
            dropped += len(override_fields)
            continue
        for field, value in override_fields.items():
            try:
                applied = _apply_override_value(
                    node, field, value, components.get(field), registry
                )
            except (KeyError, TypeError, ValueError):
                applied = False
            if applied:
                preserved += 1
            else:
                dropped += 1
    return preserved, dropped


def _update_baseline_field(
    scene: Scene,
    prefab_name: str,
    template_id: str,
    field: str,
    value: object,
) -> int:
    """Move affected instance baselines to the value just applied to a prefab."""
    updated = 0
    for link in instance_groups(scene):
        if link.name != prefab_name or not template_id:
            continue
        node = scene.find_by_id(f"{link.instance}:{template_id}")
        if node is None or node.prefab_base is None:
            continue
        if value is _MISSING:
            if field in node.prefab_base:
                node.prefab_base.pop(field)
                updated += 1
        else:
            node.prefab_base[field] = copy.deepcopy(value)
            updated += 1
    return updated


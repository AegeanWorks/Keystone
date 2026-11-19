"""Prefab override document, refresh and verdict helpers for the web console."""

from __future__ import annotations

import copy
from collections.abc import Callable, Mapping

from keystone.prefab import Prefab
from keystone.scene import Node, PrefabLink, Scene

_MISSING = object()
find_node = None
containing_instance_link = None
prefab_instance_roots = None
instance_nodes = None
map_prefab_templates = None
seed_node_baselines = None
instance_groups = None
node_override_values = None
revert_prefab_instance = None
copy_node_field = None
node_path = None
follow_path = None
seed_instance_baselines = None
capture_instance_overrides = None
apply_instance_overrides = None
update_baseline_field = None


def _ensure_prefab_baselines(
    scene: Scene,
    prefabs: Mapping[str, Prefab],
    registry: object | None,
) -> int:
    """Seed missing baselines for legacy or hand-built prefab instances."""
    seeded = 0
    for link, roots in instance_groups(scene).items():
        prefab = prefabs.get(link.name)
        template_values: dict[str, dict[str, object]] = {}
        if prefab is not None:
            for template, instance in map_prefab_templates(prefab, roots, link):
                template_values[instance.id] = node_override_values(
                    template, registry
                )
        for node in instance_nodes(roots):
            if node.prefab_base is None:
                node.prefab_base = template_values.get(
                    node.id, node_override_values(node, registry)
                )
                seeded += 1
                continue
            if registry is None:
                continue
            values = node_override_values(node, registry)
            for field in ("mesh", "material"):
                if field not in node.prefab_base:
                    node.prefab_base[field] = values.get(field)
                    seeded += 1
    return seeded


def prefab_override_document(
    scene: Scene,
    prefabs: dict[str, Prefab],
    registry: object | None = None,
) -> list[dict[str, object]]:
    """Return field-level diffs for every linked scene instance group."""
    reports: list[dict[str, object]] = []
    groups = instance_groups(scene)
    for link, roots in sorted(
        groups.items(), key=lambda item: (item[0].name, item[0].instance)
    ):
        report: dict[str, object] = {
            "prefab": link.name,
            "instance": link.instance,
            "roots": [root.id for root in roots],
            "nodes": [],
        }
        prefab = prefabs.get(link.name)
        if prefab is None:
            report["error"] = f"no saved prefab {link.name!r}"
            reports.append(report)
            continue
        if roots[0].parent is None or any(
            root.parent is not roots[0].parent for root in roots
        ):
            report["error"] = "prefab instance roots must share a parent"
            reports.append(report)
            continue
        if len(prefab.roots) != len(roots):
            report["error"] = "prefab instance root count does not match prefab"
            reports.append(report)
            continue
        node_reports: list[dict[str, object]] = []
        for template, instance in map_prefab_templates(prefab, roots, link):
            before = (
                copy.deepcopy(instance.prefab_base)
                if instance.prefab_base is not None
                else node_override_values(template, registry)
            )
            after = node_override_values(instance, registry)
            if registry is None:
                for field in ("mesh", "material"):
                    before.pop(field, None)
            fields: dict[str, dict[str, object]] = {}
            for field in sorted(set(before) | set(after)):
                if (
                    field not in before
                    or field not in after
                    or before[field] != after[field]
                ):
                    fields[field] = {
                        "template": before.get(field),
                        "instance": after.get(field),
                    }
            if fields:
                node_reports.append(
                    {
                        "id": instance.id,
                        "template_id": template.id,
                        "fields": fields,
                    }
                )
        report["nodes"] = node_reports
        if node_reports:
            reports.append(report)
    return reports


def refresh_prefab_instances(
    scene: Scene,
    prefabs: dict[str, Prefab],
    name: str,
    registry: object | None = None,
    keep_overrides: bool = False,
    is_locked: Callable[[Node], bool] | None = None,
) -> dict[str, int]:
    """Replace top-level instance groups with the current template.

    With ``keep_overrides`` set, field values that differ from each node's
    stored instance baseline are reapplied to the fresh template copy, so
    template-owned changes propagate while authored overrides survive.
    ``is_locked`` skips groups whose nodes are protected by the editor.
    """
    if not isinstance(name, str) or not name.strip():
        raise ValueError("prefab name must be a non-blank string")
    if name not in prefabs:
        raise KeyError(f"no saved prefab {name!r}")
    if is_locked is not None and not callable(is_locked):
        raise TypeError("is_locked must be callable or None")
    groups = [
        (link, roots)
        for link, roots in instance_groups(scene).items()
        if link.name == name
    ]
    if not groups:
        raise ValueError(f"no instances of prefab {name!r} in the scene")
    refreshable: list[tuple[PrefabLink, list[Node]]] = []
    skipped_nested = 0
    skipped_invalid = 0
    skipped_locked = 0
    for link, roots in groups:
        parent = roots[0].parent
        if parent is None or any(root.parent is not parent for root in roots):
            skipped_invalid += 1
            continue
        ancestor: Node | None = parent
        nested = False
        while ancestor is not None:
            if ancestor.prefab_link is not None:
                nested = True
                break
            ancestor = ancestor.parent
        if nested:
            skipped_nested += 1
            continue
        if is_locked is not None and any(
            is_locked(node) for root in roots for node in root.traverse()
        ):
            skipped_locked += 1
            continue
        refreshable.append((link, roots))
    captured: dict[str, tuple[dict[str, object], dict[str, object]]] = {}
    if keep_overrides:
        _ensure_prefab_baselines(scene, prefabs, registry)
        for _, roots in refreshable:
            captured.update(capture_instance_overrides(roots, registry))
    refreshed = 0
    preserved = 0
    dropped = 0
    for _, roots in refreshable:
        revert_prefab_instance(scene, roots[0], prefabs, registry)
        refreshed += 1
    if captured:
        nodes_by_id = {node.id: node for node in scene.traverse()}
        preserved, dropped = apply_instance_overrides(
            nodes_by_id, captured, registry
        )
    list(scene.traverse())
    return {
        "refreshed": refreshed,
        "preserved_overrides": preserved,
        "dropped_overrides": dropped,
        "skipped_nested": skipped_nested,
        "skipped_invalid": skipped_invalid,
        "skipped_locked": skipped_locked,
        "total": len(groups),
    }


def _resolve_prefab_override(
    scene: Scene,
    node_id: str,
    field: object,
    prefabs: dict[str, Prefab],
    registry: object | None,
) -> tuple[Prefab, Node, Node]:
    if not isinstance(field, str) or not field.strip():
        raise ValueError("override field must be a non-blank string")
    node = find_node(scene, node_id)
    link = containing_instance_link(node)
    if link is None:
        raise ValueError("node is not part of a prefab instance")
    prefab = prefabs.get(link.name)
    if prefab is None:
        raise KeyError(f"no saved prefab {link.name!r}")
    roots = prefab_instance_roots(scene, link)
    pairs = map_prefab_templates(prefab, roots, link)
    pair = next(
        (
            (template, instance)
            for template, instance in pairs
            if instance is node
        ),
        None,
    )
    if pair is None:
        raise ValueError("node is not mapped to the prefab template")
    template, instance = pair
    before = (
        copy.deepcopy(instance.prefab_base)
        if instance.prefab_base is not None
        else node_override_values(template, registry)
    )
    after = node_override_values(instance, registry)
    if registry is None:
        for field_name in ("mesh", "material"):
            before.pop(field_name, None)
    if field not in before and field not in after:
        raise ValueError(f"unknown override field {field!r}")
    if field in before and field in after and before[field] == after[field]:
        raise ValueError(f"field {field!r} has no prefab override")
    return prefab, template, instance


def revert_prefab_override(
    scene: Scene,
    node_id: str,
    field: object,
    prefabs: dict[str, Prefab],
    registry: object | None = None,
) -> Node:
    """Restore one field on a linked instance from its prefab template."""
    _, template, instance = _resolve_prefab_override(
        scene, node_id, field, prefabs, registry
    )
    copy_node_field(template, instance, field)  # type: ignore[arg-type]
    return instance


def apply_prefab_override(
    scene: Scene,
    node_id: str,
    field: object,
    prefabs: dict[str, Prefab],
    registry: object | None = None,
) -> Prefab:
    """Return a template copy with one instance field applied to it."""
    prefab, template, instance = _resolve_prefab_override(
        scene, node_id, field, prefabs, registry
    )
    path = node_path(prefab.roots, template)
    if path is None:
        raise ValueError("prefab template node is not reachable")
    updated = prefab.copy()
    copy_node_field(
        instance,
        follow_path(updated.roots, path),
        field,  # type: ignore[arg-type]
    )
    field_name = str(field)
    after = node_override_values(instance, registry)
    update_baseline_field(
        scene,
        prefab.name,
        template.id,
        field_name,
        after.get(field_name, _MISSING),
    )
    return updated

"""Scene-editor helpers for the local web console.

Pure functions build a hierarchy document, validate authoring commands,
capture/insert prefabs and keep bounded undo/redo snapshots. The HTTP session
owns selection, history and prefab state.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TypeVar

from keystone.asset_io import (
    rebind_node_assets,
    rebind_payload,
    rebind_prefab_assets,
)
from keystone.assets import AssetRegistry
from keystone.geometry import Material
from keystone.prefab import Prefab
from keystone.scene import (
    Scene,
)
from keystone.schema import EDITOR_ACTIONS
from keystone.web.animation_routes import (
    clip_key_count,
    remove_clip_key,
    set_clip_key,
)
from keystone.web.asset_routes import (
    _payload_id,
    asset_entries,
)
from keystone.web.component_snapshot_routes import (
    _clear_snapshot_payloads,
    _count_snapshot_payloads,
    _rebind_snapshot_nodes,
    clear_clipboard_payloads,
    component_schemas,
    count_prefab_payloads,
)
from keystone.web.editor_document_routes import (
    editor_document,
    node_document,
)
from keystone.web.history_routes import EditorHistory
from keystone.web.node_authoring_routes import (
    assign_assets,
    create_node,
    delete_node,
    duplicate_node,
    find_node,
    remove_component,
    reparent_node,
    set_component,
    set_node_properties,
    transform_from_payload,
)
from keystone.web.prefab_apply_routes import (
    _apply_instance_overrides,
    _capture_instance_overrides,
    _update_baseline_field,
)
from keystone.web.prefab_baseline_routes import (
    _containing_instance_link,
    _instance_groups,
    _instance_nodes,
    _map_prefab_templates,
    _node_override_values,
    _seed_instance_baselines,
    _seed_node_baselines,
    normalize_prefab_edit_ids,
    rename_prefab_links,
    seed_prefab_instance_baselines,
)
from keystone.web.prefab_instance_routes import (
    _prefab_instance_roots,
    apply_prefab_instance,
    insert_prefab,
    revert_prefab_instance,
    save_prefab,
    save_prefab_nodes,
)
from keystone.web.prefab_override_routes import (
    _copy_node_field,
    _follow_path,
    _node_path,
)
from keystone.web.prefab_verdict_routes import (
    apply_prefab_override,
    prefab_override_document,
    refresh_prefab_instances,
    revert_prefab_override,
)
from keystone.web.scene_group_routes import (
    add_scene,
    save_scene_group,
    scene_group_document,
    unload_scene,
)
from keystone.web.scene_history_routes import (
    _history_label,
    _history_steps,
    _restore_scene_state,
    _scene_snapshot,
)
from keystone.web.scene_mutation_routes import set_scene
from keystone.web.scene_settings_routes import (
    _finite_array,
    scene_settings_document,
)
from keystone.web.selection_edit_routes import (
    delete_selection,
    toggle_selection_visible,
    transform_selection,
)
from keystone.web.selection_routes import (
    selection_summary,
    set_selection_properties,
    set_selection_transform,
)
from keystone.web.transform_math_routes import (
    _apply_group_transform,
    _parent_linear_inverse,
)

__all__ = [
    "EDITOR_ACTIONS",
    "EditorHistory",
    "add_scene",
    "apply_prefab_instance",
    "apply_prefab_override",
    "asset_entries",
    "assign_assets",
    "clear_clipboard_payloads",
    "clip_key_count",
    "component_schemas",
    "count_prefab_payloads",
    "create_node",
    "delete_node",
    "delete_selection",
    "duplicate_node",
    "editor_document",
    "find_node",
    "insert_prefab",
    "node_document",
    "normalize_prefab_edit_ids",
    "prefab_override_document",
    "refresh_prefab_instances",
    "reload_scene_assets",
    "remove_clip_key",
    "remove_component",
    "rename_prefab_links",
    "reparent_node",
    "revert_prefab_instance",
    "revert_prefab_override",
    "save_prefab",
    "save_prefab_nodes",
    "save_scene_group",
    "scene_group_document",
    "scene_settings_document",
    "seed_prefab_instance_baselines",
    "selection_summary",
    "set_clip_key",
    "set_component",
    "set_node_properties",
    "set_scene",
    "set_selection_properties",
    "set_selection_transform",
    "toggle_selection_visible",
    "transform_from_payload",
    "transform_selection",
    "unload_scene",
    "validate_scene",
]

T = TypeVar("T")

_MISSING = object()


def reload_scene_assets(
    scene: Scene,
    registry: AssetRegistry,
    history: EditorHistory | None = None,
    prefabs: Mapping[str, Prefab] | None = None,
    clipboard: Prefab | None = None,
) -> dict[str, object]:
    """Reload file-backed assets and rebind scene, history, prefab and clipboard payloads."""
    if not isinstance(scene, Scene):
        raise TypeError("asset reload target must be a Scene")
    if not isinstance(registry, AssetRegistry):
        raise TypeError("asset reload needs an AssetRegistry")
    if history is not None and not isinstance(history, EditorHistory):
        raise TypeError("history must be an EditorHistory or None")
    if prefabs is not None and not isinstance(prefabs, Mapping):
        raise TypeError("prefabs must be a mapping of name to Prefab or None")
    if clipboard is not None and not isinstance(clipboard, Prefab):
        raise TypeError("clipboard must be a Prefab or None")
    before = {record.id: record for record in registry}
    report = registry.refresh()
    replacements: dict[int, object] = {}
    for asset_id in (*report.reloaded, *report.unchanged):
        old = before.get(asset_id)
        current = registry.get(asset_id)
        if old is None or current is None or old.payload is current.payload:
            continue
        replacements[id(old.payload)] = current.payload
    registry_rebound = 0
    for record in list(registry):
        if record.kind != "material" or not isinstance(
            record.payload, Material
        ):
            continue
        material, changed = rebind_payload(record.payload, replacements)
        if not changed:
            continue
        registry.register(
            record.id,
            material,
            kind=record.kind,
            source=record.source,
            dependencies=record.dependencies,
            replace=True,
        )
        replacements[id(record.payload)] = material
        registry_rebound += 1
    rebound = sum(
        rebind_node_assets(node, replacements) for node in scene.traverse()
    )
    history_rebound = (
        history.rebind_assets(replacements) if history is not None else 0
    )
    prefab_rebound = (
        sum(
            rebind_prefab_assets(prefab, replacements)
            for prefab in prefabs.values()
        )
        if prefabs is not None
        else 0
    )
    clipboard_rebound = (
        rebind_prefab_assets(clipboard, replacements)
        if clipboard is not None
        else 0
    )
    return {
        "schema": 1,
        "ok": report.ok,
        "checked": report.checked,
        "reloaded": list(report.reloaded),
        "unchanged": list(report.unchanged),
        "failed": [
            {"id": asset_id, "error": error} for asset_id, error in report.failed
        ],
        "missing": list(report.missing),
        "rebound": rebound,
        "history_rebound": history_rebound,
        "prefab_rebound": prefab_rebound,
        "clipboard_rebound": clipboard_rebound,
        "registry_rebound": registry_rebound,
    }


def validate_scene(
    scene: Scene,
    prefabs: dict[str, Prefab],
    registry: object | None = None,
) -> dict[str, object]:
    """Return structured errors and warnings for one authored scene."""
    issues: list[dict[str, object]] = []
    names: dict[str, list[str]] = {}
    for node in scene.traverse():
        if node is scene.root:
            continue
        if registry is None:
            continue
        if node.mesh is not None and _payload_id(registry, node.mesh, "mesh") is None:
            issues.append(
                {
                    "severity": "error",
                    "node_id": node.id,
                    "field": "mesh",
                    "message": f"node {node.id!r} references an unregistered mesh",
                }
            )
        if (
            node.material is not None
            and _payload_id(registry, node.material, "material") is None
        ):
            issues.append(
                {
                    "severity": "error",
                    "node_id": node.id,
                    "field": "material",
                    "message": f"node {node.id!r} references an unregistered material",
                }
            )
        link = node.prefab_link
        if link is not None and link.name not in prefabs:
            issues.append(
                {
                    "severity": "error",
                    "node_id": node.id,
                    "field": "prefab_link",
                    "message": f"node {node.id!r} links to missing prefab {link.name!r}",
                }
            )
        if not node.name.strip():
            issues.append(
                {
                    "severity": "warning",
                    "node_id": node.id,
                    "field": "name",
                    "message": f"node {node.id!r} has a blank name",
                }
            )
        names.setdefault(node.name, []).append(node.id)
        if node.scene_group is not None and not node.children:
            issues.append(
                {
                    "severity": "warning",
                    "node_id": node.id,
                    "field": "scene_group",
                    "message": f"scene group {node.scene_group.name!r} has no nodes",
                }
            )
    for name, ids in sorted(names.items()):
        if name and len(ids) > 1:
            issues.append(
                {
                    "severity": "warning",
                    "node_id": None,
                    "field": "name",
                    "message": f"{len(ids)} nodes share the name {name!r}: {', '.join(ids)}",
                }
            )
    if registry is None:
        issues.append(
            {
                "severity": "warning",
                "node_id": None,
                "field": "assets",
                "message": "no AssetRegistry is exposed; asset references were not checked",
            }
        )
    errors = sum(1 for issue in issues if issue["severity"] == "error")
    warnings = len(issues) - errors
    return {
        "schema": 1,
        "ok": errors == 0,
        "issues": issues,
        "errors": errors,
        "warnings": warnings,
        "node_count": len(
            [node for node in scene.traverse() if node is not scene.root]
        ),
    }


# Bind the helpers the re-exported selection setters need without importing back.
import keystone.web.selection_routes as _selection_routes

_selection_routes.set_node_properties = set_node_properties
_selection_routes.transform_from_payload = transform_from_payload

# Bind the snapshot helpers the extracted history class needs without importing back.
import keystone.web.history_routes as _history_routes

_history_routes.scene_snapshot = _scene_snapshot
_history_routes.restore_scene_state = _restore_scene_state
_history_routes.history_label = _history_label
_history_routes.history_steps = _history_steps
_history_routes.rebind_snapshot_nodes = _rebind_snapshot_nodes
_history_routes.clear_snapshot_payloads = _clear_snapshot_payloads
_history_routes.count_snapshot_payloads = _count_snapshot_payloads

# Bind the helpers the extracted override apply module needs without importing back.
import keystone.web.prefab_apply_routes as _prefab_apply_routes

_prefab_apply_routes.node_override_values = _node_override_values
_prefab_apply_routes.finite_array = _finite_array
_prefab_apply_routes.instance_groups = _instance_groups

# Bind the lookup helpers the extracted verdict module needs without importing back.
import keystone.web.prefab_verdict_routes as _prefab_verdict_routes

_prefab_verdict_routes.find_node = find_node
_prefab_verdict_routes.containing_instance_link = _containing_instance_link
_prefab_verdict_routes.prefab_instance_roots = _prefab_instance_roots
_prefab_verdict_routes.instance_nodes = _instance_nodes
_prefab_verdict_routes.map_prefab_templates = _map_prefab_templates
_prefab_verdict_routes.seed_node_baselines = _seed_node_baselines
_prefab_verdict_routes.seed_instance_baselines = _seed_instance_baselines
_prefab_verdict_routes.capture_instance_overrides = _capture_instance_overrides
_prefab_verdict_routes.apply_instance_overrides = _apply_instance_overrides
_prefab_verdict_routes.update_baseline_field = _update_baseline_field
_prefab_verdict_routes.instance_groups = _instance_groups
_prefab_verdict_routes.node_override_values = _node_override_values
_prefab_verdict_routes.revert_prefab_instance = revert_prefab_instance
_prefab_verdict_routes.copy_node_field = _copy_node_field
_prefab_verdict_routes.node_path = _node_path
_prefab_verdict_routes.follow_path = _follow_path

# Bind the prefab instance lookup the extracted node module needs.
import keystone.web.node_authoring_routes as _node_authoring_routes

_node_authoring_routes.prefab_instance_roots = _prefab_instance_roots

# Bind the baseline seeder the extracted instance module needs.
import keystone.web.prefab_instance_routes as _prefab_instance_routes

_prefab_instance_routes.seed_instance_baselines = _seed_instance_baselines

# Bind the instance-root lookup the extracted baseline module needs.
import keystone.web.prefab_baseline_routes as _prefab_baseline_routes

_prefab_baseline_routes.prefab_instance_roots = _prefab_instance_roots
# Bind the helpers the extracted selection edit module needs.
import keystone.web.selection_edit_routes as _selection_edit_routes

_selection_edit_routes.find_node = find_node
_selection_edit_routes.delete_node = delete_node
_selection_edit_routes.apply_group_transform = _apply_group_transform
_selection_edit_routes.finite_array = _finite_array
_selection_edit_routes.parent_linear_inverse = _parent_linear_inverse

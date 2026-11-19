"""Scene-editor helpers for the local web console.

Pure functions build a hierarchy document, validate authoring commands,
capture/insert prefabs and keep bounded undo/redo snapshots. The HTTP session
owns selection, history and prefab state.
"""

from __future__ import annotations

from typing import TypeVar

from keystone.schema import EDITOR_ACTIONS
from keystone.web.animation_routes import (
    clip_key_count,
    remove_clip_key,
    set_clip_key,
)
from keystone.web.asset_reload_routes import reload_scene_assets
from keystone.web.asset_routes import (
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
from keystone.web.scene_validation_routes import validate_scene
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

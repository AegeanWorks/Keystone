"""Editor document builders for the local web console.

These functions assemble the hierarchy document returned by /api/editor.
They are kept separate from the large scene-edit module.
"""

from __future__ import annotations

from keystone.component_codec import component_to_dict
from keystone.prefab import Prefab
from keystone.scene import Node, Scene
from keystone.schema import EDITOR_ACTIONS, EDITOR_SCHEMA_VERSION
from keystone.web.asset_routes import _payload_id, asset_entries
from keystone.web.history_routes import EditorHistory
from keystone.web.prefab_verdict_routes import prefab_override_document
from keystone.web.scene_group_routes import scene_group_document
from keystone.web.scene_settings_routes import scene_settings_document
from keystone.web.selection_routes import selection_summary


def _component_documents(node: Node) -> list[dict[str, object]]:
    documents: list[dict[str, object]] = []
    for component_type, component in sorted(
        node.components.items(),
        key=lambda item: (item[0].__module__, item[0].__qualname__),
    ):
        try:
            documents.append(component_to_dict(component))
        except (TypeError, ValueError) as exc:
            documents.append({"type": component_type.__name__, "error": str(exc)})
    return documents


def _node_locked(node: Node, locked_ids: set[str] | None) -> bool:
    """Whether a node or one of its ancestors is currently locked."""
    current: Node | None = node
    while current is not None:
        if locked_ids and current.id in locked_ids:
            return True
        current = current.parent
    return False


def node_document(
    node: Node,
    selected_id: str | None,
    registry: object | None = None,
    selected_ids: set[str] | None = None,
    locked_ids: set[str] | None = None,
) -> dict:
    transform = node.transform
    rotation = transform.rotation
    selected = (
        selected_ids
        if selected_ids is not None
        else ({selected_id} if selected_id is not None else set())
    )
    return {
        "id": node.id,
        "name": node.name,
        "parent_id": node.parent.id if node.parent is not None and node.parent.id else None,
        "children": [child.id for child in node.children],
        "visible": node.visible,
        "locked": _node_locked(node, locked_ids),
        "selected": node.id in selected,
        "tags": sorted(node.tags),
        "layer": node.layer,
        "components": sorted(component_type.__name__ for component_type in node.components),
        "component_data": _component_documents(node),
        "mesh": _payload_id(registry, node.mesh, "mesh"),
        "material": _payload_id(registry, node.material, "material"),
        "sprite": (
            {
                "size": node.sprite.size,
                "color": list(node.sprite.color),
                "alpha": node.sprite.alpha,
            }
            if node.sprite is not None
            else None
        ),
        "prefab_link": (
            node.prefab_link.to_dict() if node.prefab_link is not None else None
        ),
        "scene_group": (
            node.scene_group.to_dict() if node.scene_group is not None else None
        ),
        "transform": {
            "position": [transform.position.x, transform.position.y, transform.position.z],
            "rotation": [rotation.x, rotation.y, rotation.z, rotation.w],
            "scale": [transform.scale.x, transform.scale.y, transform.scale.z],
        },
        "world": list(node.world_matrix().flat()),
    }


def editor_document(
    scene: Scene,
    selected_id: str | None,
    prefabs: dict[str, Prefab],
    history: EditorHistory | None = None,
    prefab_entries: list[dict[str, object]] | None = None,
    scene_entries: list[dict[str, object]] | None = None,
    registry: object | None = None,
    assets: list[dict[str, object]] | None = None,
    component_types: list[str] | None = None,
    component_schema_documents: dict[str, dict[str, object]] | None = None,
    play_state: dict[str, object] | None = None,
    diff: dict[str, object] | None = None,
    trash: dict[str, list[dict[str, str]]] | None = None,
    selected_ids: list[str] | None = None,
    prefab_edit: dict[str, object] | None = None,
    locked_ids: set[str] | None = None,
) -> dict:
    ordered_ids = list(
        dict.fromkeys(
            selected_ids
            if selected_ids is not None
            else ([selected_id] if selected_id is not None else [])
        )
    )
    selected_set = set(ordered_ids)
    selection_details = selection_summary(scene, ordered_ids)
    nodes = [
        node_document(node, selected_id, registry, selected_set, locked_ids)
        for node in scene.traverse()
    ]
    selection = next((node for node in nodes if node["id"] == selected_id), None)
    prefab_instances = [
        {"id": node.id, **node.prefab_link.to_dict()}
        for node in scene.traverse()
        if node.prefab_link is not None
    ]
    prefab_instance_count = len(
        {
            (node.prefab_link.name, node.prefab_link.instance)
            for node in scene.traverse()
            if node.prefab_link is not None
        }
    )
    prefab_overrides = prefab_override_document(scene, prefabs, registry)
    prefab_override_count = sum(
        len(node["fields"])
        for group in prefab_overrides
        for node in group["nodes"]
    )
    scene_groups = scene_group_document(scene)
    return {
        "schema": EDITOR_SCHEMA_VERSION,
        "game": None,
        "roots": [node.id for node in scene.root.children],
        "selection": selection,
        # ADR-1025 keeps selected_id as the primary node for backward compatibility;
        # selected_ids is the ordered multi-selection set added alongside it.
        "selected_id": selected_id,
        "selected_ids": ordered_ids,
        "selection_count": len(ordered_ids),
        "locked_ids": sorted(locked_ids or set()),
        "locked_count": len(locked_ids or ()),
        "selection_summary": selection_details,
        "nodes": nodes,
        "prefab_instances": prefab_instances,
        "prefab_instance_count": prefab_instance_count,
        "prefab_overrides": prefab_overrides,
        "prefab_override_count": prefab_override_count,
        "scene_groups": scene_groups,
        "scene_group_count": len(scene_groups),
        "scene_settings": scene_settings_document(scene),
        "prefabs": (
            prefab_entries
            if prefab_entries is not None
            else [
                {"name": name, "node_count": prefabs[name].node_count}
                for name in sorted(prefabs)
            ]
        ),
        "scenes": scene_entries if scene_entries is not None else [],
        "assets": assets if assets is not None else asset_entries(registry),
        "component_types": component_types if component_types is not None else [],
        "component_schemas": (
            component_schema_documents if component_schema_documents is not None else {}
        ),
        "play": (
            play_state
            if play_state is not None
            else {"active": False, "paused": False, "frames": 0, "step": 0.0}
        ),
        "diff": diff,
        "trash": trash if trash is not None else {"prefabs": [], "scenes": []},
        "prefab_edit": prefab_edit,
        "actions": list(EDITOR_ACTIONS),
        "history": (
            history.describe()
            if history is not None
            else {"undo": 0, "redo": 0, "limit": 0}
        ),
    }

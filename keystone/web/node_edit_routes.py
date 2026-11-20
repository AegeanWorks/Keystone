"""Node-editing editor actions for the local web console.

The HTTP session owns the scene and selection; this mixin owns the node-editing
actions. ``WebProblem`` and ``scene`` are passed by the caller; the lookup and
lock helpers are injected by keystone.web.server.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.scene import Scene
from keystone.web.node_authoring_routes import (
    create_node,
    delete_node,
    duplicate_node,
    remove_component,
    reparent_node,
    save_prefab_nodes,
    set_component,
)

find_node = None
parent_locked = None
ensure_unlocked = None
ensure_subtree_unlocked = None

NODE_EDIT_ACTIONS = frozenset(
    {
        "set_component", "remove_component", "create_node", "delete_node",
        "duplicate_node", "copy_selection", "paste_nodes", "reparent_node",
    }
)


class NodeEditRoutesMixin:
    """Handles node-editing editor actions for a GameSession."""

    def node_edit_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "set_component":
            node = find_node(scene, payload.get("id"))
            self._ensure_unlocked_locked([node])
            self._apply_history(
                scene,
                lambda: set_component(
                    node,
                    payload.get("type"),
                    payload.get("data"),
                    self.component_types,
                ),
            )
            self.selected_id = node.id
        elif action == "remove_component":
            node = find_node(scene, payload.get("id"))
            self._ensure_unlocked_locked([node])
            self._apply_history(
                scene,
                lambda: remove_component(
                    node, payload.get("type"), self.component_types
                ),
            )
            self.selected_id = node.id
        elif action == "create_node":
            parent = self._parent_locked(scene, payload.get("parent"))
            node = self._apply_history(
                scene,
                lambda: create_node(
                    scene,
                    payload,
                    parent=parent,
                    registry=self._registry_locked(),
                ),
            )
            self.selected_id = node.id
        elif action == "delete_node":
            node = find_node(scene, payload.get("id"))
            self._ensure_subtree_unlocked_locked([node])
            parent = self._apply_history(scene, lambda: delete_node(scene, node))
            self.selected_id = None if parent is scene.root else parent.id
        elif action == "duplicate_node":
            node = find_node(scene, payload.get("id"))
            clone = self._apply_history(
                scene, lambda: duplicate_node(scene, node, payload.get("name"))
            )
            self.selected_id = clone.id
        elif action == "copy_selection":
            if not self.selected_ids:
                raise ValueError(
                    "select at least one node before copying"
                )
            nodes = [
                find_node(scene, node_id)
                for node_id in self.selected_ids
            ]
            clipboard, _ = save_prefab_nodes(
                nodes, "clipboard", {}
            )
            self.clipboard = clipboard
        elif action == "paste_nodes":
            if self.clipboard is None:
                raise ValueError(
                    "clipboard is empty; copy a selection first"
                )
            if "parent" in payload:
                parent = self._parent_locked(
                    scene, payload.get("parent")
                )
            elif len(self.selected_ids) == 1:
                parent = find_node(scene, self.selected_ids[0])
            else:
                parent = None
            clipboard = self.clipboard
            roots = self._apply_history(
                scene,
                lambda: clipboard.instantiate(scene, parent=parent),
            )
            list(scene.traverse())
            self._set_selected_ids([root.id for root in roots])
        elif action == "reparent_node":
            node = find_node(scene, payload.get("id"))
            self._ensure_unlocked_locked([node])
            parent = self._parent_locked(scene, payload.get("parent"))
            self._apply_history(scene, lambda: reparent_node(scene, node, parent))
            self.selected_id = node.id
        return action in NODE_EDIT_ACTIONS

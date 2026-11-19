"""Prefab-library editor actions for the local web console.

The HTTP session owns prefab state and editing; this mixin owns the prefab
library actions. ``WebProblem`` and ``scene`` are passed by the caller.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.scene import Node, Scene
from keystone.web.prefab_baseline_routes import (
    rename_prefab_links,
    seed_prefab_instance_baselines,
)
from keystone.web.prefab_instance_routes import (
    apply_prefab_instance,
    insert_prefab,
    revert_prefab_instance,
    save_prefab,
    save_prefab_nodes,
)
from keystone.web.prefab_verdict_routes import refresh_prefab_instances

find_node = None

PREFAB_ACTIONS = frozenset(
    {
        "edit_prefab", "save_prefab_edit", "close_prefab_edit",
        "refresh_prefab_instances", "save_prefab", "rename_prefab",
        "duplicate_prefab", "delete_prefab", "restore_prefab",
        "insert_prefab", "revert_prefab", "apply_prefab",
    }
)


class PrefabLibraryRoutesMixin:
    """Handles prefab-library editor actions for a GameSession."""

    def prefab_library_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "edit_prefab":
            scene = self._edit_prefab_locked(payload.get("name"))
            self._action_scene = scene
        elif action == "save_prefab_edit":
            self._save_prefab_edit_locked(scene)
        elif action == "close_prefab_edit":
            save = payload.get("save", False)
            if not isinstance(save, bool):
                raise TypeError("close_prefab_edit save must be a boolean")
            scene = self._close_prefab_edit_locked(scene, save)
            self._action_scene = scene
        elif action == "refresh_prefab_instances":
            name = payload.get("name")
            keep_overrides = payload.get("keep_overrides", False)
            if not isinstance(keep_overrides, bool):
                raise TypeError(
                    "refresh_prefab_instances keep_overrides must be a boolean"
                )
            self._ensure_prefab_locked(name)
            result = self._apply_history(
                scene,
                lambda: refresh_prefab_instances(
                    scene,
                    self.prefabs,
                    name,
                    self._registry_locked(),
                    keep_overrides=keep_overrides,
                    is_locked=self._node_locked_locked,
                ),
            )
            self.last_prefab_refresh = result
        elif action == "save_prefab":
            ids = payload.get("ids")
            if ids is not None:
                if not isinstance(ids, list) or not ids:
                    raise ValueError(
                        "save_prefab ids must be a non-empty list"
                    )
                if any(
                    not isinstance(item, str) or not item.strip()
                    for item in ids
                ):
                    raise ValueError(
                        "save_prefab ids must be non-blank strings"
                    )
                nodes: list[Node] = []
                seen: set[str] = set()
                for node_id in ids:
                    node = find_node(scene, node_id)
                    if node.id not in seen:
                        seen.add(node.id)
                        nodes.append(node)
                name = payload.get("name") or nodes[0].id or nodes[0].name
                previous = (
                    self.prefabs.get(name)
                    if isinstance(name, str)
                    else None
                )
                prefab, roots = save_prefab_nodes(
                    nodes, name, self.prefabs
                )
                self._persist_prefab_locked(name, prefab, previous)
                self._set_selected_ids([root.id for root in roots])
            else:
                node_id = payload.get("id") or self.selected_id
                if node_id is None:
                    raise ValueError(
                        "select a node before saving a prefab"
                    )
                node = find_node(scene, node_id)
                name = payload.get("name") or node.id or node.name
                previous = (
                    self.prefabs.get(name)
                    if isinstance(name, str)
                    else None
                )
                prefab = save_prefab(scene, node, name, self.prefabs)
                self._persist_prefab_locked(name, prefab, previous)
                self.selected_id = node.id
        elif action == "rename_prefab":
            if self.prefab_library is None:
                raise ValueError("no prefab library is configured")
            old = payload.get("name")
            entry = self.prefab_library.rename(old, payload.get("new_name"))
            self.prefabs.pop(old, None)
            self.prefabs.pop(entry.name, None)
            self.prefabs[entry.name] = self.prefab_library.load(entry.name)
            rename_prefab_links(scene, old, entry.name)
        elif action == "duplicate_prefab":
            if self.prefab_library is None:
                raise ValueError("no prefab library is configured")
            entry = self.prefab_library.duplicate(
                payload.get("name"), payload.get("new_name")
            )
            self.prefabs.pop(entry.name, None)
            self.prefabs[entry.name] = self.prefab_library.load(entry.name)
        elif action == "delete_prefab":
            if self.prefab_library is None:
                raise ValueError("no prefab library is configured")
            name = payload.get("name")
            self.prefab_library.delete(name)
            self.prefabs.pop(name, None)
        elif action == "restore_prefab":
            if self.prefab_library is None:
                raise ValueError("no prefab library is configured")
            entry = self.prefab_library.restore(payload.get("trash"))
            self.prefabs.pop(entry.name, None)
            self.prefabs[entry.name] = self.prefab_library.load(entry.name)
        elif action == "insert_prefab":
            name = payload.get("name")
            self._ensure_prefab_locked(name)
            parent = self._parent_locked(scene, payload.get("parent"))
            roots = self._apply_history(
                scene,
                lambda: insert_prefab(
                    scene,
                    self.prefabs,
                    name,
                    parent,
                    payload.get("instance"),
                    self._registry_locked(),
                ),
            )
            if roots:
                self.selected_id = roots[0].id
        elif action == "revert_prefab":
            node = find_node(scene, payload.get("id") or self.selected_id)
            self._ensure_subtree_unlocked_locked([node])
            link = node.prefab_link
            if link is None:
                raise ValueError("node is not a prefab instance")
            if self.prefab_library is not None:
                try:
                    self.prefabs[link.name] = self.prefab_library.load(link.name)
                except KeyError:
                    self._ensure_prefab_locked(link.name)
            else:
                self._ensure_prefab_locked(link.name)
            root = self._apply_history(
                scene,
                lambda: revert_prefab_instance(
                    scene, node, self.prefabs, self._registry_locked()
                ),
            )
            if root:
                self.selected_id = root[0].id
        elif action == "apply_prefab":
            node = find_node(scene, payload.get("id") or self.selected_id)
            self._ensure_subtree_unlocked_locked([node])
            link = node.prefab_link
            if link is None:
                raise ValueError("node is not a prefab instance")
            previous = self.prefabs.get(link.name)
            prefab = apply_prefab_instance(
                scene, node, self.prefabs, self._registry_locked()
            )
            if self.prefab_library is not None:
                try:
                    self.prefab_library.save(link.name, prefab)
                except Exception:
                    if previous is None:
                        self.prefabs.pop(link.name, None)
                    else:
                        self.prefabs[link.name] = previous
                    raise
            seed_prefab_instance_baselines(
                scene, node, self._registry_locked()
            )
            self.selected_id = node.id
        return action in PREFAB_ACTIONS

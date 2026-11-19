"""Scene-library editor actions for the local web console.

The HTTP session owns the scene library and selection; this mixin owns the
scene-library actions. ``WebProblem`` is injected by the caller.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.project import load_project


def set_project_startup_scene(*args, **kwargs):
    # Resolve lazily so tests patching keystone.web.server.set_project_startup_scene
    # affect this call. A module-level import would create a cycle.
    from keystone.web import server

    return server.set_project_startup_scene(*args, **kwargs)

from keystone.scene import Scene
from keystone.scene_diff import diff_scene_documents
from keystone.scene_snapshot import scene_to_dict
from keystone.web.scene_group_routes import add_scene, save_scene_group, unload_scene

find_node = None

SCENE_LIBRARY_ACTIONS = frozenset(
    {
        "save_scene", "load_scene", "revert_scene", "add_scene", "unload_scene",
        "save_scene_group", "diff_scene", "rename_scene", "duplicate_scene",
        "delete_scene", "restore_scene",
    }
)


class SceneLibraryRoutesMixin:
    """Handles scene-library editor actions for a GameSession."""

    def scene_library_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "save_scene":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            name = payload.get("name") or "scene"
            self.scene_library.save(name, scene)
            self.saved_scene = name
            self.scene_dirty = False
        elif action == "load_scene":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            name = payload.get("name")
            self.scene_library.load_into(name, scene)
            self.history.clear()
            self.selected_id = None
            self.last_diff = None
            self.saved_scene = name
            self.scene_dirty = False
        elif action == "revert_scene":
            name = self.saved_scene or self.startup_scene
            if name is None:
                raise ValueError(
                    "no saved scene to revert to; save the scene first"
                )
            if self.scene_library is None:
                raise problem(
                    400,
                    "revert needs a scene library",
                    "start with --project or pass --scene-dir <dir>",
                )
            try:
                self.scene_library.load_into(name, scene)
            except (KeyError, ValueError) as exc:
                raise problem(
                    400,
                    f"could not revert to scene {name!r}: {exc}",
                    "save the scene again or choose an existing startup scene",
                ) from exc
            self.history.clear()
            self.selected_id = None
            self.last_diff = None
            self.saved_scene = name
            self.scene_dirty = False
            self.last_revert = {
                "name": name,
                "node_count": len(list(scene.traverse())),
                "cleared_history": True,
            }
        elif action == "add_scene":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            parent = self._parent_locked(scene, payload.get("parent"))
            node = self._apply_history(
                scene,
                lambda: add_scene(
                    scene,
                    payload.get("name"),
                    self.scene_library,
                    parent,
                ),
            )
            self.selected_id = node.id
        elif action == "unload_scene":
            node = find_node(scene, payload.get("id"))
            parent = self._apply_history(
                scene, lambda: unload_scene(scene, node)
            )
            self.selected_id = None if parent is scene.root else parent.id
        elif action == "save_scene_group":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            node = find_node(scene, payload.get("id"))
            group = node.scene_group
            if group is None:
                raise ValueError("node is not a scene group")
            requested = payload.get("name")
            if requested is None or requested == group.name:
                save_scene_group(scene, node, self.scene_library)
            else:
                self._apply_history(
                    scene,
                    lambda: save_scene_group(
                        scene,
                        node,
                        self.scene_library,
                        requested,
                    ),
                )
            self.selected_id = node.id
        elif action == "diff_scene":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            saved = self.scene_library.document(payload.get("name"))
            current = scene_to_dict(scene, self._registry_locked())
            self.last_diff = diff_scene_documents(saved, current)
        elif action == "rename_scene":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            old = payload.get("name")
            old_saved = self.saved_scene
            entry = self.scene_library.rename(
                old, payload.get("new_name")
            )
            if self.saved_scene == old:
                self.saved_scene = entry.name
            if (
                self.startup_scene == old
                and self.project_dir is not None
            ):
                try:
                    context = load_project(self.project_dir)
                    manifest = set_project_startup_scene(
                        context, entry.name
                    )
                except (OSError, TypeError, ValueError):
                    self.saved_scene = old_saved
                    try:
                        self.scene_library.rename(
                            entry.name, old
                        )
                    # hygiene: allow best-effort rollback; the original error is re-raised
                    except (KeyError, OSError, TypeError, ValueError):
                        pass
                    raise
                self.startup_scene = manifest.startup_scene
        elif action == "duplicate_scene":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            self.scene_library.duplicate(
                payload.get("name"), payload.get("new_name")
            )
        elif action == "delete_scene":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            name = payload.get("name")
            old_startup = self.startup_scene
            if old_startup == name and self.project_dir is not None:
                context = load_project(self.project_dir)
                manifest = set_project_startup_scene(context, None)
                self.startup_scene = manifest.startup_scene
            try:
                self.scene_library.delete(name)
            except Exception:
                if (
                    old_startup == name
                    and self.project_dir is not None
                ):
                    try:
                        context = load_project(self.project_dir)
                        manifest = set_project_startup_scene(
                            context, old_startup
                        )
                        self.startup_scene = manifest.startup_scene
                    # hygiene: allow best-effort rollback; the original error is re-raised
                    except (OSError, TypeError, ValueError):
                        pass
                raise
            if self.saved_scene == name:
                self.saved_scene = None
                self.scene_dirty = True
        elif action == "restore_scene":
            if self.scene_library is None:
                raise ValueError("no scene library is configured")
            self.scene_library.restore(payload.get("trash"))
        return action in SCENE_LIBRARY_ACTIONS

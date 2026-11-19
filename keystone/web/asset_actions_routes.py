"""Asset-management actions for the local web console.

The editor session owns dispatch and locking; this mixin owns the actions that
import, reload, forget and report on project assets so they can be reviewed as
one resource. ``WebProblem`` is injected by the caller to avoid an import cycle.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.project import (
    forget_project_asset,
    import_project_asset,
    import_project_gltf,
    load_project,
    project_asset_id,
)
from keystone.scene import Scene
from keystone.web.editor import clear_clipboard_payloads, reload_scene_assets

ASSET_ACTIONS = frozenset(
    {
        "import_asset",
        "import_gltf",
        "reload_assets",
        "forget_asset",
        "asset_usages",
    }
)


class AssetActionsRoutesMixin:
    """Handles project asset editor actions for a GameSession."""

    def asset_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "import_asset":
            if self.project_dir is None:
                raise problem(
                    400,
                    "asset import needs a project directory",
                    "start the console with python -m keystone --project <dir> --serve",
                )
            registry = self._registry_locked()
            if registry is None:
                raise problem(
                    400,
                    "asset import needs an AssetRegistry",
                    "expose self.assets = AssetRegistry() in the game module",
                )
            value = payload.get("path")
            if not isinstance(value, str) or not value.strip():
                raise ValueError(
                    "import path must be a non-blank project-relative string"
                )
            try:
                context = load_project(self.project_dir)
            except (OSError, TypeError, ValueError) as exc:
                raise problem(
                    400,
                    f"could not load the project manifest: {exc}",
                    "check keystone.json and restore a valid manifest",
                ) from exc
            try:
                self.last_import = import_project_asset(
                    context,
                    registry,
                    value,
                    self.component_types,
                )
            except FileNotFoundError as exc:
                raise problem(
                    400,
                    str(exc),
                    "choose a file that exists inside the project directory",
                ) from exc
            if not self.last_import["duplicate"]:
                self.project_assets = (
                    *self.project_assets,
                    str(self.last_import["path"]),
                )
        elif action == "import_gltf":
            if self.project_dir is None:
                raise problem(
                    400,
                    "glTF import needs a project directory",
                    "start the console with python -m keystone --project <dir> --serve",
                )
            registry = self._registry_locked()
            if registry is None:
                raise problem(
                    400,
                    "glTF import needs an AssetRegistry",
                    "expose self.assets = AssetRegistry() in the game module",
                )
            if self.prefab_library is None:
                raise problem(
                    400,
                    "glTF import needs a prefab library",
                    "start with --project or pass --prefab-dir <dir>",
                )
            value = payload.get("path")
            if not isinstance(value, str) or not value.strip():
                raise ValueError(
                    "glTF path must be a non-blank project-relative string"
                )
            name = payload.get("name")
            if name is not None and (
                not isinstance(name, str) or not name.strip()
            ):
                raise ValueError(
                    "glTF prefab name must be a non-blank string or null"
                )
            try:
                context = load_project(self.project_dir)
            except (OSError, TypeError, ValueError) as exc:
                raise problem(
                    400,
                    f"could not load the project manifest: {exc}",
                    "check keystone.json and restore a valid manifest",
                ) from exc
            try:
                report = import_project_gltf(
                    context,
                    registry,
                    self.prefab_library,
                    value,
                    name,
                )
            except FileNotFoundError as exc:
                raise problem(
                    400,
                    str(exc),
                    "choose a file that exists inside the project directory",
                ) from exc
            self.last_gltf_import = report
            self.prefabs.pop(str(report["prefab"]), None)
            if not report["duplicate"]:
                self.project_assets = (
                    *self.project_assets,
                    str(report["path"]),
                )
        elif action == "reload_assets":
            registry = self._registry_locked()
            if registry is None:
                raise problem(
                    400,
                    "asset reload needs an AssetRegistry",
                    "expose self.assets = AssetRegistry() in the game module",
                )
            self.last_asset_reload = reload_scene_assets(
                scene,
                registry,
                self.history,
                self.prefabs,
                self.clipboard,
            )
        elif action == "forget_asset":
            if self.project_dir is None:
                raise problem(
                    400,
                    "asset removal needs a project directory",
                    "start the console with python -m keystone --project <dir> --serve",
                )
            registry = self._registry_locked()
            if registry is None:
                raise problem(
                    400,
                    "asset removal needs an AssetRegistry",
                    "expose self.assets = AssetRegistry() in the game module",
                )
            value = payload.get("path")
            if not isinstance(value, str) or not value.strip():
                raise ValueError(
                    "forget path must be a non-blank project-relative string"
                )
            try:
                identifier = project_asset_id(value)
            except (TypeError, ValueError) as exc:
                raise problem(
                    400,
                    str(exc),
                    "use a project-relative asset path",
                ) from exc
            usage = self._format_asset_usage(
                self._asset_usage_report_locked(
                    scene, registry, identifier
                )
            )
            if usage:
                raise problem(
                    400,
                    "asset is still used by: " + usage,
                    "remove or reassign those references before forgetting the asset",
                )
            try:
                context = load_project(self.project_dir)
            except (OSError, TypeError, ValueError) as exc:
                raise problem(
                    400,
                    f"could not load the project manifest: {exc}",
                    "check keystone.json and restore a valid manifest",
                ) from exc
            record = registry.get(identifier)
            self.last_forgotten_asset = forget_project_asset(
                context, registry, value
            )
            self.last_forgotten_asset["history_cleared"] = (
                self.history.clear_payloads({id(record.payload)})
                if record is not None
                else 0
            )
            self.last_forgotten_asset["clipboard_cleared"] = (
                clear_clipboard_payloads(
                    self.clipboard, {id(record.payload)}
                )
                if record is not None
                else 0
            )
            updated = load_project(self.project_dir)
            self.project_assets = updated.manifest.assets
            self.startup_scene = updated.manifest.startup_scene
        elif action == "asset_usages":
            registry = self._registry_locked()
            if registry is None:
                raise problem(
                    400,
                    "asset usages need an AssetRegistry",
                    "expose self.assets = AssetRegistry() in the game module",
                )
            asset = payload.get("asset")
            path = payload.get("path")
            if (asset is None) == (path is None):
                raise ValueError(
                    "asset_usages needs exactly one of asset or path"
                )
            if asset is not None:
                if not isinstance(asset, str) or not asset.strip():
                    raise ValueError(
                        "asset_usages asset must be a non-blank string"
                    )
                asset_id = asset
            else:
                if self.project_dir is None:
                    raise problem(
                        400,
                        "asset path lookup needs a project directory",
                        "start the console with python -m keystone --project <dir> --serve",
                    )
                if not isinstance(path, str) or not path.strip():
                    raise ValueError(
                        "asset_usages path must be a non-blank project-relative string"
                    )
                try:
                    asset_id = project_asset_id(path)
                except (TypeError, ValueError) as exc:
                    raise problem(
                        400,
                        str(exc),
                        "use a project-relative asset path",
                    ) from exc
            self.last_asset_usages = self._asset_usage_report_locked(
                scene, registry, asset_id
            )
        return action in ASSET_ACTIONS

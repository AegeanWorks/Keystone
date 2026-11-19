"""Project manifest actions for the local web console.

The editor session owns dispatch and locking; this mixin owns the actions that
read or write a project manifest, so they can be reviewed as one resource.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.project import (
    load_project,
    resolve_project_target,
    set_project_startup_scene,
)

PROJECT_ACTIONS = frozenset({"set_startup_scene", "build_project"})


class ProjectRoutesMixin:
    """Handles project manifest editor actions for a GameSession."""

    def project_action(
        self, action: str, payload: Mapping[str, object], problem: type[Exception]
    ) -> bool:
        if action == "set_startup_scene":
            if self.project_dir is None:
                raise problem(
                    400,
                    "startup scene needs a project directory",
                    "start the console with python -m keystone --project <dir> --serve",
                )
            name = payload.get("name")
            if name is not None and (
                not isinstance(name, str) or not name.strip()
            ):
                raise ValueError(
                    "startup scene name must be a non-blank string or null"
                )
            if name is not None:
                if self.scene_library is None:
                    raise problem(
                        400,
                        "startup scene needs a scene library",
                        "start with --project or pass --scene-dir <dir>",
                    )
                try:
                    path = self.scene_library.path_for(name)
                except ValueError as exc:
                    raise problem(
                        400,
                        str(exc),
                        "use letters, digits, '.', '_' and '-' only",
                    ) from exc
                if not path.is_file():
                    raise problem(
                        400,
                        f"scene {name!r} is not saved",
                        "save the scene before setting it as startup",
                    )
            try:
                context = load_project(self.project_dir)
            except (OSError, TypeError, ValueError) as exc:
                raise problem(
                    400,
                    f"could not load the project manifest: {exc}",
                    "check keystone.json and restore a valid manifest",
                ) from exc
            manifest = set_project_startup_scene(context, name)
            self.startup_scene = manifest.startup_scene
        if action == "build_project":
            if self.project_dir is None:
                raise problem(
                    400,
                    "build needs a project directory",
                    "start the console with python -m keystone --project <dir> --serve",
                )
            target = payload.get("target", "build")
            if not isinstance(target, str) or not target.strip():
                raise ValueError(
                    "build target must be a non-blank project-relative string"
                )
            force = payload.get("force", False)
            if not isinstance(force, bool):
                raise TypeError("build force must be a boolean")
            try:
                context = load_project(self.project_dir)
                destination = resolve_project_target(context, target)
            except (OSError, TypeError, ValueError) as exc:
                raise problem(
                    400,
                    str(exc),
                    "use a project-relative build target such as 'build'",
                ) from exc
            from keystone.export import export_project

            try:
                manifest = export_project(
                    context.directory, destination, force=force
                )
            except FileExistsError as exc:
                raise problem(
                    400,
                    str(exc),
                    "pass force=true or choose an empty target",
                ) from exc
            except (OSError, TypeError, ValueError) as exc:
                raise problem(
                    400,
                    str(exc),
                    "fix project validation errors or choose another target",
                ) from exc
            relative_target = destination.relative_to(
                context.directory.resolve()
            ).as_posix()
            self.last_build = {
                "schema": manifest["schema"],
                "target": relative_target,
                "manifest": f"{relative_target}/BUILD.json",
                "summary": manifest["summary"],
            }
        return action in PROJECT_ACTIONS

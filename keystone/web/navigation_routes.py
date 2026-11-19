"""Tilemap and navgrid editor actions for the local web console.

The HTTP session owns analysis state; this mixin owns the tilemap/navgrid
actions. ``WebProblem`` and ``scene`` are passed by the caller.
"""

from __future__ import annotations

import math
from collections.abc import Mapping

from keystone.character import CharacterBody, CharacterController
from keystone.math3d import Vec3
from keystone.nav_agent import NavAgent, nav_agent_report
from keystone.nav_authoring import grid_from_boxes, scene_boxes
from keystone.pathfinding import NavGrid, find_path, path_report, smooth_path
from keystone.physics import AABB
from keystone.scene import Scene
from keystone.tilemap import TileMap, tilemap_report

NAVIGATION_ACTIONS = frozenset(
    {
        "inspect_tilemap", "build_tilemap", "inspect_navgrid", "bake_navgrid",
        "route_navgrid", "trace_navgrid",
    }
)


class NavigationRoutesMixin:
    """Handles tilemap/navgrid editor actions for a GameSession."""

    def navigation_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action in ("inspect_tilemap", "build_tilemap"):
            document = payload.get("tilemap")
            if not isinstance(document, dict):
                raise TypeError(
                    f"{action} tilemap must be a JSON object"
                )
            tiles = TileMap.from_dict(document)
            if action == "inspect_tilemap":
                self.last_tilemap = tilemap_report(tiles)
            else:
                mesh_payload = payload.get("node")
                if not isinstance(mesh_payload, str) or not mesh_payload.strip():
                    raise ValueError(
                        "build_tilemap node must be a non-blank string"
                    )
                target = next(
                    (
                        node
                        for node in scene.traverse()
                        if node.id == mesh_payload or node.name == mesh_payload
                    ),
                    None,
                )
                if target is None:
                    raise ValueError(f"no scene node matches {mesh_payload!r}")
                mesh = tiles.mesh()
                self._apply_history(
                    scene,
                    lambda: setattr(target, "mesh", mesh),
                )
                self.last_tilemap_build = {
                    "node": target.id,
                    "vertices": len(mesh.positions),
                    "triangles": mesh.triangle_count(),
                    "colliders": len(tiles.colliders()),
                    "report": tilemap_report(tiles),
                }
        elif action in ("inspect_navgrid", "bake_navgrid"):
            def navgrid_counts(grid: NavGrid) -> dict[str, object]:
                return {
                    "width": grid.width,
                    "height": grid.height,
                    "blocked": len(grid.blocked),
                    "free": grid.width * grid.height - len(grid.blocked),
                }

            if action == "inspect_navgrid":
                document = payload.get("navgrid")
                if not isinstance(document, dict):
                    raise TypeError(
                        "inspect_navgrid navgrid must be a JSON object"
                    )
                grid = NavGrid.from_dict(document)
                self.last_navgrid = navgrid_counts(grid)
            else:
                width = payload.get("width")
                height = payload.get("height")
                cell_size = payload.get("cell_size", 1.0)
                clearance = payload.get("clearance", 0.0)
                layer = payload.get("layer")
                if layer is not None and (
                    not isinstance(layer, str) or not layer.strip()
                ):
                    raise ValueError(
                        "bake_navgrid layer must be a non-blank string or null"
                    )
                raw_origin = payload.get("origin")
                if raw_origin is None:
                    origin = None
                elif isinstance(raw_origin, (list, tuple)) and len(raw_origin) == 3:
                    origin = Vec3(*raw_origin)
                else:
                    raise ValueError(
                        "bake_navgrid origin must be three numbers or null"
                    )
                boxes = scene_boxes(scene, layer=layer)
                grid = grid_from_boxes(
                    width,
                    height,
                    boxes,
                    cell_size=cell_size,
                    origin=origin,
                    clearance=clearance,
                )
                self.last_navgrid_bake = {
                    **navgrid_counts(grid),
                    "cell_size": float(cell_size),
                    "clearance": float(clearance),
                    "layer": layer,
                    "boxes": len(boxes),
                    "document": grid.to_dict(),
                }
        elif action == "route_navgrid":
            def route_cell(label: str) -> tuple[int, int]:
                raw = payload.get(label)
                if (
                    not isinstance(raw, (list, tuple))
                    or len(raw) != 2
                    or not all(
                        isinstance(part, int) and not isinstance(part, bool)
                        for part in raw
                    )
                ):
                    raise ValueError(
                        f"route_navgrid {label} must be [x, y] integers"
                    )
                return (raw[0], raw[1])

            document = payload.get("navgrid")
            if not isinstance(document, dict):
                raise TypeError(
                    "route_navgrid navgrid must be a JSON object"
                )
            diagonal = payload.get("diagonal", False)
            if not isinstance(diagonal, bool):
                raise TypeError("route_navgrid diagonal must be a boolean")
            smooth = payload.get("smooth", True)
            if not isinstance(smooth, bool):
                raise TypeError("route_navgrid smooth must be a boolean")
            grid = NavGrid.from_dict(document)
            result = find_path(
                grid,
                route_cell("start"),
                route_cell("goal"),
                diagonal=diagonal,
            )
            smoothed = (
                smooth_path(grid, result.path)
                if smooth and result.found
                else result.path
            )
            self.last_navgrid_route = {
                "report": path_report(result),
                "route": [[x, y] for x, y in result.path],
                "smoothed": [[x, y] for x, y in smoothed],
                "diagonal": diagonal,
                "smooth": smooth,
            }
        elif action == "trace_navgrid":
            def trace_value(label: str, default: float) -> float:
                raw = payload.get(label, default)
                if (
                    isinstance(raw, bool)
                    or not isinstance(raw, (int, float))
                    or not math.isfinite(raw)
                ):
                    raise ValueError(
                        f"trace_navgrid {label} must be a finite number"
                    )
                return float(raw)

            def trace_cell(label: str) -> tuple[int, int]:
                raw = payload.get(label)
                if (
                    not isinstance(raw, (list, tuple))
                    or len(raw) != 2
                    or not all(
                        isinstance(part, int) and not isinstance(part, bool)
                        for part in raw
                    )
                ):
                    raise ValueError(
                        f"trace_navgrid {label} must be [x, y] integers"
                    )
                return (raw[0], raw[1])

            document = payload.get("navgrid")
            if not isinstance(document, dict):
                raise TypeError(
                    "trace_navgrid navgrid must be a JSON object"
                )
            grid = NavGrid.from_dict(document)
            cell_size = trace_value("cell_size", 1.0)
            height = trace_value("height", 0.95)
            speed = trace_value("speed", 2.0)
            dt = trace_value("dt", 1.0 / 60.0)
            frames = payload.get("frames", 600)
            if isinstance(frames, bool) or not isinstance(frames, int) or frames < 1:
                raise ValueError("trace_navgrid frames must be a positive integer")
            if frames > 100000:
                raise ValueError("trace_navgrid frames must be at most 100000")
            raw_origin = payload.get("origin")
            if raw_origin is None:
                origin = Vec3()
            elif isinstance(raw_origin, (list, tuple)) and len(raw_origin) == 3:
                origin = Vec3(*raw_origin)
            else:
                raise ValueError(
                    "trace_navgrid origin must be three numbers or null"
                )
            start_cell = trace_cell("start")
            goal_cell = trace_cell("goal")
            body = CharacterBody(
                position=Vec3(
                    origin.x + (start_cell[0] + 0.5) * cell_size,
                    height,
                    origin.z + (start_cell[1] + 0.5) * cell_size,
                )
            )
            agent = NavAgent(
                grid,
                CharacterController(),
                body,
                cell_size=cell_size,
                origin=origin,
                height=height,
                speed=speed,
            )
            if not agent.set_goal(goal_cell):
                self.last_navgrid_trace = {
                    "found": False,
                    "steps": 0,
                    "reached": False,
                    "report": nav_agent_report(agent),
                }
            else:
                floor = AABB(
                    Vec3(0.0, -0.5, 0.0),
                    Vec3(500.0, 0.5, 500.0),
                )
                steps = 0
                report = nav_agent_report(agent)
                for _ in range(frames):
                    report = agent.step(dt, [floor])
                    steps += 1
                    if report["done"]:
                        break
                self.last_navgrid_trace = {
                    "found": True,
                    "steps": steps,
                    "reached": bool(report["done"]),
                    "report": report,
                }
        return action in NAVIGATION_ACTIONS

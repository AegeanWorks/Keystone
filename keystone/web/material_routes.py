"""Material editor actions for the local web console.

The HTTP session owns the library and registry; this mixin owns the material
actions. ``WebProblem`` is injected by the caller.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.material_library import material_from_document
from keystone.scene import Scene

find_node = None

MATERIAL_ACTIONS = frozenset(
    {"save_material", "assign_material", "delete_material", "restore_material"}
)


class MaterialRoutesMixin:
    """Handles material editor actions for a GameSession."""

    def material_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "save_material":
            if self.material_library is None:
                raise ValueError("no material library is configured")
            registry = self._registry_locked()
            if registry is None:
                raise ValueError("save_material needs an AssetRegistry")
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "material name must be a non-blank string"
                )
            data = dict(payload)
            data.pop("action", None)
            data["name"] = name
            material = material_from_document(data, registry)
            entry = self.material_library.save(name, material)
            registry.register(
                self.material_library.asset_id(name),
                material,
                kind="material",
                source=entry.path,
                replace=True,
            )
        elif action == "assign_material":
            node_id = payload.get("id") or self.selected_id
            if node_id is None:
                raise ValueError(
                    "select a node before assigning a material"
                )
            node = find_node(scene, node_id)
            name = payload.get("name")

            def apply_material() -> None:
                if name in (None, ""):
                    node.material = None
                    return
                if self.material_library is None:
                    raise ValueError(
                        "no material library is configured"
                    )
                registry = self._registry_locked()
                if registry is None:
                    raise ValueError(
                        "assign_material needs an AssetRegistry"
                    )
                record = registry.require(
                    self.material_library.asset_id(name)
                )
                if record.kind != "material":
                    raise ValueError(
                        f"asset {record.id!r} is not a material"
                    )
                node.material = record.payload

            self._apply_history(scene, apply_material)
            self.selected_id = node.id
        elif action == "delete_material":
            if self.material_library is None:
                raise ValueError("no material library is configured")
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "material name must be a non-blank string"
                )
            asset_id = self.material_library.asset_id(name)
            registry = self._registry_locked()
            used_by: list[str] = []
            if registry is not None:
                record = registry.get(asset_id)
                if record is not None:
                    used_by = [
                        node.id
                        for node in scene.traverse()
                        if node.material is record.payload
                    ]
            if used_by:
                raise ValueError(
                    f"material {name!r} is used by nodes: "
                    + ", ".join(used_by)
                )
            self.material_library.delete(name)
            if registry is not None:
                try:
                    registry.remove(asset_id)
                # hygiene: allow registry may already be absent
                except KeyError:
                    pass
        elif action == "restore_material":
            if self.material_library is None:
                raise ValueError("no material library is configured")
            entry = self.material_library.restore(payload.get("trash"))
            registry = self._registry_locked()
            if registry is not None:
                material = self.material_library.load(entry.name)
                registry.register(
                    self.material_library.asset_id(entry.name),
                    material,
                    kind="material",
                    source=entry.path,
                    replace=True,
                )
        return action in MATERIAL_ACTIONS

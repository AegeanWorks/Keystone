"""Asset reload helper for the local web console."""

from __future__ import annotations

from collections.abc import Mapping

from keystone.asset_io import rebind_node_assets, rebind_payload, rebind_prefab_assets
from keystone.assets import AssetRegistry
from keystone.geometry import Material
from keystone.prefab import Prefab
from keystone.scene import Scene
from keystone.web.history_routes import EditorHistory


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

"""Asset-inventory and payload helpers for the local web console.

These functions describe registry assets as JSON-safe editor data. They are
kept separate from the large scene-edit module so the asset resource can be
reviewed and changed without touching editor state transitions.
"""

from __future__ import annotations

import base64
import math
from collections.abc import Mapping

from keystone.geometry import Material, MeshData
from keystone.png import png_bytes
from keystone.prefab import Prefab
from keystone.texture import TextureData


def _texture_preview(texture: TextureData, max_size: int = 64) -> str:
    scale = max(1, math.ceil(max(texture.width, texture.height) / max_size))
    thumb_width = max(1, texture.width // scale)
    thumb_height = max(1, texture.height // scale)
    pixels = bytearray()
    for y in range(thumb_height):
        source_y = min(texture.height - 1, (y * texture.height) // thumb_height)
        for x in range(thumb_width):
            source_x = min(texture.width - 1, (x * texture.width) // thumb_width)
            offset = (source_y * texture.width + source_x) * 4
            pixels.extend(texture.rgba[offset : offset + 4])
    encoded = png_bytes(thumb_width, thumb_height, bytes(pixels), flip_vertical=False)
    return "data:image/png;base64," + base64.b64encode(encoded).decode("ascii")


def _texture_metadata(texture: TextureData) -> dict:
    return {
        "name": texture.name,
        "width": texture.width,
        "height": texture.height,
        "preview": _texture_preview(texture),
    }


def _asset_metadata(registry: object | None, kind: object, payload: object) -> dict:
    if kind == "mesh" and isinstance(payload, MeshData):
        if payload.positions:
            xs, ys, zs = zip(*payload.positions)
            minimum = [min(xs), min(ys), min(zs)]
            maximum = [max(xs), max(ys), max(zs)]
        else:
            minimum = [0.0, 0.0, 0.0]
            maximum = [0.0, 0.0, 0.0]
        return {
            "vertices": len(payload.positions),
            "triangles": len(payload.indices) // 3,
            "has_uvs": bool(payload.uvs),
            "has_colors": bool(payload.colors),
            "skin_joints": len(payload.skin_joints),
            "bounds": {"min": minimum, "max": maximum},
        }
    if kind == "material" and isinstance(payload, Material):
        texture = (
            _texture_metadata(payload.texture)
            if isinstance(payload.texture, TextureData)
            else None
        )
        return {
            "color": [payload.color.x, payload.color.y, payload.color.z],
            "specular": payload.specular,
            "shininess": payload.shininess,
            "metallic": payload.metallic,
            "roughness": payload.roughness,
            "emissive": [payload.emissive.x, payload.emissive.y, payload.emissive.z],
            "checker_scale": payload.checker_scale,
            "has_texture": texture is not None,
            "texture": texture,
            "texture_id": _payload_id(registry, payload.texture, "texture"),
        }
    if kind == "texture" and isinstance(payload, TextureData):
        return _texture_metadata(payload)
    if kind == "prefab" and isinstance(payload, Prefab):
        try:
            dependencies = list(payload.asset_ids(registry))
        except (TypeError, ValueError):
            dependencies = []
        return {"node_count": payload.node_count, "asset_dependencies": dependencies}
    return {}


def asset_entries(registry: object | None) -> list[dict[str, object]]:
    """Return the registry's JSON-safe asset inventory for the editor."""
    if registry is None:
        return []
    try:
        records = list(registry)
    except TypeError:
        records = []
    if records:
        entries: list[dict[str, object]] = []
        for record in records:
            describe = getattr(record, "describe", None)
            if not callable(describe):
                continue
            try:
                entry = describe()
            except (TypeError, ValueError):
                continue
            if not isinstance(entry, dict):
                continue
            entry = dict(entry)
            entry["metadata"] = _asset_metadata(
                registry,
                getattr(record, "kind", None),
                getattr(record, "payload", None),
            )
            entries.append(entry)
        return sorted(entries, key=lambda item: str(item.get("id", "")))
    describe = getattr(registry, "describe", None)
    if not callable(describe):
        return []
    try:
        document = describe()
    except (TypeError, ValueError):
        return []
    if not isinstance(document, Mapping):
        return []
    assets = document.get("assets", [])
    if not isinstance(assets, list):
        return []
    return [item for item in assets if isinstance(item, Mapping)]


def _payload_id(registry: object | None, payload: object | None, kind: str) -> str | None:
    if payload is None or registry is None:
        return None
    for record in registry:  # type: ignore[union-attr]
        if getattr(record, "payload", None) is payload and getattr(record, "kind", None) == kind:
            return str(record.id)
    return None


def _asset_payload(
    registry: object | None,
    value: object,
    kind: str,
    label: str,
) -> object | None:
    if value is None or value == "":
        return None
    if not isinstance(value, str):
        raise TypeError(f"{label} asset id must be a string or null")
    if not value.strip():
        raise ValueError(f"{label} asset id must be non-blank or null")
    if registry is None:
        raise ValueError(f"{label} needs an AssetRegistry")
    try:
        record = registry.require(value)  # type: ignore[union-attr]
    except KeyError as exc:
        raise ValueError(f"{label} asset {value!r} is not registered") from exc
    if record.kind != kind:
        raise ValueError(f"{label} asset {value!r} is not a {kind}")
    return record.payload

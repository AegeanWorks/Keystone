"""Scene-inspection resource for the local web console.

The HTTP session owns locking and selection; this mixin owns the /api/inspector
resource so it can be reviewed without the rest of the web server.
"""

from __future__ import annotations

from keystone.web.scene import scene_document
from keystone.web.schema import SCENE_SCHEMA


def _enabled(value: object) -> bool:
    if value is None:
        return False
    return bool(getattr(value, "enabled", value))


class SceneRoutesMixin:
    """Builds the scene inspector document for a locked game session."""

    def inspector(self) -> dict:
        from keystone.batch import merge_batches, plan_batches

        with self.lock:
            scene = self._scene_locked()
            document = scene_document(scene, game=self.name)
            try:
                batches = plan_batches(scene)
            except (AttributeError, TypeError, ValueError):
                batches = {"schema": 1, "groups": 0, "draw_calls": 0, "batched_calls": 0, "saved_calls": 0, "triangles": 0, "batches": []}
            try:
                merged = merge_batches(scene)
                merged_summary = {
                    "groups": merged["groups"],
                    "merged_calls": merged["merged_calls"],
                    "saved_calls": merged["saved_calls"],
                    "triangles": merged["triangles"],
                    "skin_merged_calls": merged["skin_merged_calls"],
                    "skin_saved_calls": merged["skin_saved_calls"],
                }
            except (AttributeError, TypeError, ValueError):
                merged_summary = None
            try:
                from keystone.gpu.instancing import plan_instanced

                instanced = plan_instanced(scene)
                instancing_summary = {
                    "groups": instanced["groups"],
                    "instanced_calls": instanced["instanced_calls"],
                    "saved_calls": instanced["saved_calls"],
                    "instances": instanced["instances"],
                    "triangles": instanced["triangles"],
                }
            except (AttributeError, TypeError, ValueError):
                instancing_summary = None
            mixer = getattr(self.game, "mixer", None)
            audio = None
            if mixer is not None and hasattr(mixer, "voice_count"):
                try:
                    from keystone.audio import audio_report

                    clip = mixer.render() if hasattr(mixer, "render") else None
                    voices = mixer.voice_count() if callable(mixer.voice_count) else 0
                    buses = dict(mixer.buses) if isinstance(getattr(mixer, "buses", None), dict) else {}
                    audio = audio_report(clip, voices=voices, buses=buses) if clip is not None else {"voices": voices, "buses": buses}
                except (AttributeError, TypeError, ValueError):
                    audio = None
            animation = None
            for attribute in ("animations", "animator", "controller"):
                try:
                    controller = getattr(self.game, attribute, None)
                    clips = getattr(controller, "clips", None) if controller is not None else None
                    if not isinstance(clips, dict):
                        continue
                    from keystone.animation import animation_report

                    animation = animation_report(controller)
                except (AttributeError, TypeError, ValueError, KeyError):
                    animation = None
                    continue
                break
            particles = None
            for attribute in ("particles", "fx", "particle_system"):
                try:
                    system = getattr(self.game, attribute, None)
                    if system is None or not hasattr(system, "alive_count"):
                        continue
                    from keystone.particles import particles_report

                    particles = particles_report(system)
                except (AttributeError, TypeError, ValueError):
                    particles = None
                    continue
                break
            assets = None
            registry = getattr(self.game, "assets", None)
            if registry is not None and hasattr(registry, "describe"):
                try:
                    inventory = registry.describe()
                    counts = inventory.get("stats", {}) if isinstance(inventory, dict) else {}
                    items = inventory.get("assets", []) if isinstance(inventory, dict) else []
                    assets = {
                        "total": counts.get("total", len(items) if isinstance(items, list) else 0),
                        "kinds": counts.get("kinds", {}),
                        "ids": sorted(item.get("id", "") for item in items if isinstance(item, dict))[:64],
                        "truncated": isinstance(items, list) and len(items) > 64,
                    }
                except (AttributeError, TypeError, ValueError):
                    assets = None
            shadow = getattr(scene, "shadow", None)
            color = getattr(scene, "color", None)
            post = getattr(scene, "post", None)
            bloom = getattr(scene, "bloom", None)
            sprite = getattr(scene, "sprite", None)
            culling = getattr(scene, "culling", None)
            return {
                "schema": 1,
                "game": self.name,
                "node_count": document["node_count"],
                "mesh_count": document["mesh_count"],
                "texture_count": document["texture_count"],
                "batches": batches,
                "merged": merged_summary,
                "instancing": instancing_summary,
                "shadows": {"enabled": _enabled(shadow), "size": 1024 if _enabled(shadow) else 0},
                "color": {"enabled": _enabled(color)},
                "post": {"enabled": _enabled(post)},
                "bloom": {"enabled": _enabled(bloom)},
                "sprites": {"enabled": _enabled(sprite)},
                "culling": {"enabled": _enabled(culling)},
                "audio": audio,
                "animation": animation,
                "particles": particles,
                "assets": assets,
                "scene_schema": SCENE_SCHEMA["version"],
            }

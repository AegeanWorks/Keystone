from __future__ import annotations

from collections.abc import Mapping

from keystone.camera import MAX_PITCH
from keystone.scene import (
    POST_AA_MODES,
    POST_TONES,
    BloomSettings,
    ColorSettings,
    CullingSettings,
    DirectionalLight,
    PointLight,
    PostSettings,
    Scene,
    ShadowSettings,
    SpriteSettings,
)
from keystone.web.scene_settings_routes import (
    _finite_number,
    _payload_vec3,
    _unknown_keys,
)

ENVIRONMENT_KEYS = frozenset(
    {
        "ambient", "background", "sky", "fog_density", "light", "point_light", "point_lights",
        "shadow", "color", "post", "tone", "exposure", "vignette", "anti_alias", "bloom",
        "sprites", "culling",
    }
)


def set_scene(scene: Scene, payload: Mapping[str, object]) -> Scene:
    """Update camera and/or environment settings after full validation."""
    if not isinstance(scene, Scene):
        raise TypeError("set_scene target must be a Scene")
    if not isinstance(payload, Mapping):
        raise TypeError("set_scene payload must be a mapping")
    _unknown_keys(
        payload, {"action", "camera", "environment"}, "set_scene payload"
    )
    if "camera" not in payload and "environment" not in payload:
        raise ValueError("set_scene needs camera or environment")
    camera_payload = payload.get("camera")
    environment_payload = payload.get("environment")
    if camera_payload is not None and not isinstance(camera_payload, Mapping):
        raise TypeError("camera must be a mapping or null")
    if environment_payload is not None and not isinstance(
        environment_payload, Mapping
    ):
        raise TypeError("environment must be a mapping or null")
    if camera_payload is None and environment_payload is None:
        raise ValueError("set_scene needs camera or environment data")
    if camera_payload == {}:
        raise ValueError("camera needs at least one field")
    if environment_payload == {}:
        raise ValueError("environment needs at least one field")

    camera = scene.camera
    position = camera.position
    yaw = camera.yaw
    pitch = camera.pitch
    fov_y = camera.fov_y
    near = camera.near
    far = camera.far
    if isinstance(camera_payload, Mapping):
        _unknown_keys(
            camera_payload,
            {"position", "yaw", "pitch", "fov_y", "near", "far"},
            "camera",
        )
        if "position" in camera_payload:
            position = _payload_vec3(camera_payload["position"], "camera position")
        if "yaw" in camera_payload:
            yaw = _finite_number(camera_payload["yaw"], "camera yaw")
        if "pitch" in camera_payload:
            pitch = _finite_number(camera_payload["pitch"], "camera pitch")
        if "fov_y" in camera_payload:
            fov_y = _finite_number(camera_payload["fov_y"], "camera fov_y")
            if not 0.0 < fov_y < 180.0:
                raise ValueError("camera fov_y must be between 0 and 180")
        if "near" in camera_payload:
            near = _finite_number(camera_payload["near"], "camera near")
            if near <= 0.0:
                raise ValueError("camera near must be positive")
        if "far" in camera_payload:
            far = _finite_number(camera_payload["far"], "camera far")
        if far <= near:
            raise ValueError("camera far must be greater than near")
        pitch = max(-MAX_PITCH, min(MAX_PITCH, pitch))

    ambient = scene.ambient
    background = scene.background
    sky = scene.sky
    fog_density = scene.fog_density
    light = scene.light
    point_light = scene.point_light
    point_lights = list(scene.point_lights)
    shadow = scene.shadow.enabled
    color = scene.color.enabled
    post = scene.post.enabled
    tone = scene.post.tone
    exposure = scene.post.exposure
    vignette = scene.post.vignette
    anti_alias = scene.post.anti_alias
    bloom = scene.bloom.enabled
    sprites = scene.sprite.enabled
    culling = scene.culling.enabled
    if isinstance(environment_payload, Mapping):
        _unknown_keys(environment_payload, ENVIRONMENT_KEYS, "environment")
        for key, label in (
            ("ambient", "environment ambient"),
            ("background", "environment background"),
            ("sky", "environment sky"),
        ):
            if key in environment_payload:
                value = _payload_vec3(environment_payload[key], label)
                if key == "ambient":
                    ambient = value
                elif key == "background":
                    background = value
                else:
                    sky = value
        if "fog_density" in environment_payload:
            fog_density = _finite_number(
                environment_payload["fog_density"], "environment fog_density"
            )
            if fog_density < 0.0:
                raise ValueError("environment fog_density must be non-negative")
        if "light" in environment_payload:
            raw = environment_payload["light"]
            if not isinstance(raw, Mapping):
                raise TypeError("environment light must be a mapping")
            _unknown_keys(raw, {"direction", "color", "intensity"}, "environment light")
            direction = light.direction
            light_color = light.color
            intensity = light.intensity
            if "direction" in raw:
                direction = _payload_vec3(raw["direction"], "light direction")
            if "color" in raw:
                light_color = _payload_vec3(raw["color"], "light color")
            if "intensity" in raw:
                intensity = _finite_number(raw["intensity"], "light intensity")
            light = DirectionalLight(
                direction=direction, color=light_color, intensity=intensity
            )
        if "point_light" in environment_payload:
            raw = environment_payload["point_light"]
            if raw is None:
                point_light = None
                point_lights = []
            elif isinstance(raw, Mapping):
                _unknown_keys(
                    raw,
                    {"position", "color", "intensity", "radius"},
                    "environment point_light",
                )
                base = point_light or PointLight()
                point_position = base.position
                point_color = base.color
                point_intensity = base.intensity
                radius = base.radius
                if "position" in raw:
                    point_position = _payload_vec3(
                        raw["position"], "point light position"
                    )
                if "color" in raw:
                    point_color = _payload_vec3(raw["color"], "point light color")
                if "intensity" in raw:
                    point_intensity = _finite_number(
                        raw["intensity"], "point light intensity"
                    )
                if "radius" in raw:
                    radius = _finite_number(raw["radius"], "point light radius")
                point_light = PointLight(
                    position=point_position,
                    color=point_color,
                    intensity=point_intensity,
                    radius=radius,
                )
                # The legacy single-light field writes through the list, so a
                # script that sends only point_light keeps updating the scene.
                point_lights = [point_light]
            else:
                raise TypeError("environment point_light must be a mapping or null")
        if "point_lights" in environment_payload:
            raw_lights = environment_payload["point_lights"]
            if raw_lights is None:
                point_lights = []
            elif isinstance(raw_lights, (list, tuple)):
                parsed: list[PointLight] = []
                for index, raw in enumerate(raw_lights):
                    if not isinstance(raw, Mapping):
                        raise TypeError(
                            f"environment point_lights[{index}] must be a mapping"
                        )
                    _unknown_keys(
                        raw,
                        {"position", "color", "intensity", "radius"},
                        f"environment point_lights[{index}]",
                    )
                    base = PointLight()
                    parsed.append(
                        PointLight(
                            position=_payload_vec3(
                                raw.get("position", list(base.position)),
                                f"point_lights[{index}] position",
                            ),
                            color=_payload_vec3(
                                raw.get("color", list(base.color)),
                                f"point_lights[{index}] color",
                            ),
                            intensity=_finite_number(
                                raw.get("intensity", base.intensity),
                                f"point_lights[{index}] intensity",
                            ),
                            radius=_finite_number(
                                raw.get("radius", base.radius),
                                f"point_lights[{index}] radius",
                            ),
                        )
                    )
                point_lights = parsed
            else:
                raise TypeError("environment point_lights must be a list or null")
        toggles = {
            "shadow": (shadow, "shadow"),
            "color": (color, "color"),
            "post": (post, "post"),
            "bloom": (bloom, "bloom"),
            "sprites": (sprites, "sprites"),
            "culling": (culling, "culling"),
        }
        values: dict[str, bool] = {}
        for key, (_, label) in toggles.items():
            if key in environment_payload:
                value = environment_payload[key]
                if not isinstance(value, bool):
                    raise TypeError(f"environment {label} must be a boolean")
                values[key] = value
        shadow = values.get("shadow", shadow)
        color = values.get("color", color)
        post = values.get("post", post)
        bloom = values.get("bloom", bloom)
        sprites = values.get("sprites", sprites)
        culling = values.get("culling", culling)
        if "tone" in environment_payload:
            raw_tone = environment_payload["tone"]
            if not isinstance(raw_tone, str) or raw_tone not in POST_TONES:
                raise ValueError(
                    "environment tone must be one of " + ", ".join(POST_TONES)
                )
            tone = raw_tone
        if "exposure" in environment_payload:
            exposure = _finite_number(
                environment_payload["exposure"], "environment exposure"
            )
            if exposure < 0.0:
                raise ValueError("environment exposure must be non-negative")
        if "vignette" in environment_payload:
            vignette = _finite_number(
                environment_payload["vignette"], "environment vignette"
            )
            if not 0.0 <= vignette <= 1.0:
                raise ValueError("environment vignette must be within [0, 1]")
        if "anti_alias" in environment_payload:
            raw_aa = environment_payload["anti_alias"]
            if not isinstance(raw_aa, str) or raw_aa not in POST_AA_MODES:
                raise ValueError(
                    "environment anti_alias must be one of " + ", ".join(POST_AA_MODES)
                )
            anti_alias = raw_aa

    scene.camera.position = position
    scene.camera.yaw = yaw
    scene.camera.pitch = pitch
    scene.camera.fov_y = fov_y
    scene.camera.near = near
    scene.camera.far = far
    scene.ambient = ambient
    scene.background = background
    scene.sky = sky
    scene.fog_density = fog_density
    scene.light = light
    scene.point_lights = point_lights
    scene.shadow = ShadowSettings(enabled=shadow)
    scene.color = ColorSettings(enabled=color)
    scene.post = PostSettings(
        enabled=post,
        tone=tone,
        exposure=exposure,
        vignette=vignette,
        anti_alias=anti_alias,
    )
    scene.bloom = BloomSettings(enabled=bloom)
    scene.sprite = SpriteSettings(enabled=sprites)
    scene.culling = CullingSettings(enabled=culling)
    return scene

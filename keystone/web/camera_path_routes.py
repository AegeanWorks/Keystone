"""Camera-path authoring resource for the local web console.

The editor session owns the action dispatch; this mixin owns the camera-path
actions and their pose/payload validation so they can be reviewed as one resource.
"""

from __future__ import annotations

import math
from collections.abc import Mapping

from keystone.camera_path import (
    CameraKey,
    camera_key_from_dict,
    camera_path_from_dict,
    camera_path_report,
    camera_path_to_dict,
    insert_camera_key,
    remove_camera_key,
)
from keystone.scene import Scene

CAMERA_PATH_ACTIONS = frozenset(
    {
        "save_camera_path",
        "rename_camera_path",
        "duplicate_camera_path",
        "load_camera_path",
        "delete_camera_path",
        "restore_camera_path",
        "preview_camera_path",
        "set_camera_path_key",
        "remove_camera_path_key",
    }
)


def _camera_key_from_pose(moment: float, pose: object) -> CameraKey:
    """Build a key from a viewport pose: position plus quat or yaw/pitch.

    The stored key document always carries a quaternion; yaw/pitch is an input
    convenience for clients that own an orbit camera, never a storage shape.
    """
    if not isinstance(pose, dict):
        raise TypeError("set_camera_path_key pose must be a JSON object")
    if "position" not in pose:
        raise ValueError("set_camera_path_key pose needs a position")
    anchor = camera_key_from_dict(
        {"time": moment, "position": pose["position"]}
    )
    if "yaw" in pose or "pitch" in pose:
        unknown = set(pose) - {"position", "yaw", "pitch", "fov_y"}
        if unknown:
            raise ValueError(
                f"camera path pose has unknown keys: {sorted(unknown)}"
            )
        if "rotation" in pose:
            raise ValueError(
                "camera path pose takes rotation or yaw/pitch, not both"
            )
        return CameraKey.from_view(
            moment,
            anchor.position,
            pose.get("yaw", 0.0),
            pose.get("pitch", 0.0),
            fov_y=pose.get("fov_y", 60.0),
        )
    unknown = set(pose) - {"position", "rotation", "fov_y"}
    if unknown:
        raise ValueError(f"camera path pose has unknown keys: {sorted(unknown)}")
    document = {"time": moment, "position": pose["position"]}
    if "rotation" in pose:
        document["rotation"] = pose["rotation"]
    if "fov_y" in pose:
        document["fov_y"] = pose["fov_y"]
    return camera_key_from_dict(document)


class CameraPathRoutesMixin:
    """Handles the camera-path editor actions for a GameSession."""

    def camera_path_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "save_camera_path":
            if self.camera_path_library is None:
                raise ValueError(
                    "no camera path library is configured"
                )
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "camera path name must be a non-blank string"
                )
            data = payload.get("path")
            if not isinstance(data, dict):
                raise TypeError(
                    "save_camera_path path must be a JSON object"
                )
            camera_path = camera_path_from_dict(data)
            self.camera_path_library.save(name, camera_path)
        elif action in ("rename_camera_path", "duplicate_camera_path"):
            if self.camera_path_library is None:
                raise ValueError(
                    "no camera path library is configured"
                )
            name = payload.get("name")
            new_name = payload.get("new_name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "camera path name must be a non-blank string"
                )
            if not isinstance(new_name, str) or not new_name.strip():
                raise ValueError(
                    "camera path new_name must be a non-blank string"
                )
            try:
                if action == "rename_camera_path":
                    entry = self.camera_path_library.rename(
                        name, new_name
                    )
                else:
                    entry = self.camera_path_library.duplicate(
                        name, new_name
                    )
            except FileExistsError as exc:
                raise problem(
                    400,
                    str(exc),
                    "choose a camera path name that does not exist",
                ) from exc
            camera_path = self.camera_path_library.load(entry.name)
            self.last_camera_path_document = {
                "name": entry.name,
                "path": camera_path_to_dict(camera_path),
            }
        elif action == "load_camera_path":
            if self.camera_path_library is None:
                raise ValueError(
                    "no camera path library is configured"
                )
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "camera path name must be a non-blank string"
                )
            camera_path = self.camera_path_library.load(name)
            self.last_camera_path_document = {
                "name": name,
                "path": camera_path_to_dict(camera_path),
            }
        elif action == "delete_camera_path":
            if self.camera_path_library is None:
                raise ValueError(
                    "no camera path library is configured"
                )
            self.camera_path_library.delete(payload.get("name"))
        elif action == "restore_camera_path":
            if self.camera_path_library is None:
                raise ValueError(
                    "no camera path library is configured"
                )
            try:
                self.camera_path_library.restore(
                    payload.get("trash")
                )
            except FileExistsError as exc:
                raise problem(
                    400,
                    str(exc),
                    "rename or delete the live camera path before restoring",
                ) from exc
        elif action == "preview_camera_path":
            name = payload.get("name")
            path_payload = payload.get("path")
            if name is not None and path_payload is not None:
                raise ValueError(
                    "preview_camera_path needs name or path, not both"
                )
            if name is not None:
                if self.camera_path_library is None:
                    raise ValueError(
                        "no camera path library is configured"
                    )
                camera_path = self.camera_path_library.load(name)
                source = "library"
            else:
                if not isinstance(path_payload, dict):
                    raise TypeError(
                        "preview_camera_path path must be a JSON object"
                    )
                camera_path = camera_path_from_dict(path_payload)
                name = None
                source = "inline"
            time = payload.get("time", 0.0)
            if (
                isinstance(time, bool)
                or not isinstance(time, (int, float))
                or not math.isfinite(time)
                or time < 0.0
            ):
                raise ValueError(
                    "preview_camera_path time must be a non-negative finite number"
                )
            pose = camera_path.sample(float(time))
            self.last_camera_path_preview = {
                "name": name,
                "source": source,
                "time": round(float(time), 6),
                "pose": {
                    "position": [
                        round(pose.position.x, 6),
                        round(pose.position.y, 6),
                        round(pose.position.z, 6),
                    ],
                    "rotation": [
                        round(pose.rotation.x, 6),
                        round(pose.rotation.y, 6),
                        round(pose.rotation.z, 6),
                        round(pose.rotation.w, 6),
                    ],
                    "fov_y": round(pose.fov_y, 6),
                    "yaw": round(pose.yaw, 6),
                    "pitch": round(pose.pitch, 6),
                },
                "path": camera_path_report(camera_path),
            }
        elif action in ("set_camera_path_key", "remove_camera_path_key"):
            if self.camera_path_library is None:
                raise ValueError(
                    "no camera path library is configured"
                )
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "camera path name must be a non-blank string"
                )
            time = payload.get("time")
            if (
                isinstance(time, bool)
                or not isinstance(time, (int, float))
                or not math.isfinite(time)
                or time < 0.0
            ):
                raise ValueError(
                    "camera path key time must be a finite non-negative number"
                )
            existing = None
            try:
                existing = self.camera_path_library.load(name)
            except KeyError:
                if action == "remove_camera_path_key":
                    raise
            if action == "set_camera_path_key":
                pose = payload.get("pose")
                if pose is None:
                    key = CameraKey.from_camera(float(time), scene.camera)
                    source = "camera"
                else:
                    key = _camera_key_from_pose(float(time), pose)
                    source = "pose"
                updated, replaced = insert_camera_key(existing, key)
                self.camera_path_library.save(name, updated)
                removed = 0
            else:
                updated, removed = remove_camera_key(existing, float(time))
                self.camera_path_library.save(name, updated)
                replaced = False
                source = None
            self.last_camera_path_key = {
                "action": action,
                "name": name,
                "time": round(float(time), 6),
                "source": source,
                "keys": len(updated.keys),
                "replaced": replaced,
                "removed": removed,
                "duration": round(updated.duration, 6),
                "loop": updated.loop,
            }
            self.last_camera_path_document = {
                "name": name,
                "path": camera_path_to_dict(updated),
            }
        return action in CAMERA_PATH_ACTIONS

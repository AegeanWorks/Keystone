"""Play-mode editor actions for the local web console.

The HTTP session owns play state; this mixin owns the play-mode actions.
"""

from __future__ import annotations

from collections.abc import Mapping

from keystone.input import ActionState
from keystone.lifecycle import ComponentRuntime
from keystone.replay import FIXED_STEP
from keystone.scene import Scene
from keystone.scene_snapshot import restore_scene, scene_to_dict

PLAY_ACTIONS = frozenset(
    {"play_start", "play_step", "play_pause", "play_resume", "play_stop"}
)


class PlayModeRoutesMixin:
    """Handles play-mode editor actions for a GameSession."""

    def play_mode_action(self, action: str, payload: Mapping[str, object], scene: Scene) -> bool:
        if action == "play_start":
            if self.playing:
                raise ValueError("play mode is already active")
            registry = self._registry_locked()
            snapshot = scene_to_dict(scene, registry)
            lifecycle = ComponentRuntime(scene)
            try:
                lifecycle.start()
            except Exception:
                restore_scene(
                    scene, snapshot, registry, self.component_types
                )
                raise
            self._play_snapshot = snapshot
            self.lifecycle = lifecycle
            self.playing = True
            self.play_frames = 0
            self.play_paused = False
            self.history.clear()
        elif action == "play_step":
            if not self.playing:
                raise ValueError("play mode is not active")
            frames = payload.get("frames", 1)
            if (
                isinstance(frames, bool)
                or not isinstance(frames, int)
                or frames < 1
                or frames > 10_000
            ):
                raise ValueError("play frames must be an integer between 1 and 10000")
            actions = payload.get("actions", [])
            if not isinstance(actions, list):
                raise TypeError("play actions must be a list")
            script = [ActionState.from_dict(item) for item in actions]
            for index in range(frames):
                if script:
                    state = (
                        script[index]
                        if index < len(script)
                        else script[-1].without_pressed()
                    )
                else:
                    state = ActionState()
                if self.lifecycle is not None:
                    self.lifecycle.update(FIXED_STEP)
                self.game.update(FIXED_STEP, state)
            self.play_frames += frames
        elif action == "play_pause":
            if not self.playing:
                raise ValueError("play mode is not active")
            self.play_paused = True
        elif action == "play_resume":
            if not self.playing:
                raise ValueError("play mode is not active")
            self.play_paused = False
        elif action == "play_stop":
            if not self.playing:
                raise ValueError("play mode is not active")
            lifecycle = self.lifecycle
            self.lifecycle = None
            try:
                if lifecycle is not None:
                    lifecycle.stop()
            finally:
                if self._play_snapshot is not None:
                    restore_scene(
                        scene,
                        self._play_snapshot,
                        self._registry_locked(),
                        self.component_types,
                    )
                self.playing = False
                self.play_frames = 0
                self.play_paused = False
                self._play_snapshot = None
                self.history.clear()
                self.selected_id = None
        return action in PLAY_ACTIONS

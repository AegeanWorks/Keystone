"""State-machine editor actions for the local web console.

The HTTP session owns the library and editor state; this mixin owns the
state-machine actions. ``WebProblem`` is injected by the caller.
"""

from __future__ import annotations

import math
from collections.abc import Mapping

from keystone.animation import apply_pose
from keystone.animation_state import AnimationStateMachine
from keystone.scene import Scene

STATE_MACHINE_ACTIONS = frozenset(
    {
        "save_state_machine", "load_state_machine", "rename_state_machine",
        "duplicate_state_machine", "delete_state_machine", "restore_state_machine",
        "preview_state_machine",
    }
)


class StateMachineRoutesMixin:
    """Handles state-machine editor actions for a GameSession."""

    def state_machine_action(
        self, action: str, payload: Mapping[str, object], scene: Scene, problem: type[Exception]
    ) -> bool:
        if action == "save_state_machine":
            if self.state_machine_library is None:
                raise ValueError(
                    "no state machine library is configured"
                )
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "state machine name must be a non-blank string"
                )
            data = payload.get("machine")
            if not isinstance(data, dict):
                raise TypeError(
                    "save_state_machine machine must be a JSON object"
                )
            machine = AnimationStateMachine.from_dict(data)
            self.state_machine_library.save(name, machine)
        elif action == "load_state_machine":
            if self.state_machine_library is None:
                raise ValueError(
                    "no state machine library is configured"
                )
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "state machine name must be a non-blank string"
                )
            machine = self.state_machine_library.load(name)
            self.last_state_machine_document = {
                "name": name,
                "machine": machine.to_dict(),
            }
        elif action == "rename_state_machine":
            if self.state_machine_library is None:
                raise ValueError(
                    "no state machine library is configured"
                )
            try:
                self.state_machine_library.rename(
                    payload.get("name"), payload.get("new_name")
                )
            except FileExistsError as exc:
                raise problem(
                    400,
                    str(exc),
                    "choose a state machine name that does not exist",
                ) from exc
        elif action == "duplicate_state_machine":
            if self.state_machine_library is None:
                raise ValueError(
                    "no state machine library is configured"
                )
            try:
                self.state_machine_library.duplicate(
                    payload.get("name"), payload.get("new_name")
                )
            except FileExistsError as exc:
                raise problem(
                    400,
                    str(exc),
                    "choose a state machine name that does not exist",
                ) from exc
        elif action == "delete_state_machine":
            if self.state_machine_library is None:
                raise ValueError(
                    "no state machine library is configured"
                )
            self.state_machine_library.delete(payload.get("name"))
        elif action == "restore_state_machine":
            if self.state_machine_library is None:
                raise ValueError(
                    "no state machine library is configured"
                )
            try:
                self.state_machine_library.restore(
                    payload.get("trash")
                )
            except FileExistsError as exc:
                raise problem(
                    400,
                    str(exc),
                    "rename or delete the live state machine before restoring",
                ) from exc
        elif action == "preview_state_machine":
            if self.state_machine_library is None:
                raise ValueError(
                    "no state machine library is configured"
                )
            name = payload.get("name")
            if not isinstance(name, str) or not name.strip():
                raise ValueError(
                    "preview_state_machine name must be a non-blank string"
                )
            machine = self.state_machine_library.load(name)
            parameters = payload.get("parameters", {})
            if not isinstance(parameters, dict):
                raise TypeError(
                    "preview_state_machine parameters must be a JSON object"
                )
            for key, value in parameters.items():
                machine.set_parameter(key, value)
            triggers = payload.get("triggers", [])
            if not isinstance(triggers, list) or any(
                not isinstance(item, str) or not item.strip()
                for item in triggers
            ):
                raise ValueError(
                    "preview_state_machine triggers must be a list of non-blank strings"
                )
            for trigger in triggers:
                machine.set_trigger(trigger)
            frames = payload.get("frames", 1)
            if (
                isinstance(frames, bool)
                or not isinstance(frames, int)
                or not 1 <= frames <= 10_000
            ):
                raise ValueError(
                    "preview_state_machine frames must be an integer between 1 and 10000"
                )
            step = payload.get("step", 1.0 / 60.0)
            if (
                isinstance(step, bool)
                or not isinstance(step, (int, float))
                or not math.isfinite(step)
                or step <= 0.0
            ):
                raise ValueError(
                    "preview_state_machine step must be a positive finite number"
                )
            record = payload.get("record", True)
            if not isinstance(record, bool):
                raise TypeError(
                    "preview_state_machine record must be a boolean"
                )
            pose: dict = {}
            for _ in range(frames):
                pose = machine.advance(float(step))
            if record:
                updated = self._apply_history(
                    scene, lambda: apply_pose(scene, pose)
                )
            else:
                updated = apply_pose(scene, pose)
                self.last_diff = None
            self.last_state_machine_preview = {
                "name": name,
                "frames": frames,
                "step": round(float(step), 6),
                "current": machine.current,
                "parameters": dict(
                    sorted(machine.parameters.items())
                ),
                "events": list(machine.events),
                "updated": list(updated),
                "record": record,
                "report": machine.report(),
            }
        return action in STATE_MACHINE_ACTIONS

"""Opt-in full-state hashing, separate from the public progress snapshot."""

import unittest

from keystone.input import ActionState
from keystone.rng import RandomStream
from keystone.samples import CubeDemo
from keystone.testing import (
    STATE_SECTIONS,
    assert_full_state_deterministic,
    full_state_hash,
    state_hash,
)


class StateCube(CubeDemo):
    name = "state-cube"

    def __init__(self, seed: int = 7) -> None:
        super().__init__()
        self.rng = RandomStream(seed)
        self.spawn_queue = ["grunt", "warlord"]
        self.velocity = (1.0, 0.0, -2.0)
        self.cooldowns = {"fire": 0.5, "dash": 0.0}
        self.presentation = "hud-label"

    def full_state(self) -> dict:
        return {
            "rng": self.rng.snapshot().to_dict(),
            "spawn_queue": list(self.spawn_queue),
            "velocity": list(self.velocity),
            "cooldowns": dict(self.cooldowns),
            "presentation": self.presentation,
        }


class StateHashTest(unittest.TestCase):
    def state(self):
        return {
            "rng": {"schema": 1, "seed": 7, "state": 7},
            "spawn_queue": ["grunt", "warlord"],
            "velocity": [1.0, 0.0, -2.0],
            "cooldowns": {"fire": 0.5, "dash": 0.0},
            "presentation": "hud-label",
        }

    def test_sections_are_the_documented_hidden_fields(self):
        self.assertEqual(
            STATE_SECTIONS, ("rng", "spawn_queue", "velocity", "cooldowns")
        )

    def test_hash_is_stable_and_ignores_extra_fields(self):
        first = state_hash(self.state())
        reordered = dict(reversed(list(self.state().items())))
        reordered["presentation"] = "changed-hud-label"
        self.assertEqual(first, state_hash(reordered))
        self.assertEqual(len(first), 64)

    def test_hash_detects_every_hidden_section(self):
        baseline = state_hash(self.state())
        changes = {
            "rng": {"schema": 1, "seed": 7, "state": 8},
            "spawn_queue": ["grunt", "boss"],
            "velocity": [1.0, 0.0, -3.0],
            "cooldowns": {"fire": 0.25, "dash": 0.0},
        }
        for section, value in changes.items():
            with self.subTest(section=section):
                state = self.state()
                state[section] = value
                self.assertNotEqual(baseline, state_hash(state))

    def test_missing_section_is_actionable(self):
        state = self.state()
        del state["cooldowns"]
        with self.assertRaises(ValueError) as caught:
            state_hash(state)
        self.assertIn("Why:", str(caught.exception))
        self.assertIn("Fix:", str(caught.exception))

    def test_full_state_hash_is_opt_in(self):
        self.assertEqual(full_state_hash(StateCube()), state_hash(self.state()))
        with self.assertRaises(TypeError) as caught:
            full_state_hash(CubeDemo())
        self.assertIn("full_state()", str(caught.exception))

    def test_public_snapshot_does_not_expose_hidden_state(self):
        snapshot = StateCube().snapshot()
        for section in STATE_SECTIONS:
            self.assertNotIn(section, snapshot)

    def test_deterministic_factory_passes_and_divergent_one_fails(self):
        good = assert_full_state_deterministic(
            lambda: StateCube(), [ActionState(forward=1.0)], frames=3
        )
        self.assertTrue(good["ok"])
        self.assertEqual(good["hashes"][0], good["hashes"][1])
        seeds = iter((7, 8))
        with self.assertRaises(AssertionError):
            assert_full_state_deterministic(
                lambda: StateCube(next(seeds)),
                [ActionState(forward=1.0)],
                frames=3,
            )


if __name__ == "__main__":
    unittest.main()

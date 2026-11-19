"""The schema impact table must match source and history."""

import unittest

from keystone.schema import EDITOR_SCHEMA_VERSION
from keystone.schema_diff import current_versions, diff, history


class SchemaDiffTest(unittest.TestCase):
    def test_current_versions_match_the_source(self):
        self.assertEqual(current_versions()["editor"], EDITOR_SCHEMA_VERSION)

    def test_history_covers_the_four_recorded_bumps(self):
        records = history()
        versions = [record["version"] for record in records]
        for version in (63, 64, 65, 66):
            self.assertIn(version, versions)
        bump = next(record for record in records if record["version"] == 66)
        self.assertEqual(bump["previous"], 65)
        self.assertEqual(bump["commit"][:7], "fc6734e")
        self.assertIn("rename_camera_path", bump["added_actions"])
        self.assertIn("duplicate_camera_path", bump["added_actions"])

    def test_diff_aggregates_added_actions(self):
        report = diff(63, 66)
        self.assertEqual(report["schema"], "editor")
        self.assertEqual(report["from"], 63)
        self.assertEqual(report["to"], 66)
        self.assertEqual(len(report["versions"]), 3)
        for action in (
            "load_camera_path",
            "set_camera_path_key",
            "remove_camera_path_key",
            "rename_camera_path",
            "duplicate_camera_path",
        ):
            self.assertIn(action, report["added_actions"])
        self.assertEqual(report["removed_actions"], [])
        self.assertEqual(report["contract_impact"], "additive")

    def test_diff_rejects_an_inverted_range(self):
        with self.assertRaises(ValueError):
            diff(66, 63)


if __name__ == "__main__":
    unittest.main()

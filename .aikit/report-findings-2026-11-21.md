# Keystone report findings

Historical observations from OpenCode reports dated 2026-11-21; claims and test results have not been independently reverified. Full source logs are retained in the VaultBreak and Beaconfall project directories.

## VaultBreak ? 2026-11-21

- `/api/editor` had dropped the backward-compatible `selected_id` key promised by ADR-1025, breaking VaultBreak's integration test. Restored it in `editor_document()` with a regression assertion in `tests/test_web.py`.
- Keystone node documents expose transforms as `transform.position`, not a flat `position`; VaultBreak's test used the wrong key. The VaultBreak test now asserts the canonical `selected_ids[0]` (and `selected_id` when present), so it stays green even if engine-side uncommitted fixes are reverted.
- Keystone had unrelated uncommitted static web files from a completed task; left untouched.

## Beaconfall ? 2026-11-21

1. **`ActionState.pressed` is a one-shot edge; `held` is continuous** — this makes one-key retry safe (holding Space from the start cannot re-trigger at the finish).
2. **The default 120-frame determinism check stays on the ready screen** (`"state": "ready"`), so scripted drives are needed as gameplay evidence.
3. **One key per named action remains a game-side workaround** (`InputMap.bind` stores a single key; Beaconfall synthesises four arrow actions).
4. **`Node.add_child()` returns `None`, `Scene.add()` returns the node** — the first flash implementation caused ten errors by assigning the return of `add_child`.
5. **`Material` and `Transform` are frozen slots dataclasses** — runtime appearance/motion requires assigning a different `Material` / a whole new `Transform`, so base materials and scales must be captured at build time.
6. **`Node.visible` + transform is a complete replay/effect primitive** — ghost, trail, banner and gates all needed no engine change; a fixed node pool is the right shape for transient effects.
7. **The whole game HUD is gated by the developer overlay.** `app.py::_draw_ui` returns early when the overlay is None; `overlay.py::HumanOverlay.build` returns an empty canvas before `game_draw` when `self.visible` is false. Hiding the overlay hides every game label.
8. **`PerspectiveCamera.look_at` must be re-applied after moving the camera** or orientation goes stale; camera state is plain mutable dataclass data. Camera reference speed (30 m/s) is soft-coupled to the boost cap.
9. **Swept crossing data is reusable** for near misses without new physics; crossing-kind ordering gives collisions/checkpoints precedence at the same distance.
10. **Replay data is bidirectional** — the ghost trace interpolates by both time (ghost) and distance (pace). Adding a snapshot key (e.g. `near_misses`, `finish_delta`) keeps determinism when hidden state is input-derived.
11. **ASCII is safest for the bitmap font** (`--`, `#`, `|`), avoiding glyph-coverage questions.
12. **Deterministic camera shake needs no RNG**; composed camera effects make fixed test expectations fragile.

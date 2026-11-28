//! Failing-first tests for the pure undo/redo cursor core.

use keystone::history_core::{can_redo, can_undo, plan_push, plan_redo, plan_undo, Cursor};

fn cursor(len: usize, index: isize) -> Cursor { Cursor { len, index } }

#[test]
fn undo_redo_bounds_are_pure() {
    assert!(!can_undo(cursor(0, -1)));
    assert!(!can_redo(cursor(0, -1)));
    assert!(!can_undo(cursor(2, 0)));
    assert!(can_redo(cursor(2, 0)));
    assert!(can_undo(cursor(2, 1)));
    assert!(!can_redo(cursor(2, 1)));
    assert_eq!(plan_undo(cursor(2, 1)), Some(0));
    assert_eq!(plan_undo(cursor(2, 0)), None);
    assert_eq!(plan_redo(cursor(2, 0)), Some(1));
    assert_eq!(plan_redo(cursor(2, 1)), None);
}

#[test]
fn push_discards_the_redo_branch() {
    let plan = plan_push(cursor(3, 1), 64);
    assert_eq!(plan.truncate_to, Some(2));
    assert_eq!(plan.drop_front, 0);
    assert_eq!(plan.index, 2);

    let plan = plan_push(cursor(1, 0), 64);
    assert_eq!(plan.truncate_to, None);
    assert_eq!(plan.index, 1);
}

#[test]
fn bounded_push_drops_oldest_and_moves_cursor() {
    let plan = plan_push(cursor(3, 3), 3);
    assert_eq!(plan.drop_front, 1);
    assert_eq!(plan.index, 2);

    let mut state = cursor(0, -1);
    for _ in 0..5 {
        let plan = plan_push(state, 3);
        state = cursor(4 - plan.drop_front.min(4), plan.index);
        // The shell applies `truncate_to` + one append before dropping front.
        let before = if let Some(t) = plan.truncate_to { t } else { state.len };
        let after_push = (before + 1).saturating_sub(plan.drop_front);
        state = cursor(after_push, plan.index);
    }
    assert_eq!(state.len, 3);
    assert_eq!(state.index, 2);
}

#[test]
fn cursor_core_is_total_and_cheap() {
    let started = std::time::Instant::now();
    for len in 0..8 {
        for index in -2..8 {
            let state = cursor(len, index);
            let _ = (can_undo(state), can_redo(state), plan_undo(state), plan_redo(state));
            for capacity in 1..5 {
                let plan = plan_push(state, capacity);
                assert!(plan.index == -1 || plan.index >= 0);
            }
        }
    }
    assert!(started.elapsed().as_secs_f64() < 2.0);
}

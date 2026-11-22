//! Pure functional core for bounded undo/redo cursor arithmetic.
//!
//! No JSON values, no clones: the shell owns the snapshot vector and asks this
//! core only where the cursor moves, what to truncate, and how many oldest
//! entries to drop. See `reports/keystone-architecture-audit-2026-11-22.md`.

/// Position in a retained snapshot list. `index == -1` means empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub len: usize,
    pub index: isize,
}

/// Pure plan for one `push`: truncate a redo branch, append, then evict from
/// the front until the capacity bound holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PushPlan {
    pub truncate_to: Option<usize>,
    pub drop_front: usize,
    pub index: isize,
}

pub fn can_undo(cursor: Cursor) -> bool { cursor.index > 0 }

pub fn can_redo(cursor: Cursor) -> bool {
    cursor.index >= 0 && (cursor.index as usize) < cursor.len.saturating_sub(1)
}

/// New cursor on undo, or `None` at the bottom.
pub fn plan_undo(cursor: Cursor) -> Option<isize> {
    can_undo(cursor).then_some(cursor.index - 1)
}

/// New cursor on redo, or `None` at the top.
pub fn plan_redo(cursor: Cursor) -> Option<isize> {
    can_redo(cursor).then_some(cursor.index + 1)
}

/// Total push plan. A cursor is never left out of `[0, len)` unless empty.
pub fn plan_push(cursor: Cursor, capacity: usize) -> PushPlan {
    let capacity = capacity.max(1);
    let mut len = cursor.len;
    let mut index = cursor.index;
    let truncate_to = if index >= 0 && (index as usize) < len.saturating_sub(1) {
        Some(index as usize + 1)
    } else {
        None
    };
    if let Some(target) = truncate_to { len = target; }
    len += 1;
    index = len as isize - 1;
    let mut drop_front = 0usize;
    while len > capacity {
        len -= 1;
        drop_front += 1;
        index = if index > 0 { index - 1 } else if len > 0 { 0 } else { -1 };
    }
    PushPlan { truncate_to, drop_front, index }
}

/// Empty state after `clear`.
pub fn cleared() -> Cursor { Cursor { len: 0, index: -1 } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_is_total() {
        for len in 0..4 {
            for index in -2..5 {
                let cursor = Cursor { len, index };
                let _ = (can_undo(cursor), can_redo(cursor), plan_undo(cursor), plan_redo(cursor));
                for capacity in 1..4 {
                    let plan = plan_push(cursor, capacity);
                    assert!(plan.index == -1 || plan.index >= 0);
                }
            }
        }
        assert_eq!(cleared(), Cursor { len: 0, index: -1 });
    }
}

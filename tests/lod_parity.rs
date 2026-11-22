//! Failing-first contract tests for scene streaming / LOD.

use keystone::lod::{
    select_screen_error_level, LodGroup, LodLevel, StreamingState, StreamBudget,
};

fn group(id: &str, distance: f64) -> LodGroup {
    LodGroup::new(
        id,
        keystone::math3d::Vec3::new(distance, 0.0, 0.0),
        vec![
            LodLevel::new("high", 0.0, 10_000).unwrap(),
            LodLevel::new("medium", 20.0, 3_000).unwrap(),
            LodLevel::new("low", 60.0, 800).unwrap(),
        ],
    ).unwrap()
}

#[test]
fn distance_selects_expected_levels() {
    let mut near = group("near", 5.0);
    let mut mid = group("mid", 30.0);
    let mut far = group("far", 100.0);
    assert_eq!(near.select(0.0).name, "high");
    assert_eq!(mid.select(0.0).name, "medium");
    assert_eq!(far.select(0.0).name, "low");
    assert!(near.select(0.0).triangles > far.select(0.0).triangles);
}

#[test]
fn hysteresis_prevents_thrashing_at_boundaries() {
    let mut object = group("edge", 19.9);
    assert_eq!(object.select(0.05).name, "high");
    // Slightly past the threshold: with hysteresis the old level is kept.
    object.set_position(keystone::math3d::Vec3::new(20.2, 0.0, 0.0));
    assert_eq!(object.select(0.05).name, "high");
    // Well past the hysteresis band: switch to the coarser level.
    object.set_position(keystone::math3d::Vec3::new(23.0, 0.0, 0.0));
    assert_eq!(object.select(0.05).name, "medium");
    // Moving back inside the band must not flip immediately.
    object.set_position(keystone::math3d::Vec3::new(19.0, 0.0, 0.0));
    assert_eq!(object.select(0.05).name, "medium");
    object.set_position(keystone::math3d::Vec3::new(15.0, 0.0, 0.0));
    assert_eq!(object.select(0.05).name, "high");
}

#[test]
fn screen_error_scales_with_distance_and_resolution() {
    let near = select_screen_error_level(1.0, 1.0, 720.0, 2.0);
    let far = select_screen_error_level(50.0, 1.0, 720.0, 2.0);
    let detailed = select_screen_error_level(50.0, 1.0, 1440.0, 2.0);
    assert!(near < far, "farther objects need coarser geometry");
    assert!(detailed < far, "higher resolution needs more detail at the same distance");
    assert!(select_screen_error_level(1.0, 1.0, 720.0, 2.0) >= 0.0);
}

#[test]
fn budget_evicts_farthest_high_detail_entries() {
    let budget = StreamBudget::new(2).unwrap();
    let mut state = StreamingState::new(budget);
    let near = group("near", 5.0);
    let middle = group("middle", 25.0);
    let far = group("far", 90.0);
    state.submit(&near);
    state.submit(&middle);
    state.submit(&far);

    let resident = state.resolve();
    assert!(resident.len() <= 2, "budget must cap resident entries");
    let names: Vec<&str> = resident.iter().map(|entry| entry.group_id.as_str()).collect();
    assert!(names.contains(&"near"), "the nearest object stays resident");
    assert!(names.contains(&"middle"), "middle detail is preferable to the farthest object");
    assert!(!names.contains(&"far"), "the farthest high-detail entry is evicted first");
}

#[test]
fn streaming_decisions_are_deterministic_and_bounded() {
    let budget = StreamBudget::new(3).unwrap();
    let mut first = StreamingState::new(budget);
    let mut second = StreamingState::new(budget);
    for index in 0..10 {
        let object = group(&format!("obj-{index}"), index as f64 * 7.0);
        first.submit(&object);
        second.submit(&object);
    }
    assert_eq!(first.resolve(), second.resolve(), "streaming must be deterministic");
    assert!(first.resolve().len() <= 3);
    assert!(StreamBudget::new(0).is_err());
    assert!(LodLevel::new("bad", -1.0, 10).is_err());
    assert!(LodLevel::new("bad", 1.0, 0).is_err());
}

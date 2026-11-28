//! Deterministic navmesh and perception contracts with behavior-tree wiring.

use keystone as k;
use k::behavior_tree::{BehaviorNode, BehaviorStatus, BehaviorTree};
use k::math3d::Vec3;
use k::navmesh::NavMesh;
use k::navigation::PathFollower;
use k::perception::{observe, Blackboard, Observed, Observer, PerceptionSnapshot};
use std::collections::BTreeSet;

fn point(x: f64, z: f64) -> Vec3 { Vec3::new(x, 0.0, z) }

fn square(x0: f64, x1: f64, z0: f64, z1: f64) -> Vec<Vec3> {
    vec![point(x0, z0), point(x1, z0), point(x1, z1), point(x0, z1)]
}

fn corridor() -> NavMesh {
    NavMesh::new(vec![square(0.0, 2.0, 0.0, 2.0), square(2.0, 4.0, 0.0, 2.0)]).unwrap()
}

fn separated() -> NavMesh {
    NavMesh::new(vec![square(0.0, 2.0, 0.0, 2.0), square(4.0, 6.0, 0.0, 2.0)]).unwrap()
}

#[test]
fn navmesh_validates_polygon_geometry() {
    assert!(NavMesh::new(vec![square(0.0, 1.0, 0.0, 1.0)]).is_ok());
    assert!(NavMesh::new(vec![vec![point(0.0, 0.0), point(1.0, 0.0)]]).is_err());
    assert!(NavMesh::new(vec![vec![point(0.0, 0.0), point(1.0, 0.0), Vec3::new(f64::NAN, 0.0, 1.0)]]).is_err());
    assert!(NavMesh::new(vec![vec![point(0.0, 0.0), point(1.0, 0.0), point(2.0, 0.0)]]).is_err());
    let concave = vec![point(0.0, 0.0), point(2.0, 2.0), point(0.0, 2.0), point(1.0, 1.0)];
    assert!(NavMesh::new(vec![concave]).is_err());
}

#[test]
fn polygon_membership_and_line_of_sight_are_deterministic() {
    let mesh = corridor();
    assert_eq!(mesh.len(), 2);
    assert_eq!(mesh.polygon_at(point(1.0, 1.0)), Some(0));
    assert_eq!(mesh.polygon_at(point(3.0, 1.0)), Some(1));
    assert_eq!(mesh.polygon_at(point(9.0, 9.0)), None);
    // The shared edge is internal and must not block line of sight.
    assert!(mesh.line_of_sight(point(0.5, 1.0), point(3.5, 1.0)));
    assert_eq!(mesh.line_of_sight(point(0.5, 1.0), point(3.5, 1.0)), mesh.line_of_sight(point(0.5, 1.0), point(3.5, 1.0)));
    let gap = separated();
    assert!(!gap.line_of_sight(point(0.5, 1.0), point(4.5, 1.0)));
    assert!(gap.find_path(point(0.5, 1.0), point(4.5, 1.0)).is_err());
}

#[test]
fn navmesh_route_smooths_and_keeps_every_segment_visible() {
    let mesh = NavMesh::new(vec![
        square(0.0, 2.0, 0.0, 2.0), square(2.0, 4.0, 0.0, 2.0), square(2.0, 4.0, 2.0, 4.0),
    ]).unwrap();
    let start = point(0.5, 0.5);
    let goal = point(3.5, 3.5);
    let path = mesh.find_path(start, goal).unwrap();
    assert_eq!(path.points.first().copied(), Some(start));
    assert_eq!(path.points.last().copied(), Some(goal));
    assert!(path.polygons.len() >= 2);
    assert!(path.length > 0.0);
    assert_eq!(path, mesh.find_path(start, goal).unwrap());
    for pair in path.points.windows(2) {
        assert!(mesh.line_of_sight(pair[0], pair[1]));
    }
    assert!(path.report()["points"].is_array());
}

#[test]
fn navmesh_route_drives_the_existing_path_follower() {
    let mesh = corridor();
    let start = point(0.5, 1.0);
    let goal = point(3.5, 1.0);
    let route = k::navigation::navmesh_route(&mesh, start, goal).unwrap();
    assert_eq!(route, mesh.find_path(start, goal).unwrap().points);
    let mut follower: PathFollower = k::navigation::navmesh_path_follower(&mesh, start, goal, 2.0, 0.1).unwrap();
    assert_eq!(follower.target(), Some(route[0]));
    let (wish, done) = follower.advance(start).unwrap();
    assert!(!done && wish.length() > 0.0);
}

fn observer() -> Observer {
    Observer::new(point(0.0, 0.0), Vec3::RIGHT, 10.0, std::f64::consts::FRAC_PI_4, 3.0).unwrap()
}

fn targets() -> Vec<Observed> {
    vec![
        Observed::new("front", point(5.0, 0.0), 0.0).unwrap(),
        Observed::new("back", point(-5.0, 0.0), 0.0).unwrap(),
        Observed::new("noisy", point(2.0, 0.0), 5.0).unwrap(),
        Observed::new("far", point(20.0, 0.0), 0.0).unwrap(),
        Observed::new("side", point(0.0, 5.0), 1.0).unwrap(),
    ]
}

#[test]
fn perception_respects_sight_cone_range_and_hearing() {
    let snap = observe(&observer(), &targets(), None).unwrap();
    assert_eq!(snap.visible, BTreeSet::from(["front".to_string(), "noisy".to_string()]));
    assert_eq!(snap.heard, BTreeSet::from(["noisy".to_string()]));
    assert_eq!(snap.distances["front"], 5.0);
    assert_eq!(snap, observe(&observer(), &targets(), None).unwrap());
    assert!(Observer::new(point(0.0, 0.0), Vec3::ZERO, 1.0, 0.1, 1.0).is_err());
    assert!(Observed::new("", point(1.0, 1.0), 0.0).is_err());
}

#[test]
fn perception_honours_navmesh_line_of_sight() {
    let watcher = Observer::new(point(0.5, 1.0), Vec3::RIGHT, 10.0, std::f64::consts::FRAC_PI_2, 1.0).unwrap();
    let visible_target = vec![Observed::new("reachable", point(3.5, 1.0), 0.0).unwrap()];
    assert!(observe(&watcher, &visible_target, Some(&corridor())).unwrap().visible.contains("reachable"));
    let blocked_target = vec![Observed::new("across_gap", point(4.5, 1.0), 0.0).unwrap()];
    assert!(!observe(&watcher, &blocked_target, Some(&separated())).unwrap().visible.contains("across_gap"));
}

#[test]
fn perception_blackboard_feeds_behavior_tree_selectors() {
    let snap = observe(&observer(), &targets(), None).unwrap();
    let board = Blackboard::from_snapshot(&snap);
    assert!(board.facts["visible:front"]);
    assert!(board.facts["heard:noisy"]);
    assert!(board.facts["enemy_visible"]);
    assert!(board.report()["facts"]["visible:front"] == true);

    let cond = |key: &str| BehaviorNode::Condition(key.to_string());
    let action = |name: &str| BehaviorNode::Action(name.to_string());
    let tree = BehaviorTree::new(BehaviorNode::Selector(vec![
        BehaviorNode::Sequence(vec![cond("visible:front"), action("attack")]),
        BehaviorNode::Sequence(vec![cond("heard:front"), action("investigate")]),
        action("patrol"),
    ]));
    let (status, actions) = tree.tick_blackboard(&board);
    assert_eq!(status, BehaviorStatus::Success);
    assert_eq!(actions, vec!["attack".to_string()]);
    assert_eq!(tree.tick_perception(&snap), (status, actions));
    let (_, patrol) = tree.tick_perception(&PerceptionSnapshot::default());
    assert_eq!(patrol, vec!["patrol".to_string()]);
}

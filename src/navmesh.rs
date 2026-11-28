//! Deterministic polygon navmesh with line-of-sight and A* polygon routing.
//! Grid A* lives in pathfinding; this module handles authored convex polygons.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

const EPS: f64 = 1e-9;

/// A convex walkable polygon on the horizontal XZ plane.
#[derive(Debug, Clone, PartialEq)]
pub struct NavPolygon {
    pub vertices: Vec<Vec3>,
}

fn cross2(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    (b.x - a.x) * (c.z - a.z) - (b.z - a.z) * (c.x - a.x)
}

impl NavPolygon {
    fn new(vertices: Vec<Vec3>) -> Result<Self> {
        if vertices.len() < 3 {
            return Err(KeystoneError::invalid("a navmesh polygon needs at least three vertices"));
        }
        for vertex in &vertices {
            vertex.require_finite("navmesh vertex")?;
        }
        let mut positive = 0;
        let mut negative = 0;
        let mut area2 = 0.0;
        for index in 0..vertices.len() {
            let turn = cross2(vertices[index], vertices[(index + 1) % vertices.len()],
                vertices[(index + 2) % vertices.len()]);
            if turn > EPS { positive += 1; }
            if turn < -EPS { negative += 1; }
            let a = vertices[index];
            let b = vertices[(index + 1) % vertices.len()];
            area2 += a.x * b.z - b.x * a.z;
        }
        if positive != 0 && negative != 0 || area2.abs() <= EPS {
            return Err(KeystoneError::invalid("navmesh polygons must be convex with positive area"));
        }
        Ok(Self { vertices })
    }

    fn winding(&self) -> f64 {
        cross2(self.vertices[0], self.vertices[1], self.vertices[2])
    }

    fn contains(&self, point: Vec3) -> bool {
        let sign = self.winding().signum();
        for index in 0..self.vertices.len() {
            let turn = cross2(self.vertices[index], self.vertices[(index + 1) % self.vertices.len()], point);
            if turn.signum() != sign && turn.abs() > EPS { return false; }
        }
        true
    }

    fn center(&self) -> Vec3 {
        let count = self.vertices.len() as f64;
        let sum = self.vertices.iter().fold(Vec3::ZERO, |acc, v| acc + *v);
        point(sum.x / count, sum.z / count)
    }
}

fn point(x: f64, z: f64) -> Vec3 { Vec3::new(x, 0.0, z) }

fn edge_key(a: Vec3, b: Vec3) -> (u64, u64, u64, u64) {
    let first = (a.x.to_bits(), a.z.to_bits());
    let second = (b.x.to_bits(), b.z.to_bits());
    if first <= second { (first.0, first.1, second.0, second.1) }
    else { (second.0, second.1, first.0, first.1) }
}

fn proper_cross(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> bool {
    let o1 = cross2(a, b, c);
    let o2 = cross2(a, b, d);
    let o3 = cross2(c, d, a);
    let o4 = cross2(c, d, b);
    let crosses = |x: f64, y: f64| (x > EPS && y < -EPS) || (x < -EPS && y > EPS);
    crosses(o1, o2) && crosses(o3, o4)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct OrdF64(f64);
impl Eq for OrdF64 {}
impl Ord for OrdF64 {
    fn cmp(&self, other: &Self) -> Ordering { self.0.total_cmp(&other.0) }
}
impl PartialOrd for OrdF64 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) }
}

/// A routed, string-pulled path through the mesh.
#[derive(Debug, Clone, PartialEq)]
pub struct NavPath {
    pub points: Vec<Vec3>,
    pub polygons: Vec<usize>,
    pub length: f64,
}

impl NavPath {
    pub fn report(&self) -> Value {
        let round = |value: f64| (value * 1e6).round() / 1e6;
        json!({
            "points": self.points.iter().map(|p| p.as_array()).collect::<Vec<_>>(),
            "polygons": self.polygons,
            "length": round(self.length),
        })
    }
}

/// A set of convex polygons with adjacency derived from shared edges.
#[derive(Debug, Clone, PartialEq)]
pub struct NavMesh {
    pub polygons: Vec<NavPolygon>,
    pub links: Vec<Vec<usize>>,
    boundary: Vec<(Vec3, Vec3)>,
}

impl NavMesh {
    pub fn new(polygons: Vec<Vec<Vec3>>) -> Result<Self> {
        if polygons.is_empty() { return Err(KeystoneError::invalid("a navmesh needs at least one polygon")); }
        let polygons = polygons.into_iter().map(NavPolygon::new).collect::<Result<Vec<_>>>()?;
        let mut edge_counts: BTreeMap<(u64, u64, u64, u64), usize> = BTreeMap::new();
        for polygon in polygons.iter() {
            for offset in 0..polygon.vertices.len() {
                let a = polygon.vertices[offset];
                let b = polygon.vertices[(offset + 1) % polygon.vertices.len()];
                *edge_counts.entry(edge_key(a, b)).or_default() += 1;
            }
        }
        let mut boundary = Vec::new();
        let mut links = vec![Vec::new(); polygons.len()];
        for (first, polygon) in polygons.iter().enumerate() {
            for offset in 0..polygon.vertices.len() {
                let a = polygon.vertices[offset];
                let b = polygon.vertices[(offset + 1) % polygon.vertices.len()];
                if *edge_counts.get(&edge_key(a, b)).unwrap_or(&0) > 1 { continue; }
                boundary.push((a, b));
            }
            for (second, other) in polygons.iter().enumerate() {
                if first == second { continue; }
                let shared = polygon.vertices.iter().enumerate().any(|(i, a)| {
                    let b = polygon.vertices[(i + 1) % polygon.vertices.len()];
                    other.vertices.iter().enumerate().any(|(j, c)| {
                        let d = other.vertices[(j + 1) % other.vertices.len()];
                        edge_key(*a, b) == edge_key(*c, d)
                    })
                });
                if shared { links[first].push(second); }
            }
        }
        Ok(Self { polygons, links, boundary })
    }

    pub fn len(&self) -> usize { self.polygons.len() }

    pub fn polygon_at(&self, point: Vec3) -> Option<usize> {
        if !point.x.is_finite() || !point.z.is_finite() { return None; }
        self.polygons.iter().position(|polygon| polygon.contains(point))
    }

    /// True when both endpoints are walkable and the segment stays inside the
    /// mesh. Edges shared by two polygons are internal and never block sight.
    pub fn line_of_sight(&self, from: Vec3, to: Vec3) -> bool {
        if self.polygon_at(from).is_none() || self.polygon_at(to).is_none() { return false; }
        !self.boundary.iter().any(|(a, b)| proper_cross(*a, *b, from, to))
    }

    /// Route between two walkable points, then pull the polygon chain straight
    /// wherever a direct segment keeps line of sight.
    pub fn find_path(&self, start: Vec3, goal: Vec3) -> Result<NavPath> {
        start.require_finite("navmesh start")?;
        goal.require_finite("navmesh goal")?;
        let from = self.polygon_at(start)
            .ok_or_else(|| KeystoneError::invalid("navmesh start is not on the mesh"))?;
        let to = self.polygon_at(goal)
            .ok_or_else(|| KeystoneError::invalid("navmesh goal is not on the mesh"))?;
        let centers: Vec<Vec3> = self.polygons.iter().map(|p| p.center()).collect();
        let heuristic = |index: usize| (centers[index] - centers[to]).length();
        let mut came_from: BTreeMap<usize, usize> = BTreeMap::new();
        let mut best: BTreeMap<usize, f64> = BTreeMap::new();
        best.insert(from, 0.0);
        let mut frontier = BTreeSet::new();
        frontier.insert((OrdF64(heuristic(from)), from));
        while let Some((_, current)) = frontier.pop_first() {
            if current == to { break; }
            let current_cost = best[&current];
            for &next in &self.links[current] {
                let candidate = current_cost + (centers[current] - centers[next]).length();
                if candidate < *best.get(&next).unwrap_or(&f64::INFINITY) {
                    best.insert(next, candidate);
                    came_from.insert(next, current);
                    frontier.insert((OrdF64(candidate + heuristic(next)), next));
                }
            }
        }
        if !best.contains_key(&to) {
            return Err(KeystoneError::invalid("navmesh goal is unreachable from the start"));
        }
        let mut reversed = vec![to];
        let mut cursor = to;
        while cursor != from {
            cursor = *came_from.get(&cursor)
                .ok_or_else(|| KeystoneError::invalid("navmesh route broke during reconstruction"))?;
            reversed.push(cursor);
        }
        reversed.reverse();
        let mut raw = vec![start];
        for &index in &reversed {
            let center = centers[index];
            if center != start && center != goal { raw.push(center); }
        }
        raw.push(goal);
        let mut points = vec![start];
        let mut cursor = 0;
        while cursor + 1 < raw.len() {
            let mut farthest = raw.len() - 1;
            while farthest > cursor + 1 && !self.line_of_sight(raw[cursor], raw[farthest]) {
                farthest -= 1;
            }
            points.push(raw[farthest]);
            cursor = farthest;
        }
        let length = points.windows(2).map(|pair| (pair[0] - pair[1]).length()).sum();
        Ok(NavPath { points, polygons: reversed, length })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_keys_are_order_independent() {
        assert_eq!(edge_key(point(0.0, 0.0), point(1.0, 2.0)),
            edge_key(point(1.0, 2.0), point(0.0, 0.0)));
    }

    #[test]
    fn a_single_polygon_routes_to_itself() {
        let mesh = NavMesh::new(vec![square(0.0, 2.0, 0.0, 2.0)]).unwrap();
        let path = mesh.find_path(point(0.5, 0.5), point(1.5, 1.5)).unwrap();
        assert_eq!(path.points, vec![point(0.5, 0.5), point(1.5, 1.5)]);
    }
}

#[cfg(test)]
fn square(x0: f64, x1: f64, z0: f64, z1: f64) -> Vec<Vec3> {
    vec![point(x0, z0), point(x1, z0), point(x1, z1), point(x0, z1)]
}

//! Deterministic, CPU-only quadric edge-collapse mesh simplification.
//!
//! Every decision is made from sorted edge keys and IEEE total_cmp costs, so
//! the same source mesh always yields the same reduced mesh regardless of the
//! order in which its triangles were authored. No GPU backend is involved.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Minimum squared cross-product magnitude for a triangle to count as real.
const MIN_AREA_SQ: f64 = 1e-18;

/// An indexed triangle mesh with finite positions and real triangles.
#[derive(Debug, Clone, PartialEq)]
pub struct TriangleMesh {
    pub positions: Vec<[f64; 3]>,
    pub indices: Vec<usize>,
}

impl TriangleMesh {
    /// Validate shape, index bounds, coordinate finiteness and triangle area.
    pub fn new(positions: Vec<[f64; 3]>, indices: Vec<usize>) -> Result<Self> {
        if indices.len() % 3 != 0 {
            return Err(KeystoneError::invalid("triangle indices must be a multiple of three"));
        }
        if positions.iter().any(|p| !p.iter().all(|c| c.is_finite())) {
            return Err(KeystoneError::invalid("mesh positions must be finite"));
        }
        if indices.iter().any(|&i| i >= positions.len()) {
            return Err(KeystoneError::invalid("mesh index out of range"));
        }
        for tri in indices.chunks_exact(3) {
            let a = tri[0];
            let b = tri[1];
            let c = tri[2];
            if a == b || b == c || a == c || triangle_area_sq(&positions, a, b, c) <= MIN_AREA_SQ {
                return Err(KeystoneError::invalid("mesh contains a degenerate triangle"));
            }
        }
        Ok(Self { positions, indices })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "positions": self.positions.iter().map(|p| json!(p)).collect::<Vec<_>>(),
            "indices": self.indices,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let positions = value.get("positions").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("mesh needs a positions array"))?
            .iter()
            .map(|entry| {
                let coords = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("mesh position must be a triple"))?;
                if coords.len() != 3 {
                    return Err(KeystoneError::invalid("mesh position must be a triple"));
                }
                let mut p = [0.0; 3];
                for (slot, item) in p.iter_mut().zip(coords.iter()) {
                    *slot = item.as_f64()
                        .ok_or_else(|| KeystoneError::invalid("mesh position must be numeric"))?;
                }
                Ok(p)
            })
            .collect::<Result<Vec<[f64; 3]>>>()?;
        let indices = value.get("indices").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("mesh needs an indices array"))?
            .iter()
            .map(|item| item.as_u64().map(|v| v as usize)
                .ok_or_else(|| KeystoneError::invalid("mesh index must be a non-negative integer")))
            .collect::<Result<Vec<usize>>>()?;
        Self::new(positions, indices)
    }
}

/// Serializable bounds that stop simplification.
#[derive(Debug, Clone, PartialEq)]
pub struct SimplifySettings {
    pub target_triangles: usize,
    pub max_vertices: usize,
    pub epsilon: f64,
}

impl SimplifySettings {
    pub fn new(target_triangles: usize, max_vertices: usize, epsilon: f64) -> Result<Self> {
        if target_triangles < 2 || max_vertices < 3
            || !epsilon.is_finite() || epsilon <= 0.0 {
            return Err(KeystoneError::invalid("mesh simplification settings are invalid"));
        }
        Ok(Self { target_triangles, max_vertices, epsilon })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "target_triangles": self.target_triangles,
            "max_vertices": self.max_vertices,
            "epsilon": self.epsilon,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("target_triangles").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("max_vertices").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("epsilon").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "target_triangles": self.target_triangles,
            "max_vertices": self.max_vertices,
        })
    }
}

/// Replayable simplification session. Output is rebuilt from the immutable
/// source on every step, which makes stepping idempotent and order-stable.
#[derive(Debug, Clone, PartialEq)]
pub struct SimplifyRuntime {
    settings: SimplifySettings,
    source: TriangleMesh,
    output: TriangleMesh,
    collapses: usize,
    error: f64,
    tick: u64,
}

impl SimplifyRuntime {
    pub fn new(settings: SimplifySettings, source: TriangleMesh) -> Result<Self> {
        let (output, collapses, error) = simplify(&settings, &source)?;
        Ok(Self { settings, source, output, collapses, error, tick: 0 })
    }

    pub fn settings(&self) -> &SimplifySettings { &self.settings }
    pub fn source(&self) -> &TriangleMesh { &self.source }
    pub fn output(&self) -> &TriangleMesh { &self.output }
    pub fn collapses(&self) -> usize { self.collapses }
    pub fn error(&self) -> f64 { self.error }

    /// Rebuild the reduced mesh from the source and return the fresh report.
    pub fn step(&mut self) -> Result<Value> {
        let (output, collapses, error) = simplify(&self.settings, &self.source)?;
        self.output = output;
        self.collapses = collapses;
        self.error = error;
        self.tick = self.tick.saturating_add(1);
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "source_triangles": self.source.indices.len() / 3,
            "triangles": self.output.indices.len() / 3,
            "collapses": self.collapses,
            "error": self.error,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "source": self.source.to_json(),
            "output": self.output.to_json(),
            "collapses": self.collapses,
            "error": self.error,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = SimplifySettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("missing settings"))?)?;
        let source = TriangleMesh::from_json(
            value.get("source").ok_or_else(|| KeystoneError::invalid("missing source"))?)?;
        let output = TriangleMesh::from_json(
            value.get("output").ok_or_else(|| KeystoneError::invalid("missing output"))?)?;
        let collapses = value.get("collapses").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("missing collapses"))? as usize;
        let error = value.get("error").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("missing error"))?;
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("missing tick"))?;
        Ok(Self { settings, source, output, collapses, error, tick })
    }
}

/// Eight corners, twelve outward-facing triangles, no shared-vertex tricks.
pub fn cube_mesh() -> TriangleMesh {
    let positions = vec![
        [-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0],
        [-1.0, -1.0,  1.0], [1.0, -1.0,  1.0], [1.0, 1.0,  1.0], [-1.0, 1.0,  1.0],
    ];
    let indices = vec![
        0, 2, 1, 0, 3, 2, // -z
        4, 5, 6, 4, 6, 7, // +z
        0, 1, 5, 0, 5, 4, // -y
        1, 2, 6, 1, 6, 5, // +x
        2, 3, 7, 2, 7, 6, // +y
        3, 0, 4, 3, 4, 7, // -x
    ];
    TriangleMesh::new(positions, indices).expect("cube mesh is valid")
}

/// Pack the outer product of a plane (n, d) into ten symmetric entries.
fn pack_quadric(n: [f64; 3], d: f64) -> [f64; 10] {
    let (x, y, z) = (n[0], n[1], n[2]);
    [x * x, x * y, x * z, x * d, y * y, y * z, y * d, z * z, z * d, d * d]
}

fn add_quadric(a: [f64; 10], b: [f64; 10]) -> [f64; 10] {
    let mut out = [0.0; 10];
    for index in 0..10 {
        out[index] = a[index] + b[index];
    }
    out
}

fn triangle_area_sq(positions: &[[f64; 3]], a: usize, b: usize, c: usize) -> f64 {
    let u = [positions[b][0] - positions[a][0],
             positions[b][1] - positions[a][1],
             positions[b][2] - positions[a][2]];
    let v = [positions[c][0] - positions[a][0],
             positions[c][1] - positions[a][1],
             positions[c][2] - positions[a][2]];
    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]
}

fn plane_quadric(positions: &[[f64; 3]], tri: [usize; 3]) -> [f64; 10] {
    let a = positions[tri[0]];
    let u = [positions[tri[1]][0] - a[0], positions[tri[1]][1] - a[1], positions[tri[1]][2] - a[2]];
    let v = [positions[tri[2]][0] - a[0], positions[tri[2]][1] - a[1], positions[tri[2]][2] - a[2]];
    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let length_sq = cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2];
    if !length_sq.is_finite() || length_sq <= MIN_AREA_SQ {
        return [0.0; 10];
    }
    let inv_len = 1.0 / length_sq.sqrt();
    let n = [cross[0] * inv_len, cross[1] * inv_len, cross[2] * inv_len];
    let d = -(n[0] * a[0] + n[1] * a[1] + n[2] * a[2]);
    pack_quadric(n, d)
}

fn det3(m: [[f64; 3]; 3]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

fn eval_quadric(q: [f64; 10], p: [f64; 3]) -> f64 {
    let (x, y, z) = (p[0], p[1], p[2]);
    q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + q[3] * 2.0 * x
        + q[4] * y * y + 2.0 * q[5] * y * z + q[6] * 2.0 * y
        + q[7] * z * z + q[8] * 2.0 * z + q[9]
}

/// Optimal collapse point of two summed quadrics and its quadratic error.
///
/// The 3x3 upper block is solved with Cramer's rule; a near-singular or
/// non-finite solution falls back to the midpoint of the two endpoints.
pub fn collapse_cost(
    qa: [f64; 10], qb: [f64; 10], pa: [f64; 3], pb: [f64; 3], epsilon: f64,
) -> (f64, [f64; 3]) {
    let q = add_quadric(qa, qb);
    let midpoint = [(pa[0] + pb[0]) * 0.5, (pa[1] + pb[1]) * 0.5, (pa[2] + pb[2]) * 0.5];
    let a = [[q[0], q[1], q[2]], [q[1], q[4], q[5]], [q[2], q[5], q[7]]];
    let b = [-q[3], -q[6], -q[8]];
    let det = det3(a);
    let point = if det.abs() < epsilon {
        midpoint
    } else {
        let solve = |column: usize| -> f64 {
            let mut m = a;
            for row in 0..3 {
                m[row][column] = b[row];
            }
            det3(m) / det
        };
        let candidate = [solve(0), solve(1), solve(2)];
        if candidate.iter().all(|v| v.is_finite()) { candidate } else { midpoint }
    };
    let mut cost = eval_quadric(q, point);
    if !cost.is_finite() || cost < 0.0 {
        cost = eval_quadric(q, midpoint);
    }
    if !cost.is_finite() || cost < 0.0 {
        cost = 0.0;
    }
    (cost, point)
}

/// Canonical triangle list: sorted corners and sorted triangle order.
fn canonical_triangles(indices: &[usize]) -> Vec<[usize; 3]> {
    let mut triangles: Vec<[usize; 3]> = indices.chunks_exact(3)
        .map(|chunk| {
            let mut tri = [chunk[0], chunk[1], chunk[2]];
            tri.sort_unstable();
            tri
        })
        .collect();
    triangles.sort_unstable();
    triangles
}

/// Run the full deterministic reduction from an immutable source mesh.
fn simplify(settings: &SimplifySettings, source: &TriangleMesh)
    -> Result<(TriangleMesh, usize, f64)> {
    let mut positions = source.positions.clone();
    let mut triangles = canonical_triangles(&source.indices);
    let mut quadrics = vec![[0.0; 10]; positions.len()];
    for tri in &triangles {
        let plane = plane_quadric(&positions, *tri);
        for &vertex in tri.iter() {
            quadrics[vertex] = add_quadric(quadrics[vertex], plane);
        }
    }

    let mut collapses = 0usize;
    let mut error = 0.0f64;
    let iteration_cap = source.indices.len() / 3 + 1;
    for _ in 0..iteration_cap {
        // Both bounds are goals: stop once the triangle budget and the vertex
        // ceiling are satisfied (a cube already satisfies the ceiling).
        if triangles.len() <= settings.target_triangles
            && positions.len() <= settings.max_vertices {
            break;
        }
        if positions.len() <= 3 {
            break;
        }

        let mut edges = BTreeSet::new();
        for tri in &triangles {
            for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                let (lo, hi) = if a < b { (a, b) } else { (b, a) };
                edges.insert((lo, hi));
            }
        }
        if edges.is_empty() {
            break;
        }

        let mut candidates: Vec<(f64, usize, usize)> = edges.iter()
            .map(|&(keep, remove)| {
                let (cost, _) = collapse_cost(
                    quadrics[keep], quadrics[remove],
                    positions[keep], positions[remove], settings.epsilon,
                );
                (cost, keep, remove)
            })
            .collect();
        candidates.sort_by(|left, right| {
            left.0.total_cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
        });
        let (cost, keep, remove) = candidates[0];
        let (_, point) = collapse_cost(
            quadrics[keep], quadrics[remove],
            positions[keep], positions[remove], settings.epsilon,
        );

        positions[keep] = point;
        quadrics[keep] = add_quadric(quadrics[keep], quadrics[remove]);
        for tri in triangles.iter_mut() {
            for vertex in tri.iter_mut() {
                if *vertex == remove {
                    *vertex = keep;
                }
            }
        }

        let mut seen = BTreeSet::new();
        triangles.retain(|tri| {
            if triangle_area_sq(&positions, tri[0], tri[1], tri[2]) <= MIN_AREA_SQ {
                return false;
            }
            seen.insert(*tri)
        });
        positions.remove(remove);
        quadrics.remove(remove);
        for tri in triangles.iter_mut() {
            for vertex in tri.iter_mut() {
                if *vertex > remove {
                    *vertex -= 1;
                }
            }
        }
        triangles.sort_unstable();

        error += cost;
        collapses += 1;
    }

    let indices = triangles.iter().flat_map(|tri| tri.iter().copied()).collect();
    let output = TriangleMesh::new(positions, indices)?;
    Ok((output, collapses, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_target() {
        assert!(SimplifySettings::new(0, 8, 1e-9).is_err());
        assert!(SimplifySettings::new(1, 8, 1e-9).is_err());
        assert!(SimplifySettings::new(8, 2, 1e-9).is_err());
        assert!(SimplifySettings::new(8, 8, 0.0).is_err());
        assert!(SimplifySettings::new(8, 8, f64::NAN).is_err());
        assert!(SimplifySettings::new(2, 8, 1e-9).is_ok());
    }

    #[test]
    fn quadric_cost_on_plane() {
        // A single plane is rank deficient: the solver falls back to the
        // midpoint and reports the plane equation evaluated there.
        let plane_z = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let (cost, point) = collapse_cost(
            plane_z, plane_z, [0.0, 0.0, 1.0], [0.0, 0.0, 2.0], 1e-9,
        );
        assert_eq!(point, [0.0, 0.0, 1.5]);
        // Both inputs are summed, so the doubled plane evaluates to 2 * 1.5^2.
        assert!((cost - 4.5).abs() < 1e-12);

        // Three orthogonal planes form identity: the optimum is the origin.
        let plane_x = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let plane_y = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let (solved_cost, solved) = collapse_cost(
            add_quadric(plane_x, plane_y),
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 1e-9,
        );
        assert_eq!(solved, [0.0, 0.0, 0.0]);
        assert_eq!(solved_cost, 0.0);
    }
}

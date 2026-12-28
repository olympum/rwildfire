// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 AbstractOBJMeshWFFunc, OBJMeshWFFunc,
// OBJMeshUtil, SimpleMesh, and NeightboursList (Andreas Maschke, LGPL-2.1-or-later).
// See NOTICE.md.

use crate::marsaglia::Marsaglia;
use std::collections::HashMap;

pub(crate) struct ObjMesh {
    vertices: Vec<[f32; 3]>,
    faces: Vec<[u32; 3]>,
    /// Optional cumulative face-weight prefix sums matching JWildfire's
    /// `SimpleMesh.distributeFaces()` without duplicating millions of faces.
    prefix_counts: Option<Vec<usize>>,
}

#[inline]
fn ftoi(raw: f64) -> i32 {
    (raw.abs() + 0.5).copysign(raw) as i32
}

#[inline]
fn vertex_key(x: f64, y: f64, z: f64) -> (i32, i32, i32) {
    const PREC: f64 = 10_000.0;
    (ftoi(x * PREC), ftoi(y * PREC), ftoi(z * PREC))
}

impl ObjMesh {
    /// Exact port of `OBJMeshUtil.createDfltMesh()` (8 vertices, 12 triangles).
    /// Note JWildfire's third quad vertex order `(v5, v6, v7, v4)` is preserved verbatim.
    pub(crate) fn create_default() -> Self {
        let vertices = vec![
            [-1.0_f32, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
        ];
        let mut faces = Vec::with_capacity(12);
        for [a, b, c, d] in [
            [0_u32, 1, 2, 3],
            [1, 5, 6, 2],
            [5, 6, 7, 4],
            [4, 7, 3, 0],
            [3, 2, 6, 7],
            [0, 1, 5, 4],
        ] {
            faces.push([a, b, c]);
            faces.push([a, c, d]);
        }
        Self {
            vertices,
            faces,
            prefix_counts: None,
        }
    }

    /// Construct a mesh from raw triangle indices, validating indices and
    /// projected subdivided face budget before running JWildfire's mutually
    /// exclusive `OBJMeshUtil.loadAndSmoothMeshFromFile` pipeline:
    /// `subdiv_level > 0` runs `interpolate` + `taubin_smooth`; `subdiv_level == 0`
    /// runs `distribute_faces`.
    #[allow(dead_code)]
    pub(crate) fn from_raw_and_smooth(
        vertices: Vec<[f32; 3]>,
        faces: Vec<[u32; 3]>,
        subdiv_level: i32,
        smooth_passes: i32,
        lambda: f64,
        mu: f64,
        max_subdiv_faces: usize,
    ) -> Result<Self, String> {
        let vertex_count = vertices.len();
        for &[a, b, c] in &faces {
            if a as usize >= vertex_count
                || b as usize >= vertex_count
                || c as usize >= vertex_count
            {
                return Err("obj mesh face index out of bounds".into());
            }
        }
        let subdiv_level = subdiv_level.clamp(0, 6);
        let smooth_passes = smooth_passes.clamp(0, 24);
        if subdiv_level > 0 {
            let factor = 1_usize << (2 * subdiv_level as u32);
            let projected = faces.len().checked_mul(factor);
            if projected.is_none_or(|n| n > max_subdiv_faces) {
                return Err("unsupported obj mesh subdivided face budget".into());
            }
            let mut mesh = Self {
                vertices,
                faces,
                prefix_counts: None,
            };
            for _ in 0..subdiv_level {
                mesh = mesh.interpolate();
                mesh.taubin_smooth(smooth_passes, lambda, mu);
            }
            Ok(mesh)
        } else {
            let mut mesh = Self {
                vertices,
                faces,
                prefix_counts: None,
            };
            mesh.distribute_faces();
            Ok(mesh)
        }
    }

    pub(crate) fn face_count(&self) -> usize {
        match &self.prefix_counts {
            Some(prefix) => prefix.last().copied().unwrap_or(0),
            None => self.faces.len(),
        }
    }

    #[inline]
    fn face_at(&self, index: usize) -> [u32; 3] {
        match &self.prefix_counts {
            Some(prefix) => {
                let raw = prefix.partition_point(|&end| end <= index);
                self.faces[raw]
            }
            None => self.faces[index],
        }
    }

    /// Exact port of `SimpleMesh.distributeFaces()` using a compact O(log N)
    /// prefix-sum index table instead of materializing duplicated face entries.
    #[allow(dead_code)]
    fn distribute_faces(&mut self) {
        let mut areas = Vec::with_capacity(self.faces.len());
        let mut area_min = f64::MAX;
        let mut area_max = 0.0_f64;
        for &[i1, i2, i3] in &self.faces {
            let p1 = self.vertices[i1 as usize];
            let p2 = self.vertices[i2 as usize];
            let p3 = self.vertices[i3 as usize];
            let ax = f64::from(p2[0] - p1[0]);
            let ay = f64::from(p2[1] - p1[1]);
            let az = f64::from(p2[2] - p1[2]);
            let bx = f64::from(p3[0] - p1[0]);
            let by = f64::from(p3[1] - p1[1]);
            let bz = f64::from(p3[2] - p1[2]);
            let cx = ay * bz - az * by;
            let cy = az * bx - ax * bz;
            let cz = ax * by - ay * bx;
            let area = crate::fast_sqrt::sqrt(cx * cx + cy * cy + cz * cz);
            areas.push(area);
            if area < area_min {
                area_min = area;
            }
            if area > area_max {
                area_max = area;
            }
        }
        if (area_min - area_max).abs() > 1.0e-8 {
            let max_faces = if self.faces.len() < 5000 { 5000 } else { 500 };
            let mut prefix = Vec::with_capacity(self.faces.len());
            let mut total = 0_usize;
            for area in areas {
                let count = ftoi(area / area_min).min(max_faces).max(0) as usize;
                total = total.saturating_add(count);
                prefix.push(total);
            }
            self.prefix_counts = Some(prefix);
        }
    }

    /// Exact port of `SimpleMesh.interpolate()`.
    #[allow(dead_code)]
    fn interpolate(&self) -> Self {
        let mut vertices: Vec<[f32; 3]> = Vec::with_capacity(self.vertices.len() * 4);
        let mut map: HashMap<(i32, i32, i32), u32> =
            HashMap::with_capacity(self.vertices.len() * 4);
        let mut faces: Vec<[u32; 3]> = Vec::with_capacity(self.faces.len() * 4);

        let mut add_vertex = |v: [f32; 3]| -> u32 {
            let key = vertex_key(f64::from(v[0]), f64::from(v[1]), f64::from(v[2]));
            if let Some(&idx) = map.get(&key) {
                return idx;
            }
            let idx = vertices.len() as u32;
            vertices.push(v);
            map.insert(key, idx);
            idx
        };

        let intersect = |a: [f32; 3], b: [f32; 3]| -> [f32; 3] {
            [
                (f64::from(a[0]) + f64::from(b[0] - a[0]) * 0.5) as f32,
                (f64::from(a[1]) + f64::from(b[1] - a[1]) * 0.5) as f32,
                (f64::from(a[2]) + f64::from(b[2] - a[2]) * 0.5) as f32,
            ]
        };

        for &[i1, i2, i3] in &self.faces {
            let v1 = self.vertices[i1 as usize];
            let v2 = self.vertices[i2 as usize];
            let v3 = self.vertices[i3 as usize];
            let v4 = intersect(v1, v2);
            let v5 = intersect(v2, v3);
            let v6 = intersect(v3, v1);
            let nv1 = add_vertex(v1);
            let nv2 = add_vertex(v2);
            let nv3 = add_vertex(v3);
            let nv4 = add_vertex(v4);
            let nv5 = add_vertex(v5);
            let nv6 = add_vertex(v6);
            faces.push([nv1, nv4, nv6]);
            faces.push([nv4, nv2, nv5]);
            faces.push([nv5, nv3, nv6]);
            faces.push([nv4, nv5, nv6]);
        }

        Self {
            vertices,
            faces,
            prefix_counts: None,
        }
    }

    /// Exact port of `SimpleMesh.taubinSmooth()` and `NeightboursList`.
    #[allow(dead_code)]
    fn taubin_smooth(&mut self, passes: i32, lambda: f64, mu: f64) {
        if passes <= 0 {
            return;
        }
        let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); self.vertices.len()];
        let mut add = |from: u32, to: u32| {
            let list = &mut neighbours[from as usize];
            if !list.contains(&to) {
                list.push(to);
            }
        };
        for &[v1, v2, v3] in &self.faces {
            add(v1, v2);
            add(v1, v3);
            add(v2, v1);
            add(v2, v3);
            add(v3, v1);
            add(v3, v2);
        }
        for _ in 0..passes {
            self.laplace_smooth(&neighbours, lambda);
            self.laplace_smooth(&neighbours, mu);
        }
    }

    #[allow(dead_code)]
    fn laplace_smooth(&mut self, neighbours: &[Vec<u32>], strength: f64) {
        let mut displacements = vec![[0.0_f32; 3]; self.vertices.len()];
        for (i, n_list) in neighbours.iter().enumerate() {
            if n_list.len() > 1 {
                let weight = 1.0 / n_list.len() as f64;
                let v = self.vertices[i];
                let d = &mut displacements[i];
                for &n in n_list {
                    let vn = self.vertices[n as usize];
                    // Mirror Java `d.x += (vn.x - v.x) * weight` (float += double).
                    d[0] = (f64::from(d[0]) + f64::from(vn[0] - v[0]) * weight) as f32;
                    d[1] = (f64::from(d[1]) + f64::from(vn[1] - v[1]) * weight) as f32;
                    d[2] = (f64::from(d[2]) + f64::from(vn[2] - v[2]) * weight) as f32;
                }
            }
        }
        for (v, d) in self.vertices.iter_mut().zip(displacements.iter()) {
            v[0] = (f64::from(v[0]) + f64::from(d[0]) * strength) as f32;
            v[1] = (f64::from(v[1]) + f64::from(d[1]) * strength) as f32;
            v[2] = (f64::from(v[2]) + f64::from(d[2]) * strength) as f32;
        }
    }

    /// Exact port of `AbstractOBJMeshWFFunc.transform()` (untextured path).
    pub(crate) fn sample(
        &self,
        rng: &mut Marsaglia,
        scale: [f64; 3],
        offset: [f64; 3],
    ) -> Option<[f64; 3]> {
        let face_count = self.face_count();
        if face_count == 0 {
            return None;
        }
        let idx = ((rng.next() * face_count as f64) as usize).min(face_count - 1);
        let [i1, i2, i3] = self.face_at(idx);
        let xf = |v: [f32; 3]| -> [f64; 3] {
            [
                f64::from((f64::from(v[0]) * scale[0] + offset[0]) as f32),
                f64::from((f64::from(v[1]) * scale[1] + offset[1]) as f32),
                f64::from((f64::from(v[2]) * scale[2] + offset[2]) as f32),
            ]
        };
        let p1 = xf(self.vertices[i1 as usize]);
        let p2 = xf(self.vertices[i2 as usize]);
        let p3 = xf(self.vertices[i3 as usize]);
        let sqrt_r1 = crate::fast_sqrt::sqrt(rng.next());
        let r2 = rng.next();
        let a = 1.0 - sqrt_r1;
        let b = sqrt_r1 * (1.0 - r2);
        let c = r2 * sqrt_r1;
        Some([
            a * p1[0] + b * p2[0] + c * p3[0],
            a * p1[1] + b * p2[1] + c * p3[1],
            a * p1[2] + b * p2[2] + c * p3[2],
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_cube_matches_jwildfire_topology_and_sampling() {
        let mesh = ObjMesh::create_default();
        assert_eq!(mesh.vertices.len(), 8);
        assert_eq!(mesh.face_count(), 12);
        // Verify face 3 preserves JWildfire's exact `(v5, v6, v7, v4)` split.
        assert_eq!(mesh.faces[4], [5, 6, 7]);
        assert_eq!(mesh.faces[5], [5, 7, 4]);

        let mut rng = Marsaglia::seeded(741103597);
        let pt = mesh
            .sample(&mut rng, [1.5, 0.5, 2.0], [0.25, -0.5, 1.0])
            .expect("non-empty cube");
        assert!(pt.iter().all(|v| v.is_finite()));

        // Exactly 3 RNG draws consumed.
        let mut ref_rng = Marsaglia::seeded(741103597);
        for _ in 0..3 {
            let _ = ref_rng.next();
        }
        assert_eq!(rng.next().to_bits(), ref_rng.next().to_bits());
    }

    #[test]
    fn distribute_faces_weights_unequal_and_degenerate_triangles() {
        let mesh = ObjMesh::from_raw_and_smooth(
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [3.0, 0.0, 0.0],
                [0.0, 3.0, 0.0],
            ],
            vec![[0, 1, 2], [0, 3, 4]],
            0,
            12,
            0.42,
            -0.45,
            400_000,
        )
        .expect("valid mesh");
        // Second triangle has 9x area of first -> 1 + 9 = 10 virtual faces.
        assert_eq!(mesh.face_count(), 10);
        assert_eq!(mesh.face_at(0), [0, 1, 2]);
        for i in 1..10 {
            assert_eq!(mesh.face_at(i), [0, 3, 4]);
        }

        // Mixed zero-area + nonzero-area: matches Java's 5,000 copies of the nondegenerate face.
        let mixed = ObjMesh::from_raw_and_smooth(
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            vec![[0, 0, 0], [0, 1, 2]],
            0,
            12,
            0.42,
            -0.45,
            400_000,
        )
        .expect("mixed mesh");
        assert_eq!(mixed.face_count(), 5000);
        assert_eq!(mixed.face_at(0), [0, 1, 2]);
        assert_eq!(mixed.face_at(4999), [0, 1, 2]);

        // All-zero areas: |area_min - area_max| == 0 <= EPSILON -> original face list retained.
        let all_zero = ObjMesh::from_raw_and_smooth(
            vec![[0.0, 0.0, 0.0]],
            vec![[0, 0, 0], [0, 0, 0]],
            0,
            12,
            0.42,
            -0.45,
            400_000,
        )
        .expect("all-zero mesh");
        assert_eq!(all_zero.face_count(), 2);
    }

    #[test]
    fn interpolate_and_taubin_smooth_match_java_bits_and_enforce_guards() {
        let base = ObjMesh::create_default();
        // Zero smoothing passes leaves interpolated vertices untouched.
        let zero_pass = ObjMesh::from_raw_and_smooth(
            base.vertices.clone(),
            base.faces.clone(),
            1,
            0,
            0.42,
            -0.45,
            400_000,
        )
        .expect("subdiv=1 passes=0");
        assert_eq!(zero_pass.face_count(), 48);
        assert_eq!(zero_pass.vertices.len(), 26);
        assert_eq!(zero_pass.vertices[0], [-1.0_f32, -1.0, 1.0]);

        // Independent JWildfire 9.20 reference bits for interpolate() + taubinSmooth(4, 0.42, -0.45).
        let smoothed = ObjMesh::from_raw_and_smooth(
            base.vertices.clone(),
            base.faces.clone(),
            1,
            4,
            0.42,
            -0.45,
            400_000,
        )
        .expect("subdiv=1 passes=4");
        assert_eq!(
            smoothed.vertices[0].map(f32::to_bits),
            [0xbf4a_dc1b, 0xbf65_14bd, 0x3f65_01e7]
        );
        assert_eq!(
            smoothed.vertices[5].map(f32::to_bits),
            [0xbce5_fbfa, 0x3c03_b1e3, 0x3f94_231c]
        );

        // Out-of-bounds face index and over-budget subdivision are rejected before allocating.
        assert!(ObjMesh::from_raw_and_smooth(
            vec![[0.0; 3]],
            vec![[0, 1, 0]],
            0,
            12,
            0.42,
            -0.45,
            100
        )
        .is_err());
        assert!(ObjMesh::from_raw_and_smooth(
            base.vertices,
            base.faces,
            3,
            12,
            0.42,
            -0.45,
            100, // 12 * 64 = 768 > 100
        )
        .is_err());
    }
}

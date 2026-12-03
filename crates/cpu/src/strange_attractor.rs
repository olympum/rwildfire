// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 Strange3DFunc and AbstractOBJMeshWFFunc.
use crate::{fast_sqrt, marsaglia::Marsaglia};
use std::collections::HashSet;

type Vec3 = [f64; 3];

#[derive(Debug)]
pub(crate) struct Attractor {
    vertices: Vec<[f32; 3]>,
    faces: Vec<[usize; 3]>,
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn unit(a: Vec3) -> Vec3 {
    let scale = 1.0 / dot(a, a).sqrt();
    a.map(|v| v * scale)
}
fn cross([x, y, z]: Vec3, [a, b, c]: Vec3) -> Vec3 {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}

impl Attractor {
    pub(crate) fn build(
        count: usize,
        warmup: usize,
        radius: f64,
        dt: f64,
        mut p: Vec3,
        [a, b, c]: Vec3,
    ) -> Result<Self, String> {
        if !(1..=5000).contains(&count) || warmup > 1000 {
            return Err("unsupported attractor integration length".into());
        }
        let eval = |[x, y, z]: Vec3, t| {
            [
                x + ((1.0 / b - a) * x + z + x * y) * t,
                y + (-b * y - x * x) * t,
                z + (-x - c * z) * t,
            ]
        };
        let advance = |p: &mut Vec3| {
            // Later axes read the already-advanced coordinates.
            p[0] = eval(*p, dt / 2.0)[0];
            p[1] = eval(*p, dt / 2.0)[1];
            p[2] = eval(*p, dt / 2.0)[2];
        };
        let shape: [[f64; 2]; 3] = std::array::from_fn(|i| {
            let angle = i as f64 / 1.5 * std::f64::consts::PI;
            [angle.cos() * radius, angle.sin() * radius]
        });
        let mut vertices = Vec::with_capacity(count * 3 + 2);
        let mut keys = HashSet::with_capacity(count * 3 + 2);
        let mut push = |v: Vec3| {
            if !v.iter().all(|v| v.is_finite() && v.abs() < 10000.0) {
                return Err("nonfinite or unbounded attractor geometry");
            }
            let key = v.map(|v| {
                let v = v * 10000.0;
                if v < 0.0 {
                    -((-v + 0.5) as i32)
                } else {
                    (v + 0.5) as i32
                }
            });
            // Native faces use sequential indices regardless of vertex merging.
            if !keys.insert(key) {
                return Err("unsupported attractor vertex collision");
            }
            vertices.push(v.map(|v| v as f32));
            Ok(())
        };
        for _ in 0..warmup {
            advance(&mut p);
        }
        let mut first = p;
        for i in 0..count {
            let old = p;
            advance(&mut p);
            advance(&mut p);
            let tangent = unit(sub(p, old));
            let normal = if i == 0 {
                first = p;
                [1.0, 0.0, 0.0]
            } else {
                sub(eval(p, dt), p)
            };
            let projection = dot(tangent, normal) / dot(tangent, tangent);
            let normal = unit(sub(normal, tangent.map(|v| v * projection)));
            let binormal = unit(cross(tangent, normal));
            for [x, y] in shape {
                push(std::array::from_fn(|i| {
                    p[i] + x * normal[i] + y * binormal[i]
                }))?;
            }
        }
        push(first)?;
        push(p)?;
        let mut faces = Vec::with_capacity(count * 6);
        for i in 0..count - 1 {
            for j in 0..3 {
                let a = i * 3 + j;
                let b = i * 3 + (j + 1) % 3;
                faces.extend([[a, b, a + 3], [a + 3, b, b + 3]]);
            }
        }
        for j in 0..3 {
            let k = (j + 1) % 3;
            faces.extend([
                [k, j, count * 3],
                [(count - 1) * 3 + j, (count - 1) * 3 + k, count * 3 + 1],
            ]);
        }
        Ok(Self { vertices, faces })
    }

    pub(crate) fn sample(&self, rng: &mut Marsaglia) -> Vec3 {
        let index = ((rng.next() * self.faces.len() as f64) as usize).min(self.faces.len() - 1);
        let [p, q, r] = self.faces[index].map(|i| self.vertices[i].map(f64::from));
        let u = fast_sqrt::sqrt(rng.next());
        let v = rng.next();
        let [a, b, c] = [1.0 - u, u * (1.0 - v), v * u];
        std::array::from_fn(|i| a * p[i] + b * q[i] + c * r[i])
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 FlameRendererView (Andreas Maschke,
// LGPL-2.1-or-later). See NOTICE.md.
use crate::camera_matrix::matrix;

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub(crate) enum Focus {
    New { center: [f64; 3], area: f64 },
    Legacy { cam_z: f64 },
}

pub(crate) struct Camera {
    pub(crate) orientation: [f64; 4], // pitch, yaw, roll, bank in degrees
    pub(crate) perspective: f64,
    pub(crate) position: [f64; 3],
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    pub(crate) focus: Option<Focus>,
}

pub(crate) struct View {
    camera: Camera,
    matrix: [[f64; 3]; 3],
    origin: [f64; 2],
    span: [f64; 2],
    scale: [f64; 2],
}

impl View {
    pub(crate) fn new(
        camera: Camera,
        image: [usize; 2],
        raster: [usize; 2],
        border: usize,
        ppu: f64,
        center: [f64; 2],
    ) -> Self {
        let [pitch, yaw, roll, bank] = camera.orientation;
        let border_units = border as f64 / ppu;
        let corner: [f64; 2] = std::array::from_fn(|i| center[i] - image[i] as f64 / ppu / 2.0);
        let origin = corner.map(|c| c - border_units);
        let span =
            std::array::from_fn(|i| corner[i] + image[i] as f64 / ppu + border_units - origin[i]);
        let scale = std::array::from_fn(|i| raster[i] as f64 / span[i]);
        Self {
            camera,
            matrix: matrix(pitch, yaw, roll, bank),
            origin,
            span,
            scale,
        }
    }

    // Camera-space depth is scaled like x. The unprojected point is kept by
    // the caller for shadow projection and the solid raster's world origin.
    pub(crate) fn project(&self, [x, y, z]: [f64; 3]) -> Option<[f64; 4]> {
        let [cx, cy, cz] = self.matrix.map(|[a, b, c]| a * x + b * y + c * z);
        let [tx, ty, tz] = self.camera.position;
        let (cx, cy, cz) = (cx + tx, cy + ty, cz + tz);
        let zr = 1.0 - self.camera.perspective * cz + tz;
        if zr < 1e-8 {
            return None;
        }
        let px = cx / zr;
        let py = cy / zr;
        let sx = px * 1.0 + py * 0.0 + -self.origin[0];
        let sy = py * 1.0 - px * 0.0 + -self.origin[1];
        if !(sx >= 0.0 && sx <= self.span[0] && sy >= 0.0 && sy <= self.span[1]) {
            return None;
        }
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        let distance = self.camera.focus.as_ref().map_or(0.0, |f| match *f {
            Focus::New { center, area } => {
                let [fx, fy, fz] = center;
                let (dx, dy, dz) = (cx - fx, cy - fy, cz - fz);
                let dist = crate::java_half_power::half_power(dx * dx + dy * dy + dz * dz);
                let fade = area / 2.25;
                let near = area - fade;
                if dist > area {
                    dist
                } else if dist > near {
                    let t = ((dist - near) / fade).clamp(0.0, 1.0);
                    t * t * t * (t * (t * 6.0 - 15.0) + 10.0) * dist
                } else {
                    0.0
                }
            }
            Focus::Legacy { cam_z } => {
                let zdist = cam_z - cz;
                if zdist > 0.0 {
                    zdist
                } else {
                    0.0
                }
            }
        });
        #[cfg(not(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        )))]
        let distance = 0.0;
        Some([
            self.scale[0] * sx,
            self.scale[1] * sy,
            cz * self.scale[0],
            distance,
        ])
    }
}

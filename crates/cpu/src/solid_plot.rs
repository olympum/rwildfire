// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    antialias::Antialias, marsaglia::Marsaglia, solid_camera::View, solid_shadow::LightProjection,
};

pub(crate) struct Plotter<'a> {
    pub(crate) view: &'a View,
    pub(crate) raster: [usize; 2],
    pub(crate) lights: &'a [Option<LightProjection>],
    pub(crate) antialias: Antialias,
}

pub(crate) struct PlotPoint {
    pub(crate) world: [f64; 3],
    pub(crate) hidden: bool,
    pub(crate) receive_only_shadows: bool,
}

pub(crate) struct CameraSample {
    pub(crate) pixel: [usize; 2],
    pub(crate) depth: f64,
    pub(crate) focus_distance: f64,
}

impl Plotter<'_> {
    pub(crate) fn route(
        &self,
        point: PlotPoint,
        rng: &mut Marsaglia,
        mut emit_light: impl FnMut(usize, [f64; 3]),
    ) -> Option<CameraSample> {
        if point.hidden {
            return None;
        }
        // Shadow casters need not be visible to the camera. Emit lights
        // before camera rejection and before consuming camera jitter RNG.
        if !point.receive_only_shadows {
            for (index, light) in self.lights.iter().enumerate() {
                if let Some(light) = light {
                    emit_light(index, light.project(point.world));
                }
            }
        }
        let [x, y, depth, focus_distance] = self.view.project(point.world)?;
        let [dx, dy] = self.antialias.jitter(rng);
        let [ix, iy] = [(x + dx + 0.5) as i32, (y + dy + 0.5) as i32];
        let pixel = [usize::try_from(ix).ok()?, usize::try_from(iy).ok()?];
        if pixel[0] >= self.raster[0] || pixel[1] >= self.raster[1] {
            return None;
        }
        Some(CameraSample {
            pixel,
            depth,
            focus_distance,
        })
    }
}

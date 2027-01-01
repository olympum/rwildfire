// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    fast_sqrt,
    solid_ao::{self, AoSettings},
    solid_geometry::SolidGeometry,
    solid_shadow::{FastShadowMap, LightProjection, SmoothShadowKernel},
};

#[derive(Clone, Copy)]
pub(crate) struct CameraHit {
    pub(crate) pixel: [usize; 2],
    pub(crate) depth: f64,
    pub(crate) origin: [f64; 3],
    pub(crate) rgb: [f64; 3],
    pub(crate) material: f64,
    pub(crate) distance: f64,
    pub(crate) receive_only: bool,
}

#[derive(Clone, Copy)]
struct Surface {
    origin: [f32; 3],
    rgb: [f32; 3],
    material: f32,
    dof: f32,
}

pub(crate) struct SolidRaster {
    dims: [usize; 2],
    geometry: SolidGeometry,
    surfaces: Vec<Surface>,
    lights: Vec<Option<(LightProjection, FastShadowMap)>>,
}

pub(crate) struct Bin {
    pub(crate) present: bool,
    pub(crate) rgb: [f32; 3],
    pub(crate) normal: [f32; 3],
    pub(crate) depth: f32,
    pub(crate) ao: f32,
    pub(crate) material: f32,
    pub(crate) distance: f64,
}

pub(crate) struct ResolvedRaster {
    pub(crate) bins: Vec<Bin>,
    pub(crate) visibility: Vec<f64>,
    #[allow(dead_code)]
    pub(crate) light_count: usize,
    pub(crate) has_shadows: bool,
}

impl SolidRaster {
    pub(crate) fn new(
        [w, h]: [usize; 2],
        lights: Vec<Option<(LightProjection, FastShadowMap)>>,
    ) -> Self {
        let count = w.checked_mul(h).expect("raster dimensions overflow");
        Self {
            dims: [w, h],
            geometry: SolidGeometry::new(w, h),
            surfaces: vec![
                Surface {
                    origin: [-f32::MAX; 3],
                    rgb: [0.0; 3],
                    material: 0.0,
                    dof: 0.0
                };
                count
            ],
            lights,
        }
    }

    pub(crate) fn camera(&mut self, hit: CameraHit) {
        let [x, y] = hit.pixel;
        if self.geometry.plot(x, y, hit.depth, hit.origin) {
            self.surfaces[y * self.dims[0] + x] = Surface {
                origin: hit.origin.map(|v| v as f32),
                rgb: if hit.rgb.into_iter().all(|v| v >= 0.0) {
                    hit.rgb.map(|v| v as f32)
                } else {
                    [0.0; 3]
                },
                material: if hit.receive_only {
                    -1.0
                } else {
                    hit.material as f32
                },
                dof: hit.distance as f32,
            };
        }
    }

    pub(crate) fn light(&mut self, index: usize, xyz: [f64; 3]) {
        self.lights[index]
            .as_mut()
            .expect("batch from noncasting light")
            .1
            .plot(xyz);
    }

    #[allow(dead_code)]
    pub(crate) fn all_lights_ready(&self) -> bool {
        self.lights
            .iter()
            .all(|light| light.as_ref().is_none_or(|(_, map)| map.is_ready()))
    }

    #[allow(dead_code)]
    pub(crate) fn estimated_bytes_for(
        [w, h]: [usize; 2],
        lights: &[Option<(LightProjection, FastShadowMap)>],
    ) -> usize {
        let pixels = w.saturating_mul(h);
        let camera_bytes = pixels.saturating_mul(
            std::mem::size_of::<Surface>()
                + std::mem::size_of::<f32>()
                + std::mem::size_of::<[f32; 3]>(),
        );
        let light_bytes: usize = lights
            .iter()
            .filter_map(|l| l.as_ref().map(|(_, map)| map.estimated_bytes()))
            .fold(0usize, usize::saturating_add);
        camera_bytes.saturating_add(light_bytes)
    }

    #[allow(dead_code)]
    pub(crate) fn estimated_bytes(&self) -> usize {
        Self::estimated_bytes_for(self.dims, &self.lights)
    }

    #[allow(dead_code)]
    pub(crate) fn clone_empty_ready(&self) -> Option<Self> {
        let mut lights = Vec::with_capacity(self.lights.len());
        for light in &self.lights {
            match light {
                None => lights.push(None),
                Some((proj, map)) => lights.push(Some((*proj, map.clone_empty_ready()?))),
            }
        }
        Some(Self::new(self.dims, lights))
    }

    #[allow(dead_code)]
    pub(crate) fn merge_from(&mut self, other: &Self) {
        debug_assert_eq!(self.dims, other.dims);
        debug_assert_eq!(self.lights.len(), other.lights.len());
        for (i, (&depth, &origin)) in other
            .geometry
            .depths()
            .iter()
            .zip(other.geometry.origins())
            .enumerate()
        {
            if self.geometry.merge_pixel(i, depth, origin) {
                self.surfaces[i] = other.surfaces[i];
            }
        }
        for (dst_light, src_light) in self.lights.iter_mut().zip(&other.lights) {
            if let (Some((_, dst_map)), Some((_, src_map))) = (dst_light, src_light) {
                dst_map.merge_ready_from(src_map);
            }
        }
    }

    #[allow(dead_code)]
    pub(crate) fn finish(
        self,
        ao: Option<&AoSettings>,
        dof: f64,
        oversample: usize,
    ) -> ResolvedRaster {
        self.finish_cancellable_with_shadows(ao, dof, oversample, None, &|| false)
            .expect("infallible solid raster finish")
    }

    #[allow(dead_code)]
    pub(crate) fn finish_cancellable(
        self,
        ao: Option<&AoSettings>,
        dof: f64,
        oversample: usize,
        cancelled: &impl Fn() -> bool,
    ) -> Result<ResolvedRaster, String> {
        self.finish_cancellable_with_shadows(ao, dof, oversample, None, cancelled)
    }

    pub(crate) fn finish_cancellable_with_shadows(
        self,
        ao: Option<&AoSettings>,
        dof: f64,
        oversample: usize,
        smooth_radius: Option<f64>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<ResolvedRaster, String> {
        let [w, h] = self.dims;
        let n = self.surfaces.len();
        let depth: Vec<_> = (0..n)
            .map(|i| self.geometry.depth_at(i % w, i / w).unwrap_or(-f32::MAX))
            .collect();
        let normals: Vec<_> = (0..n)
            .map(|i| {
                self.geometry
                    .normal_at(i % w, i / w)
                    .unwrap_or([-f32::MAX; 3])
            })
            .collect();
        let occlusion = match ao {
            None => vec![0.0; n],
            Some(settings) => {
                solid_ao::calculate_cancellable(w, h, &depth, &normals, settings, cancelled)?
            }
        };
        let (wf, hf) = (w as f64, h as f64);
        let img_size = fast_sqrt::sqrt(wf * wf + hf * hf);
        let amount = if dof > 1e-8 {
            dof * img_size / (1000.0 * oversample as f64)
        } else {
            0.0
        };
        let light_count = self.lights.len();
        let has_shadows = self.lights.iter().any(Option::is_some);
        let smooth_kernel = if has_shadows {
            smooth_radius.and_then(|r| SmoothShadowKernel::new(r, img_size))
        } else {
            None
        };
        let acc_maps: Vec<Option<Vec<f32>>> = if smooth_kernel.is_some() {
            let mut maps = Vec::with_capacity(light_count);
            for light in &self.lights {
                let acc = match light {
                    Some((projection, map)) => {
                        let mut buf = Vec::with_capacity(n);
                        for (idx, surface) in self.surfaces.iter().enumerate() {
                            if idx % w == 0 && cancelled() {
                                return Err("render cancelled".into());
                            }
                            buf.push(map.accelerated_visibility(projection, surface.origin));
                        }
                        Some(buf)
                    }
                    None => None,
                };
                maps.push(acc);
            }
            maps
        } else {
            Vec::new()
        };
        let mut bins = Vec::with_capacity(n);
        let mut visibility = Vec::with_capacity(n * light_count);
        for (i, surface) in self.surfaces.into_iter().enumerate() {
            if i % w == 0 && cancelled() {
                return Err("render cancelled".into());
            }
            let present = normals[i][0] != -f32::MAX;
            let (rgb, normal, z) = if present {
                (surface.rgb, normals[i], depth[i])
            } else {
                ([0.0; 3], [0.0; 3], 0.0)
            };
            bins.push(Bin {
                present,
                rgb,
                normal,
                depth: z,
                ao: occlusion[i],
                material: surface.material,
                distance: (f64::from(surface.dof) * amount).abs(),
            });
            if let Some(kernel) = &smooth_kernel {
                let (px, py) = (i % w, i / w);
                for (l_idx, light) in self.lights.iter().enumerate() {
                    let vis = match (light, &acc_maps[l_idx]) {
                        (Some((_, map)), Some(acc)) => {
                            kernel.evaluate(acc, w, h, px, py, map.residual_light())
                        }
                        _ => 1.0,
                    };
                    visibility.push(vis);
                }
            } else {
                visibility.extend(self.lights.iter().map(|light| {
                    light.as_ref().map_or(1.0, |(projection, map)| {
                        map.visibility(projection, surface.origin)
                    })
                }));
            }
        }
        Ok(ResolvedRaster {
            bins,
            visibility,
            light_count,
            has_shadows,
        })
    }
}

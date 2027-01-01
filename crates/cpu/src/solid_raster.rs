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

    #[allow(dead_code)] // Included directly by standalone oracle examples.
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

    #[allow(dead_code)] // Included directly by standalone oracle examples.
    pub(crate) fn estimated_peak_bytes_for(
        [w, h]: [usize; 2],
        lights: &[Option<(LightProjection, FastShadowMap)>],
        smooth_shadows: bool,
    ) -> usize {
        let base = Self::estimated_bytes_for([w, h], lights);
        let pixels = w.saturating_mul(h);
        let light_count = lights.len();
        let casting_lights = lights.iter().filter(|l| l.is_some()).count();
        let smooth_acc_bytes = if smooth_shadows {
            pixels
                .saturating_mul(casting_lights)
                .saturating_mul(std::mem::size_of::<f32>())
        } else {
            0
        };
        // Peak during finish_cancellable_with_shadows*: depth (f32) + normals ([f32; 3])
        // + occlusion (f32) + resolved bins + visibility (light_count * f32) + optional smooth acc maps.
        let finish_per_pixel = std::mem::size_of::<f32>()
            + std::mem::size_of::<[f32; 3]>()
            + std::mem::size_of::<f32>()
            + std::mem::size_of::<Bin>()
            + light_count.saturating_mul(std::mem::size_of::<f32>());
        base.saturating_add(pixels.saturating_mul(finish_per_pixel))
            .saturating_add(smooth_acc_bytes)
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

    /// Multi-threaded finalization bit-identical to `finish_cancellable_with_shadows`.
    /// Parallelizes geometry normal extraction, AO, smooth shadow visibility maps,
    /// and per-pixel shadow filtering across row bands.
    #[allow(dead_code)]
    pub(crate) fn finish_cancellable_with_shadows_threads(
        self,
        ao: Option<&AoSettings>,
        dof: f64,
        oversample: usize,
        smooth_radius: Option<f64>,
        threads: usize,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<ResolvedRaster, String> {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

        if threads <= 1 || self.dims[1] < 2 {
            return self.finish_cancellable_with_shadows(
                ao,
                dof,
                oversample,
                smooth_radius,
                cancelled,
            );
        }
        if cancelled() {
            return Err("render cancelled".into());
        }
        struct StopGuard<'a> {
            flag: &'a AtomicBool,
            armed: bool,
        }
        impl Drop for StopGuard<'_> {
            fn drop(&mut self) {
                if self.armed {
                    self.flag.store(true, Relaxed);
                }
            }
        }

        let [w, h] = self.dims;
        let n = self.surfaces.len();
        let workers = threads.min(h);
        let rows_per_band = h.div_ceil(workers);
        let band_elems = rows_per_band * w;

        // 1. Parallel depth + 16-neighbor normal extraction.
        let mut depth = vec![-f32::MAX; n];
        let mut normals = vec![[-f32::MAX; 3]; n];
        {
            let geom_ref = &self.geometry;
            let failed = AtomicBool::new(false);
            let mut spawn_err: Option<String> = None;
            let worker_err = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for (band_idx, (d_chunk, n_chunk)) in depth
                    .chunks_mut(band_elems)
                    .zip(normals.chunks_mut(band_elems))
                    .enumerate()
                {
                    let y_start = band_idx * rows_per_band;
                    let failed_ref = &failed;
                    match std::thread::Builder::new().spawn_scoped(
                        scope,
                        move || -> Result<(), String> {
                            let mut guard = StopGuard {
                                flag: failed_ref,
                                armed: true,
                            };
                            for (local_y, (d_row, n_row)) in
                                d_chunk.chunks_mut(w).zip(n_chunk.chunks_mut(w)).enumerate()
                            {
                                if cancelled() || failed_ref.load(Relaxed) {
                                    if cancelled() {
                                        guard.armed = false;
                                    }
                                    return Err("render cancelled".into());
                                }
                                let y = y_start + local_y;
                                for x in 0..w {
                                    d_row[x] = geom_ref.depth_at(x, y).unwrap_or(-f32::MAX);
                                    n_row[x] = geom_ref.normal_at(x, y).unwrap_or([-f32::MAX; 3]);
                                }
                            }
                            guard.armed = false;
                            Ok(())
                        },
                    ) {
                        Ok(h) => handles.push(h),
                        Err(err) => {
                            failed.store(true, Relaxed);
                            spawn_err = Some(format!("failed to spawn normal worker: {err}"));
                            break;
                        }
                    }
                }
                let mut first_non_cancel: Option<String> = None;
                let mut first_cancel: Option<String> = None;
                for h in handles {
                    let res = h
                        .join()
                        .unwrap_or_else(|_| Err("normal worker panicked".into()));
                    if let Err(e) = res {
                        if e == "render cancelled" {
                            if first_cancel.is_none() {
                                first_cancel = Some(e);
                            }
                        } else if first_non_cancel.is_none() {
                            first_non_cancel = Some(e);
                        }
                    }
                }
                first_non_cancel.or(first_cancel)
            });
            if let Some(e) = spawn_err.or(worker_err) {
                return Err(e);
            }
            if cancelled() {
                return Err("render cancelled".into());
            }
        }

        // 2. Parallel bit-exact ambient occlusion (with exact per-band Marsaglia::skip).
        let occlusion = match ao {
            None => vec![0.0; n],
            Some(settings) => solid_ao::calculate_cancellable_threads(
                w, h, &depth, &normals, settings, threads, cancelled,
            )?,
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

        // 3. Parallel smooth-shadow accelerated visibility maps.
        let acc_maps: Vec<Option<Vec<f32>>> = if smooth_kernel.is_some() {
            let mut maps = Vec::with_capacity(light_count);
            for light in &self.lights {
                let acc = match light {
                    Some((projection, map)) => {
                        let mut buf = vec![0.0_f32; n];
                        let surfaces_ref = &self.surfaces;
                        let failed = AtomicBool::new(false);
                        let mut spawn_err: Option<String> = None;
                        let worker_err = std::thread::scope(|scope| {
                            let mut handles = Vec::with_capacity(workers);
                            for (band_idx, chunk) in buf.chunks_mut(band_elems).enumerate() {
                                let base_i = band_idx * band_elems;
                                let failed_ref = &failed;
                                match std::thread::Builder::new().spawn_scoped(
                                    scope,
                                    move || -> Result<(), String> {
                                        let mut guard = StopGuard {
                                            flag: failed_ref,
                                            armed: true,
                                        };
                                        for (local_y, row) in chunk.chunks_mut(w).enumerate() {
                                            if cancelled() || failed_ref.load(Relaxed) {
                                                if cancelled() {
                                                    guard.armed = false;
                                                }
                                                return Err("render cancelled".into());
                                            }
                                            let row_i = base_i + local_y * w;
                                            for (x, dst) in row.iter_mut().enumerate() {
                                                *dst = map.accelerated_visibility(
                                                    projection,
                                                    surfaces_ref[row_i + x].origin,
                                                );
                                            }
                                        }
                                        guard.armed = false;
                                        Ok(())
                                    },
                                ) {
                                    Ok(h) => handles.push(h),
                                    Err(err) => {
                                        failed.store(true, Relaxed);
                                        spawn_err = Some(format!(
                                            "failed to spawn shadow-acc worker: {err}"
                                        ));
                                        break;
                                    }
                                }
                            }
                            let mut first_non_cancel: Option<String> = None;
                            let mut first_cancel: Option<String> = None;
                            for h in handles {
                                let res = h
                                    .join()
                                    .unwrap_or_else(|_| Err("shadow-acc worker panicked".into()));
                                if let Err(e) = res {
                                    if e == "render cancelled" {
                                        if first_cancel.is_none() {
                                            first_cancel = Some(e);
                                        }
                                    } else if first_non_cancel.is_none() {
                                        first_non_cancel = Some(e);
                                    }
                                }
                            }
                            first_non_cancel.or(first_cancel)
                        });
                        if let Some(e) = spawn_err.or(worker_err) {
                            return Err(e);
                        }
                        if cancelled() {
                            return Err("render cancelled".into());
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

        // 4. Parallel bin assembly + FAST/SMOOTH per-pixel shadow visibility evaluation.
        let mut bins: Vec<Bin> = (0..n)
            .map(|_| Bin {
                present: false,
                rgb: [0.0; 3],
                normal: [0.0; 3],
                depth: 0.0,
                ao: 0.0,
                material: 0.0,
                distance: 0.0,
            })
            .collect();
        let mut visibility = vec![1.0_f64; n * light_count];
        {
            let surfaces_ref = &self.surfaces;
            let depth_ref = &depth;
            let normals_ref = &normals;
            let occlusion_ref = &occlusion;
            let lights_ref = &self.lights;
            let acc_maps_ref = &acc_maps;
            let smooth_ref = smooth_kernel.as_ref();
            let vis_band_elems = band_elems * light_count;
            let failed = AtomicBool::new(false);
            let mut spawn_err: Option<String> = None;
            let worker_err = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                if light_count == 0 {
                    for (band_idx, bin_chunk) in bins.chunks_mut(band_elems).enumerate() {
                        let base_i = band_idx * band_elems;
                        let failed_ref = &failed;
                        match std::thread::Builder::new().spawn_scoped(
                            scope,
                            move || -> Result<(), String> {
                                let mut guard = StopGuard {
                                    flag: failed_ref,
                                    armed: true,
                                };
                                for (local_y, bin_row) in bin_chunk.chunks_mut(w).enumerate() {
                                    if cancelled() || failed_ref.load(Relaxed) {
                                        if cancelled() {
                                            guard.armed = false;
                                        }
                                        return Err("render cancelled".into());
                                    }
                                    let row_i = base_i + local_y * w;
                                    for (x, dst_bin) in bin_row.iter_mut().enumerate() {
                                        let i = row_i + x;
                                        let surface = surfaces_ref[i];
                                        let present = normals_ref[i][0] != -f32::MAX;
                                        let (rgb, normal, z) = if present {
                                            (surface.rgb, normals_ref[i], depth_ref[i])
                                        } else {
                                            ([0.0; 3], [0.0; 3], 0.0)
                                        };
                                        *dst_bin = Bin {
                                            present,
                                            rgb,
                                            normal,
                                            depth: z,
                                            ao: occlusion_ref[i],
                                            material: surface.material,
                                            distance: (f64::from(surface.dof) * amount).abs(),
                                        };
                                    }
                                }
                                guard.armed = false;
                                Ok(())
                            },
                        ) {
                            Ok(h) => handles.push(h),
                            Err(err) => {
                                failed.store(true, Relaxed);
                                spawn_err =
                                    Some(format!("failed to spawn raster-resolve worker: {err}"));
                                break;
                            }
                        }
                    }
                } else {
                    for (band_idx, (bin_chunk, vis_chunk)) in bins
                        .chunks_mut(band_elems)
                        .zip(visibility.chunks_mut(vis_band_elems))
                        .enumerate()
                    {
                        let y_start = band_idx * rows_per_band;
                        let base_i = band_idx * band_elems;
                        let failed_ref = &failed;
                        match std::thread::Builder::new().spawn_scoped(
                            scope,
                            move || -> Result<(), String> {
                                let mut guard = StopGuard {
                                    flag: failed_ref,
                                    armed: true,
                                };
                                for (local_y, (bin_row, vis_row)) in bin_chunk
                                    .chunks_mut(w)
                                    .zip(vis_chunk.chunks_mut(w * light_count))
                                    .enumerate()
                                {
                                    if cancelled() || failed_ref.load(Relaxed) {
                                        if cancelled() {
                                            guard.armed = false;
                                        }
                                        return Err("render cancelled".into());
                                    }
                                    let py = y_start + local_y;
                                    let row_i = base_i + local_y * w;
                                    for (px, (dst_bin, dst_vis)) in bin_row
                                        .iter_mut()
                                        .zip(vis_row.chunks_exact_mut(light_count))
                                        .enumerate()
                                    {
                                        let i = row_i + px;
                                        let surface = surfaces_ref[i];
                                        let present = normals_ref[i][0] != -f32::MAX;
                                        let (rgb, normal, z) = if present {
                                            (surface.rgb, normals_ref[i], depth_ref[i])
                                        } else {
                                            ([0.0; 3], [0.0; 3], 0.0)
                                        };
                                        *dst_bin = Bin {
                                            present,
                                            rgb,
                                            normal,
                                            depth: z,
                                            ao: occlusion_ref[i],
                                            material: surface.material,
                                            distance: (f64::from(surface.dof) * amount).abs(),
                                        };
                                        if let Some(kernel) = smooth_ref {
                                            for (l_idx, light) in lights_ref.iter().enumerate() {
                                                dst_vis[l_idx] = match (light, &acc_maps_ref[l_idx])
                                                {
                                                    (Some((_, map)), Some(acc)) => kernel.evaluate(
                                                        acc,
                                                        w,
                                                        h,
                                                        px,
                                                        py,
                                                        map.residual_light(),
                                                    ),
                                                    _ => 1.0,
                                                };
                                            }
                                        } else {
                                            for (l_idx, light) in lights_ref.iter().enumerate() {
                                                dst_vis[l_idx] = light.as_ref().map_or(
                                                    1.0,
                                                    |(projection, map)| {
                                                        map.visibility(projection, surface.origin)
                                                    },
                                                );
                                            }
                                        }
                                    }
                                }
                                guard.armed = false;
                                Ok(())
                            },
                        ) {
                            Ok(h) => handles.push(h),
                            Err(err) => {
                                failed.store(true, Relaxed);
                                spawn_err =
                                    Some(format!("failed to spawn raster-resolve worker: {err}"));
                                break;
                            }
                        }
                    }
                }
                let mut first_non_cancel: Option<String> = None;
                let mut first_cancel: Option<String> = None;
                for h in handles {
                    let res = h
                        .join()
                        .unwrap_or_else(|_| Err("raster-resolve worker panicked".into()));
                    if let Err(e) = res {
                        if e == "render cancelled" {
                            if first_cancel.is_none() {
                                first_cancel = Some(e);
                            }
                        } else if first_non_cancel.is_none() {
                            first_non_cancel = Some(e);
                        }
                    }
                }
                first_non_cancel.or(first_cancel)
            });
            if let Some(e) = spawn_err.or(worker_err) {
                return Err(e);
            }
            if cancelled() {
                return Err("render cancelled".into());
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

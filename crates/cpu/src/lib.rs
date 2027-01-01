mod angle_reduce;
mod antialias;
pub mod backdrop;
mod camera_matrix;
pub use backdrop::BackdropImage;
mod channel_mixer;
mod crackle;
mod direct_perlin;
mod dragon_tanh;
mod fast_atan;
mod fast_ejulia;
mod fast_pow;
mod fast_sin;
mod fast_sqrt;
mod fast_tan;
mod filter;
mod formula;
mod indexed_xml;
mod java_log;
mod marsaglia;
mod obj_mesh;
mod render;
mod saturation;
pub mod scene;
mod weighting_field;
pub use render::{
    default_render_threads, render, render_quality_500_with_raster, render_with_raster, Antialias,
    Bin, RenderRequest, ResolvedStill, Sample, Sampler, StillSettings, MAX_RENDER_THREADS,
    PREVIEW_SEED,
};
mod java_half_power;
mod pixel_xml;
mod solid_ao;
mod solid_camera;
mod solid_geometry;
mod solid_pixels;
mod solid_plot;
mod solid_post_dof;
mod solid_raster;
mod solid_shading;
mod solid_shadow;
mod solid_still;
mod strange_attractor;
#[doc(hidden)]
pub use solid_still::{
    render_solid_no_denoising_oracle, render_solid_oracle, solid_oracle_batches,
};
pub use solid_still::{
    render_solid_preview, render_solid_preview_no_denoising,
    render_solid_preview_no_denoising_threads, render_solid_preview_threads,
    render_solid_still_threads, validate_solid_still, SOLID_PREVIEW_SIZE,
};
#[cfg(test)]
mod proptest_specs;

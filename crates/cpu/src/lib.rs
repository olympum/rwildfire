mod angle_reduce;
mod antialias;
pub mod backdrop;
mod camera_matrix;
pub use backdrop::BackdropImage;
mod cellular_noise;
mod cubic_noise;
mod direct_perlin;
mod dragon_tanh;
mod fast_atan;
mod fast_ejulia;
mod fast_pow;
mod fast_sin;
mod fast_sqrt;
mod fast_tan;
mod filter;
mod java_log;
mod marsaglia;
#[allow(dead_code)] // AFFINE PERLIN_NOISE weighting is integrated in a later slice.
mod perlin_noise;
mod render;
mod saturation;
pub mod scene;
mod simplex_noise;
#[allow(dead_code)] // AFFINE VALUE_NOISE weighting is integrated in a later slice.
mod value_noise;
pub use render::{
    render, render_quality_500_with_raster, render_with_raster, Antialias, Bin, RenderRequest,
    ResolvedStill, Sample, Sampler, StillSettings, PREVIEW_SEED,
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
pub use solid_still::{render_solid_oracle, solid_oracle_batches};
pub use solid_still::{render_solid_preview, SOLID_PREVIEW_SIZE};

//! Public facade re-exporting the CPU 3D terrain camera, DEM input types, and renderer
//! (`target/cpp-ref/src/core/Terrain3dService.cpp:163-429`).

pub use crate::terrain3d_camera::*;
pub use crate::terrain3d_dem::*;
pub use crate::terrain3d_render::*;

#[cfg(test)]
#[path = "viewport3d_renderer_tests.rs"]
mod viewport3d_renderer_tests;

#[cfg(test)]
#[path = "terrain3d_drape_tests.rs"]
mod terrain3d_drape_tests;

#[cfg(test)]
#[path = "terrain3d_drape_tests_b.rs"]
mod terrain3d_drape_tests_b;

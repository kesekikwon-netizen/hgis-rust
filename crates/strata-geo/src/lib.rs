#![allow(
    unknown_lints,
    float_literal_f32_fallback,
    clippy::chunks_exact_to_as_chunks,
    clippy::drain_collect
)]
#![forbid(unsafe_code)]

pub mod align_fit;
pub mod boolean_split;
pub mod buffer_round;
pub mod cadastral_parcel;
pub mod cluster_traverse;
pub mod contour_surface;
pub mod contour_tin;
pub mod crs_transform;
pub mod gcp_solve;
pub mod georef_quality;
pub mod helmert_solve;
pub mod mbr_catalog;
pub mod polygon_erase;
pub mod polygon_inner_pieces;
pub mod polygon_split;
pub mod polygon_ops;
pub mod sliver_hole;
pub mod snap_index;
pub mod snap_vertex_ops;
pub mod trench_edit;
pub mod trench_generate;
pub mod trench_grid;
pub mod trench_grid_snap;
pub mod trench_lshape;
pub mod trench_plan;
pub mod trench_plan_area;
pub mod trench_plan_fill;
pub mod trench_plan_ratio;
pub mod trench_stats;
pub mod trench_types;

#[cfg(test)]
#[path = "polygon_ops_tests.rs"]
mod polygon_ops_tests;

#[cfg(test)]
#[path = "georef_tests.rs"]
mod georef_tests;

#[cfg(test)]
#[path = "trench_grid_tests.rs"]
mod trench_grid_tests;

#[cfg(test)]
#[path = "trench_plan_a_tests.rs"]
mod trench_plan_a_tests;

#[cfg(test)]
#[path = "trench_plan_b_tests.rs"]
mod trench_plan_b_tests;

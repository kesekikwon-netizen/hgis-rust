#![allow(
    unknown_lints,
    float_literal_f32_fallback,
    clippy::chunks_exact_to_as_chunks,
    clippy::drain_collect
)]
pub mod atlas_tiles;
pub mod badge_placer;
pub mod badge_rings;
pub mod pdf_geotiff;
pub mod picture_pdf;
pub mod raster_stretch;
pub mod sheet_composer;
pub mod sheet_decorations;
pub mod sheet_drawing;
pub mod sheet_geometry;
pub mod sheet_heritage;
pub mod sheet_labels;
pub mod sheet_layout;
pub mod sheet_legend_flow;
pub mod sheet_legend_layout;
pub mod sheet_pdf_export;
pub mod sheet_pdf_legend;
pub mod sheet_pdf_tiled;
pub mod sheet_pdf_vector;
pub mod sheet_scalebar;
pub mod standard_scales;
pub mod tile_print;
pub mod tile_print_plan;

#![allow(
    unknown_lints,
    float_literal_f32_fallback,
    clippy::chunks_exact_to_as_chunks,
    clippy::drain_collect
)]
#![forbid(unsafe_code)]

pub mod cad_csv_io;
pub mod cad_dxf_input;
pub mod cad_gnss_photo;
pub mod cad_korean_text;
pub mod cad_layer_policy;
pub mod csv_control_points;
pub mod edit_buffer;
pub mod gpkg;
pub mod gpkg_diary;
pub mod gpkg_geometry;
pub mod gpkg_project;
pub mod gpkg_repository;
pub mod gpkg_repository_write;
pub mod gpkg_schema;
pub mod gpkg_sql_functions;
pub mod gpkg_wkt;
pub mod layer_policy;
pub mod polygon_pieces;
pub mod project_actions;
pub mod project_recent;
pub mod qgis_project;
pub mod qt_ini;
pub mod recent_surveys;
pub mod sqlite_read;
pub mod survey_facts;
pub mod survey_facts_probe;
pub mod session_save;
pub mod shp_io;
pub mod shp_writer;
pub mod survey_gpkg_add_table;
pub mod survey_gpkg_apply;
pub mod survey_gpkg_create;
pub mod survey_gpkg_ddl;
pub mod survey_gpkg_layer_sets;
pub mod survey_gpkg_migrate;
pub mod survey_gpkg_read;
pub mod survey_gpkg_save;
pub mod survey_gpkg_buffers;
pub mod topo_sheet;
pub mod wkb_codec;
pub mod workflow_guide;

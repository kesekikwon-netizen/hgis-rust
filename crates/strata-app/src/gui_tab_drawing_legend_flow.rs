//! Re-exports shared layout-legend column-flow helpers from `strata_layout::sheet_legend_flow`
//! (`target/cpp-ref/src/core/LayoutService.cpp:1458-1534`).

#[cfg(test)]
#[path = "gui_tab_drawing_legend_flow_tests.rs"]
mod tests;

#[cfg(test)]
use strata_layout::sheet_legend_flow::{legend_cell, legend_column_rows, legend_columns};

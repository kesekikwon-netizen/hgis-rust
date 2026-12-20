//! Terrain 3D tab (`target/cpp-ref/src/app/KaTerrain3dStudio.cpp:84-149`, `:340-482`, `:541-548`).

use std::path::{Path, PathBuf};

use eframe::egui::{self, Stroke};
use strata_engine::picture_info;
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::map_geotiff_export::{build_map_export_snapshot, canonical_cmp_key};
use crate::gui_theme_fonts::ui_colors;
use crate::ref_vector::data::Look;
use crate::topo_download::dem::{self, DEM_KEY};

#[path = "gui_tab_terrain3d_export.rs"]
pub(crate) mod gui_tab_terrain3d_export;
#[path = "gui_tab_terrain3d_render.rs"]
pub(crate) mod gui_tab_terrain3d_render;
#[path = "gui_tab_terrain3d_view.rs"]
pub(crate) mod gui_tab_terrain3d_view;
#[path = "strata3d_link.rs"]
pub(crate) mod strata3d_link;

pub(crate) use gui_tab_terrain3d_view::Terrain3dSessionState;

use gui_tab_terrain3d_render::{DemSourceSpec, SceneBuildRequest, NO_DEM_MSG};

/// No-scene notice (`target/cpp-ref/src/app/KaTerrain3dStudio.cpp:466-468`, `:543-545`).
const NO_SCENE_MESSAGE: &str = "먼저 지도 화면을 입체로 만드세요.";

fn name_skips_dem(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    name.contains("위성") || low.contains("satellite") || name.contains("지적") || name.contains("음영")
}

fn name_prefers_dem(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("dem") || name.contains("고도") || name.contains("표고") || low.contains("elevation")
}

fn is_remote_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    s.starts_with("/vsicurl") || s.contains("http://") || s.contains("https://")
}

fn display_name_for_files(files: &[PathBuf]) -> String {
    files
        .first()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "현재 화면".to_owned())
}

/// Discovers local DEM raster files for the active survey (`KaTerrain3dStudio.cpp:340-356`,
/// `Terrain3dService.cpp:443-471`). Never performs network requests.
pub(crate) fn discover_dem_source(app: &StrataAppState) -> Option<DemSourceSpec> {
    if let Some(path) = app.ref_vectors.file_of(DEM_KEY) {
        let files = if path.is_file() { vec![path.to_path_buf()] } else { dem::files_of(path) };
        if !files.is_empty() {
            return Some(DemSourceSpec { display_name: display_name_for_files(&files), files });
        }
    }
    if let Some(dir) = crate::survey_folder::survey_folder(app.survey_path.as_deref()).map(|f| f.join("DEM")) {
        let files = dem::files_of(&dir);
        if !files.is_empty() {
            return Some(DemSourceSpec { display_name: display_name_for_files(&files), files });
        }
    }
    let (mut preferred, mut other) = (Vec::new(), Vec::new());
    for pic in app.pictures.layers.iter().filter(|l| !l.align_pending && l.file.is_file() && !is_remote_path(&l.file)) {
        let label = app
            .left_layers
            .entries
            .iter()
            .find(|e| e.layer_key == pic.key)
            .map_or_else(|| display_name_for_files(std::slice::from_ref(&pic.file)), |e| e.label_ko.clone());
        if name_skips_dem(&label) { continue; }
        if name_prefers_dem(&label) { preferred.push(pic.file.clone()); } else { other.push(pic.file.clone()); }
    }
    if let Some(file) = preferred.into_iter().next() {
        return Some(DemSourceSpec { display_name: display_name_for_files(std::slice::from_ref(&file)), files: vec![file] });
    }
    if other.len() == 1 && picture_info(&other[0]).is_ok_and(|info| info.bands == 1) {
        let file = other.remove(0);
        return Some(DemSourceSpec { display_name: display_name_for_files(std::slice::from_ref(&file)), files: vec![file] });
    }
    None
}

pub(crate) fn capture_scene_build_request(app: &StrataAppState) -> Result<SceneBuildRequest, String> {
    let bb = app.home_map.viewport.world_bbox();
    if bb.iter().any(|v| !v.is_finite()) || !(bb[2] > bb[0] && bb[3] > bb[1]) {
        return Err("지도 화면 범위가 없습니다.".to_owned());
    }
    let source = discover_dem_source(app).ok_or_else(|| NO_DEM_MSG.to_owned())?;
    // KaTerrain3dStudio.cpp:308 — clip.scale(1.08) around viewport center.
    let (cx, cy) = ((bb[0] + bb[2]) * 0.5, (bb[1] + bb[3]) * 0.5);
    let (hw, hh) = ((bb[2] - bb[0]) * 0.54, (bb[3] - bb[1]) * 0.54);
    let clip_work_rect = [cx - hw, cy - hh, cx + hw, cy + hh];
    let work_epsg = CrsCode::from(app.work_crs).epsg_number();
    let dem_keys: Vec<String> = source.files.iter().map(|p| canonical_cmp_key(p)).collect();

    let mut map_snap = build_map_export_snapshot(app, 96.0).ok();
    if let Some(snap) = &mut map_snap {
        snap.ref_vectors.retain(|rv| !matches!(rv.spec.look, Look::Heights { .. } | Look::Relief { .. }));
        snap.pictures.retain(|p| !dem_keys.contains(&canonical_cmp_key(&p.file)));
        // KaTerrain3dStudio.cpp:225-231 — draw survey_area topmost over all overlays.
        snap.survey.sort_by_key(|item| i32::from(item.layer.table == "survey_area"));
        if !app.home_map.terrain3d.allow_tile_cache { snap.tiles.clear(); }
    }
    let dem_ramp = app.dem_shown().then(|| app.dem_ramp(app.dem_look.preset)).flatten();
    Ok(SceneBuildRequest {
        source, clip_work_rect, work_epsg, dem_ramp, relief_strength: app.dem_look.relief_opacity(), map_snap,
    })
}

/// Primary Ash-Gold CTA button (`#D4A84B` fill + `#111114` ink; disabled-safe without `.strong()`).
fn primary_gold_cta(ui: &mut egui::Ui, enabled: bool, label: &str, h: f32) -> egui::Response {
    let btn = egui::Button::new(label).corner_radius(ui_colors::RADIUS_CTRL).min_size(egui::vec2(ui.available_width(), h));
    if !enabled || !ui.is_enabled() {
        return ui.add_enabled(enabled, btn);
    }
    let saved = ui.visuals().widgets.clone();
    let w = &mut ui.visuals_mut().widgets;
    for (v, f, s) in [(&mut w.inactive, ui_colors::gold_solid(), 1.0), (&mut w.hovered, ui_colors::gold_hover(), 1.0), (&mut w.active, ui_colors::gold_deep(), 1.5)] {
        (v.bg_fill, v.weak_bg_fill, v.bg_stroke, v.fg_stroke) = (f, f, Stroke::new(s, ui_colors::gold_bright()), Stroke::new(1.0, ui_colors::gold_ink()));
    }
    let resp = ui.add(btn);
    ui.visuals_mut().widgets = saved;
    resp
}

impl StrataAppState {
    fn auto_fill_key(&self) -> String {
        let bb = self.home_map.viewport.world_bbox();
        let dem_ref = self.ref_vectors.file_of(DEM_KEY).map(Path::to_path_buf);
        format!(
            "{:?}|{:?}|{:?}|{}|{:.1},{:.1},{:.1},{:.1}",
            self.survey_path, self.work_crs, dem_ref, self.pictures.layers.len(), bb[0], bb[1], bb[2], bb[3]
        )
    }

    /// Triggers background DEM clip + drape + 3D build (`KaTerrain3dStudio.cpp:363-423`).
    pub(crate) fn trigger_terrain3d_autofill(&mut self, ctx: &egui::Context) {
        if self.status_bar_hint == NO_SCENE_MESSAGE { self.status_bar_hint.clear(); }
        match capture_scene_build_request(self) {
            Ok(req) => {
                let (survey, crs, z) = (self.survey_path.clone(), self.work_crs, self.terrain3d_z_exaggeration);
                self.home_map.terrain3d.enqueue_build(ctx, survey, crs, req, z);
            }
            Err(err) => {
                self.home_map.terrain3d.status = err;
            }
        }
    }

    fn pick_export_path(&mut self, is_sheet: bool) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(ov) = self.home_map.terrain3d.save_overrides[usize::from(is_sheet)].take() {
            return Some(ov);
        }
        let mut dlg = if is_sheet {
            rfd::FileDialog::new()
                .set_title("입체지형 도면출력")
                .set_file_name("입체지형_도면.png")
                .add_filter("PNG (*.png)", &["png"])
                .add_filter("PDF (*.pdf)", &["pdf"])
        } else {
            rfd::FileDialog::new()
                .set_title("이미지 저장")
                .set_file_name("입체지형.png")
                .add_filter("PNG (*.png)", &["png"])
                .add_filter("JPEG (*.jpg)", &["jpg", "jpeg"])
        };
        if let Some(dir) = self.survey_path.as_deref().and_then(Path::parent).filter(|d| d.is_dir()) {
            dlg = dlg.set_directory(dir);
        }
        let mut path = dlg.save_file()?;
        if path.extension().is_none() { path.set_extension("png"); }
        Some(path)
    }

    fn handle_terrain3d_export_click(&mut self, ctx: &egui::Context, is_sheet: bool) {
        if !self.home_map.terrain3d.has_scene() {
            // target/cpp-ref/src/app/KaTerrain3dStudio.cpp:464-469, :541-546
            self.show_status_message(NO_SCENE_MESSAGE);
            self.status_bar_hint = NO_SCENE_MESSAGE.to_owned();
            return;
        }
        if let Some(dest) = self.pick_export_path(is_sheet) {
            let (survey, crs, z) = (self.survey_path.clone(), self.work_crs, self.terrain3d_z_exaggeration);
            self.home_map.terrain3d.start_export(ctx, survey, crs, dest, is_sheet, z);
        }
    }

    fn render_strata3d_bridge_buttons(&mut self, ui: &mut egui::Ui) {
        // target/cpp-ref/src/app/KaTerrain3dStudio.cpp:124-126 + KaStrata3dLink.cpp:15-82
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        let busy = self.modals.strata3d.busy;
        let open_resp = ui
            .add_enabled(!busy, egui::Button::new(strata3d_link::OPEN_BTN_LABEL).corner_radius(ui_colors::RADIUS_CTRL).min_size(egui::vec2(ui.available_width(), 28.0)))
            .on_hover_text(strata3d_link::OPEN_BTN_TIP)
            .on_disabled_hover_text(strata3d_link::OPEN_BTN_TIP);
        if open_resp.clicked() {
            let (survey, pipe, exe) = (self.survey_path.clone(), strata3d_link::pipe_name(), strata3d_link::find_executable());
            self.modals.strata3d.start_open_with(survey.as_deref(), pipe, exe, std::sync::Arc::new(strata3d_link::WindowsPipeTransport));
        }
        let sheet_resp = ui
            .add_enabled(!busy, egui::Button::new(strata3d_link::SHEET_BTN_LABEL).corner_radius(ui_colors::RADIUS_CTRL).min_size(egui::vec2(ui.available_width(), 28.0)))
            .on_hover_text(strata3d_link::SHEET_BTN_TIP)
            .on_disabled_hover_text(strata3d_link::SHEET_BTN_TIP);
        if sheet_resp.clicked() {
            let mut picker = rfd::FileDialog::new()
                .set_title("strata-3d 입체지형 도면 저장")
                .add_filter("PNG 이미지 (*.png)", &["png"])
                .set_file_name("strata3d_sheet.png");
            if let Some(dir) = self.survey_path.as_deref().and_then(Path::parent).filter(|d| d.is_dir()) {
                picker = picker.set_directory(dir);
            }
            if let Some(mut png) = picker.save_file() {
                if png.extension().is_none() { png.set_extension("png"); }
                let (pdf, pipe) = (png.with_extension("pdf"), strata3d_link::pipe_name());
                self.modals.strata3d.start_sheet_for_survey(
                    self.survey_path.as_deref(), pipe, png, pdf, std::sync::Arc::new(strata3d_link::WindowsPipeTransport),
                );
            }
        }
        if !self.modals.strata3d.status.is_empty() {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(&self.modals.strata3d.status).size(11.5).color(ui_colors::ink_muted()));
        }
    }

    /// Left `terrain3dPanel` (`KaTerrain3dStudio.cpp:84-126`) and right `KaTerrain3dView` (`:127-136`).
    pub(crate) fn render_terrain3d_tab_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        if self.modals.strata3d.poll_for_survey(self.survey_path.as_deref()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        self.poll_terrain3d(ctx);
        // KaTerrain3dStudio.cpp:358-361 — auto-start on tab open if a DEM exists for this view.
        let auto_key = self.auto_fill_key();
        if self.home_map.terrain3d.last_auto_key.as_deref() != Some(auto_key.as_str())
            && !self.home_map.terrain3d.is_building()
        {
            self.home_map.terrain3d.last_auto_key = Some(auto_key);
            if discover_dem_source(self).is_some() {
                self.trigger_terrain3d_autofill(ctx);
            } else if !self.home_map.terrain3d.has_scene() && self.home_map.terrain3d.status.is_empty() {
                self.home_map.terrain3d.status = NO_DEM_MSG.to_owned();
            }
        }
        egui::Panel::left("ka_terrain3d_left_panel")
            .resizable(true).default_size(230.0).size_range(200.0..=260.0)
            .frame(egui::Frame::NONE.fill(ui_colors::chrome()).inner_margin(egui::Margin::same(10)))
            .show(ui, |ui| {
                // target/cpp-ref/src/app/KaTerrain3dStudio.cpp:91-100 — caption and empty hint.
                ui.add_space(4.0);
                ui.label(egui::RichText::new("입체지형").size(ui_colors::TYPE_LEAD).strong().color(ui_colors::ink()));
                if !self.home_map.terrain3d.has_scene() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("지금 지도에 보이는 화면을 고해상 입체로 만듭니다. 탭을 열면 자동으로 시작합니다.").size(ui_colors::TYPE_LABEL).color(ui_colors::ink_muted()));
                }
                ui.add_space(8.0);
                // target/cpp-ref/src/app/KaTerrain3dStudio.cpp:102-110 — action buttons.
                let building = self.home_map.terrain3d.is_building();
                let exporting = self.home_map.terrain3d.is_exporting();
                if primary_gold_cta(ui, !building, "화면을 입체로", 30.0).on_disabled_hover_text("지도 화면을 입체로 만드는 중…").clicked() {
                    self.trigger_terrain3d_autofill(ctx);
                }
                if ui.add_enabled(!exporting, egui::Button::new("이미지 저장").corner_radius(ui_colors::RADIUS_CTRL).min_size(egui::vec2(ui.available_width(), 28.0))).clicked() {
                    self.handle_terrain3d_export_click(ctx, false);
                }
                if ui.add_enabled(!exporting, egui::Button::new("입체지형 도면출력").corner_radius(ui_colors::RADIUS_CTRL).min_size(egui::vec2(ui.available_width(), 28.0))).clicked() {
                    self.handle_terrain3d_export_click(ctx, true);
                }
                // target/cpp-ref/src/app/KaTerrain3dStudio.cpp:111-119 — height exaggeration spin box.
                ui.add_space(6.0);
                ui.label(egui::RichText::new("높이 과장").size(12.5).strong().color(ui_colors::ink()));
                let z_resp = ui.add_sized(
                    [ui.available_width(), 24.0],
                    egui::DragValue::new(&mut self.terrain3d_z_exaggeration).range(0.2..=12.0).speed(0.1).fixed_decimals(1).suffix(" 배"),
                );
                self.home_map.terrain3d.z_dragging = z_resp.dragged();
                // target/cpp-ref/src/app/KaTerrain3dStudio.cpp:120-123 — status label.
                if !self.home_map.terrain3d.status.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&self.home_map.terrain3d.status).size(ui_colors::TYPE_LABEL).color(ui_colors::ink_muted()));
                }
                self.render_strata3d_bridge_buttons(ui);
            });
        self.render_terrain3d_view(ctx, ui);
    }
}

#[cfg(test)]
#[path = "gui_tab_terrain3d_tests.rs"]
mod tests;

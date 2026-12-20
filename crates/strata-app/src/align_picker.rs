//! Explicit source selection, target/cpp-ref/src/app/MainWindowAlign.cpp:844-876.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use crate::app_state::user_files::{dxf, Refused, USER_PREFIX};
use crate::app_state::StrataAppState;

type Picked = Result<Option<(PathBuf, strata_engine::PictureInfo)>, String>;

const SURVEY_TABLES: [&str; 4] = ["survey_area", "feature_poly", "trial_trench", "control_points"];

fn is_survey_gpkg(path: &Path) -> bool {
    strata_storage::survey_gpkg_read::read_survey_tables(path)
        .is_ok_and(|tables| tables.iter().any(|t| SURVEY_TABLES.contains(&t.table.as_str())))
}

#[derive(Debug, Default)]
pub(crate) struct PickerSlot(pub Option<Receiver<Picked>>);
impl Clone for PickerSlot {
    fn clone(&self) -> Self {
        Self(None)
    }
}

impl StrataAppState {
    pub(crate) fn request_align_file(&mut self) {
        if self.align.picker.0.is_some() {
            return;
        }
        if cfg!(test) {
            let (send, receive) = channel();
            drop(send.send(Ok(None)));
            self.align.picker.0 = Some(receive);
            return;
        }
        // Run rfd::FileDialog on the UI thread (Windows STA requirement; matches open_vector_layer).
        let Some(file) = rfd::FileDialog::new()
            .set_title("맞출 도면")
            .add_filter(
                "맞출 도면 (그림·CAD·벡터)",
                &["png", "jpg", "jpeg", "tif", "tiff", "dxf", "shp", "gpkg", "geojson"],
            )
            .add_filter("그림 도면", &["png", "jpg", "jpeg", "tif", "tiff"])
            .add_filter("CAD·벡터 도면", &["dxf", "shp", "gpkg", "geojson"])
            .pick_file()
        else {
            return;
        };
        self.handle_picked_align_path(file);
    }

    pub(crate) fn handle_picked_align_path(&mut self, file: PathBuf) {
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "dwg" => self.show_status_message(dxf::DWG_REFUSED),
            "dxf" => {
                let before: BTreeSet<String> = self
                    .left_layers
                    .entries
                    .iter()
                    .map(|e| e.layer_key.clone())
                    .collect();
                match self.add_user_dxf(&file, dxf::DxfCrsChoice::NoCoordinates) {
                    Ok(_) => {
                        let picked_row = self
                            .left_layers
                            .entries
                            .iter()
                            .find(|e| {
                                e.layer_key.starts_with(USER_PREFIX)
                                    && !e.layer_key.starts_with("user:buffer_")
                                    && !before.contains(&e.layer_key)
                            })
                            .or_else(|| {
                                self.left_layers.entries.iter().find(|e| {
                                    e.layer_key.starts_with(USER_PREFIX)
                                        && !e.layer_key.starts_with("user:buffer_")
                                })
                            })
                            .map(|e| (e.layer_key.clone(), e.label_ko.clone()));
                        if let Some((key, label)) = picked_row {
                            self.right_inspector.selected_layer_key = Some(label);
                            self.start_align_session(&key);
                        }
                    }
                    Err(Refused::NotYet(words)) => self.show_status_message(words),
                    Err(Refused::Unreadable) => self.show_status_message(format!(
                        "맞출 도면 파일을 열지 못했습니다. {}",
                        file.display()
                    )),
                }
            }
            "gpkg" if is_survey_gpkg(&file) => {
                self.show_status_message("조사 파일(.gpkg)은 맞출 도면으로 선택할 수 없습니다.");
            }
            "shp" | "gpkg" | "geojson" => {
                let before: BTreeSet<String> = self
                    .left_layers
                    .entries
                    .iter()
                    .map(|e| e.layer_key.clone())
                    .collect();
                self.open_vector_file(&file);
                let added_row = self
                    .left_layers
                    .entries
                    .iter()
                    .find(|e| {
                        e.layer_key.starts_with(USER_PREFIX)
                            && !e.layer_key.starts_with("user:buffer_")
                            && !before.contains(&e.layer_key)
                    })
                    .map(|e| (e.layer_key.clone(), e.label_ko.clone()));
                if let Some((key, label)) = added_row {
                    self.right_inspector.selected_layer_key = Some(label);
                    self.start_align_session(&key);
                }
            }
            _ => {
                // Probe raster metadata off the UI thread so large GeoTIFFs never stall rendering.
                let (send, receive) = channel();
                std::thread::spawn(move || {
                    let result = strata_engine::picture_info(&file)
                        .map(|info| Some((file, info)))
                        .map_err(|why| why.0);
                    drop(send.send(result));
                });
                self.align.picker.0 = Some(receive);
            }
        }
    }

    pub(crate) fn poll_align_picker(&mut self, ctx: &eframe::egui::Context) {
        let Some(receive) = self.align.picker.0.take() else { return };
        match receive.try_recv() {
            Err(TryRecvError::Empty) => {
                self.align.picker.0 = Some(receive);
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            Err(TryRecvError::Disconnected) | Ok(Ok(None)) => {}
            Ok(Err(why)) => self.show_status_message(format!("맞출 도면 파일을 열지 못했습니다. {why}")),
            Ok(Ok(Some((file, info)))) => {
                use crate::app_state::picture_layers::{looks_unreferenced, PictureLayer, PICTURE_PREFIX};
                let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let title = self.free_layer_title(&stem, PICTURE_PREFIX);
                let key = format!("{PICTURE_PREFIX}{title}");
                let geotiff = file
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "tif" | "tiff" | "gtiff"));
                let transform = info.transform.unwrap_or([0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
                let layer = PictureLayer::new(
                    key.clone(),
                    file,
                    &info,
                    transform,
                    info.epsg,
                    looks_unreferenced(&info),
                    geotiff && info.bands >= 3,
                );
                self.put_picture_row(layer, &title);
                self.right_inspector.selected_layer_key = Some(title);
                self.start_align_session(&key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn align_without_a_selected_picture_requests_explicit_file_selection() {
        let mut app = StrataAppState::new_startup();
        app.handle_ribbon_click("정합");
        assert!(app.align.picker.0.is_some(), "C++ file selection was replaced by a guide with no action");
        assert!(app.align.raster.is_none());
    }
    #[test]
    fn chosen_real_picture_is_added_and_opens_a_pixel_map_session() {
        let temp = tempfile::tempdir().expect("temporary picture");
        let file = temp.path().join("picked.png");
        image::save_buffer(&file, &[240; 32 * 16 * 3], 32, 16, image::ColorType::Rgb8).expect("actual file");
        let info = strata_engine::picture_info(&file).expect("actual metadata");
        let mut app = StrataAppState::new_startup();
        let (send, receive) = std::sync::mpsc::channel();
        app.align.picker.0 = Some(receive);
        send.send(Ok(Some((file.clone(), info)))).expect("recorded selection boundary");
        app.poll_align_picker(&eframe::egui::Context::default());
        assert!(app.align.raster.as_ref().is_some_and(|s| s.original.file == file), "actual selection did not enter the session");
        assert!(app.pictures.layers.iter().any(|p| p.file == file && p.align_pending));
        assert_eq!(app.right_inspector.selected_layer_key.as_deref(), Some("picked"));
        assert_eq!(app.alignable_layer_name().as_deref(), Some("picked"));
    }
    #[test]
    fn picked_dxf_enters_vector_align_and_survey_gpkg_is_rejected() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dxf = temp.path().join("cad_pick.dxf");
        std::fs::write(
            &dxf,
            "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n10\n10\n0\n20\n10\n0\nENDSEC\n0\nEOF\n",
        )
        .expect("dxf");
        let mut app = StrataAppState::new_startup();
        app.handle_picked_align_path(dxf);
        assert!(app.align.vector.is_some(), "picked DXF must enter vector align session");
        assert_eq!(app.alignable_layer_name().as_deref(), Some("cad_pick"));

        let survey = temp.path().join("survey.gpkg");
        strata_storage::gpkg::GpkgRepository::create_new_survey(&survey, strata_types::crs::WorkCrs::Epsg5187).expect("survey");
        let mut app2 = StrataAppState::new_startup();
        app2.handle_picked_align_path(survey);
        assert!(app2.survey_path.is_none(), "survey GPKG picked in align must not replace open survey");
        assert!(app2.align.vector.is_none() && app2.align.raster.is_none());
    }
}

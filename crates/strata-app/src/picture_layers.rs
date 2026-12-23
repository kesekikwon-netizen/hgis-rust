//! Pictures of the user on the map and Drawing Studio sheets — C++ `MainWindow::addRasterFromPath`
//! (`MainWindow.cpp:2884-2937`), `MainWindow::applyAlignMove` (`MainWindowAlign.cpp:653-664`), and
//! paper-scan ink display (`GeorefService.cpp:526-610`).

use std::path::{Path, PathBuf};

use strata_engine::{picture_info, PictureInfo};
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::left_layer_panel::LayerTreeEntry;
use read::PictureCache;

/// The beginning of a picture row's `layer_key`.
pub(crate) const PICTURE_PREFIX: &str = "picture:";
/// The longest side of what is read for one view (a texture of this size is some 64 MB).
const MOST_SIDE: usize = 4096;

/// The words of a picture without coordinates (MainWindow.cpp:2916-2917).
pub(crate) const UNREFERENCED: &str = "좌표 없는 그림입니다. 더보기 → 맞추기로 지적 위에 올리세요.";

#[cfg(test)]
pub(crate) use pixels::knock_out_paper;
#[cfg(test)]
pub(crate) use mesh::outer_minus_inner_strips;
pub(crate) use read::PictureCacheSet;

/// The part of the picture a view needs: `window` is `[col, row, cols, rows]` of the file, read at `size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) window: [usize; 4],
    pub(crate) size: [usize; 2],
}

/// A picture on the map.
pub(crate) struct PictureLayer {
    pub(crate) key: String,
    pub(crate) file: PathBuf,
    pub(crate) size: [usize; 2],
    /// Pixel → the picture's CRS, GDAL's order.
    pub(crate) transform: [f64; 6],
    /// The picture's CRS when known (retained across work-CRS switches so EPSG:5187<->5186 never shifts 200 km).
    pub(crate) source_epsg: Option<u32>,
    /// Without coordinates: it waits for 맞추기.
    pub(crate) align_pending: bool,
    /// Legacy flag kept for snapshot/align undo compatibility; styling uses unified `looks_like_paper_scan`.
    pub(crate) knock_out_white: bool,
    /// `QgsBrightnessContrastFilter` sample offset, −255..255, 0 is the file (`BasemapOps.cpp:2316-2329`).
    pub(crate) brightness: i32,
    /// How many times the shown picture was dropped or replaced (`KaDrawingStudio.cpp:1211` `invalidateCache`).
    pub(crate) cache_epoch: u32,
    cache: PictureCache,
}

impl PictureLayer {
    pub(crate) fn clear_picture_cache(&mut self) {
        self.cache.clear_for_reload();
        self.retry_read();
        self.cache_epoch = self.cache_epoch.saturating_add(1);
    }

    pub(crate) fn new(
        key: String,
        file: PathBuf,
        info: &PictureInfo,
        transform: [f64; 6],
        source_epsg: Option<u32>,
        align_pending: bool,
        knock_out_white: bool,
    ) -> Self {
        Self {
            key,
            file,
            size: [info.width, info.height],
            transform,
            source_epsg,
            align_pending,
            knock_out_white,
            brightness: 0,
            cache_epoch: 0,
            cache: PictureCache::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn shown(&self) -> Option<Wanted> {
        self.cache.slots[0].shown.as_ref().map(|(w, _, _)| *w)
    }

    #[cfg(test)]
    pub(crate) fn drawing_shown(&self) -> Option<Wanted> {
        self.cache.slots[1].shown.as_ref().map(|(w, _, _)| *w)
    }
}

/// The pictures of the open survey.
#[derive(Default)]
pub(crate) struct PictureLayers {
    pub(crate) layers: Vec<PictureLayer>,
    pub(super) immediate: bool,
}

impl PictureLayers {
    /// Swaps runtime GPU/worker caches with an isolated `SheetScene` (`ref_vector_print.rs` mirror).
    pub(crate) fn swap_caches(&mut self, set: &mut PictureCacheSet) {
        read::swap_picture_caches(self, set);
    }

    /// True when any visible picture key in `keys` currently has an in-flight or queued decode.
    pub(crate) fn is_shown_busy(&self, keys: &[&str]) -> bool {
        self.layers
            .iter()
            .any(|l| keys.contains(&l.key.as_str()) && l.cache.slots.iter().any(|s| s.reading.is_some() || s.pending_detail.is_some()))
    }
}

/// A copy of the app state knows which pictures there are; what is shown stays with the original.
impl Clone for PictureLayers {
    fn clone(&self) -> Self {
        let layers = self
            .layers
            .iter()
            .map(|l| PictureLayer {
                key: l.key.clone(),
                file: l.file.clone(),
                size: l.size,
                transform: l.transform,
                source_epsg: l.source_epsg,
                align_pending: l.align_pending,
                knock_out_white: l.knock_out_white,
                brightness: l.brightness,
                cache_epoch: 0,
                cache: PictureCache::default(),
            })
            .collect();
        Self { layers, immediate: false }
    }
}

impl std::fmt::Debug for PictureLayers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.layers.iter().map(|l| &l.key)).finish()
    }
}

/// Where a pixel lies: GDAL's transform.
pub(crate) fn place(t: &[f64; 6], col: f64, row: f64) -> [f64; 2] {
    [t[0] + col * t[1] + row * t[2], t[3] + col * t[4] + row * t[5]]
}

/// The pixel at a point, the transform turned round; none when the transform is flat.
pub(crate) fn pixel_at(t: &[f64; 6], xy: [f64; 2]) -> Option<[f64; 2]> {
    let det = t[1] * t[5] - t[2] * t[4];
    if det.abs() < 1e-18 {
        return None;
    }
    let (dx, dy) = (xy[0] - t[0], xy[1] - t[3]);
    Some([(t[5] * dx - t[2] * dy) / det, (t[1] * dy - t[4] * dx) / det])
}

/// C++ `GeorefService::looksUnreferencedRaster` (GeorefService.cpp:612-631): a picture that sits on its own pixel
/// plane (no transform, or one that keeps it within 0 … width, 0 … height) has no coordinates.
pub(crate) fn looks_unreferenced(info: &PictureInfo) -> bool {
    let (w, h) = (info.width as f64, info.height as f64);
    if info.width < 2 || info.height < 2 {
        return true;
    }
    let Some(t) = info.transform else { return true };
    let corners = [place(&t, 0.0, 0.0), place(&t, w, 0.0), place(&t, w, h), place(&t, 0.0, h)];
    let (min_x, max_x) = corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| (lo.min(c[0]), hi.max(c[0])));
    let (min_y, max_y) = corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| (lo.min(c[1]), hi.max(c[1])));
    if !(min_x.is_finite() && max_y.is_finite()) || max_x - min_x <= 0.0 || max_y - min_y <= 0.0 {
        return true;
    }
    if min_x > -2.0 && min_y > -2.0 && max_x < w + 2.0 && max_y < h + 2.0 {
        return true;
    }
    ((max_x - min_x) - w).abs() < 2.0 && ((max_y - min_y) - h).abs() < 2.0 && min_x < w + 10.0 && min_y < h + 10.0
}

/// C++ `MainWindow::applyAlignMove` (`MainWindowAlign.cpp:653-664`): non-`SurveyData` basemap,
/// WMS-cadastral, reference-tile, and reference rows sit below aligned pictures (pictures never jump above `SurveyData`).
fn is_underlay_row(entry: &LayerTreeEntry) -> bool {
    if entry.group == LegendGroup::SurveyData {
        return false;
    }
    matches!(entry.group, LegendGroup::ReferenceMap | LegendGroup::Basemap | LegendGroup::Cadastral)
        || entry.layer_key == "vworld_cadastral_wms"
        || crate::ref_tile_layers::ref_tile_layer(&entry.layer_key).is_some()
        || entry.label_ko.contains("위성")
        || entry.label_ko.contains("지적")
}

/// The layer of a picture file; with whether it has no coordinates. `None` when GDAL cannot open it.
pub(crate) fn picture_layer_of(path: &Path, key: String, _work_epsg: u32) -> Option<(PictureLayer, PictureInfo)> {
    let info = picture_info(path).ok()?;
    let unreferenced = looks_unreferenced(&info);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let geotiff = matches!(ext.as_str(), "tif" | "tiff" | "gtiff");
    // Without coordinates it sits on its pixel plane until 맞추기 (GDAL's own transform for such a file).
    let transform = info.transform.unwrap_or([0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    // Retain `info.epsg` even when it matches `work_epsg` so later 5187<->5186 switches reproject properly.
    let layer = PictureLayer::new(key, path.to_path_buf(), &info, transform, info.epsg, unreferenced, geotiff && info.bands >= 3);
    Some((layer, info))
}

impl StrataAppState {
    /// `addRasterFromPath` (MainWindow.cpp:2884-2937): places a picture above basemap/cadastral, unchecked
    /// while waiting for 맞추기; zooms the map to a GeoTIFF on the work map.
    pub(crate) fn add_raster_from_path(&mut self, path: &Path) -> Option<(String, String)> {
        let work_epsg = strata_types::crs::CrsCode::from(self.work_crs).epsg_number();
        let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let title = self.free_layer_title(&stem, PICTURE_PREFIX);
        let key = format!("{PICTURE_PREFIX}{title}");
        let (layer, info) = picture_layer_of(path, key.clone(), work_epsg)?;
        let geotiff = path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "tif" | "tiff" | "gtiff"));
        let (unreferenced, geotiff_box) = (layer.align_pending, geotiff.then(|| layer.work_box(work_epsg)).flatten());
        self.put_picture_row(layer, &title);
        if unreferenced {
            return Some((title, UNREFERENCED.to_owned()));
        }
        if let Some(found) = geotiff_box.filter(|b| self.sits_on_work_map(*b)) {
            self.home_map.set_view_extent(found);
        }
        let crs = info.epsg.map_or_else(|| self.work_crs.auth_id().to_string(), |epsg| format!("EPSG:{epsg}"));
        let words = format!("그림 추가: {title} · {crs} · 화면 {}", self.work_crs.auth_id());
        Some((title, words))
    }

    /// Re-stacks an existing picture row above basemap/cadastral (`MainWindowAlign.cpp:653-664`).
    pub(crate) fn restack_picture_row(&mut self, key: &str) {
        let Some(idx) = self.left_layers.entries.iter().position(|e| e.layer_key == key) else { return };
        let row = self.left_layers.entries.remove(idx);
        let at = self.left_layers.entries.iter().position(is_underlay_row).unwrap_or(self.left_layers.entries.len());
        self.left_layers.entries.insert(at, row);
    }

    /// Places or re-stacks the picture row above basemap/cadastral (`MainWindowAlign.cpp:653-664`),
    /// checked unless the picture waits for 맞추기.
    pub(crate) fn put_picture_row(&mut self, layer: PictureLayer, title: &str) {
        let (key, waiting) = (layer.key.clone(), layer.align_pending);
        self.pictures.layers.retain(|l| l.key != key);
        self.pictures.layers.push(layer);
        let kept = self.left_layers.entries.iter().position(|e| e.layer_key == key).map(|i| self.left_layers.entries.remove(i));
        let (opacity, brightness) = kept.map_or((1.0, 0.0), |old| (old.opacity, old.brightness));
        let at = self.left_layers.entries.iter().position(is_underlay_row).unwrap_or(self.left_layers.entries.len());
        self.left_layers.entries.insert(
            at,
            LayerTreeEntry {
                layer_key: key,
                label_ko: title.to_owned(),
                group: LegendGroup::ReferenceMap,
                visible: !waiting,
                opacity,
                brightness,
                read_only: true,
                snap_enabled: false,
                feature_count: 0,
            },
        );
        self.home_map.real_survey.layer_visible.insert(title.to_owned(), !waiting);
        self.is_dirty = true;
    }

    /// Rows of an earlier survey do not belong to the next one.
    pub(crate) fn remove_picture_layers(&mut self) {
        self.pictures.layers.clear();
        self.left_layers.entries.retain(|e| !e.layer_key.starts_with(PICTURE_PREFIX));
    }
}

#[cfg(test)]
#[path = "picture_layers_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "picture_layers_tests_b.rs"]
mod tests_b;

#[cfg(test)]
#[path = "picture_layers_c05_tests.rs"]
mod c05_tests;

#[path = "picture_layers_mesh.rs"]
mod mesh;

#[path = "picture_layers_paint.rs"]
mod paint;

#[path = "picture_layers_read.rs"]
mod read;

#[path = "picture_layers_pixels.rs"]
pub(crate) mod pixels;

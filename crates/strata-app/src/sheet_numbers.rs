//! The numbers of the heritage sites on a sheet (`target/cpp-ref/src/core/HeritageLayoutNumbers.cpp`): the
//! rows of the 「유산」 button that are checked in the legend are numbered for the map of the sheet, and the
//! sheet draws a badge on every numbered site. The rule is `strata_refmap::heritage_numbers`.

use std::path::PathBuf;
use std::sync::Arc;

use strata_layout::badge_rings::{BadgePlacer, Paper, Rings, ToPaper};
use strata_layout::sheet_heritage::{ink_for_badge_rgb, layout_badge_circle_size_mm};
use strata_refmap::heritage_numbers::Site;
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::heritage_run::KEY_PREFIX;

#[path = "sheet_numbers_async.rs"]
mod async_worker;
#[path = "sheet_numbers_debounce.rs"]
mod debounce;

pub(crate) use debounce::BadgePlaceMode;

#[cfg(test)]
#[path = "sheet_numbers_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sheet_numbers_async_tests.rs"]
mod async_tests;

/// The height of the number in a badge, in millimetres of paper (`:1064-1083`: Malgun Gothic Bold 1.82 mm).
const LETTER_MM: f32 = 1.82;
/// The paper left between two badges (`kNumberGapMm`).
const NUMBER_GAP_MM: f64 = 0.3;
/// Names take the place of numbers at this scale and larger (`kNamesMaxScale`).
const NAMES_MAX_SCALE: f64 = 5000.0;
/// A site's name on the sheet: black letters of 2.2 mm with a white edge, no box (`kNameSizeMm`,
/// `kNameHaloMm`, `:112-115`). The edge is a stroke of 0.5 mm along the letters: half of it lies outside.
pub(crate) const NAME_MM: f32 = 2.2;
pub(crate) const NAME_HALO_MM: f32 = 0.5;

/// A numbered site of the sheet.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Badge {
    /// The legend row of its layer.
    pub(crate) layer_key: String,
    /// The name of its kind (「지정유산」 …).
    pub(crate) kind: &'static str,
    pub(crate) name: String,
    pub(crate) number: u32,
    pub(crate) colour: [u8; 3],
    /// The point of the site the number belongs to, in the work CRS.
    pub(crate) at: [f64; 2],
    /// Where the badge stands: on that point, or the free place it was moved to (`place_badges`).
    pub(crate) placed: [f64; 2],
    /// The ground of the site on the sheet: a badge that must move looks for a free place on it first.
    pub(crate) ground: Vec<Rings>,
}

/// The paper of a sheet for the placing of its badges: how map coordinates become millimetres of paper,
/// the visible map frame and the legend cards over it (millimetres), and the scale of the sheet.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SheetPaper {
    pub(crate) to_paper: ToPaper,
    pub(crate) frame: [f64; 4],
    pub(crate) blocks: Vec<[f64; 4]>,
    pub(crate) scale: f64,
    /// With names in place of numbers: how wide the letters of each site's name are, in millimetres.
    pub(crate) names: Option<Vec<f64>>,
}

/// Whether names stand in place of the numbers: the sheet asks for them and its scale is 1:5,000 or
/// larger; a shown 1:5,000 may be 5000.3 in the map (`HeritageLayoutNumbers.h:66`, `.cpp:630-632`).
pub(crate) fn names_shown(scale: f64, wanted: bool) -> bool {
    wanted && scale > 0.0 && scale < NAMES_MAX_SCALE + 0.5
}

/// The paper a name takes, in millimetres, from the width of its letters: the letters and their white edge
/// (`nameBoxMm`, `:117-123`).
pub(crate) fn name_box_mm(letters_mm: f64) -> [f64; 2] {
    [letters_mm + f64::from(NAME_HALO_MM), f64::from(NAME_MM) * 1.15 + f64::from(NAME_HALO_MM)]
}

/// The kinds that have a site on the sheet, each once in the order of the sites, with their colours: with
/// names on the map the legend lists the kinds and no site (`:1207, 1281-1293`). The C++ makes a row for
/// every layer, so two layers of one kind repeat the row; here a kind is listed once, as the check says
/// (「범례에는 유적 종류만 남깁니다」, `KaDrawingStudio.cpp:975-989`).
pub(crate) fn legend_kinds(badges: &[Badge]) -> Vec<(&'static str, [u8; 3])> {
    let mut kinds: Vec<(&'static str, [u8; 3])> = Vec::new();
    for badge in badges {
        if !kinds.iter().any(|(kind, _)| *kind == badge.kind) {
            kinds.push((badge.kind, badge.colour));
        }
    }
    kinds
}

/// How many rows the sites take in the legend: one for each site, or with names one for each kind. The
/// legend and the placing of the badges both count by this (the badges keep off the legend's card).
#[cfg(test)]
pub(crate) fn legend_site_rows(badges: &[Badge], names: bool) -> usize {
    if names {
        legend_kinds(badges).len()
    } else {
        badges.len()
    }
}

/// Moves the badges, or the names in their place, that would cover each other, lie off the map frame or
/// under a legend card (`HeritageLayoutNumbers.cpp:968-995`).
pub(crate) fn place_badges(badges: &mut [Badge], paper: &SheetPaper) {
    let scale = if paper.scale > 0.0 { paper.scale } else { 5000.0 };
    let (origins, grounds): (Vec<[f64; 2]>, Vec<Vec<Rings>>) = badges.iter().map(|badge| (badge.at, badge.ground.clone())).unzip();
    let allowed = Paper { frame: paper.frame, blocks: paper.blocks.clone() };
    let placed = if let Some(letters) = paper.names.as_ref().filter(|letters| letters.len() == badges.len()) {
        // Every name keeps off every other by its own box and the gap; names step by their height (`:972-981`).
        let boxes: Vec<[f64; 2]> = letters.iter().map(|wide| name_box_mm(*wide).map(|side| side + NUMBER_GAP_MM)).collect();
        let step = (name_box_mm(0.0)[1] + NUMBER_GAP_MM) / 1000.0 * scale;
        BadgePlacer::new(paper.to_paper, Some(allowed), step).place_all_boxes(&origins, &boxes, &grounds)
    } else {
        let diameters: Vec<f64> = badges.iter().map(|badge| layout_badge_circle_size_mm(badge.number as usize)).collect();
        // Badge centres stay the sheet's widest badge and a gap apart on paper (`:186-192, 983-990`).
        let step = (diameters.iter().copied().fold(0.0, f64::max) + NUMBER_GAP_MM) / 1000.0 * scale;
        BadgePlacer::new(paper.to_paper, Some(allowed), step).place_all(&origins, &diameters, &grounds)
    };
    for (badge, at) in badges.iter_mut().zip(placed) {
        badge.placed = at;
    }
}

/// How a badge is drawn, in points of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BadgeLook {
    pub(crate) diameter: f32,
    pub(crate) ink: [u8; 3],
    /// The height of the number.
    pub(crate) letter: f32,
}

/// The look of the badge of a number on a sheet shown at `px_per_mm` points for a millimetre of paper: a
/// circle in the colour of the kind, the number black on a light colour and white on a dark one
/// (`circleSize`, `inkFor`, `:103-110`).
pub(crate) fn badge_look(number: u32, colour: [u8; 3], px_per_mm: f32) -> BadgeLook {
    // A diameter of a few millimetres loses nothing as f32.
    #[allow(clippy::cast_possible_truncation)]
    let diameter_mm = layout_badge_circle_size_mm(number as usize) as f32;
    BadgeLook { diameter: diameter_mm * px_per_mm, ink: ink_for_badge_rgb(colour), letter: LETTER_MM * px_per_mm }
}

/// The sites of a layer's copy: read once, kept while the row draws that file.
pub(super) type Sites = Arc<Vec<Site>>;
pub(super) type SharedBadges = Arc<[Badge]>;
pub(super) type ReadSiteEntry = (PathBuf, u32, Sites);
pub(super) type PlacedCache = (SharedBadges, SheetPaper, SharedBadges);

/// What the numbers were asked for: the checked rows with their files in the order of the legend, the map
/// frame of the sheet, the raw survey-area `(srs_id, wkt_geom)` records (reprojected off-thread), and the work CRS.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Asked {
    pub(super) rows: Vec<(String, PathBuf)>,
    pub(super) sheet_box: [f64; 4],
    pub(super) survey: Vec<(i32, String)>,
    pub(super) work_epsg: u32,
}

/// Converts raw survey-area `(srs_id, wkt)` records into work-CRS WKT polygons off the UI thread.
/// Returns `Ok(Vec::new())` when no survey area exists, and `Err(())` when a survey area has an
/// unknown/invalid CRS so callers fail closed rather than falling back to the whole sheet.
pub(super) fn survey_wkts_in_work_crs(raw: &[(i32, String)], work_epsg: u32) -> Result<Vec<String>, ()> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    use strata_engine::Transformer;
    use strata_storage::{gpkg_wkt::wkt_to_parts, wkb_codec::WkbGeometry};
    let mut out = Vec::with_capacity(raw.len());
    for (srs_id, wkt) in raw {
        let source = u32::try_from(*srs_id).ok().filter(|s| *s > 0).ok_or(())?;
        let carry = if source == work_epsg { None } else { Some(Transformer::new(source, work_epsg).map_err(|_| ())?) };
        for part in wkt_to_parts(wkt).unwrap_or_default() {
            let WkbGeometry::Polygon(rings) = part else { continue };
            let rings = match &carry {
                None => rings,
                Some(tr) => rings.iter().map(|r| tr.transform_all(r)).collect::<Result<Vec<_>, _>>().map_err(|_| ())?,
            };
            let ring_s = |r: &Vec<[f64; 2]>| format!("({})", r.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(", "));
            out.push(format!("POLYGON ({})", rings.iter().map(ring_s).collect::<Vec<_>>().join(", ")));
        }
    }
    if out.is_empty() { return Err(()); }
    Ok(out)
}

/// What the sheet remembers between frames.
pub(crate) struct SheetNumbers {
    /// The sites of the copies read so far, with the CRS of their shapes.
    read: Vec<ReadSiteEntry>,
    last: Option<(Asked, SharedBadges)>,
    /// The badges as they were numbered, the paper they were placed on, and where they stand.
    placed: Option<PlacedCache>,
    pending_badges: Option<async_worker::PendingBadges>,
    queued_badges: Option<async_worker::QueuedBadges>,
    pending_placed: Option<async_worker::PendingPlaced>,
    queued_placed: Option<async_worker::QueuedPlaced>,
    placed_debounce: Option<debounce::PlacedDebounce>,
    clock: Arc<dyn Fn() -> std::time::Instant + Send + Sync>,
    #[cfg(test)]
    badges_spawns: usize,
    #[cfg(test)]
    placed_spawns: usize,
    #[cfg(test)]
    worker_gate: Option<async_worker::TestGate>,
}

/// The name the switch 「번호」 of a legend row is kept under, beside the row's other switches.
fn numbers_switch(row_name: &str) -> String {
    format!("{row_name} · 번호")
}

impl StrataAppState {
    /// Whether the legend shows the switch 「번호」 for this row: a heritage row, while the sheet is shown.
    pub(crate) fn is_sheet_numbers_row(&self, layer_key: &str) -> bool {
        self.active_tab == crate::app_state::MainTab::Drawing && layer_key.starts_with(KEY_PREFIX)
    }

    /// Whether the sites of this heritage row are numbered on the sheet.
    pub(crate) fn sheet_numbers_on(&self, row_name: &str) -> bool {
        self.home_map.real_survey.is_label_visible(&numbers_switch(row_name))
    }

    /// The switch 「번호」 of a heritage row on the sheet (`ka_hgis/layout_numbers_visible`,
    /// `LayerLabelControls.cpp:98-102, 155-161`).
    pub(crate) fn toggle_sheet_numbers(&mut self, row_name: &str) {
        self.home_map.real_survey.toggle_label_visible(&numbers_switch(row_name));
    }

    pub(super) fn build_sheet_badges_asked(&self, sheet_box: [f64; 4]) -> Option<Asked> {
        let visible = &self.home_map.real_survey;
        let rows: Vec<(String, PathBuf)> = self
            .left_layers
            .entries
            .iter()
            .filter(|entry| entry.layer_key.starts_with(KEY_PREFIX) && entry.visible && visible.is_layer_visible(&entry.label_ko) && visible.is_label_visible(&numbers_switch(&entry.label_ko)))
            .filter_map(|entry| Some((entry.layer_key.clone(), self.ref_vectors.file_of(&entry.layer_key)?.to_path_buf())))
            .collect();
        if rows.is_empty() {
            return None;
        }
        let survey: Vec<(i32, String)> = self
            .survey_tables
            .iter()
            .filter(|t| crate::survey_area_setup::is_survey_area_key(&t.table))
            .flat_map(|t| t.layer.features.iter().map(move |f| (t.srs_id, f.wkt_geom.clone())))
            .collect();
        Some(Asked { rows, sheet_box, survey, work_epsg: CrsCode::from(self.work_crs).epsg_number() })
    }

    /// Synchronous badge calculation (for tests); shares cached `Arc<[Badge]>`.
    #[cfg(test)]
    pub(crate) fn sheet_heritage_badges(&mut self, sheet_box: [f64; 4]) -> SharedBadges {
        let Some(asked) = self.build_sheet_badges_asked(sheet_box) else {
            self.sheet_numbers.last = None;
            return Arc::from([]);
        };
        if let Some((known, badges)) = &self.sheet_numbers.last {
            if *known == asked {
                return Arc::clone(badges);
            }
        }
        self.sheet_numbers.read.retain(|(file, ..)| asked.rows.iter().any(|(_, used)| used == file));
        let (newly_read, badges) = async_worker::compute_badges(&asked, &self.sheet_numbers.read);
        for (file, epsg, sites) in newly_read {
            if !self.sheet_numbers.read.iter().any(|(known, ..)| *known == file) {
                self.sheet_numbers.read.push((file, epsg, sites));
            }
        }
        self.sheet_numbers.last = Some((asked, Arc::clone(&badges)));
        badges
    }

    /// Synchronous badge placement; shares cached `Arc<[Badge]>`.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn sheet_heritage_badges_placed(&mut self, sheet_box: [f64; 4], paper: SheetPaper) -> Arc<[Badge]> {
        let numbered = self.sheet_heritage_badges(sheet_box);
        if let Some((known, on, placed)) = &self.sheet_numbers.placed {
            if (Arc::ptr_eq(known, &numbered) || *known == numbered) && *on == paper {
                return Arc::clone(placed);
            }
        }
        let mut placed_vec = numbered.to_vec();
        place_badges(&mut placed_vec, &paper);
        let placed: Arc<[Badge]> = Arc::from(placed_vec);
        self.sheet_numbers.placed = Some((numbered, paper, Arc::clone(&placed)));
        placed
    }
}

//! Reference maps a ribbon button fetches for the area around the drawn survey area (지질; 토양 and 수계
//! follow): what each button is, the area it asks for, and the maps already kept in the survey folder.
//!
//! C++: `MainWindow::downloadGeologyMap` and `startReferenceDownload`
//! (`target/cpp-ref/src/app/MainWindowOverlay.cpp:405-472`, `:529-640`). There the area is the map view;
//! here it is the survey area grown by the button's radius (owner 2026-11-15, docs/RUST_PLAN.md 2.9).

use std::path::{Path, PathBuf};

use strata_engine::{PolygonRings, Scope, Transformer};
use strata_refmap::{geology_prepare, river_prepare, soil_prepare};
use strata_refmap::transfer::{Download, Prepared, Stopped};
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::ref_vector::data::{LabelLook, Look, PolygonFill};
use crate::survey_area_setup::is_survey_area_key;

#[path = "dem_landform_run.rs"]
pub(crate) mod dem_landform;
#[path = "ref_map_run.rs"]
pub(crate) mod run;
#[path = "ref_map_soil_topics.rs"]
pub(crate) mod soil_topics;
pub(crate) use soil_topics::{
    dem_landform_spec, is_categorized_ref_key, ref_map_kind_by_key, DEM_LANDFORM_KEY, DEM_LANDFORM_TITLE,
};
#[cfg(test)]
#[path = "ref_map_tests.rs"]
pub(crate) mod tests;
#[cfg(test)]
#[path = "ref_map_tests_b.rs"]
mod tests_b;
#[cfg(test)]
#[path = "ref_map_tests_c.rs"]
mod tests_c;
#[cfg(test)]
#[path = "ref_map_tests_river.rs"]
mod tests_river;
#[cfg(test)]
#[path = "ref_map_tests_soil.rs"]
mod tests_soil;
#[cfg(test)]
#[path = "ref_map_tests_soil_b.rs"]
mod tests_soil_b;

type Fetch = fn(&Scope, &Path, Download<'_>, &dyn Fn() -> bool) -> Result<Prepared, Stopped>;
type FetchWithKey = fn(&Scope, &Path, &str, Download<'_>, &dyn Fn() -> bool) -> Result<Prepared, Stopped>;

/// The function of strata-refmap that fetches and stores one kind of map.
pub(crate) enum Prepare {
    /// A public service: no key, no account.
    Open(Fetch),
    /// A service that asks for the user's VWorld key (the third argument).
    VworldKey(FetchWithKey),
}

/// One kind of reference map and its button.
pub(crate) struct RefMapKind {
    /// `layer_key` of its legend row.
    pub(crate) key: &'static str,
    /// Legend title, as in the C++ (`GeologyMapService.cpp:59`).
    pub(crate) title: &'static str,
    /// Its name in the bottom gauge.
    pub(crate) job_title: &'static str,
    pub(crate) file_name: &'static str,
    pub(crate) table: &'static str,
    /// The CRS the map is stored in.
    pub(crate) stored_epsg: u32,
    /// How far around the survey area the map reaches, metres.
    pub(crate) radius_m: f64,
    pub(crate) look: Look,
    pub(crate) label: Option<LabelLook>,
    pub(crate) prepare: Prepare,
    /// `MainWindowDownloads.cpp:93-103`.
    pub(crate) needs_survey: &'static str,
    pub(crate) needs_area: &'static str,
    pub(crate) offline: &'static str,
    /// Gauge line while the map is fetched (`MainWindowDownloads.cpp:24`).
    pub(crate) fetching: &'static str,
    /// `MainWindowOverlay.cpp:672`.
    pub(crate) added: &'static str,
    /// A map kept from an earlier fetch for the same area was put on the map without asking the service.
    pub(crate) kept: &'static str,
    /// `MainWindowOverlay.cpp:635`.
    pub(crate) cancelled: &'static str,
}

/// 지질 — the KIGAM 1:50,000 geology, 10 km around the survey area.
pub(crate) const GEOLOGY: RefMapKind = RefMapKind {
    key: "ref_geology",
    title: "지질도(KIGAM 1:5만)",
    job_title: "지질도",
    file_name: geology_prepare::FILE_NAME,
    table: geology_prepare::TABLE,
    stored_epsg: geology_prepare::STORED_EPSG,
    radius_m: 10_000.0,
    // Fill opacity 220, outline (80, 80, 80, 130) 0.12 mm (`eraFillSymbol`, GeologyMapService.cpp:98-108);
    // grey for a unit without a colour (the 「기타」 category, :382-458).
    look: Look::Polygons { stroke: [80, 80, 80, 130], width_mm: 0.12, fill: PolygonFill::Column { name: geology_prepare::COLOUR_COLUMN, alpha: 220, missing: [200, 200, 200] } },
    // The symbol of every unit over it (GeologyMapService.cpp:426-455).
    label: Some(LabelLook { column: "기호", size_pt: 8.0, ink: [40, 40, 40], halo_mm: 0.6, halo: [255, 255, 255, 220], bold: false, closest_scale: None, inside_only: false }),
    prepare: Prepare::Open(geology_prepare::prepare),
    needs_survey: "먼저 「새 조사」를 만들거나 조사를 여세요. 받은 자료는 조사 폴더에 저장해 다음에도 인터넷 없이 열 수 있게 합니다.",
    needs_area: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 10km 안의 지질도를 받습니다.",
    offline: "인터넷 접속이 꺼져 있어 지질도 서버에 연결할 수 없습니다.",
    fetching: "지질도 자료를 내려받는 중입니다. 지도 작업을 계속할 수 있습니다.",
    added: "지질도를 추가했습니다. 조사 저장으로 지도 구성을 보관하세요.",
    kept: "보관해 둔 지질도를 올렸습니다. 다시 누르면 숨깁니다.",
    cancelled: "지질도 내려받기를 취소했습니다. 기존 지도는 유지됩니다.",
};

/// 토양 — the NAAS (흙토람) soil terrain map, 10 km around the survey area.
pub(crate) const SOIL: RefMapKind = RefMapKind {
    key: "ref_soil",
    title: "토양도(흙토람)",
    job_title: "토양도",
    file_name: soil_prepare::FILE_NAME,
    table: soil_prepare::TABLE,
    stored_epsg: soil_prepare::STORED_EPSG,
    radius_m: 10_000.0,
    // Fill opacity 175, outline (40, 44, 52, 180) 0.28 mm (`terrainFillSymbol`, SoilMapService.cpp:68-78);
    // grey for a unit without a colour (the 「미분류」 category, :162).
    look: Look::Polygons { stroke: [40, 44, 52, 180], width_mm: 0.28, fill: PolygonFill::Column { name: soil_prepare::COLOUR_COLUMN, alpha: 175, missing: [200, 200, 200] } },
    // The short name of the terrain class where it fits into its unit, at 1:40 000 or closer
    // (`applyTerrainLabels`, SoilMapService.cpp:200-236).
    label: Some(LabelLook { column: soil_prepare::LABEL_COLUMN, size_pt: 8.0, ink: [28, 32, 38], halo_mm: 0.7, halo: [255, 255, 255, 235], bold: true, closest_scale: Some(40_000.0), inside_only: true }),
    prepare: Prepare::Open(soil_prepare::prepare),
    needs_survey: GEOLOGY.needs_survey,
    needs_area: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 10km 안의 토양도를 받습니다.",
    offline: "인터넷 접속이 꺼져 있어 토양도 서버에 연결할 수 없습니다.",
    fetching: "토양도 자료를 내려받는 중입니다. 지도 작업을 계속할 수 있습니다.",
    added: "토양도를 추가했습니다. 조사 저장으로 지도 구성을 보관하세요.",
    kept: "보관해 둔 토양도를 올렸습니다. 다시 누르면 숨깁니다.",
    cancelled: "토양도 내려받기를 취소했습니다. 기존 지도는 유지됩니다.",
};

/// 수계 — the river network of VWorld (national and local rivers), 10 km around the survey area.
pub(crate) const RIVER: RefMapKind = RefMapKind {
    key: "ref_river",
    title: "수계도(하천망)",
    job_title: "수계도",
    file_name: river_prepare::FILE_NAME,
    table: river_prepare::TABLE,
    stored_epsg: river_prepare::STORED_EPSG,
    radius_m: 10_000.0,
    // Fill opacity 230, outline the fill made darker, opaque, 0.32 mm (`waterFillSymbol`,
    // RiverMapService.cpp:67-80); the light blue of 「기타 수계」 for a river without a colour (:218).
    look: Look::Polygons { stroke: [80, 131, 157, 255], width_mm: 0.32, fill: PolygonFill::Columns { fill: river_prepare::COLOUR_COLUMN, line: river_prepare::LINE_COLUMN, alpha: 230, missing: [120, 196, 236] } },
    // The river's name in blue with a white edge (RiverMapService.cpp:224-252).
    label: Some(LabelLook { column: river_prepare::NAME_COLUMN, size_pt: 8.0, ink: [0, 72, 186], halo_mm: 0.7, halo: [255, 255, 255, 225], bold: true, closest_scale: None, inside_only: false }),
    prepare: Prepare::VworldKey(river_prepare::prepare),
    needs_survey: GEOLOGY.needs_survey,
    needs_area: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 10km 안의 수계도를 받습니다.",
    offline: "인터넷 접속이 꺼져 있어 수계도 서버에 연결할 수 없습니다.",
    fetching: "수계도 자료를 내려받는 중입니다. 지도 작업을 계속할 수 있습니다.",
    added: "수계도를 추가했습니다. 조사 저장으로 지도 구성을 보관하세요.",
    kept: "보관해 둔 수계도를 올렸습니다. 다시 누르면 숨깁니다.",
    cancelled: "수계도 내려받기를 취소했습니다. 기존 지도는 유지됩니다.",
};

/// `MainWindowOverlay.cpp:565-567`: a map that needs the user's VWorld key, and none is stored.
pub(crate) const NO_VWORLD_KEY: &str = "VWorld 인증키가 없습니다. 배경지도 설정에서 키를 먼저 등록하세요.";
/// `SurveyScopeClip.cpp:57`.
pub(crate) const AREA_CRS_UNKNOWN: &str = "조사구역 좌표계를 확인하지 못했습니다.";
/// The survey-area shapes cannot be joined or grown (the C++ then cuts nothing, `SurveyScopeClip.cpp:22`;
/// here the area decides what is fetched, so the press says why nothing starts).
pub(crate) const AREA_UNREADABLE: &str = "조사구역 도형을 확인하지 못했습니다.";
/// `MainWindowOverlay.cpp:607`.
pub(crate) const BUSY: &str = "지도 자료를 내려받고 있습니다. 완료를 기다리거나 취소하세요.";
/// Beside a kept map: the area it was fetched for, and whether it is whole.
pub(super) const SCOPE_NOTE: &str = "ka-hgis-scope.json";

fn polygon_wkt(rings: &[Vec<[f64; 2]>]) -> String {
    let ring = |r: &Vec<[f64; 2]>| format!("({})", r.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(", "));
    format!("POLYGON ({})", rings.iter().map(ring).collect::<Vec<_>>().join(", "))
}

/// The drawn survey areas grown by `radius`, in the work CRS. `Ok(None)`: no survey area is drawn.
pub(crate) fn survey_scope(app: &StrataAppState, radius: f64) -> Result<Option<Scope>, String> {
    // What the engine says about a shape it cannot join or grow is not for the status line.
    Scope::around(&survey_area_wkts(app)?, radius).map_err(|_| AREA_UNREADABLE.to_owned())
}

/// The drawn survey areas as WKT polygons of the work CRS.
pub(crate) fn survey_area_wkts(app: &StrataAppState) -> Result<Vec<String>, String> {
    Ok(survey_area_rings(app)?.iter().map(|rings| polygon_wkt(rings)).collect())
}

/// The shapes of the drawn survey areas in the work CRS: every survey-area shape is carried into the work
/// CRS first, as `SurveyScopeClip::surveyUnion` does (`SurveyScopeClip.cpp:40-70`).
pub(crate) fn survey_area_rings(app: &StrataAppState) -> Result<Vec<PolygonRings>, String> {
    let work_epsg = CrsCode::from(app.work_crs).epsg_number();
    let mut shapes = Vec::new();
    for table in app.survey_tables.iter().filter(|t| is_survey_area_key(&t.table)) {
        let source = u32::try_from(table.srs_id).ok().filter(|s| *s > 0).ok_or_else(|| AREA_CRS_UNKNOWN.to_owned())?;
        let carry = Transformer::new(source, work_epsg).map_err(|_| AREA_CRS_UNKNOWN.to_owned())?;
        for feature in &table.layer.features {
            for part in wkt_to_parts(&feature.wkt_geom).unwrap_or_default() {
                let WkbGeometry::Polygon(rings) = part else {
                    continue;
                };
                let rings = if source == work_epsg { rings } else { rings.iter().map(|r| carry.transform_all(r)).collect::<Result<Vec<_>, _>>().map_err(|_| AREA_CRS_UNKNOWN.to_owned())? };
                shapes.push(rings);
            }
        }
    }
    Ok(shapes)
}

/// What is written beside a stored map: the radius and the shape (stored CRS) of the scope it was fetched
/// and cut for, and whether the map is whole (stored without a warning such as missing official colours).
#[cfg(test)]
pub(crate) fn scope_note(radius: f64, scope: &[PolygonRings], complete: bool) -> String {
    serde_json::json!({"radius_m": radius, "complete": complete, "scope": scope}).to_string()
}

/// Whether the shape in a note is this scope: the same polygons, rings and points, each within a metre.
pub(super) fn same_scope(noted: &serde_json::Value, scope: &[PolygonRings]) -> bool {
    let Ok(noted) = serde_json::from_value::<Vec<PolygonRings>>(noted.clone()) else {
        return false;
    };
    let same_ring = |a: &Vec<[f64; 2]>, b: &Vec<[f64; 2]>| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (p[0] - q[0]).abs() < 1.0 && (p[1] - q[1]).abs() < 1.0);
    noted.len() == scope.len() && noted.iter().zip(scope).all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(ring, other)| same_ring(ring, other)))
}

/// The newest map of this kind in the survey folder that is whole, opens, and was fetched for this very
/// area: the same radius and the same shape of the scope. The box of the scope would not say that (a
/// survey area added between two others leaves it as it is). A map without such a note is not it: one
/// fetched for another area, one stored with a warning (it is fetched again), one the C++ app stored (its
/// area is not known and it has no colour column).
pub(crate) fn kept_map(survey_folder: &Path, kind: &RefMapKind, scope: &[PolygonRings]) -> Option<PathBuf> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(survey_folder).ok()?.flatten() {
        let folder = entry.path();
        let is_ours = folder.is_dir() && folder.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ka-hgis-reference-"));
        let file = folder.join(kind.file_name);
        if !is_ours || !file.is_file() {
            continue;
        }
        let Some(note) = std::fs::read(folder.join(SCOPE_NOTE)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else {
            continue;
        };
        let same_radius = note["radius_m"].as_f64().is_some_and(|r| (r - kind.radius_m).abs() < 1e-6);
        let whole = note["complete"].as_bool() == Some(true);
        let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if let (true, true, true, Some(written)) = (same_radius, whole, same_scope(&note["scope"], scope), written) {
            if newest.as_ref().is_none_or(|(known, _)| written > *known) && strata_engine::table_facts(&file, kind.table).is_ok() {
                newest = Some((written, file));
            }
        }
    }
    newest.map(|(_, file)| file)
}

impl crate::app_state::StrataAppState {
    /// ReferenceStatus 「받기」 entrypoint: never toggles an existing layer OFF.
    /// If the legend row already exists with a local file on disk, ensures it is visible;
    /// otherwise proceeds to the real fetch / AccountSettings redirect path.
    pub(crate) fn request_reference_map_download(&mut self, kind: &'static RefMapKind) {
        self.active_tab = crate::app_state::MainTab::Map;
        if let Some(entry) = self.left_layers.entries.iter_mut().find(|e| e.layer_key == kind.key) {
            if self.ref_vectors.spec_of(kind.key).is_some_and(|s| s.file.is_file()) {
                entry.visible = true;
                let name = entry.label_ko.clone();
                self.home_map.real_survey.layer_visible.insert(name, true);
                self.show_status_message(kind.kept);
                return;
            }
        }
        self.start_reference_map_fetch(kind);
    }
}

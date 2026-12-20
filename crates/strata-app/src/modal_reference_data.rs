//! Real filesystem-backed rows for `ReferenceStatus` (`KaReferenceStatusDialog.cpp`,
//! `ReferenceInventory.cpp:20-188`). Zero invented dates, sizes, extents, or city names.

use std::path::{Path, PathBuf};

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;

#[path = "modal_reference_fs.rs"]
mod fs_meta;
use fs_meta::{dataset_bytes, extent_label, find_file_in_dir, first_existing_file, format_bytes, format_mtime, ring_extent};

/// Real availability state (`ReferenceInventory.h` / `ReferenceInventory.cpp:159-185`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReferenceAvailability {
    Offline,
    Online,
    Missing,
}

/// Download action triggered by the 「받기」 button on a `ReferenceStatus` row.
#[derive(Clone, Copy)]
pub(crate) enum ReferenceDownloadAction {
    Modal(ActiveModalDialog),
    RefMap(&'static crate::ref_vector::map::RefMapKind),
}

impl std::fmt::Debug for ReferenceDownloadAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Modal(m) => f.debug_tuple("Modal").field(m).finish(),
            Self::RefMap(k) => f.debug_tuple("RefMap").field(&k.key).finish(),
        }
    }
}

impl PartialEq for ReferenceDownloadAction {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Modal(a), Self::Modal(b)) => a == b,
            (Self::RefMap(a), Self::RefMap(b)) => a.key == b.key,
            _ => false,
        }
    }
}

impl Eq for ReferenceDownloadAction {}

#[derive(Debug, Clone)]
pub(crate) struct ReferenceStatusEntry {
    pub(crate) name: String,
    pub(crate) kind: &'static str,
    pub(crate) extent_text: String,
    pub(crate) received_text: String,
    pub(crate) size_text: String,
    pub(crate) offline_text: String,
    pub(crate) availability: ReferenceAvailability,
    pub(crate) download_action: ReferenceDownloadAction,
    pub(crate) config_modal: ActiveModalDialog,
}

impl ReferenceStatusEntry {
    #[must_use]
    pub(crate) const fn is_offline(&self) -> bool {
        matches!(self.availability, ReferenceAvailability::Offline)
    }

    #[must_use]
    pub(crate) const fn is_online(&self) -> bool {
        matches!(self.availability, ReferenceAvailability::Online)
    }
}

struct RowSpec<'a> {
    name: &'a str,
    kind: &'static str,
    file: Option<PathBuf>,
    extent: Option<[f64; 4]>,
    in_memory_count: usize,
    has_online_layer: bool,
    online_note: &'static str,
    download_action: ReferenceDownloadAction,
    config_modal: ActiveModalDialog,
}

fn build_entry(spec: RowSpec<'_>) -> ReferenceStatusEntry {
    if let Some(path) = spec.file {
        let meta = std::fs::metadata(&path).ok();
        let bytes = dataset_bytes(&path);
        return ReferenceStatusEntry {
            name: spec.name.to_owned(),
            kind: spec.kind,
            extent_text: extent_label(spec.extent),
            received_text: format_mtime(meta.and_then(|m| m.modified().ok())),
            size_text: bytes.map_or_else(|| "—".to_owned(), format_bytes),
            offline_text: "현장 사용 가능".to_owned(),
            availability: ReferenceAvailability::Offline,
            download_action: spec.download_action,
            config_modal: spec.config_modal,
        };
    }
    if spec.in_memory_count > 0 {
        return ReferenceStatusEntry {
            name: spec.name.to_owned(),
            kind: spec.kind,
            extent_text: extent_label(spec.extent),
            received_text: format!("저장 전 ({}건)", spec.in_memory_count),
            size_text: "—".to_owned(),
            offline_text: "현장 사용 가능".to_owned(),
            availability: ReferenceAvailability::Offline,
            download_action: spec.download_action,
            config_modal: spec.config_modal,
        };
    }
    if spec.has_online_layer {
        return ReferenceStatusEntry {
            name: spec.name.to_owned(),
            kind: spec.kind,
            extent_text: extent_label(spec.extent),
            received_text: "받지 않음".to_owned(),
            size_text: "—".to_owned(),
            offline_text: format!("인터넷 필요 · {}", spec.online_note),
            availability: ReferenceAvailability::Online,
            download_action: spec.download_action,
            config_modal: spec.config_modal,
        };
    }
    ReferenceStatusEntry {
        name: spec.name.to_owned(),
        kind: spec.kind,
        extent_text: "—".to_owned(),
        received_text: "받지 않음".to_owned(),
        size_text: "—".to_owned(),
        offline_text: "파일 없음".to_owned(),
        availability: ReferenceAvailability::Missing,
        download_action: spec.download_action,
        config_modal: spec.config_modal,
    }
}

fn find_heritage_file_and_extent(app: &StrataAppState) -> (Option<PathBuf>, Option<[f64; 4]>) {
    let mut file = None;
    let mut ext: Option<[f64; 4]> = None;
    for entry in &app.left_layers.entries {
        if !entry.layer_key.starts_with("ref_heritage:") {
            continue;
        }
        if file.is_none() {
            file = app.ref_vectors.spec_of(&entry.layer_key).map(|s| s.file.clone()).filter(|p| p.is_file());
        }
        if let Some(e) = app.ref_vectors.extent_of(&entry.layer_key) {
            ext = Some(match ext {
                Some(b) => [b[0].min(e[0]), b[1].min(e[1]), b[2].max(e[2]), b[3].max(e[3])],
                None => e,
            });
        }
    }
    (file, ext)
}

/// Collects the 7 reference status rows strictly from real filesystem metadata and real Rust
/// Strata layer keys (`cadastral_near`, `ref_topo`, `ref_dem`, `ref_dem_relief`, `ref_heritage:*`,
/// `ref_geology`, `ref_soil`, `ref_river`) and storage subdirectories (`지적도/표시`, `지형도/합침`).
#[must_use]
pub(crate) fn collect_reference_status_rows(app: &StrataAppState) -> Vec<ReferenceStatusEntry> {
    let survey_dir = app.survey_path.as_deref().and_then(Path::parent).filter(|d| d.is_dir());
    let has_layer_key = |keys: &[&str]| {
        app.left_layers.entries.iter().any(|e| keys.iter().any(|k| e.layer_key == *k || e.layer_key.starts_with(k)))
    };
    let ref_file = |key: &str| -> Option<PathBuf> {
        app.ref_vectors.spec_of(key).map(|s| s.file.clone()).filter(|p| p.is_file())
    };
    let ref_extent = |key: &str| -> Option<[f64; 4]> { app.ref_vectors.extent_of(key) };

    let cad_file = first_existing_file(
        [ref_file("cadastral_near"), ref_file("cadastral"), ref_file("ref_cadastral")]
            .into_iter()
            .flatten()
            .chain(survey_dir.and_then(|d| find_file_in_dir(&d.join("지적도").join("표시"), &[], &["gpkg", "shp"])))
            .chain(survey_dir.and_then(|d| find_file_in_dir(&d.join("지적도"), &[], &["gpkg", "shp"]))),
    );
    let cad_rings: Vec<Vec<[f64; 2]>> = app.home_map.real_survey.cadastral_parcels.iter().map(|p| p.ring.clone()).collect();

    let topo_file = first_existing_file(
        [ref_file("ref_topo")]
            .into_iter()
            .flatten()
            .chain(survey_dir.and_then(|d| find_file_in_dir(&d.join("지형도").join("합침"), &[], &["gpkg", "dxf", "shp"])))
            .chain(survey_dir.and_then(|d| find_file_in_dir(&d.join("지형도"), &[], &["gpkg", "dxf", "shp"]))),
    );
    let dem_file = first_existing_file(
        [ref_file("ref_dem"), ref_file("ref_dem_relief")]
            .into_iter()
            .flatten()
            .chain(survey_dir.and_then(|d| find_file_in_dir(d, &["DEM.tif", "dem.tif"], &[])))
            .chain(survey_dir.and_then(|d| find_file_in_dir(&d.join("DEM"), &[], &["tif", "tiff"]))),
    );
    let (her_ref_file, her_ref_ext) = find_heritage_file_and_extent(app);
    let her_file = first_existing_file(
        her_ref_file
            .into_iter()
            .chain(survey_dir.and_then(|d| find_file_in_dir(&d.join("주변유적"), &[], &["gpkg", "shp", "zip"]))),
    );
    let her_rings: Vec<Vec<[f64; 2]>> = app.home_map.real_survey.heritage_polys.iter().map(|p| p.ring.clone()).collect();
    let geo_file = first_existing_file(
        [ref_file("ref_geology")]
            .into_iter()
            .flatten()
            .chain(survey_dir.and_then(|d| find_file_in_dir(d, &["지질도_KIGAM.gpkg"], &[]))),
    );
    let soil_file = first_existing_file(
        [ref_file("ref_soil")]
            .into_iter()
            .flatten()
            .chain(survey_dir.and_then(|d| find_file_in_dir(d, &["토양도_흙토람.gpkg"], &[]))),
    );
    let hydro_file = first_existing_file(
        [ref_file("ref_river"), ref_file("ref_hydro")]
            .into_iter()
            .flatten()
            .chain(survey_dir.and_then(|d| find_file_in_dir(d, &["수계도_VWorld.gpkg"], &[]))),
    );

    vec![
        build_entry(RowSpec {
            name: "지적도", kind: "지적도", file: cad_file,
            extent: ref_extent("cadastral_near").or_else(|| ring_extent(&cad_rings)),
            in_memory_count: cad_rings.len(), has_online_layer: has_layer_key(&["vworld_cadastral_wms"]),
            online_note: "오프라인 저장 불가",
            download_action: ReferenceDownloadAction::Modal(ActiveModalDialog::CadastralDownload), config_modal: ActiveModalDialog::AccountSettings,
        }),
        build_entry(RowSpec {
            name: "국토지리정보원 수치지형도 1:5,000", kind: "수치지형도", file: topo_file,
            extent: ref_extent("ref_topo"), in_memory_count: app.modals.topo_records.len(),
            has_online_layer: false, online_note: "오프라인 저장 불가",
            download_action: ReferenceDownloadAction::Modal(ActiveModalDialog::TopographicImport), config_modal: ActiveModalDialog::AccountSettings,
        }),
        build_entry(RowSpec {
            name: "지표모델(DSM) 30m · DEM", kind: "DEM", file: dem_file,
            extent: ref_extent("ref_dem").or_else(|| ref_extent("ref_dem_relief")),
            in_memory_count: usize::from(app.home_map.dem_grid.is_some()),
            has_online_layer: false, online_note: "오프라인 저장 불가",
            download_action: ReferenceDownloadAction::Modal(ActiveModalDialog::DemDownload), config_modal: ActiveModalDialog::DemClass,
        }),
        build_entry(RowSpec {
            name: "국가유산청 지정·비지정 주변유적", kind: "주변유적", file: her_file,
            extent: her_ref_ext.or_else(|| ring_extent(&her_rings)),
            in_memory_count: her_rings.len(), has_online_layer: false, online_note: "오프라인 저장 불가",
            download_action: ReferenceDownloadAction::Modal(ActiveModalDialog::HeritageRegionSelect), config_modal: ActiveModalDialog::AccountSettings,
        }),
        build_entry(RowSpec {
            name: "한국지질자원연구원 1:50,000 지질도 (KIGAM)", kind: "지질도", file: geo_file,
            extent: ref_extent("ref_geology"), in_memory_count: 0,
            has_online_layer: has_layer_key(&["ref_geology"]), online_note: "오프라인 저장 가능",
            download_action: ReferenceDownloadAction::RefMap(&crate::ref_vector::map::GEOLOGY), config_modal: ActiveModalDialog::AccountSettings,
        }),
        build_entry(RowSpec {
            name: "농촌진흥청 흙토람 정밀토양도 (RDA)", kind: "토양도", file: soil_file,
            extent: ref_extent("ref_soil"), in_memory_count: 0,
            has_online_layer: has_layer_key(&["ref_soil"]), online_note: "오프라인 저장 전 제공처 조건 확인",
            download_action: ReferenceDownloadAction::RefMap(&crate::ref_vector::map::SOIL), config_modal: ActiveModalDialog::AccountSettings,
        }),
        build_entry(RowSpec {
            name: "수계도 · 하천망 (VWorld)", kind: "수계도", file: hydro_file,
            extent: ref_extent("ref_river"), in_memory_count: 0,
            has_online_layer: has_layer_key(&["ref_river"]), online_note: "오프라인 저장 불가",
            download_action: ReferenceDownloadAction::RefMap(&crate::ref_vector::map::RIVER), config_modal: ActiveModalDialog::AccountSettings,
        }),
    ]
}

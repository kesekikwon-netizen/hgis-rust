//! Which city the survey area lies in, plus adjacent 시·군 within 1~5 km
//! (`target/cpp-ref/src/core/HeritageRegionResolver.cpp:292-353`, `HeritageNearbyRegions.cpp:174-236`,
//! `app/MainWindow.cpp:3101-3166`): Phase 1 asks VWorld's address service for one point inside
//! the survey area; Phase 2 queries VWorld `LT_C_ADSIGG_INFO` over the 5 km scope (EPSG:4326)
//! and auto-selects adjacent cities within 1 km while listing 1~5 km neighbors unchecked.

use std::sync::mpsc::{Receiver, TryRecvError};

use strata_engine::{point_on_surface, Scope, Transformer};
use strata_net::heritage_region::{
    address_url, districts_url, parse_address, parse_districts, same_region, HeritageRegion,
    NEARBY_AUTO_M, NEARBY_LIST_M, NOT_FOUND, NOT_REACHED, NO_KEY, TIMEOUT_SECS,
};
use strata_refmap::river_request::{REFERER, USER_AGENT};
use strata_refmap::transfer::{Request, TransferFailure};
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;
use crate::modal_controller_state::NearbyHeritageChoice;
use crate::ref_vector::map::run::NotAsked;

#[cfg(test)]
#[path = "heritage_resolve_tests.rs"]
mod tests;

/// `MainWindow.cpp:3101-3106`.
const FINDING: &str = "조사구역이 속한 시·군을 찾는 중입니다…";
/// `HeritageRegionResolver.cpp:296`.
const STILL_FINDING: &str = "이전 판정이 아직 끝나지 않았습니다. 잠시 뒤 다시 누르세요.";
/// `:82`.
const TIMED_OUT: &str = "행정구역 서버의 응답 시간이 초과되었습니다. 시·군을 직접 고르세요.";
/// What the dialog says above its lists (`KaHeritageSetupDialogs.cpp:91-94`).
const CONFIRM: &str = "조사구역이 속한 시·군을 확인하세요.\n자료는 선택한 시·군 단위로만 받습니다.";
const PICK_BELOW: &str = "조사구역이 속한 시·군을 아래에서 직접 선택하면 계속 받을 수 있습니다.";
const NEARBY_FAILED: &str = "행정구역 서버에서 주변 5km 이웃 시·군을 확인하지 못했습니다.";
const NEARBY_MORE: &str = "주변 5km 이웃 시·군이 많아 일부만 보입니다.";

/// Pending Phase 2 (`LT_C_ADSIGG_INFO`) lookup (`HeritageNearbyRegions.cpp:186-236`).
pub(crate) struct PendingNearby {
    primary: HeritageRegion,
    answer: Receiver<Result<Vec<u8>, TransferFailure>>,
    scope_5km_wgs: Scope,
    scope_1km_wgs: Option<Scope>,
}

impl StrataAppState {
    /// The point the city is asked for: one inside the survey area, also when the area is hollow or bent
    /// (`lookupPoint`, `:221-229`), in degrees, longitude first.
    fn heritage_lookup_point(&self) -> Option<[f64; 2]> {
        let rings = crate::ref_vector::map::survey_area_rings(self).ok()?;
        let inside = point_on_surface(&rings).ok()??;
        Transformer::new(CrsCode::from(self.work_crs).epsg_number(), 4326)
            .ok()?
            .transform(inside)
            .ok()
    }

    /// Reprojected WGS 84 scope around the survey area (`HeritageNearbyRegions.cpp:49-63`).
    fn heritage_scope_wgs84(&self, meters: f64) -> Option<Scope> {
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let scope = crate::ref_vector::map::survey_scope(self, meters).ok()??;
        scope.reprojected(work_epsg, 4326).ok()
    }

    /// After a press that may go on: the city is asked for, and the dialog opens when the answer is there.
    pub(crate) fn begin_heritage_region(&mut self) {
        if self.heritage.resolving.is_some() || self.heritage.resolving_nearby.is_some() {
            return self.show_status_message(STILL_FINDING);
        }
        let Some([lon, lat]) = self.heritage_lookup_point() else {
            return self.open_heritage_dialog(Err(NOT_FOUND.to_owned()), Vec::new(), None);
        };
        let question = move |key: &str| Request {
            url: address_url(key, lon, lat),
            user_agent: USER_AGENT,
            referer: Some(REFERER),
            idle_secs: TIMEOUT_SECS,
            total_secs: TIMEOUT_SECS,
        };
        match self.ref_maps.ask_vworld(question) {
            Ok(answer) => {
                self.show_status_message(FINDING);
                self.heritage.resolving = Some(answer);
            }
            Err(NotAsked::NoKey) => {
                self.open_heritage_dialog(Err(NO_KEY.to_owned()), Vec::new(), None);
            }
            Err(NotAsked::Offline) => {
                self.open_heritage_dialog(Err(NOT_REACHED.to_owned()), Vec::new(), None);
            }
        }
    }

    /// Phase 2: queries VWorld `LT_C_ADSIGG_INFO` over the 5 km scope (`HeritageNearbyRegions.cpp:186-236`).
    fn begin_heritage_nearby(&mut self, primary: HeritageRegion) {
        let Some(scope_5km_wgs) = self.heritage_scope_wgs84(NEARBY_LIST_M) else {
            return self.open_heritage_dialog(
                Ok(primary),
                Vec::new(),
                Some("조사구역 좌표계로 주변 5km 범위를 만들지 못해 이웃 시·군은 확인하지 않았습니다.".to_owned()),
            );
        };
        let Ok(bbox) = scope_5km_wgs.bbox() else {
            return self.open_heritage_dialog(Ok(primary), Vec::new(), Some(NEARBY_FAILED.to_owned()));
        };
        let scope_1km_wgs = self.heritage_scope_wgs84(NEARBY_AUTO_M);
        let question = move |key: &str| Request {
            url: districts_url(key, bbox),
            user_agent: USER_AGENT,
            referer: Some(REFERER),
            idle_secs: 8,
            total_secs: 8,
        };
        match self.ref_maps.ask_vworld(question) {
            Ok(answer) => {
                self.heritage.resolving_nearby = Some(PendingNearby {
                    primary,
                    answer,
                    scope_5km_wgs,
                    scope_1km_wgs,
                });
            }
            Err(NotAsked::NoKey) => self.open_heritage_dialog(
                Ok(primary),
                Vec::new(),
                Some("VWorld API 키가 없어 주변 5km에 걸친 이웃 시·군은 확인하지 못했습니다.".to_owned()),
            ),
            Err(NotAsked::Offline) => {
                self.open_heritage_dialog(Ok(primary), Vec::new(), Some(NEARBY_FAILED.to_owned()));
            }
        }
    }

    /// Every frame: takes the Phase 1 address answer and Phase 2 nearby-districts answer.
    pub(crate) fn drive_heritage_region(&mut self, ctx: &eframe::egui::Context) {
        if let Some(answer) = self.heritage.resolving.as_ref() {
            let found = match answer.try_recv() {
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    return;
                }
                Ok(Ok(body)) => {
                    parse_address(&body).and_then(|region| region.ok_or_else(|| NOT_FOUND.to_owned()))
                }
                Ok(Err(TransferFailure::Timeout)) => Err(TIMED_OUT.to_owned()),
                Ok(Err(TransferFailure::ServiceUnavailable)) => Err(strata_refmap::transfer::SERVICE_UNAVAILABLE.to_owned()),
                Ok(Err(TransferFailure::Network | TransferFailure::Cancelled))
                | Err(TryRecvError::Disconnected) => Err(NOT_REACHED.to_owned()),
            };
            self.heritage.resolving = None;
            match found {
                Ok(primary) => self.begin_heritage_nearby(primary),
                Err(reason) => {
                    self.open_heritage_dialog(Err(reason), Vec::new(), None);
                    return;
                }
            }
        }
        let Some(pending) = self.heritage.resolving_nearby.as_ref() else {
            return;
        };
        let reply = match pending.answer.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            Ok(Ok(body)) => parse_districts(&body),
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => None,
        };
        let Some(pending) = self.heritage.resolving_nearby.take() else {
            return;
        };
        let (nearby, note) = match reply {
            Some(parsed) => {
                let choices = collect_nearby_choices(
                    &pending.primary,
                    &parsed.features,
                    &pending.scope_5km_wgs,
                    pending.scope_1km_wgs.as_ref(),
                );
                let note = parsed.more.then(|| NEARBY_MORE.to_owned());
                (choices, note)
            }
            None => (Vec::new(), Some(NEARBY_FAILED.to_owned())),
        };
        self.open_heritage_dialog(Ok(pending.primary), nearby, note);
    }

    /// Opens the dialog with resolved primary city and nearby choices (`MainWindow.cpp:3110-3116`).
    fn open_heritage_dialog(
        &mut self,
        found: Result<HeritageRegion, String>,
        nearby: Vec<NearbyHeritageChoice>,
        nearby_note: Option<String>,
    ) {
        match found {
            Ok(region) => {
                (self.modals.heritage_sido, self.modals.heritage_city) = (region.sido, region.city);
                self.heritage.region_note = None;
            }
            Err(reason) => self.heritage.region_note = Some(reason),
        }
        self.modals.heritage_nearby = nearby;
        self.modals.heritage_nearby_note = nearby_note;
        if self.home_map.draw_guide_message.as_deref() == Some(FINDING) {
            self.home_map.draw_guide_message = None;
        }
        self.modals.active = Some(ActiveModalDialog::HeritageRegionSelect);
    }

    /// What the dialog says above the two lists.
    pub(crate) fn heritage_region_words(&self) -> String {
        match &self.heritage.region_note {
            Some(reason) => format!("{reason}\n{PICK_BELOW}"),
            None => CONFIRM.to_owned(),
        }
    }
}

/// Filters `LT_C_ADSIGG_INFO` districts against 5 km (listed) and 1 km (auto-checked ON).
fn collect_nearby_choices(
    primary: &HeritageRegion,
    features: &[strata_net::heritage_region::DistrictFeature],
    scope_5km: &Scope,
    scope_1km: Option<&Scope>,
) -> Vec<NearbyHeritageChoice> {
    let Ok(test_5km) = scope_5km.test() else {
        return Vec::new();
    };
    let test_1km = scope_1km.and_then(|s| s.test().ok());
    let mut out: Vec<NearbyHeritageChoice> = Vec::new();
    for feat in features {
        if same_region(&feat.region, primary) {
            continue;
        }
        let touches_5km = feat
            .polygons
            .iter()
            .any(|poly| test_5km.touches_polygon(poly).unwrap_or(false));
        if !touches_5km {
            continue;
        }
        let within_1km = test_1km.as_ref().is_some_and(|t| {
            feat.polygons
                .iter()
                .any(|poly| t.touches_polygon(poly).unwrap_or(false))
        });
        if let Some(existing) = out.iter_mut().find(|c| {
            same_region(
                &HeritageRegion {
                    sido: c.sido.clone(),
                    city: c.city.clone(),
                },
                &feat.region,
            )
        }) {
            if within_1km {
                existing.within_1km = true;
                existing.checked = true;
            }
        } else {
            out.push(NearbyHeritageChoice {
                sido: feat.region.sido.clone(),
                city: feat.region.city.clone(),
                checked: within_1km,
                within_1km,
            });
        }
    }
    // Deterministic order: 1 km auto-selected neighbors first, then canonical name order.
    out.sort_by(|a, b| {
        b.within_1km
            .cmp(&a.within_1km)
            .then_with(|| a.sido.cmp(&b.sido))
            .then_with(|| a.city.cmp(&b.city))
    });
    out
}

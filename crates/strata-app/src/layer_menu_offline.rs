//! 「오프라인 저장 — 지금 화면 범위」 (`layer.offline`).
//! Ported from `target/cpp-ref/src/app/MainWindowOffline.cpp:217-315`.
//! Policy rules live in `layer_menu_offline_policy.rs`; MBTiles writer lives in `layer_menu_offline_pack.rs`.
//! All CRS conversions from work CRS (EPSG:5187/5186) to EPSG:3857 go through PROJ (`strata_engine::Transformer`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, RichText, Vec2};
use strata_engine::Transformer;
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::basemap_tiles::{tile_url, TileGrid, TileKind};

use super::offline_pack::{
    build_mbtiles_pack_with, load_tile_bytes, resolution_at_zoom, tile_count, PackOptions,
};
use super::offline_policy::{format_data_size, offline_caching_for_url};
use super::ui_state::{with_ui_state, OfflineAskState, OfflineJobState, OfflinePackOutcome};

const MAX_OFFLINE_TILES: i64 = 20_000;

/// Maps a legend `layer_key` to its WebMercator XYZ tile kind and source URL template.
/// Non-WebMercator grids (e.g. `History1919` EPSG:5179) return `None` here so they are never fed to 3857 math.
pub(crate) fn layer_tile_kind_and_url(app: &StrataAppState, key: &str) -> Result<(TileKind, String), &'static str> {
    let kind = match key {
        "vworld_satellite" => TileKind::Satellite,
        "vworld_base" => TileKind::Base,
        "ref_terrain_map" => TileKind::Terrain,
        "ref_daedongyeojido" => TileKind::Daedongyeojido,
        "ref_history_1919" => TileKind::History1919,
        _ => return Err("위성처럼 인터넷에서 받아 오는 배경 레이어를 먼저 고르세요."),
    };
    if kind.grid() != TileGrid::WebMercator {
        return Err("이 배경지도는 웹메르카토르(EPSG:3857) XYZ 타일이 아니라 오프라인 저장을 지원하지 않습니다.");
    }
    let api_key = app.tile_key_for(kind);
    let url = tile_url(kind, &api_key, 0, 0, 0);
    Ok((kind, url))
}

fn viewport_bbox_3857(app: &StrataAppState) -> Result<[f64; 4], String> {
    let work_box = app.home_map.viewport.world_bbox();
    let work_epsg = CrsCode::from(app.work_crs).epsg_number();
    let tr = Transformer::new(work_epsg, 3857)
        .map_err(|_| "화면 범위를 좌표 변환하지 못했습니다.".to_owned())?;
    tr.transform_box(work_box)
        .map_err(|_| "화면 범위를 좌표 변환하지 못했습니다.".to_owned())
}

fn safe_layer_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_alphanumeric() || c == '_' || ('\u{AC00}'..='\u{D7A3}').contains(&c) {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    format!("{out}_오프라인.mbtiles")
}

/// Validates grid, policy, active job, destination folder, and viewport for `layer.offline`.
pub(crate) fn request_offline_save(app: &mut StrataAppState, key: &str) -> bool {
    let (_, url) = match layer_tile_kind_and_url(app, key) {
        Ok(pair) => pair,
        Err(msg) => {
            app.show_status_message(msg);
            return false;
        }
    };
    let name = app
        .left_layers
        .entries
        .iter()
        .find(|e| e.layer_key == key)
        .map_or_else(|| key.to_owned(), |e| e.label_ko.clone());
    request_offline_save_for_url(app, key, &name, &url)
}

/// Core policy + active-job + folder + viewport check usable for any URL/source.
pub(crate) fn request_offline_save_for_url(
    app: &mut StrataAppState,
    key: &str,
    layer_name: &str,
    source_url: &str,
) -> bool {
    let policy = offline_caching_for_url(source_url);
    if !policy.allowed {
        app.show_status_message(policy.message);
        return false;
    }
    if with_ui_state(app, |st| st.offline_job.is_some()) {
        app.show_status_message("이미 오프라인 지도를 저장하고 있습니다. 끝난 뒤 다시 시도하세요.");
        return false;
    }
    let Some(survey_dir) = app.survey_path.as_ref().and_then(|p| p.parent()) else {
        app.show_status_message("먼저 조사 파일을 열거나 저장한 뒤 오프라인 저장을 실행하세요.");
        return false;
    };
    let bbox_3857 = match viewport_bbox_3857(app) {
        Ok(b) => b,
        Err(msg) => {
            app.show_status_message(msg);
            return false;
        }
    };
    let mupp = app.home_map.viewport.meters_per_pixel.max(1e-6);
    let mut z = 0_u8;
    while z < 19 && resolution_at_zoom(z) > mupp {
        z += 1;
    }
    let max_zoom = z.saturating_add(1).clamp(10, 19);
    let min_zoom = max_zoom.saturating_sub(6).max(8);
    let tiles = tile_count(bbox_3857, min_zoom, max_zoom);
    if tiles <= 0 {
        app.show_status_message("범위가 비었습니다. 조사구역으로 확대한 뒤 다시 하세요.");
        return false;
    }
    if tiles > MAX_OFFLINE_TILES {
        app.show_status_message(format!(
            "타일 {tiles}장은 너무 많습니다. 조사구역으로 더 확대한 뒤 하세요."
        ));
        return false;
    }
    let jpeg = source_url.contains(".jpeg") || source_url.contains(".jpg");
    let size_text = format_data_size(tiles * if jpeg { 20 } else { 35 } * 1024);
    let message = if policy.ask_first {
        format!("{}\n계속할까요?", policy.message)
    } else {
        format!(
            "지금 화면 범위를 타일 {tiles}장(줌 {min_zoom}~{max_zoom}, 예상 크기 약 {size_text})으로 받아 둡니다.\n받는 동안 지도 작업을 계속할 수 있습니다. 계속할까요?"
        )
    };
    let default_out_path = Some(survey_dir.join(safe_layer_filename(layer_name)));
    with_ui_state(app, |st| {
        st.offline_ask = Some(OfflineAskState {
            layer_key: key.to_owned(),
            layer_name: layer_name.to_owned(),
            title: "오프라인 저장".to_owned(),
            message,
            ask_policy_first: policy.ask_first,
            bbox_3857,
            min_zoom,
            max_zoom,
            jpeg,
            default_out_path,
        });
    });
    true
}

/// Spawns a background thread to write an MBTiles pack tagged with the current survey path.
pub(crate) fn spawn_offline_pack_with<F>(
    app: &mut StrataAppState,
    ask: OfflineAskState,
    out_path: PathBuf,
    fetcher: F,
) -> bool
where
    F: Fn(u8, u32, u32) -> Option<Vec<u8>> + Send + 'static,
{
    if with_ui_state(app, |st| st.offline_job.is_some()) {
        app.show_status_message("이미 오프라인 지도를 저장하고 있습니다. 끝난 뒤 다시 시도하세요.");
        return false;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_worker = Arc::clone(&cancel);
    let opt = PackOptions {
        name: ask.layer_name.clone(),
        bbox_3857: ask.bbox_3857,
        min_zoom: ask.min_zoom,
        max_zoom: ask.max_zoom,
        jpeg: ask.jpeg,
    };
    let (tx, rx) = mpsc::channel();
    let out_worker = out_path.clone();
    std::thread::spawn(move || {
        let result = build_mbtiles_pack_with(&opt, &out_worker, &cancel_worker, fetcher);
        let _ = tx.send(OfflinePackOutcome { out_path: out_worker, result });
    });
    let survey_path = app.survey_path.clone();
    with_ui_state(app, |st| {
        st.offline_job = Some(OfflineJobState { survey_path, layer_name: ask.layer_name, cancel, rx });
    });
    app.show_status_message("오프라인 지도를 저장하는 중입니다…");
    true
}

/// Renders the confirmation modal and polls any active background offline pack thread.
pub(crate) fn poll_and_render_offline(app: &mut StrataAppState, ctx: &egui::Context) {
    let outcome = with_ui_state(app, |st| {
        let job = st.offline_job.as_ref()?;
        match job.rx.try_recv() {
            Ok(out) => {
                st.offline_job = None;
                Some(Ok(out))
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                None
            }
            Err(TryRecvError::Disconnected) => {
                st.offline_job = None;
                Some(Err("오프라인 지도 저장이 중단되었습니다.".to_owned()))
            }
        }
    });
    match outcome {
        Some(Ok(out)) => match out.result {
            Ok(n) => app.show_status_message(format!(
                "내려받기를 마쳤습니다 ({n}장). 인터넷 없이 이 범위의 지도를 볼 수 있습니다. {}",
                out.out_path.display()
            )),
            Err(err) => app.show_status_message(format!("오프라인 저장 실패: {err}")),
        },
        Some(Err(msg)) => app.show_status_message(msg),
        None => {}
    }

    let running_name = with_ui_state(app, |st| st.offline_job.as_ref().map(|j| j.layer_name.clone()));
    if let Some(name) = running_name {
        let mut cancel_now = false;
        egui::Window::new("오프라인 지도 저장")
            .id(egui::Id::unique("ka_layer_offline_progress"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -40.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("「{name}」 저장 중…"));
                    cancel_now = ui.button("취소").clicked();
                });
            });
        if cancel_now {
            with_ui_state(app, |st| {
                if let Some(job) = st.offline_job.as_ref() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
            });
        }
    }

    let Some(ask) = with_ui_state(app, |st| st.offline_ask.clone()) else { return };
    let (mut yes, mut no) = (false, false);
    // target/cpp-ref/src/app/MainWindowOffline.cpp:239-297: modal question blocks underlying workspace.
    egui::Modal::new(egui::Id::unique("ka_layer_offline_ask")).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.0).min(440.0));
        ui.label(RichText::new(&ask.title).size(14.0).strong());
        ui.add_space(4.0);
        ui.label(&ask.message);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            yes = ui.button("예").clicked();
            no = ui.button("아니요").clicked();
        });
    });
    no |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if yes {
        with_ui_state(app, |st| st.offline_ask = None);
        if ask.ask_policy_first {
            let mut next = ask;
            next.ask_policy_first = false;
            let tiles = tile_count(next.bbox_3857, next.min_zoom, next.max_zoom);
            let size_text = format_data_size(tiles * if next.jpeg { 20 } else { 35 } * 1024);
            next.message = format!(
                "지금 화면 범위를 타일 {tiles}장(줌 {}~{}, 예상 크기 약 {size_text})으로 받아 둡니다.\n받는 동안 지도 작업을 계속할 수 있습니다. 계속할까요?",
                next.min_zoom, next.max_zoom
            );
            with_ui_state(app, |st| st.offline_ask = Some(next));
        } else if let Some(out) = ask.default_out_path.clone() {
            if let Ok((kind, _)) = layer_tile_kind_and_url(app, &ask.layer_key) {
                let api_key = app.tile_key_for(kind);
                let _ = spawn_offline_pack_with(app, ask, out, move |z, x, y| {
                    load_tile_bytes(kind, &api_key, z, x, y)
                });
            }
        } else {
            app.show_status_message("먼저 조사 파일을 열거나 저장한 뒤 오프라인 저장을 실행하세요.");
        }
    } else if no {
        with_ui_state(app, |st| st.offline_ask = None);
    }
}

#[cfg(test)]
pub(crate) fn offline_ask_state_for_test(app: &StrataAppState) -> Option<OfflineAskState> {
    with_ui_state(app, |st| st.offline_ask.clone())
}

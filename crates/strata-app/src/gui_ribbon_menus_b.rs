//! 리본 우클릭 팝업 메뉴(뒷부분) — 더보기·바깥 클릭 닫기.

use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;
use crate::gui_theme_fonts::ui_colors;

#[path = "more_menu_basemaps.rs"]
mod basemaps;
#[path = "more_menu_csv_gcp.rs"]
mod csv_gcp;
#[path = "more_menu_extract.rs"]
mod extract;
#[path = "more_menu_hygiene.rs"]
mod hygiene;
#[path = "more_menu_ui_state.rs"]
mod ui_state;

/// MainWindowRibbon.cpp:659-660, key from KaShellFocus.h:27.
const TIP_MAP_FOCUS: &str =
    "리본과 왼쪽 패널을 잠시 숨겨 지도를 넓게 봅니다. 다시 누르면 돌아옵니다 (Ctrl+F11)";
/// MainWindowRibbon.cpp:670-671, key from KaShellFocus.h:28.
const TIP_LEFT_PANEL: &str = "레이어·파일함 패널을 접거나 다시 폅니다 (F9)";

struct MoreRow {
    label: &'static str,
    tip: Option<&'static str>,
}

fn more_row(label: &'static str) -> MoreRow {
    MoreRow { label, tip: None }
}

impl StrataAppState {
    /// True when any More-menu confirmation/notice modal (`extract`, `hygiene`, `csv_gcp`,
    /// `google_notice`) is open and owns input.
    pub(crate) fn more_menu_overlay_open(&self) -> bool {
        ui_state::any_open()
    }

    /// 팝업 메뉴 뒷부분. `anchor` 는 앞부분과 같은 값을 쓴다.
    pub(crate) fn render_ribbon_context_menus_b(
        &mut self,
        ctx: &egui::Context,
        anchor: Pos2,
        old_map_rect: Option<egui::Rect>,
    ) {
        // ── 더보기 (MainWindowRibbon.cpp:628-710 — 불러오기·배경 / 화면 / 계정과 키 / 상태와 정보)
        if self.ribbon.more_menu_open {
            let mut picked: Option<&'static str> = None;
            egui::Window::new("ka_more_menu")
                .title_bar(false)
                .resizable(false)
                .fixed_pos(anchor)
                .frame(
                    ui_colors::active_window_frame(&ctx.style())
                        .fill(ui_colors::surface())
                        .corner_radius(ui_colors::RADIUS_CTRL)
                        .inner_margin(egui::Margin::symmetric(8, 8)),
                )
                .show(ctx, |ui| {
                    ui.set_min_width(236.0);
                    ui.label(
                        egui::RichText::new("불러오기·배경")
                            .size(ui_colors::TYPE_CAPTION)
                            .strong()
                            .color(ui_colors::ink_muted()),
                    );
                    for row in [
                        more_row("벡터·도면 불러오기"),
                        more_row("참조 벡터를 조사 파일 밖으로…"),
                        more_row("조사 폴더 임시 자료 정리…"),
                        more_row("토양도 SHP 불러오기"),
                        more_row("CSV 기준점"),
                        more_row("맞추기"),
                        more_row("OSM 배경"),
                        more_row("Google 위성"),
                    ] {
                        if paint_more_row(ui, &row) {
                            picked = Some(row.label);
                        }
                    }
                    ui.separator();
                    ui.label(
                        egui::RichText::new("화면")
                            .size(ui_colors::TYPE_CAPTION)
                            .strong()
                            .color(ui_colors::ink_muted()),
                    );
                    for row in [
                        more_row("파일함 보이기/숨기기"),
                        MoreRow {
                            label: "지도 넓게 보기",
                            tip: Some(TIP_MAP_FOCUS),
                        },
                        MoreRow {
                            label: "왼쪽 패널 접기/펴기",
                            tip: Some(TIP_LEFT_PANEL),
                        },
                        more_row("화면·소리 설정 (큰 글씨·효과음)…"),
                    ] {
                        if paint_more_row(ui, &row) {
                            picked = Some(row.label);
                        }
                    }
                    ui.separator();
                    ui.label(
                        egui::RichText::new("계정과 키 · 상태와 정보")
                            .size(ui_colors::TYPE_CAPTION)
                            .strong()
                            .color(ui_colors::ink_muted()),
                    );
                    for row in [
                        more_row("API 키 입력 · 계정 설정…"),
                        more_row("자료 준비 상태"),
                        more_row("정보"),
                    ] {
                        if paint_more_row(ui, &row) {
                            picked = Some(row.label);
                        }
                    }
                });
            if let Some(item) = picked {
                self.ribbon.more_menu_open = false;
                self.apply_more_menu_item(item);
            }
        }
        extract::render_dialog(self, ctx);
        hygiene::render_dialog(self, ctx);
        csv_gcp::render_dialog(self, ctx);
        basemaps::render_google_notice(ctx);

        // target/cpp-ref/src/app/MainWindowContextMenus.cpp:192: QMenu closes on Escape as well as an outside click.
        // target/cpp-ref/src/app/MainWindowRibbon.cpp:490: the opening click belongs to the whole toolbutton.
        let just_opened = std::mem::take(&mut self.ribbon.context_menu_just_opened);
        let outside = ctx.input(|i| {
            !just_opened
                && i.pointer.any_click()
                && i.pointer.interact_pos().is_some_and(|p| {
                    old_map_rect.map_or_else(
                        || {
                            !(anchor.x - 16.0 <= p.x
                                && p.x <= anchor.x + 450.0
                                && anchor.y - 36.0 <= p.y
                                && p.y <= anchor.y + 420.0)
                        },
                        |rect| !rect.contains(p),
                    )
                })
        });
        if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.ribbon.dem_menu_open = false;
            self.ribbon.soil_menu_open = false;
            self.ribbon.cadastral_menu_open = false;
            self.ribbon.topo_menu_open = false;
            self.ribbon.old_map_menu_open = false;
            self.ribbon.more_menu_open = false;
        }
    }

    /// One row, one action. Unmatched text does not open the account window.
    fn apply_more_menu_item(&mut self, item: &str) {
        match item {
            "참조 벡터를 조사 파일 밖으로…" => extract::open_dialog(self),
            "조사 폴더 임시 자료 정리…" => hygiene::open_dialog(self),
            "토양도 SHP 불러오기" => self.open_soil_shapefile(),
            "CSV 기준점" => csv_gcp::open_dialog(self),
            "자료 준비 상태" => {
                self.modals.active = Some(ActiveModalDialog::ReferenceStatus);
            }
            "맞추기" => self.handle_ribbon_click("정합"),
            "OSM 배경" => basemaps::select_osm_basemap(self),
            "Google 위성" => basemaps::select_google_basemap(self),
            "벡터·도면 불러오기" => self.open_vector_layer(),
            "파일함 보이기/숨기기" => {
                self.home_map.files_open = !self.home_map.files_open;
            }
            "지도 넓게 보기" => self.toggle_map_focus(),
            "왼쪽 패널 접기/펴기" => self.toggle_left_panel(),
            "화면·소리 설정 (큰 글씨·효과음)…" => {
                self.theme_menu_open = !self.theme_menu_open;
            }
            "API 키 입력 · 계정 설정…" => {
                self.modals.active = Some(ActiveModalDialog::AccountSettings);
            }
            "정보" => self.modals.active = Some(ActiveModalDialog::About),
            _ => {}
        }
    }

    fn open_soil_shapefile(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("토양도 SHP 불러오기")
            .add_filter("Shapefile (*.shp)", &["shp"])
            .pick_file();
        if let Some(path) = picked {
            self.open_vector_file(&path);
        }
    }
}

fn paint_more_row(ui: &mut egui::Ui, row: &MoreRow) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(232.0, 22.0), egui::Sense::click());
    let pressed = response.is_pointer_button_down_on();
    let hovered = response.hovered();
    let (fill, fg) = if pressed {
        (ui_colors::gold_wash(), ui_colors::gold_bright())
    } else if hovered {
        (ui_colors::hover(), ui_colors::ink())
    } else {
        (Color32::TRANSPARENT, ui_colors::ink())
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, ui_colors::RADIUS_MARK, fill);
    }
    if pressed {
        ui.painter().rect_stroke(
            rect,
            ui_colors::RADIUS_MARK,
            Stroke::new(1.0, ui_colors::gold_bright()),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        row.label,
        egui::FontId::proportional(ui_colors::TYPE_LABEL),
        fg,
    );
    let response = match row.tip {
        Some(tip) => response.on_hover_text(tip),
        None => response,
    };
    response.clicked()
}

#[cfg(test)]
#[path = "more_menu_modal_tests.rs"]
mod modal_tests;

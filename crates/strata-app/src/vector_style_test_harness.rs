//! Input harness, target/cpp-ref/src/app/MainWindowEditing.cpp:451-610.
use crate::{app_state::StrataAppState, menu_popup::MenuPick};
use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};

// EPSG:5187 test geometry, target/cpp-ref/src/core/FeatureRecordStyle.cpp:119-137.
pub(super) fn assert_hatch_hole_and_opacity(app: &mut StrataAppState) {
    let t = app
        .survey_tables
        .iter_mut()
        .find(|t| t.table == "feature_poly")
        .unwrap();
    t.srs_id = 5187;
    t.layer.features.truncate(1);
    t.layer.features[0].wkt_geom = "POLYGON ((200000 450000,200100 450000,200100 450100,200000 450100,200000 450000),(200030 450030,200030 450070,200070 450070,200070 450030,200030 450030))".into();
    t.layer.features[0]
        .attributes
        .insert("kind".into(), "수혈".into());
    t.layer.features[0]
        .attributes
        .insert("period".into(), "미정".into());
    app.left_layers
        .entries
        .retain(|e| e.layer_key == "feature_poly");
    let title = app.left_layers.entries[0].label_ko.clone();
    app.home_map
        .real_survey
        .label_visible
        .insert(title.clone(), false);
    app.home_map.real_survey.layer_visible.insert(title, true);
    app.home_map.viewport = strata_canvas2d::viewport::ViewportTransform::new(
        [200050.0, 450050.0],
        1.0,
        [100.0, 100.0],
    );
    for (zoom, opacity) in [(1.0, 1.0), (2.0, 0.4), (1.0, 0.0)] {
        app.left_layers.entries[0].opacity = opacity;
        let ctx = egui::Context::default();
        let mut out = ctx.run_pass(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0))),
                ..Default::default()
            },
            |ctx| {
                app.paint_survey_tables_in(
                    ctx,
                    &ctx.layer_painter(egui::LayerId::background()),
                    ctx.content_rect(),
                    &app.home_map.viewport,
                    zoom,
                );
            },
        );
        let mut textures = crate::gui_tab_drawing::sheet_raster::Textures::default();
        textures.apply(&mut out.textures_delta);
        let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
        let picture =
            crate::gui_tab_drawing::sheet_raster::paint(&primitives, &textures, 1.0, [100, 100]);
        assert_eq!(picture.unknown_pictures, 0);
        // 5-point inset exceeds the 0.6 mm outline half-width at zoom 2 plus 1 px AA.
        // target/cpp-ref/src/core/FeatureRecordStyle.cpp:122-126.
        for y in 35..65 {
            for x in 35..65 {
                assert_eq!(
                    picture.at([x, y]),
                    [255; 3],
                    "hatch leaked into hole at {x},{y}"
                );
            }
        }
        let ink = (8..27)
            .flat_map(|y| (8..27).map(move |x| [x, y]))
            .any(|p| picture.at(p) != [255; 3]);
        assert_eq!(
            ink,
            opacity > 0.0,
            "hatch visibility at zoom {zoom}, opacity {opacity}"
        );
    }
}

pub(super) struct Harness {
    pub(super) app: StrataAppState,
    pub(super) ctx: egui::Context,
    _dir: tempfile::TempDir,
}

impl Harness {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.gpkg");
        std::fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../samples/demo_survey/demo.gpkg"),
            &path,
        )
        .unwrap();
        let mut app = StrataAppState::new_startup();
        assert!(app.open_survey_gpkg(&path));
        let ctx = egui::Context::default();
        crate::gui_theme_fonts::configure_korean_fonts_and_theme(
            &ctx,
            &strata_types::theme_tokens::ThemeTokens::default(),
        );
        Self {
            app,
            ctx,
            _dir: dir,
        }
    }

    pub(super) fn open(&mut self) {
        self.app.run_layer_menu_action(
            Some("feature_poly"),
            &MenuPick {
                id: "layer.style",
                value: String::new(),
            },
        );
        for _ in 0..3 {
            self.frame(Vec::new());
        }
    }

    pub(super) fn frame(&mut self, events: Vec<Event>) -> Vec<egui::epaint::ClippedShape> {
        let mut out = self.ctx.run_pass(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 850.0))),
                events,
                ..Default::default()
            },
            |ctx| {
                let _ = self.app.handle_cpp_keyboard_shortcuts(ctx);
                crate::dialogs_modal::render_active_modal_dialogs(&mut self.app, ctx);
            },
        );
        out.textures_delta.clear();
        out.shapes
    }

    pub(super) fn click(&mut self, label: &str) {
        let shapes = self.frame(Vec::new());
        let mut at = None;
        fn find(s: &egui::Shape, label: &str, at: &mut Option<Pos2>) {
            match s {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    *at = Some(t.pos + t.galley.size() * 0.5)
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| find(s, label, at)),
                _ => {}
            }
        }
        for s in shapes {
            find(&s.shape, label, &mut at);
        }
        let pos = at.unwrap_or_else(|| panic!("missing {label}"));
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(Vec::new());
    }

    pub(super) fn style(&self) -> Option<crate::survey_style::DomainStyle> {
        self.app
            .home_map
            .real_survey
            .layer_styles
            .get("feature_poly")
            .copied()
    }
}

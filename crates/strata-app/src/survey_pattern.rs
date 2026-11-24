//! Polygon hatch tiles, target/cpp-ref/src/core/FeatureRecordStyle.cpp:29-94.
use crate::feature_style::Pattern;
use crate::survey_style::{mm_to_points, qt_premultiplied};
use eframe::egui::{self, Color32, Pos2, Shape};

// O(64^2) per pattern, one texture lookup per fragment; target/cpp-ref/src/core/FeatureRecordStyle.cpp:36-57.
fn tile(pattern: Pattern) -> egui::ColorImage {
    let mut image = egui::ColorImage::new([64, 64], Color32::TRANSPARENT);
    let side = tile_mm(pattern);
    let ink = qt_premultiplied([31, 41, 55, 200]);
    let line = |v: f32| {
        let d = v.rem_euclid(1.8);
        d.min(1.8 - d) <= 0.09
    };
    for y in 0..64 {
        for x in 0..64 {
            let (u, v) = (
                (x as f32 + 0.5) / 64.0 * side,
                (y as f32 + 0.5) / 64.0 * side,
            );
            let b = line((u + v) * std::f32::consts::FRAC_1_SQRT_2);
            let f = line((u - v) * std::f32::consts::FRAC_1_SQRT_2);
            let on = match pattern {
                Pattern::None => false,
                Pattern::Bdiagonal => b,
                Pattern::Fdiagonal => f,
                Pattern::Horizontal => line(v),
                Pattern::Vertical => line(u),
                Pattern::Cross => line(u) || line(v),
                Pattern::Diagcross => b || f,
                Pattern::Dots => (u - 0.9).hypot(v - 0.9) <= 0.225,
            };
            if on {
                image.pixels[y * 64 + x] =
                    Color32::from_rgba_premultiplied(ink[0], ink[1], ink[2], ink[3]);
            }
        }
    }
    image
}

fn tile_mm(pattern: Pattern) -> f32 {
    match pattern {
        Pattern::Bdiagonal | Pattern::Fdiagonal | Pattern::Diagcross => {
            1.8 * std::f32::consts::SQRT_2
        }
        _ => 1.8,
    }
}

// Triangulation clips fill and texture at holes, target/cpp-ref/src/core/FeatureRecordStyle.cpp:49-57.
pub(super) fn hatch(
    p: &egui::Painter,
    rings: &[Vec<Pos2>],
    pattern: Pattern,
    zoom: f32,
    opacity: f32,
) {
    if pattern == Pattern::None || opacity <= 0.0 {
        return;
    }
    let id = egui::Id::new(("ka_feature_hatch", pattern));
    let texture = p
        .ctx()
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let texture = p.ctx().load_texture(
                format!("feature hatch {pattern:?}"),
                tile(pattern),
                egui::TextureOptions::LINEAR_REPEAT,
            );
            p.ctx().data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        });
    let a = (opacity * 255.0).round() as u8;
    let Shape::Mesh(mut mesh) =
        super::gui_tab_map_survey::fill_mesh(rings, Color32::from_rgba_premultiplied(a, a, a, a))
    else {
        return;
    };
    let mesh = std::sync::Arc::make_mut(&mut mesh);
    mesh.texture_id = texture.id();
    let span = mm_to_points(tile_mm(pattern)) * zoom;
    for v in &mut mesh.vertices {
        v.uv = Pos2::new(v.pos.x / span, v.pos.y / span);
    }
    p.add(Shape::mesh(mesh.clone()));
}

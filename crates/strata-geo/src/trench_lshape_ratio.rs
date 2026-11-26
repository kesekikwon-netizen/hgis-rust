//! Ratio search and area fill for L-shaped trenches (`target/cpp-ref/src/core/TrenchLShape.cpp:98-149, 202-288`).

use geo::{Area, BoundingRect, Contains, Geometry, MultiPolygon};

use crate::trench_lshape::{polygon_of, square_l, valid_cell, valid_shape, valid_spec, Frame};
use crate::trench_plan::{total_area, Cell, RatioFill, Spec, MAX_CELLS};
use crate::trench_plan_area::{area_problem, as_multipolygon, AREA_NOT_POLYGON};
use crate::trench_plan_ratio::{fmt_qstring_arg, number_from_high_side};

const MIN_GAP: f64 = 1.0;
const MAX_GAP: f64 = 120.0;

struct AreaGrid {
    area_mp: MultiPolygon<f64>,
    env_min: [f64; 2],
    env_max: [f64; 2],
    frame: Frame,
    u_min: f64,
    u_max: f64,
    v_min: f64,
    v_max: f64,
}

fn area_grid(area_mp: MultiPolygon<f64>, azimuth_deg: f64) -> Option<AreaGrid> {
    let env = area_mp.bounding_rect()?;
    let frame = Frame::new(
        azimuth_deg,
        (env.min().x + env.max().x) * 0.5,
        (env.min().y + env.max().y) * 0.5,
    );
    let (mut u_min, mut u_max, mut v_min, mut v_max) =
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for x in [env.min().x, env.max().x] {
        for y in [env.min().y, env.max().y] {
            let l = frame.local(x, y);
            u_min = u_min.min(l[0]);
            u_max = u_max.max(l[0]);
            v_min = v_min.min(l[1]);
            v_max = v_max.max(l[1]);
        }
    }
    Some(AreaGrid {
        area_mp,
        env_min: [env.min().x, env.min().y],
        env_max: [env.max().x, env.max().y],
        frame,
        u_min,
        u_max,
        v_min,
        v_max,
    })
}

fn fill(
    grid: &AreaGrid,
    width: f64,
    arm: f64,
    bend: i32,
    gap_u: f64,
    gap_v: f64,
    prefix: &str,
) -> Result<Vec<Cell>, ()> {
    let (step_u, step_v) = (arm + gap_u, arm + gap_v);
    let count_u = (grid.u_max - grid.u_min) / step_u + 1.0;
    let count_v = (grid.v_max - grid.v_min) / step_v + 1.0;
    if !count_u.is_finite() || !count_v.is_finite() || count_u * count_v > MAX_CELLS as f64 {
        return Err(());
    }
    let mut out = Vec::new();
    let nv = count_v as i64;
    let nu = count_u as i64;
    for j in 0..nv {
        let v0 = grid.v_min + (j as f64) * step_v;
        if v0 + arm > grid.v_max + 1e-9 {
            continue;
        }
        for i in 0..nu {
            let u0 = grid.u_min + (i as f64) * step_u;
            if u0 + arm > grid.u_max + 1e-9 {
                continue;
            }
            let cell = square_l(
                format!("{prefix}{}", out.len() + 1),
                grid.frame,
                u0,
                v0,
                arm,
                width,
                bend,
            );
            // Fast bounding-box rejection before exact polygon containment test.
            let inside_env = cell.ring.iter().all(|p| {
                p[0] >= grid.env_min[0] - 1e-9
                    && p[0] <= grid.env_max[0] + 1e-9
                    && p[1] >= grid.env_min[1] - 1e-9
                    && p[1] <= grid.env_max[1] + 1e-9
            });
            if !inside_env {
                continue;
            }
            let poly = polygon_of(&cell);
            if !grid.area_mp.contains(&poly) {
                continue;
            }
            if valid_cell(&cell) {
                out.push(cell);
            }
        }
    }
    Ok(out)
}

/// Fills `area` with whole L-shaped trenches (`TrenchLShape.cpp:202-225`).
///
/// # Errors
/// Returns the Korean user-facing reason when `area` or `spec` yields no L-shaped trench.
pub fn build_in_area(spec: &Spec, area: Option<&Geometry<f64>>) -> Result<Vec<Cell>, String> {
    if let Some(problem) = area_problem(area) {
        return Err(problem);
    }
    if !valid_spec(spec) {
        return Err(
            "ㄱ·ㄴ자 트렌치 규격이 맞지 않습니다. 폭은 2 m 이하, 팔 길이는 폭보다 길고 20 m 이하, 둑은 0 m 이상이어야 합니다."
                .to_owned(),
        );
    }
    let Some(area_mp) = area.and_then(as_multipolygon) else {
        return Err(AREA_NOT_POLYGON.to_owned());
    };
    let Some(grid) = area_grid(area_mp, spec.azimuth_deg) else {
        return Err("조사구역 면을 읽지 못했습니다. 조사구역을 다시 그리거나 선택하세요.".to_owned());
    };
    let Ok(mut out) = fill(
        &grid,
        spec.trench_width,
        spec.arm_length,
        spec.arm_bend,
        spec.balk_width,
        spec.balk_width,
        &spec.name_prefix,
    ) else {
        return Err("구역에 비해 트렌치 간격이 좁아 칸 수가 한도를 넘습니다. 둑(간격)을 키우세요.".to_owned());
    };
    if out.is_empty() {
        return Err(
            "현재 팔 길이와 방향으로는 구역 안에 온전히 들어가는 ㄱ·ㄴ자 트렌치가 없습니다. 구역이 좁으면 회전이나 둑을 바꿔 보세요."
                .to_owned(),
        );
    }
    number_from_high_side(&mut out, spec.azimuth_deg, &spec.name_prefix);
    Ok(out)
}

/// Searches independent U/V gaps (1..=120 m) for whole L-shaped trenches reaching `target_pct`
/// (`TrenchLShape.cpp:227-288`).
#[must_use]
pub fn build_for_target_ratio(
    area: Option<&Geometry<f64>>,
    target_pct: f64,
    width: f64,
    azimuth_deg: f64,
    arm_length: f64,
    arm_bend: i32,
) -> RatioFill {
    let mut best = RatioFill::default();
    if !valid_shape(width, arm_length)
        || !(0..=3).contains(&arm_bend)
        || !target_pct.is_finite()
        || target_pct <= 0.0
        || target_pct > 100.0
        || !azimuth_deg.is_finite()
    {
        best.error = "폭은 0 초과 2 m 이하, 팔 길이는 폭보다 길고 20 m 이하, 목표 비율은 0 초과 100% 이하의 유효한 값이어야 합니다.".to_owned();
        return best;
    }
    if let Some(problem) = area_problem(area) {
        best.error = problem;
        return best;
    }
    let Some(geom) = area else {
        best.error = AREA_NOT_POLYGON.to_owned();
        return best;
    };
    let Some(area_mp) = as_multipolygon(geom) else {
        best.error = AREA_NOT_POLYGON.to_owned();
        return best;
    };
    let area_m2 = geom.unsigned_area();
    let target_area = area_m2 * (target_pct / 100.0);
    if !area_m2.is_finite() || area_m2 <= 1e-6 || !target_area.is_finite() || target_area <= 0.0 {
        best.error = "조사구역 면적과 목표 면적을 계산하지 못했습니다.".to_owned();
        return best;
    }
    let Some(grid) = area_grid(area_mp, azimuth_deg) else {
        best.error = "조사구역 면적과 목표 면적을 계산하지 못했습니다.".to_owned();
        return best;
    };
    best.area_m2 = area_m2;
    let prefix = if target_pct <= 3.5 { "Sp-" } else { "Tr-" };
    let one_l = width * (2.0 * arm_length - width);

    let mut best_area = f64::INFINITY;
    let mut best_spread = 0.0_f64;
    let mut gap_u = MIN_GAP;
    while gap_u <= MAX_GAP {
        let mut reached = false;
        let mut gap_v = MIN_GAP;
        while gap_v <= MAX_GAP {
            if let Ok(cells) = fill(&grid, width, arm_length, arm_bend, gap_u, gap_v, prefix) {
                let candidate_area = (cells.len() as f64) * one_l;
                if candidate_area < target_area {
                    break;
                }
                reached = true;
                let fewer = candidate_area < best_area - one_l * 0.5;
                if fewer || (candidate_area < best_area + one_l * 0.5 && gap_u + gap_v > best_spread) {
                    best_area = candidate_area;
                    best_spread = gap_u + gap_v;
                    best.cells = cells;
                    best.balk = gap_u.min(gap_v);
                }
            }
            gap_v += 1.0;
        }
        if !reached {
            break;
        }
        gap_u += 1.0;
    }
    if best.cells.is_empty() {
        best.error = format!(
            "현재 구역과 방향에서는 팔 {} m ㄱ·ㄴ자 트렌치로 목표 {}%를 채울 수 없습니다. 기존 격자는 유지됩니다.",
            fmt_qstring_arg(arm_length),
            fmt_qstring_arg(target_pct)
        );
        return best;
    }
    number_from_high_side(&mut best.cells, azimuth_deg, prefix);
    best.arm = arm_length;
    best.length = best.cells[0].length;
    best.azimuth_deg = azimuth_deg;
    best.ratio_pct = total_area(&best.cells) / area_m2 * 100.0;
    best
}

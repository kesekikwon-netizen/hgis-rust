//! Overview page, cut marks, label band, and glyph-width right-elision for tiled vector PDFs
//! (`target/cpp-ref/src/core/TilePrint.cpp:104-255`).

use crate::sheet_pdf_export::mm_to_pdf_points;
use crate::sheet_pdf_tiled::{TiledPdfPage, TiledPdfPlan};
use crate::sheet_pdf_vector::{font::EmbeddedFace, text_at, text_at_elided, Run, VectorSheetPdf};

const LABEL_BAND_MM: f64 = 6.0;
const CHECK_BAR_MM: f64 = 50.0;
const ELLIPSIS: char = '…';

fn grid_sheet_number(plan: &TiledPdfPlan<'_>, page: &TiledPdfPage) -> u32 {
    page.row * plan.cols.max(1) + page.col + 1
}

fn grid_total_sheets(plan: &TiledPdfPlan<'_>) -> u32 {
    let grid = plan.rows.saturating_mul(plan.cols);
    if grid > 0 { grid } else { u32::try_from(plan.pages.len()).unwrap_or(1) }
}

/// Formats `value` to 1 decimal place, stripping a trailing `.0`
/// (`TilePrint.cpp:192`, `KaPrintDialog.cpp:64`).
#[must_use]
pub fn format_decimal_1(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_owned()
}

fn char_width_pt(ch: char, size_pt: f64, face: Option<&EmbeddedFace>) -> f64 {
    let advance_em = face
        .and_then(|f| f.cid.get(&ch).and_then(|cid| f.width.get(cid)).copied())
        .map_or_else(|| if ch.is_ascii() { 600.0 } else { 1000.0 }, f64::from);
    (advance_em / 1000.0) * size_pt
}

fn elide_right(text: &str, size_pt: f64, max_w_pt: f64, face: Option<&EmbeddedFace>) -> String {
    if !max_w_pt.is_finite() || max_w_pt <= 0.0 {
        return String::new();
    }
    let full: f64 = text.chars().map(|ch| char_width_pt(ch, size_pt, face)).sum();
    if full <= max_w_pt {
        return text.to_owned();
    }
    let ell_w = char_width_pt(ELLIPSIS, size_pt, face);
    if max_w_pt < ell_w {
        return String::new();
    }
    let budget = max_w_pt - ell_w;
    let mut out = String::new();
    let mut used = 0.0;
    for ch in text.chars() {
        let w = char_width_pt(ch, size_pt, face);
        if used + w > budget {
            break;
        }
        out.push(ch);
        used += w;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push(ELLIPSIS);
    out
}

/// Applies `QFontMetricsF::elidedText(..., Qt::ElideRight, width)` using the embedded TrueType
/// glyph advance widths (`TilePrint.cpp:176-177, 201-202, 251-252`).
pub(super) fn elide_runs(runs: &mut [Run], face: Option<&EmbeddedFace>) {
    for run in runs {
        if let Some(limit) = run.max_width_pt {
            run.text = elide_right(&run.text, run.size, limit, face);
        }
    }
}

// target/cpp-ref/src/core/TilePrint.cpp:181-255
pub(super) fn build_overview_page(doc: &VectorSheetPdf<'_>, plan: &TiledPdfPlan<'_>) -> (String, Vec<Run>) {
    let mut body = String::from("0 0 0 rg 0 0 0 RG\n");
    let mut runs = Vec::new();
    let paper_h = plan.paper_mm[1];
    let [mx, my, mw, mh] = plan.printable_mm;
    let name = if doc.title.trim().is_empty() { "도면" } else { doc.title.trim() };
    text_at_elided(&mut runs, paper_h, mx, my + 1.0, mm_to_pdf_points(6.0), mw, &format!("{name} — 붙이는 순서"));
    let out_w = doc.sheet.width_mm * plan.scale;
    let out_h = doc.sheet.height_mm * plan.scale;
    let orient = if plan.landscape { "가로" } else { "세로" };
    let sheet_word = if plan.sheet_name.is_empty() { "용지" } else { plan.sheet_name };
    let mut summary = format!(
        "{sheet_word} 용지 {}장 ({orient}로 놓고 가로 {}장 × 세로 {}장) · 붙이면 {} × {} cm",
        plan.pages.len(),
        plan.cols,
        plan.rows,
        format_decimal_1(out_w / 10.0),
        format_decimal_1(out_h / 10.0)
    );
    if !plan.paper_scale_text.is_empty() {
        summary.push_str(" · 종이 위 축척 ");
        summary.push_str(plan.paper_scale_text);
    }
    let body_pt = mm_to_pdf_points(3.4);
    text_at_elided(&mut runs, paper_h, mx, my + 10.0, body_pt, mw, &summary);
    let steps = [
        "1. 번호 순서대로 늘어놓습니다. 1번이 왼쪽 위입니다.",
        "2. 각 장의 오른쪽·아래 점선을 따라 자릅니다. 맨 오른쪽 줄과 맨 아래 줄은 그쪽을 자르지 않습니다.",
        "3. 자른 가장자리를 옆 장 그림의 시작선(모서리의 짧은 선)에 맞춰 겹쳐 붙입니다.",
        "4. 각 장 아래의 확인선을 자로 재어 5 cm면 크기가 맞게 찍힌 것입니다.",
    ];
    let line_h = 5.4;
    let steps_top = my + mh - steps.len() as f64 * line_h;
    let box_top = my + 18.0;
    let box_h = steps_top - my - 22.0;
    if box_h > 10.0 {
        let mut ext_w = out_w;
        let mut ext_h = out_h;
        for tile in plan.pages {
            ext_w = ext_w.max(tile.source_mm[0] + tile.source_mm[2]);
            ext_h = ext_h.max(tile.source_mm[1] + tile.source_mm[3]);
        }
        let k = (mw / ext_w.max(1e-6)).min(box_h / ext_h.max(1e-6));
        let ox = mx + (mw - ext_w * k) * 0.5;
        let oy = box_top;
        let draw_s = plan.scale * k;
        let dx = mm_to_pdf_points(ox);
        let dy = mm_to_pdf_points(paper_h - oy - out_h * k);
        let (cx, cy, cw, ch) = (dx, dy, mm_to_pdf_points(out_w * k), mm_to_pdf_points(out_h * k));
        body.push_str(&format!("q {cx:.2} {cy:.2} {cw:.2} {ch:.2} re W n {draw_s:.6} 0 0 {draw_s:.6} {dx:.2} {dy:.2} cm /Fm0 Do Q\n"));
        let pen_w = mm_to_pdf_points(0.4);
        body.push_str(&format!("q {pen_w:.2} w 0.145 0.388 0.922 RG\n"));
        for tile in plan.pages {
            let rx = ox + tile.source_mm[0] * k;
            let ry = oy + tile.source_mm[1] * k;
            let rw = tile.source_mm[2] * k;
            let rh = tile.source_mm[3] * k;
            body.push_str(&format!(
                "{:.2} {:.2} {:.2} {:.2} re S\n",
                mm_to_pdf_points(rx),
                mm_to_pdf_points(paper_h - ry - rh),
                mm_to_pdf_points(rw),
                mm_to_pdf_points(rh)
            ));
            let num_mm = (rw.min(rh) * 0.3).clamp(4.0, 12.0);
            let sheet_no = grid_sheet_number(plan, tile);
            text_at(&mut runs, paper_h, rx + rw * 0.5 - num_mm * 0.3, ry + (rh - num_mm) * 0.5, mm_to_pdf_points(num_mm), &sheet_no.to_string());
        }
        body.push_str("Q\n");
    }
    for (i, step) in steps.iter().enumerate() {
        text_at_elided(&mut runs, paper_h, mx, steps_top + i as f64 * line_h, body_pt, mw, step);
    }
    (body, runs)
}

// target/cpp-ref/src/core/TilePrint.cpp:104-178, 435-454
pub(super) fn build_tile_page(doc: &VectorSheetPdf<'_>, plan: &TiledPdfPlan<'_>, page: &TiledPdfPage) -> (String, Vec<Run>) {
    let mut body = String::new();
    let mut runs = Vec::new();
    let paper_h = plan.paper_mm[1];
    let [tx, ty, cw, ch] = page.target_mm;
    let [sx, sy, _, _] = page.source_mm;
    let vis_w = (doc.sheet.width_mm * plan.scale - sx).clamp(0.0, cw);
    let vis_h = (doc.sheet.height_mm * plan.scale - sy).clamp(0.0, ch);
    if vis_w > 0.0 && vis_h > 0.0 {
        let clip_x = mm_to_pdf_points(tx);
        let clip_y = mm_to_pdf_points(paper_h - ty - vis_h);
        let clip_w = mm_to_pdf_points(vis_w);
        let clip_h = mm_to_pdf_points(vis_h);
        let dx = mm_to_pdf_points(tx - sx);
        let dy = mm_to_pdf_points(paper_h - ty + sy - plan.scale * doc.sheet.height_mm);
        body.push_str(&format!(
            "q {clip_x:.2} {clip_y:.2} {clip_w:.2} {clip_h:.2} re W n {:.6} 0 0 {:.6} {dx:.2} {dy:.2} cm /Fm0 Do Q\n",
            plan.scale, plan.scale
        ));
    }
    if plan.marks {
        draw_cut_marks(&mut body, paper_h, plan, page);
        draw_band(&mut body, &mut runs, paper_h, doc.title, plan, page);
    }
    (body, runs)
}

fn draw_cut_marks(body: &mut String, paper_h: f64, plan: &TiledPdfPlan<'_>, page: &TiledPdfPage) {
    let [tx, ty, cw, ch] = page.target_mm;
    let (w_cut, w_tick) = (mm_to_pdf_points(0.25), mm_to_pdf_points(0.3));
    let (dash_on, dash_off) = (mm_to_pdf_points(2.0), mm_to_pdf_points(1.5));
    body.push_str(&format!("q 0.314 0.314 0.314 RG {w_cut:.2} w [{dash_on:.2} {dash_off:.2}] 0 d\n"));
    if page.col + 1 < plan.cols {
        let x = mm_to_pdf_points(tx + cw - plan.overlap_mm);
        body.push_str(&format!("{x:.2} {:.2} m {x:.2} {:.2} l S\n", mm_to_pdf_points(paper_h - ty), mm_to_pdf_points(paper_h - ty - ch)));
    }
    if page.row + 1 < plan.rows {
        let y = mm_to_pdf_points(paper_h - (ty + ch - plan.overlap_mm));
        body.push_str(&format!("{:.2} {y:.2} m {:.2} {y:.2} l S\n", mm_to_pdf_points(tx), mm_to_pdf_points(tx + cw)));
    }
    body.push_str(&format!("[] 0 d {w_tick:.2} w\n"));
    let len = 5.0;
    if page.col > 0 {
        let x = mm_to_pdf_points(tx);
        body.push_str(&format!("{x:.2} {:.2} m {x:.2} {:.2} l S\n", mm_to_pdf_points(paper_h - ty), mm_to_pdf_points(paper_h - ty - len)));
        body.push_str(&format!("{x:.2} {:.2} m {x:.2} {:.2} l S\n", mm_to_pdf_points(paper_h - (ty + ch - len)), mm_to_pdf_points(paper_h - (ty + ch))));
    }
    if page.row > 0 {
        let y = mm_to_pdf_points(paper_h - ty);
        body.push_str(&format!("{:.2} {y:.2} m {:.2} {y:.2} l S\n", mm_to_pdf_points(tx), mm_to_pdf_points(tx + len)));
        body.push_str(&format!("{:.2} {y:.2} m {:.2} {y:.2} l S\n", mm_to_pdf_points(tx + cw - len), mm_to_pdf_points(tx + cw)));
    }
    body.push_str("Q\n");
}

fn draw_band(body: &mut String, runs: &mut Vec<Run>, paper_h: f64, title: &str, plan: &TiledPdfPlan<'_>, page: &TiledPdfPage) {
    let [tx, ty, cw, ch] = page.target_mm;
    let top = ty + ch + 0.6;
    let h = LABEL_BAND_MM - 0.6;
    let rows = plan.rows.max(1);
    let cols = plan.cols.max(1);
    let cell = 1.4_f64.min((h - 0.4) / f64::from(rows)).min(30.0 / f64::from(cols));
    let map_top = top + (h - cell * f64::from(rows)) * 0.5;
    body.push_str(&format!("q {:.2} w 0.353 0.353 0.353 RG 0.157 0.157 0.157 rg\n", mm_to_pdf_points(0.12)));
    for r in 0..rows {
        for c in 0..cols {
            let op = if r == page.row && c == page.col { "B" } else { "S" };
            body.push_str(&format!(
                "{:.2} {:.2} {:.2} {:.2} re {op}\n",
                mm_to_pdf_points(tx + f64::from(c) * cell),
                mm_to_pdf_points(paper_h - (map_top + f64::from(r + 1) * cell)),
                mm_to_pdf_points(cell),
                mm_to_pdf_points(cell)
            ));
        }
    }
    let map_w = f64::from(cols) * cell;
    let mut text_right = tx + cw;
    if cw - map_w > CHECK_BAR_MM + 70.0 {
        let x0 = tx + cw - CHECK_BAR_MM;
        let x1 = tx + cw;
        let y = mm_to_pdf_points(paper_h - (top + h * 0.72));
        let t = mm_to_pdf_points(1.0);
        body.push_str(&format!("0 0 0 RG {:.2} w\n", mm_to_pdf_points(0.25)));
        body.push_str(&format!("{:.2} {y:.2} m {:.2} {y:.2} l S\n", mm_to_pdf_points(x0), mm_to_pdf_points(x1)));
        body.push_str(&format!("{:.2} {:.2} m {:.2} {:.2} l S\n", mm_to_pdf_points(x0), y - t, mm_to_pdf_points(x0), y + t));
        body.push_str(&format!("{:.2} {:.2} m {:.2} {:.2} l S\n", mm_to_pdf_points(x1), y - t, mm_to_pdf_points(x1), y + t));
        text_at(runs, paper_h, x0 + CHECK_BAR_MM * 0.25, top + 0.2, mm_to_pdf_points(2.2), "5 cm 확인선");
        // TilePrint.cpp:163: reserve 3 mm gap before the 5 cm verification bar.
        text_right = x0 - 3.0;
    }
    body.push_str("Q\n");
    let sheet_no = grid_sheet_number(plan, page);
    let total = grid_total_sheets(plan);
    let mut text = format!("{sheet_no}번 장 ({}행 {}열) / 전체 {total}장", page.row + 1, page.col + 1);
    if !plan.paper_scale_text.is_empty() {
        text.push_str(" · 종이 위 축척 ");
        text.push_str(plan.paper_scale_text);
    }
    if !title.trim().is_empty() {
        text.push_str(" · ");
        text.push_str(title.trim());
    }
    let text_x = tx + map_w + 2.0;
    let max_w = (text_right - text_x).max(0.0);
    text_at_elided(runs, paper_h, text_x, top + 1.2, mm_to_pdf_points(2.6), max_w, &text);
}

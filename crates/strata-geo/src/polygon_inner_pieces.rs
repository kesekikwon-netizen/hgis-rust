//! Inner pieces of one polygon feature: holes and parts nested inside another part
//! (`target/cpp-ref/src/core/PolygonPieces.cpp:1-114`).

use geo::{Area, Contains, Coord, Distance, Euclidean, InteriorPoint, LineString, Point, Polygon};

use crate::polygon_erase::{erased, Rings};

/// One inner outline of a polygon or multipolygon: `ring > 0` is a hole, `ring == 0` is an inner part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InnerPiece {
    pub part: usize,
    pub ring: usize,
}

impl InnerPiece {
    #[must_use]
    pub const fn is_hole(self) -> bool {
        self.ring > 0
    }
}

fn filled(ring: &[[f64; 2]]) -> Polygon<f64> {
    Polygon::new(
        LineString::from(ring.iter().map(|p| Coord { x: p[0], y: p[1] }).collect::<Vec<_>>()),
        Vec::new(),
    )
}

fn has_piece(parts: &[Rings], piece: InnerPiece) -> bool {
    parts
        .get(piece.part)
        .and_then(|rings| rings.get(piece.ring))
        .is_some_and(|ring| ring.len() >= 4)
}

/// True when a larger part's outer shell surrounds `parts[index]` (`PolygonPieces.cpp:31-43`).
fn lies_in_another_part(parts: &[Rings], index: usize) -> bool {
    let Some(shell_ring) = parts.get(index).and_then(|rings| rings.first()) else {
        return false;
    };
    if shell_ring.len() < 4 {
        return false;
    }
    let shell = filled(shell_ring);
    let Some(probe) = shell.interior_point() else {
        return false;
    };
    let area = shell.unsigned_area();
    for (other, rings) in parts.iter().enumerate() {
        if other == index {
            continue;
        }
        let Some(outer) = rings.first().filter(|r| r.len() >= 4) else {
            continue;
        };
        let around = filled(outer);
        if around.unsigned_area() > area && around.contains(&probe) {
            return true;
        }
    }
    false
}

/// Smallest hole or nested part within `tolerance` metres of `point` (`PolygonPieces.cpp:47-69`).
#[must_use]
pub fn inner_piece_at(parts: &[Rings], point: [f64; 2], tolerance: f64) -> Option<InnerPiece> {
    if !point[0].is_finite() || !point[1].is_finite() || !tolerance.is_finite() || tolerance < 0.0 {
        return None;
    }
    let probe = Point::new(point[0], point[1]);
    let mut best: Option<InnerPiece> = None;
    let mut best_area = f64::INFINITY;
    let mut consider = |ring: &[[f64; 2]], part: usize, ring_index: usize| {
        if ring.len() < 4 {
            return;
        }
        let shape = filled(ring);
        let distance = Euclidean.distance(&shape, &probe);
        if !distance.is_finite() || distance > tolerance {
            return;
        }
        let area = shape.unsigned_area();
        if area < best_area {
            best_area = area;
            best = Some(InnerPiece { part, ring: ring_index });
        }
    };
    for (part, rings) in parts.iter().enumerate() {
        for (ring_index, ring) in rings.iter().enumerate().skip(1) {
            consider(ring, part, ring_index);
        }
        if parts.len() > 1 && lies_in_another_part(parts, part) {
            if let Some(outer) = rings.first() {
                consider(outer, part, 0);
            }
        }
    }
    best
}

/// Filled single polygon representing `piece` (`PolygonPieces.cpp:71-75`).
#[must_use]
pub fn outline(parts: &[Rings], piece: InnerPiece) -> Option<Rings> {
    if !has_piece(parts, piece) {
        return None;
    }
    Some(vec![parts[piece.part][piece.ring].clone()])
}

/// Returns `parts` with `piece` removed (removing a hole also drops islands inside it; `PolygonPieces.cpp:77-100`).
#[must_use]
pub fn without_piece(parts: &[Rings], piece: InnerPiece) -> Option<Vec<Rings>> {
    if !has_piece(parts, piece) {
        return None;
    }
    let mut out = parts.to_vec();
    if !piece.is_hole() {
        if out.len() < 2 {
            return None;
        }
        out.remove(piece.part);
        return Some(out);
    }
    let hole = filled(&parts[piece.part][piece.ring]);
    let hole_area = hole.unsigned_area();
    let mut islands = Vec::new();
    for (part, rings) in parts.iter().enumerate() {
        if part == piece.part {
            continue;
        }
        let Some(outer) = rings.first().filter(|r| r.len() >= 4) else {
            continue;
        };
        let shell = filled(outer);
        let Some(probe) = shell.interior_point() else {
            continue;
        };
        if shell.unsigned_area() < hole_area && hole.contains(&probe) {
            islands.push(part);
        }
    }
    out[piece.part].remove(piece.ring);
    for idx in islands.into_iter().rev() {
        out.remove(idx);
    }
    Some(out)
}

/// Removes an inner part and cuts its outline out of the remaining parts (`PolygonPieces.cpp:102-112`).
#[must_use]
pub fn with_piece_cut_out(parts: &[Rings], piece: InnerPiece) -> Option<Vec<Rings>> {
    if piece.is_hole() {
        return None;
    }
    let cutter = outline(parts, piece)?;
    let rest = without_piece(parts, piece)?;
    let cut = erased(&rest, &[cutter]);
    (!cut.is_empty()).then_some(cut)
}

#[cfg(test)]
#[path = "polygon_inner_pieces_tests.rs"]
mod tests;

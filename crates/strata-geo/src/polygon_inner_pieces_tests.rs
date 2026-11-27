//! Ported from `target/cpp-ref/tests/test_polygon_pieces.cpp:40-171` (6 cases).

use crate::polygon_erase::Rings;
use crate::polygon_inner_pieces::{inner_piece_at, outline, with_piece_cut_out, without_piece, InnerPiece};

fn square_ring(x: f64, y: f64, size: f64) -> Vec<[f64; 2]> {
    vec![[x, y], [x + size, y], [x + size, y + size], [x, y + size], [x, y]]
}

fn holed() -> Vec<Rings> {
    vec![vec![square_ring(200_010.0, 450_010.0, 60.0), square_ring(200_030.0, 450_030.0, 10.0)]]
}

fn nested() -> Vec<Rings> {
    vec![vec![square_ring(200_010.0, 450_010.0, 60.0)], vec![square_ring(200_030.0, 450_030.0, 10.0)]]
}

fn ring_area(r: &[[f64; 2]]) -> f64 {
    (r.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>() * 0.5).abs()
}

fn parts_area(parts: &[Rings]) -> f64 {
    parts
        .iter()
        .map(|rings| {
            let outer = rings.first().map_or(0.0, |r| ring_area(r));
            let holes: f64 = rings.iter().skip(1).map(|r| ring_area(r)).sum();
            outer - holes
        })
        .sum()
}

fn ring_count(parts: &[Rings]) -> usize {
    parts.iter().map(Vec::len).sum()
}

/// 1. `test_polygon_pieces.cpp:43-57` (`holeIsFoundAndFilled`)
#[test]
fn polygon_inner_pieces_hole_is_found_and_filled() {
    let g = holed();
    assert_eq!(inner_piece_at(&g, [200_035.0, 450_035.0], 0.5), Some(InnerPiece { part: 0, ring: 1 }));
    assert_eq!(inner_piece_at(&g, [200_015.0, 450_015.0], 0.5), None);
    assert_eq!(inner_piece_at(&g, [200_029.8, 450_035.0], 0.5), Some(InnerPiece { part: 0, ring: 1 }));
    assert_eq!(inner_piece_at(&g, [200_029.8, 450_035.0], 0.1), None);
    let out = outline(&g, InnerPiece { part: 0, ring: 1 }).expect("outline");
    assert!((parts_area(&[out]) - 100.0).abs() < 1e-6);

    let filled = without_piece(&g, InnerPiece { part: 0, ring: 1 }).expect("filled");
    assert!((parts_area(&filled) - 3600.0).abs() < 1e-6);
    assert_eq!(ring_count(&filled), 1);
    assert_eq!(filled.len(), 1);
    assert!(with_piece_cut_out(&g, InnerPiece { part: 0, ring: 1 }).is_none());
}

/// 2. `test_polygon_pieces.cpp:59-75` (`innerPartIsRemovedOrCutOut`)
#[test]
fn polygon_inner_pieces_inner_part_is_removed_or_cut_out() {
    let g = nested();
    let piece = inner_piece_at(&g, [200_035.0, 450_035.0], 0.5).expect("inner part");
    assert_eq!(piece, InnerPiece { part: 1, ring: 0 });
    assert_eq!(inner_piece_at(&g, [200_015.0, 450_015.0], 0.5), None);

    let without = without_piece(&g, piece).expect("without");
    assert_eq!(without.len(), 1);
    assert!((parts_area(&without) - 3600.0).abs() < 1e-6);

    let cut = with_piece_cut_out(&g, piece).expect("cut");
    assert!((parts_area(&cut) - 3500.0).abs() < 1e-6);
    assert_eq!(ring_count(&cut), 2);
}

/// 3. `test_polygon_pieces.cpp:77-84` (`smallestPieceWinsWhenPartsAreStacked`)
#[test]
fn polygon_inner_pieces_smallest_wins_when_stacked() {
    let g = vec![
        vec![square_ring(200_010.0, 450_010.0, 60.0)],
        vec![square_ring(200_020.0, 450_020.0, 30.0)],
        vec![square_ring(200_030.0, 450_030.0, 10.0)],
    ];
    assert_eq!(inner_piece_at(&g, [200_035.0, 450_035.0], 0.5), Some(InnerPiece { part: 2, ring: 0 }));
    assert_eq!(inner_piece_at(&g, [200_023.0, 450_023.0], 0.5), Some(InnerPiece { part: 1, ring: 0 }));
    let without = without_piece(&g, InnerPiece { part: 1, ring: 0 }).expect("without middle");
    assert_eq!(without.len(), 2);
}

/// 4. `test_polygon_pieces.cpp:86-100` (`separatePartsAndStalePiecesAreLeftAlone`)
#[test]
fn polygon_inner_pieces_separate_parts_and_stale_indices() {
    let apart = vec![
        vec![square_ring(200_010.0, 450_010.0, 20.0)],
        vec![square_ring(200_050.0, 450_010.0, 20.0)],
    ];
    assert_eq!(inner_piece_at(&apart, [200_055.0, 450_015.0], 0.5), None);
    let single = vec![vec![square_ring(200_010.0, 450_010.0, 60.0)]];
    assert!(without_piece(&single, InnerPiece { part: 0, ring: 0 }).is_none());
    assert!(without_piece(&holed(), InnerPiece { part: 0, ring: 2 }).is_none());
    assert!(outline(&holed(), InnerPiece { part: 3, ring: 0 }).is_none());
    assert!(with_piece_cut_out(&apart, InnerPiece { part: 5, ring: 0 }).is_none());
    assert!(inner_piece_at(&[], [200_030.0, 450_030.0], 1.0).is_none());
}

/// 5. `test_polygon_pieces.cpp:102-116` (`islandGoesWithItsHole`)
#[test]
fn polygon_inner_pieces_island_goes_with_its_hole() {
    let g = vec![
        vec![square_ring(200_010.0, 450_010.0, 60.0), square_ring(200_020.0, 450_020.0, 30.0)],
        vec![square_ring(200_030.0, 450_030.0, 10.0)],
    ];
    assert_eq!(inner_piece_at(&g, [200_035.0, 450_035.0], 0.5), Some(InnerPiece { part: 1, ring: 0 }));
    assert_eq!(inner_piece_at(&g, [200_023.0, 450_023.0], 0.5), Some(InnerPiece { part: 0, ring: 1 }));
    let filled = without_piece(&g, InnerPiece { part: 0, ring: 1 }).expect("fill hole");
    assert_eq!(filled.len(), 1);
    assert_eq!(ring_count(&filled), 1);
    assert!((parts_area(&filled) - 3600.0).abs() < 1e-6);

    let no_island = without_piece(&g, InnerPiece { part: 1, ring: 0 }).expect("drop island");
    assert_eq!(ring_count(&no_island), 2);
    assert!((parts_area(&no_island) - 2700.0).abs() < 1e-6);
}

/// 6. `test_polygon_pieces.cpp:118-170` (geometry-level check: hole cut into an edit-buffer shape is picked as hole)
#[test]
fn polygon_inner_pieces_newly_cut_hole_is_picked_before_save() {
    let before = vec![vec![square_ring(200_010.0, 450_010.0, 60.0)]];
    assert_eq!(inner_piece_at(&before, [200_035.0, 450_035.0], 0.5), None);
    let after_cut = holed();
    let hit = inner_piece_at(&after_cut, [200_035.0, 450_035.0], 0.5).expect("newly cut hole");
    assert_eq!(hit, InnerPiece { part: 0, ring: 1 });
    assert!(hit.is_hole());
    let restored = without_piece(&after_cut, hit).expect("fill newly cut hole");
    assert!((parts_area(&restored) - 3600.0).abs() < 1e-6);
}

//! Offline MBTiles tile-pack math and SQLite writer (`target/cpp-ref/src/core/TilePackService.cpp:25-51`).
//! Uses pure WebMercator XYZ tile-grid arithmetic (the scheme definition itself) and `rusqlite`
//! to write an MBTiles 1.3 SQLite database in one transaction with TMS row inversion (`(1 << z) - 1 - y`).
//! Atomic replacement uses a unique temp sibling and rollback backup so an existing file survives failure.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use rusqlite::{params, Connection};

use crate::basemap_fetch::{cached_tile_in, looks_like_image, tile_cache_dir, tile_cache_path_in};
use crate::basemap_tiles::{tile_url, TileKind};

use super::offline_policy::referer_for_url;

/// Half the side of the EPSG:3857 world square in metres (`TilePackService.cpp:26`).
pub(crate) const WEB_MERCATOR_HALF_WORLD: f64 = 20_037_508.342_789_244;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Metres per pixel at zoom `z` for 256 px tiles (`TilePackService.cpp:28-32`).
pub(crate) fn resolution_at_zoom(z: u8) -> f64 {
    (WEB_MERCATOR_HALF_WORLD * 2.0) / (256.0 * f64::from(1_u32 << u32::from(z.min(22))))
}

/// Converts a finite value into a clamped tile index in `0..=last` (`last < 2^22`) without lossy `as` casts.
fn checked_tile_index(val: f64, last: u32) -> Option<u32> {
    if !val.is_finite() {
        return None;
    }
    let clamped = val.floor().clamp(0.0, f64::from(last));
    let mut rem = clamped;
    let mut idx = 0_u32;
    for bit in (0..22_u32).rev() {
        let weight = f64::from(1_u32 << bit);
        if rem >= weight {
            idx |= 1_u32 << bit;
            rem -= weight;
        }
    }
    Some(idx.min(last))
}

/// XYZ tile range `(c0, r0, c1, r1)` covering EPSG:3857 bbox `[min_x, min_y, max_x, max_y]`.
/// XYZ origin is top-left (`y` increases south).
pub(crate) fn xyz_tile_range(bbox_3857: [f64; 4], z: u8) -> Option<(u32, u32, u32, u32)> {
    let [min_x, min_y, max_x, max_y] = bbox_3857;
    if !bbox_3857.iter().all(|v| v.is_finite()) || max_x <= min_x || max_y <= min_y {
        return None;
    }
    let half = WEB_MERCATOR_HALF_WORLD;
    let n_u32 = 1_u32 << u32::from(z.min(22));
    let last = n_u32 - 1;
    let span = (half * 2.0) / f64::from(n_u32);
    let c0 = checked_tile_index((min_x + half) / span, last)?;
    let c1 = checked_tile_index((max_x + half) / span, last)?;
    let r0 = checked_tile_index((half - max_y) / span, last)?;
    let r1 = checked_tile_index((half - min_y) / span, last)?;
    Some((c0, r0, c1, r1))
}

/// Total XYZ tile count across `min_zoom..=max_zoom` (`TilePackService.cpp:34-51`).
pub(crate) fn tile_count(bbox_3857: [f64; 4], min_zoom: u8, max_zoom: u8) -> i64 {
    let (lo, hi) = if min_zoom <= max_zoom { (min_zoom, max_zoom) } else { (max_zoom, min_zoom) };
    let mut total = 0_i64;
    for z in lo..=hi.min(22) {
        let Some((c0, r0, c1, r1)) = xyz_tile_range(bbox_3857, z) else {
            return 0;
        };
        total += i64::from(c1 - c0 + 1) * i64::from(r1 - r0 + 1);
    }
    total
}

/// Options for writing an MBTiles pack.
#[derive(Debug, Clone)]
pub(crate) struct PackOptions {
    pub(crate) name: String,
    pub(crate) bbox_3857: [f64; 4],
    pub(crate) min_zoom: u8,
    pub(crate) max_zoom: u8,
    pub(crate) jpeg: bool,
}

fn unique_sibling(path: &Path, suffix: &str) -> PathBuf {
    let pid = std::process::id();
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let stem = path.file_name().and_then(|s| s.to_str()).unwrap_or("pack.mbtiles");
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    parent.join(format!("{stem}.{pid}.{seq}.{suffix}"))
}

/// Replaces `out_path` with `tmp_path` without pre-deleting an existing file permanently:
/// moves the old file to a rollback backup, renames `tmp_path` into place, and restores the backup on error.
fn replace_file_atomically(tmp_path: &Path, out_path: &Path) -> Result<(), String> {
    if !out_path.exists() {
        return std::fs::rename(tmp_path, out_path)
            .map_err(|_| "받은 지도를 저장하지 못했습니다. 저장 공간을 확인하세요. 기존 파일은 유지됩니다.".to_owned());
    }
    let backup = unique_sibling(out_path, "bak");
    std::fs::rename(out_path, &backup)
        .map_err(|_| "기존 배경지도 파일을 교체할 수 없습니다. 파일이 다른 프로그램에서 열려 있는지 확인하세요. 기존 파일은 유지됩니다.".to_owned())?;
    match std::fs::rename(tmp_path, out_path) {
        Ok(()) => {
            let _ = std::fs::remove_file(&backup);
            Ok(())
        }
        Err(_) => {
            let _ = std::fs::rename(&backup, out_path);
            Err("받은 지도를 저장하지 못했습니다. 저장 공간을 확인하세요. 기존 파일은 유지됩니다.".to_owned())
        }
    }
}

/// Writes an MBTiles 1.3 SQLite file atomically via a unique temp sibling using `fetcher`.
/// `fetcher(z, x, y)` returns raw JPEG/PNG tile bytes or `None` when missing/offline.
pub(crate) fn build_mbtiles_pack_with<F>(
    opt: &PackOptions,
    out_path: &Path,
    cancel: &AtomicBool,
    fetcher: F,
) -> Result<usize, String>
where
    F: Fn(u8, u32, u32) -> Option<Vec<u8>>,
{
    if cancel.load(Ordering::Relaxed) {
        return Err("배경지도 내려받기를 취소했습니다. 기존 파일은 유지됩니다.".to_owned());
    }
    if tile_count(opt.bbox_3857, opt.min_zoom, opt.max_zoom) <= 0 {
        return Err("범위가 비었습니다. 조사구역을 먼저 그리세요.".to_owned());
    }
    let parent = out_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|_| "저장 폴더를 만들지 못했습니다. 폴더 권한과 남은 공간을 확인하세요.".to_owned())?;
    let tmp_path = unique_sibling(out_path, "tmp");

    let written = match write_sqlite_pack(&tmp_path, opt, cancel, fetcher) {
        Ok(n) => n,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e);
        }
    };
    if written == 0 {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("저장할 수 있는 타일이 없습니다. 인터넷 연결 또는 캐시를 확인하세요.".to_owned());
    }
    {
        let check = Connection::open(&tmp_path)
            .map_err(|_| "받은 배경지도 파일을 다시 읽지 못했습니다. 기존 파일은 유지됩니다.".to_owned())?;
        let count: i64 = check
            .query_row("SELECT COUNT(*) FROM tiles", [], |r| r.get(0))
            .map_err(|_| "받은 배경지도 파일을 다시 읽지 못했습니다. 기존 파일은 유지됩니다.".to_owned())?;
        if count <= 0 {
            let _ = std::fs::remove_file(&tmp_path);
            return Err("받은 배경지도 파일이 비어 있습니다. 기존 파일은 유지됩니다.".to_owned());
        }
    }
    if let Err(err) = replace_file_atomically(&tmp_path, out_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(written)
}

fn write_sqlite_pack<F>(
    tmp_path: &Path,
    opt: &PackOptions,
    cancel: &AtomicBool,
    fetcher: F,
) -> Result<usize, String>
where
    F: Fn(u8, u32, u32) -> Option<Vec<u8>>,
{
    let mut conn = Connection::open(tmp_path)
        .map_err(|_| "배경지도 저장 파일을 열지 못했습니다. 폴더 권한과 남은 공간을 확인하세요.".to_owned())?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS metadata (name TEXT, value TEXT);
         CREATE TABLE IF NOT EXISTS tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB);
         CREATE UNIQUE INDEX IF NOT EXISTS tile_index ON tiles (zoom_level, tile_column, tile_row);",
    )
    .map_err(|_| "MBTiles 구조를 만들지 못했습니다.".to_owned())?;

    let tx = conn
        .transaction()
        .map_err(|_| "MBTiles 트랜잭션을 시작하지 못했습니다.".to_owned())?;
    let fmt = if opt.jpeg { "jpg" } else { "png" };
    let min_z = opt.min_zoom.to_string();
    let max_z = opt.max_zoom.to_string();
    for (k, v) in [
        ("name", opt.name.as_str()),
        ("type", "baselayer"),
        ("version", "1.3"),
        ("format", fmt),
        ("minzoom", min_z.as_str()),
        ("maxzoom", max_z.as_str()),
    ] {
        tx.execute("INSERT INTO metadata (name, value) VALUES (?1, ?2)", params![k, v])
            .map_err(|_| "MBTiles 메타데이터를 쓰지 못했습니다.".to_owned())?;
    }

    let mut written = 0_usize;
    let (lo, hi) = (opt.min_zoom.min(opt.max_zoom), opt.max_zoom.max(opt.min_zoom).min(22));
    for z in lo..=hi {
        let Some((c0, r0, c1, r1)) = xyz_tile_range(opt.bbox_3857, z) else { continue };
        let max_row = (1_u32 << u32::from(z)) - 1;
        for y in r0..=r1 {
            for x in c0..=c1 {
                if cancel.load(Ordering::Relaxed) {
                    return Err("배경지도 내려받기를 취소했습니다. 기존 파일은 유지됩니다.".to_owned());
                }
                if let Some(bytes) = fetcher(z, x, y) {
                    if !bytes.is_empty() {
                        // MBTiles 1.3 stores TMS row order (origin at south-west).
                        let tms_y = max_row.saturating_sub(y);
                        tx.execute(
                            "INSERT OR REPLACE INTO tiles (zoom_level, tile_column, tile_row, tile_data) VALUES (?1, ?2, ?3, ?4)",
                            params![i64::from(z), i64::from(x), i64::from(tms_y), bytes],
                        )
                        .map_err(|_| "타일을 MBTiles에 저장하지 못했습니다.".to_owned())?;
                        written += 1;
                    }
                }
            }
        }
    }
    tx.commit()
        .map_err(|_| "MBTiles 트랜잭션을 완료하지 못했습니다.".to_owned())?;
    Ok(written)
}

/// Builds the curl command for offline tile saving (`BasemapPolicy.h:122-127`):
/// sends `Referer: https://localhost` ONLY for VWorld URLs; all other hosts get the honest app User-Agent.
pub(crate) fn offline_tile_curl(url: &str, dest: &Path) -> Command {
    let mut cmd = Command::new("curl");
    strata_types::process::no_window(&mut cmd);
    let referer = referer_for_url(url);
    cmd.args(["-sS", "-L", "--max-time", "12"]);
    if !referer.is_empty() {
        cmd.args(["-H", &format!("Referer: {referer}")]);
    }
    let agent = concat!("User-Agent: Strata/", env!("CARGO_PKG_VERSION"), " (desktop GIS)");
    cmd.args(["-H", agent, "-o"]).arg(dest);
    cmd
}

/// Offline-safe tile loader: checks disk cache first, and only fetches via `offline_tile_curl`
/// when `strata_net::network::is_allowed()` is true (`STRATA_OFFLINE=1` performs zero HTTP).
pub(crate) fn load_tile_bytes(kind: TileKind, key: &str, z: u8, x: u32, y: u32) -> Option<Vec<u8>> {
    if !kind.is_xyz() {
        return None;
    }
    let root = tile_cache_dir();
    if let Some(hit) = cached_tile_in(&root, kind, z, x, y) {
        return std::fs::read(hit).ok();
    }
    if !strata_net::network::is_allowed() {
        return None;
    }
    let url = tile_url(kind, key, z, x, y);
    if url.is_empty() {
        return None;
    }
    let dest = tile_cache_path_in(&root, kind, z, x, y);
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let out = strata_net::curl_stdin::output_with_url_on_stdin(offline_tile_curl(&url, &dest), &url);
    if !matches!(out, Ok(o) if o.status.success()) {
        return None;
    }
    match std::fs::read(&dest) {
        Ok(bytes) if looks_like_image(&bytes) => Some(bytes),
        _ => {
            let _ = std::fs::remove_file(&dest);
            None
        }
    }
}

//! 배경지도 타일을 실제로 내려받아 디스크에 캐시한다.
//!
//! C++ 은 QGIS 가 타일을 받아 그리지만 Rust 는 직접 받아야 한다.
//! `curl` 을 쓴다(이 저장소의 다른 HTTP 코드와 같은 방식 — `heritage_http` 참조).
//! 받은 파일은 `%LOCALAPPDATA%\ka-hgis\tiles\<종류>\<z>\<x>\<y>.<ext>` 에 캐시한다.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use crate::basemap_tiles::{tile_url, TileKind};

static PART_SEQ: AtomicU64 = AtomicU64::new(0);

/// 캐시 폴더(없으면 만든다).
#[must_use]
pub fn tile_cache_dir() -> PathBuf {
    static CACHED: OnceLock<PathBuf> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let base = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            base.join("ka-hgis").join("tiles")
        })
        .clone()
}

/// 현재 VWorld 키(설정에서 읽는다).
#[must_use]
pub fn current_key() -> String {
    strata_secrets::vworld::VworldSettings::load_api_key()
}

/// 텍스처 이름에 쓸 짧은 종류 키.
#[must_use]
pub fn tile_filename_key(kind: TileKind) -> &'static str {
    kind_dir(kind)
}

fn kind_dir(kind: TileKind) -> &'static str {
    match kind {
        TileKind::Satellite => "satellite",
        TileKind::Base => "base",
        TileKind::Cadastral => "cadastral",
        TileKind::Daedongyeojido => "daedongyeojido",
        // Not `opentopomap`: that folder of the first builds holds notice pictures ("Generic referrer
        // detected") the service sent before the request named the program honestly (`tile_curl_for`).
        TileKind::Terrain => "opentopomap-2",
        TileKind::History1919 => "history-1919",
    }
}

fn ext_for(kind: TileKind) -> &'static str {
    match kind {
        TileKind::Satellite => "jpeg",
        TileKind::Base | TileKind::Cadastral | TileKind::Daedongyeojido | TileKind::Terrain | TileKind::History1919 => "png",
    }
}

/// 캐시 경로.
#[cfg(test)]
#[must_use]
pub fn tile_cache_path(kind: TileKind, z: u8, x: u32, y: u32) -> PathBuf {
    tile_cache_path_in(&tile_cache_dir(), kind, z, x, y)
}

pub(crate) fn tile_cache_path_in(root: &Path, kind: TileKind, z: u8, x: u32, y: u32) -> PathBuf {
    root.join(kind_dir(kind))
        .join(z.to_string())
        .join(x.to_string())
        .join(format!("{y}.{}", ext_for(kind)))
}

/// 파일이 진짜 이미지인지 앞 2~4 바이트로 확인한다.
/// VWorld 는 키가 만료되면 HTTP 200 + XML 오류를 주므로 이 검사가 필수다.
#[must_use]
pub fn looks_like_image(bytes: &[u8]) -> bool {
    bytes.len() > 16
        && (bytes.starts_with(&[0xFF, 0xD8])          // JPEG
            || bytes.starts_with(&[0x89, b'P', b'N', b'G']) // PNG
            || bytes.starts_with(b"GIF8")
            || (bytes.starts_with(b"RIFF") && bytes.len() > 12 && &bytes[8..12] == b"WEBP"))
}

struct PartFileGuard {
    path: PathBuf,
    armed: bool,
}

impl PartFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PartFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn part_path_for(dest: &Path) -> PathBuf {
    let seq = PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut name = dest.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
    name.push(format!(".p{}.{seq}.part", std::process::id()));
    dest.with_file_name(name)
}

fn file_has_image_magic(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() <= 16 {
        return false;
    }
    let mut buf = [0u8; 32];
    let mut read = 0usize;
    while read < buf.len() {
        match file.read(&mut buf[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
    looks_like_image(&buf[..read])
}

fn commit_part_tile(part: &mut PartFileGuard, dest: &Path) -> Option<PathBuf> {
    if !file_has_image_magic(part.path()) {
        return None;
    }
    if std::fs::rename(part.path(), dest).is_ok() {
        part.disarm();
        return Some(dest.to_path_buf());
    }
    // On Windows a sibling worker may have published a valid tile first or left a stale target.
    if dest.is_file() && file_has_image_magic(dest) {
        return Some(dest.to_path_buf());
    }
    let _ = std::fs::remove_file(dest);
    if std::fs::rename(part.path(), dest).is_ok() {
        part.disarm();
        return Some(dest.to_path_buf());
    }
    None
}

/// 캐시에 이미 있으면 그 경로를, 없으면 `None`.
pub(crate) fn cached_tile_in(root: &Path, kind: TileKind, z: u8, x: u32, y: u32) -> Option<PathBuf> {
    let p = tile_cache_path_in(root, kind, z, x, y);
    if p.is_file() {
        // 크기가 0 이거나 XML 오류가 저장돼 있으면 버린다.
        if file_has_image_magic(&p) {
            return Some(p);
        }
        let _ = std::fs::remove_file(&p);
    }
    None
}

/// 타일 한 장을 내려받아 캐시에 저장하고 경로를 돌려준다.
///
/// 네트워크가 없거나 키가 만료되면 `None`. 화면은 그 타일만 비고 나머지는 그려진다.
pub fn fetch_tile(kind: TileKind, key: &str, z: u8, x: u32, y: u32) -> Option<PathBuf> {
    fetch_tile_in(&tile_cache_dir(), kind, key, z, x, y)
}

pub(crate) fn fetch_tile_in(
    root: &Path,
    kind: TileKind,
    key: &str,
    z: u8,
    x: u32,
    y: u32,
) -> Option<PathBuf> {
    if !kind.is_xyz() {
        return None;
    }
    if let Some(hit) = cached_tile_in(root, kind, z, x, y) {
        return Some(hit);
    }
    if crate::shutdown_hub::ShutdownHub::global().is_cancelled() || !strata_net::network::is_allowed() {
        return None;
    }
    let url = tile_url(kind, key, z, x, y);
    if url.is_empty() {
        return None;
    }
    let dest = tile_cache_path_in(root, kind, z, x, y);
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut part = PartFileGuard::new(part_path_for(&dest));
    if !run_curl(kind, &url, part.path()) || crate::shutdown_hub::ShutdownHub::global().is_cancelled() {
        return None;
    }
    commit_part_tile(&mut part, &dest)
}

/// 타일 받기 curl 명령(주소 없이). VWorld 는 Referer 를 인증에 쓰므로 반드시 보낸다.
pub(crate) fn tile_curl(dest: &Path) -> Command {
    let mut cmd = Command::new("curl");
    strata_types::process::no_window(&mut cmd);
    cmd.args(["-sS", "-L", "--max-time", "12", "-H", "Referer: https://localhost", "-H", "User-Agent: Mozilla/5.0", "-o"]).arg(dest);
    cmd
}

/// The fetch command of one tile kind. The terrain tiles come from a volunteer-run service: it is told which
/// program asks, and gets no made-up Referer (docs/RUST_PLAN.md 2.8). Every other kind keeps `tile_curl`.
pub(crate) fn tile_curl_for(kind: TileKind, dest: &Path) -> Command {
    if !matches!(kind, TileKind::Terrain | TileKind::History1919) {
        return tile_curl(dest);
    }
    let mut cmd = Command::new("curl");
    strata_types::process::no_window(&mut cmd);
    let agent = concat!("User-Agent: Strata/", env!("CARGO_PKG_VERSION"), " (desktop GIS)");
    cmd.args(["-sS", "-L", "--max-time", "12", "-H", agent, "-o"]).arg(dest);
    cmd
}

/// curl 로 받아 `.part` 파일로 쓴다. 키가 든 주소는 명령줄이 아니라 표준입력으로 준다(SEC1).
fn run_curl(kind: TileKind, url: &str, dest: &Path) -> bool {
    if !strata_net::network::is_allowed() || crate::shutdown_hub::ShutdownHub::global().is_cancelled() {
        return false;
    }
    let out = strata_net::curl_stdin::output_with_url_on_stdin_until(
        tile_curl_for(kind, dest),
        url,
        &|| crate::shutdown_hub::ShutdownHub::global().is_cancelled(),
    );
    matches!(out, Ok(Some(o)) if o.status.success())
}

#[cfg(test)]
mod sec1_tests {
    use std::path::Path;

    /// SEC1 — 위성 타일·지적 WMS 받기의 curl 명령줄에는 「key=」·키 값이 없다(주소는 표준입력으로). 가짜 키만.
    #[test]
    fn keyed_urls_stay_off_the_command_line() {
        const FAKE: &str = "FAKE-TEST-KEY-0000";
        let dest = Path::new("tile.png");
        let tile = format!("https://api.vworld.kr/req/wmts/1.0.0/{FAKE}/Satellite/18/1/2.jpeg");
        let wms = format!("https://api.vworld.kr/req/wms?SERVICE=WMS&KEY={FAKE}&key={FAKE}&crs=EPSG:3857");
        for (cmd, url) in [(super::tile_curl(dest), tile), (crate::basemap_cadastral::cadastral_curl(dest), wms)] {
            let (cmd, config) = strata_net::curl_stdin::with_url_on_stdin(cmd, &url);
            let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            assert!(args.iter().all(|a| !a.to_ascii_lowercase().contains("key=") && !a.contains(FAKE)), "{args:?}");
            assert!(config.contains(FAKE));
        }
    }

    #[test]
    fn atomic_part_commit_publishes_valid_image_and_drops_corrupt_part() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("42.png");
        let bad_part = super::part_path_for(&dest);
        {
            let mut guard = super::PartFileGuard::new(bad_part.clone());
            std::fs::write(guard.path(), b"<?xml version=\"1.0\"?><Error/>").expect("write bad");
            assert_eq!(super::commit_part_tile(&mut guard, &dest), None);
        }
        assert!(!bad_part.exists() && !dest.exists(), "corrupt .part must be removed on drop");
        for magic in [b"\x89PNG\r\n\x1a\n0123456789".as_slice(), b"\xff\xd8\xff\xe0012345678901234", b"RIFF0000WEBP0123456789"] {
            let _ = std::fs::remove_file(&dest);
            let good_part = super::part_path_for(&dest);
            let mut guard = super::PartFileGuard::new(good_part.clone());
            std::fs::write(guard.path(), magic).expect("write good");
            assert_eq!(super::commit_part_tile(&mut guard, &dest), Some(dest.clone()));
            drop(guard);
            assert!(!good_part.exists() && dest.is_file());
        }
    }
}

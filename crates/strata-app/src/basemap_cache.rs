//! GPU texture caches for XYZ basemap tiles and VWorld cadastral tiles.

use std::collections::{HashMap, HashSet};

use eframe::egui;

use crate::basemap_cadastral_jobs::{CadKey, TexKey};
use crate::basemap_tiles::TileKind;

/// 타일 텍스처 캐시. egui::TextureHandle 은 Debug 가 아니므로 직접 구현한다.
#[derive(Clone, Default)]
pub struct TileTextureCache(pub HashMap<TexKey, egui::TextureHandle>);

impl std::fmt::Debug for TileTextureCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TileTextureCache").field("len", &self.0.len()).finish()
    }
}

impl TileTextureCache {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }
    #[must_use]
    pub fn get(&self, k: &TexKey) -> Option<&egui::TextureHandle> {
        self.0.get(k)
    }
    pub fn insert(&mut self, k: TexKey, v: egui::TextureHandle) {
        self.0.insert(k, v);
    }
    /// Drops the textures of the given kinds that are not in `keep`. The other kinds share this store and stay.
    pub fn retain_kinds(&mut self, kinds: &[TileKind], keep: &HashSet<TexKey>) {
        self.0.retain(|k, _| !kinds.contains(&k.0) || keep.contains(k));
    }
}

/// 지적 타일 `(z, x, y)` 별 텍스처 캐시.
#[derive(Clone, Default)]
pub struct CadastralCellCache(pub HashMap<CadKey, egui::TextureHandle>);

impl std::fmt::Debug for CadastralCellCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CadastralCellCache").field("len", &self.0.len()).finish()
    }
}

impl CadastralCellCache {
    #[must_use]
    pub fn get(&self, k: &CadKey) -> Option<&egui::TextureHandle> {
        self.0.get(k)
    }
    pub fn insert(&mut self, k: CadKey, v: egui::TextureHandle) {
        self.0.insert(k, v);
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn retain_keys(&mut self, keep: &HashSet<CadKey>) {
        self.0.retain(|k, _| keep.contains(k));
    }
}

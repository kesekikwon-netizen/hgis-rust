//! GPU texture caches for XYZ basemap tiles and VWorld cadastral tiles with per-kind LRU eviction.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use eframe::egui;

use crate::basemap_cadastral_jobs::{CadKey, TexKey};
use crate::basemap_tiles::TileKind;

#[derive(Clone)]
pub struct TileLru<K: Eq + Hash> {
    tick: u64,
    last_used: HashMap<K, u64>,
}

impl<K: Eq + Hash> Default for TileLru<K> {
    fn default() -> Self {
        Self { tick: 0, last_used: HashMap::new() }
    }
}

impl<K: Copy + Eq + Hash> TileLru<K> {
    fn bump(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1).max(1);
        self.tick
    }

    fn touch_one(&mut self, k: K) {
        let t = self.bump();
        self.last_used.insert(k, t);
    }

    fn touch_set(&mut self, used: &HashSet<K>) {
        if used.is_empty() {
            return;
        }
        let t = self.bump();
        for &k in used {
            self.last_used.insert(k, t);
        }
    }

    fn age(&self, k: &K) -> u64 {
        self.last_used.get(k).copied().unwrap_or(0)
    }

    fn remove(&mut self, k: &K) {
        self.last_used.remove(k);
    }
}

/// 타일 텍스처 캐시. egui::TextureHandle 은 Debug 가 아니므로 직접 구현한다.
/// `.0` tuple field is preserved for test compatibility; `.1` tracks per-key LRU recency.
#[derive(Clone, Default)]
pub struct TileTextureCache(pub HashMap<TexKey, egui::TextureHandle>, TileLru<TexKey>);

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
        self.1.touch_one(k);
    }
    pub fn touch_used(&mut self, used: &HashSet<TexKey>) {
        self.1.touch_set(used);
    }
    /// Removes one key from both the texture store and LRU metadata.
    pub fn remove(&mut self, k: &TexKey) {
        self.0.remove(k);
        self.1.remove(k);
    }
    /// Retains entries matching `keep` and drops evicted keys from LRU metadata too.
    pub fn retain_entries(&mut self, mut keep: impl FnMut(&TexKey) -> bool) {
        let lru = &mut self.1;
        self.0.retain(|k, _| {
            let stays = keep(k);
            if !stays {
                lru.remove(k);
            }
            stays
        });
    }
    /// Drops the textures of the given kinds that are not in `keep`. The other kinds share this store and stay.
    pub fn retain_kinds(&mut self, kinds: &[TileKind], keep: &HashSet<TexKey>) {
        let lru = &mut self.1;
        self.0.retain(|k, _| {
            let stays = !kinds.contains(&k.0) || keep.contains(k);
            if !stays {
                lru.remove(k);
            }
            stays
        });
    }
    /// Evicts oldest unused entries belonging to `kinds` only when their combined count exceeds `limit`,
    /// preserving neighbor tiles, stand-in zooms, and all other tile kinds in the shared store.
    pub fn evict_kinds_lru(&mut self, kinds: &[TileKind], keep: &HashSet<TexKey>, limit: usize) {
        let count = self.0.keys().filter(|k| kinds.contains(&k.0)).count();
        let excess = count.saturating_sub(limit);
        if excess == 0 {
            return;
        }
        let mut victims: Vec<(u64, TexKey)> = self
            .0
            .keys()
            .filter(|k| kinds.contains(&k.0) && !keep.contains(*k))
            .map(|&k| (self.1.age(&k), k))
            .collect();
        victims.sort_unstable_by_key(|&(age, k)| (age, k.1, k.2, k.3));
        for (_, k) in victims.into_iter().take(excess) {
            self.0.remove(&k);
            self.1.remove(&k);
        }
    }
}

/// 지적 타일 `(z, x, y)` 별 텍스처 캐시 (LRU 축출로 이웃·상위 줌 스탠드인 유지).
#[derive(Clone, Default)]
pub struct CadastralCellCache(pub HashMap<CadKey, egui::TextureHandle>, TileLru<CadKey>);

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
        self.1.touch_one(k);
    }
    pub fn touch_used(&mut self, used: &HashSet<CadKey>) {
        self.1.touch_set(used);
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }
    #[allow(dead_code)]
    pub fn retain_keys(&mut self, keep: &HashSet<CadKey>) {
        let lru = &mut self.1;
        self.0.retain(|k, _| {
            let stays = keep.contains(k);
            if !stays {
                lru.remove(k);
            }
            stays
        });
    }
    /// Evicts oldest unused entries only when total count exceeds `limit`.
    pub fn evict_lru(&mut self, keep: &HashSet<CadKey>, limit: usize) {
        let excess = self.0.len().saturating_sub(limit);
        if excess == 0 {
            return;
        }
        let mut victims: Vec<(u64, CadKey)> = self
            .0
            .keys()
            .filter(|k| !keep.contains(*k))
            .map(|&k| (self.1.age(&k), k))
            .collect();
        victims.sort_unstable_by_key(|&(age, k)| (age, k.0, k.1, k.2));
        for (_, k) in victims.into_iter().take(excess) {
            self.0.remove(&k);
            self.1.remove(&k);
        }
    }
}

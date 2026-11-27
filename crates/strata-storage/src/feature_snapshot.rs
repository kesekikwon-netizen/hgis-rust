//! Owned rows for index work; stored values follow target/cpp-ref/src/app/MainWindowEditing.cpp:782-920.
use super::FeatureRecord;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug)]
pub struct SharedFeatureRows {
    rows: Arc<Vec<FeatureRecord>>,
    revision: u64,
}

impl Default for SharedFeatureRows {
    fn default() -> Self {
        Self { rows: Arc::new(Vec::new()), revision: next_revision() }
    }
}

impl PartialEq for SharedFeatureRows {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}

impl SharedFeatureRows {
    /// Monotonic revision bumped whenever rows are mutated, undone, redone, or replaced.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Bumps the monotonic revision (used on undo/redo swaps where a prior snapshot is restored).
    pub fn bump_revision(&mut self) {
        self.revision = next_revision();
    }
}

impl From<Vec<FeatureRecord>> for SharedFeatureRows {
    fn from(records: Vec<FeatureRecord>) -> Self {
        Self { rows: Arc::new(records), revision: next_revision() }
    }
}

impl Deref for SharedFeatureRows {
    type Target = Vec<FeatureRecord>;
    fn deref(&self) -> &Self::Target {
        &self.rows
    }
}

impl DerefMut for SharedFeatureRows {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.revision = next_revision();
        Arc::make_mut(&mut self.rows)
    }
}

impl Serialize for SharedFeatureRows {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.deref().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SharedFeatureRows {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<FeatureRecord>::deserialize(deserializer).map(Self::from)
    }
}

impl<'a> IntoIterator for &'a SharedFeatureRows {
    type Item = &'a FeatureRecord;
    type IntoIter = std::slice::Iter<'a, FeatureRecord>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut SharedFeatureRows {
    type Item = &'a mut FeatureRecord;
    type IntoIter = std::slice::IterMut<'a, FeatureRecord>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

#[derive(Clone, Debug)]
pub struct FeatureSnapshot(SharedFeatureRows);

impl FeatureSnapshot {
    pub(super) fn new(records: SharedFeatureRows) -> Self {
        Self(records)
    }
    pub fn records(&self) -> &[FeatureRecord] {
        &self.0
    }
    // Record identity only; table identity, CRS and target scope belong to the index request (SNAP1A).
    pub fn same_revision(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0.rows, &other.0.rows)
    }
}

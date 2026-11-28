// SPDX-License-Identifier: GPL-3.0-only
//! Restore points ring buffer, retention manager, and metadata serialization.
//!
//! Ported from `web/restore-points.js` (TurboWarp `src/lib/tw-restore-point-api.js`, GPL-3.0).

use std::collections::{BTreeMap, HashMap, HashSet};

use rw_core::RestorePoint;
use serde::{Deserialize, Serialize};

use crate::platform::PlatformIo;

/// Default automatic restore point interval: 5 minutes (`web/restore-points.js:673`).
pub const DEFAULT_INTERVAL_MS: u64 = 5 * 60 * 1000;

/// TurboWarp subgroup pruning constants (`web/restore-points.js:223-231`).
const SUBGROUP_PERIOD_SECONDS: u64 = 60 * 60;
const MAX_FOR_FIRST_SUBGROUP: usize = 4;
const MAX_PER_GROUP: usize = ((MAX_FOR_FIRST_SUBGROUP + 1) * MAX_FOR_FIRST_SUBGROUP / 2) + 2;
/// TurboWarp's total automatic restore point cap (`MAX_TOTAL = MAX_PER_GROUP * 2 = 24`,
/// `tw-restore-point-api.js:200-201`). Manual restore points do not count against it.
pub const DEFAULT_MAX_COUNT: usize = MAX_PER_GROUP * 2;
/// TurboWarp has no byte cap: retention is purely count/subgroup based. The field is kept for
/// optional native safety limits and defaults to unlimited.
pub const DEFAULT_MAX_BYTES: usize = usize::MAX;

/// Restore point creation source (`TYPE_AUTOMATIC = 0`, `TYPE_MANUAL = 1` in `web/restore-points.js:5-6`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RestorePointKind {
    Automatic,
    Manual,
}

impl RestorePointKind {
    /// Numeric type code matching TurboWarp IndexedDB metadata (`0` automatic, `1` manual).
    pub fn type_code(self) -> u8 {
        match self {
            Self::Automatic => 0,
            Self::Manual => 1,
        }
    }
}

/// Configuration for [`RestorePointManager`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestorePointConfig {
    /// Interval between automatic restore points in milliseconds (`0` disables auto-save).
    pub interval_ms: u64,
    /// Maximum number of retained restore points before eviction.
    pub max_count: usize,
    /// Maximum total deduplicated storage budget in bytes before eviction.
    pub max_bytes: usize,
}

impl Default for RestorePointConfig {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_INTERVAL_MS,
            max_count: DEFAULT_MAX_COUNT,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }
}

/// Input payload describing a snapshot to record in [`RestorePointManager`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestorePointInput {
    pub title: String,
    pub kind: RestorePointKind,
    pub project_size: usize,
    pub thumbnail_size: usize,
    pub thumbnail_width: u32,
    pub thumbnail_height: u32,
    /// Maps `md5ext` asset filenames to their uncompressed byte size.
    pub assets: BTreeMap<String, usize>,
}

/// Metadata for a single stored restore point (`web/restore-points.js:13-22`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorePointEntry {
    pub id: u64,
    pub title: String,
    /// Creation timestamp in Unix milliseconds.
    pub created_ms: u64,
    pub kind: RestorePointKind,
    pub project_size: usize,
    pub thumbnail_size: usize,
    pub thumbnail_width: u32,
    pub thumbnail_height: u32,
    /// Maps `md5ext` asset filenames to byte sizes.
    pub assets: BTreeMap<String, usize>,
}

impl RestorePointEntry {
    /// Creation timestamp in Unix seconds (matching TurboWarp's `metadata.created`).
    pub fn created_unix_secs(&self) -> u64 {
        self.created_ms / 1000
    }

    /// Total byte size attributed to this snapshot alone (without cross-entry deduplication).
    pub fn standalone_size_bytes(&self) -> usize {
        self.project_size
            .saturating_add(self.thumbnail_size)
            .saturating_add(self.assets.values().copied().sum::<usize>())
    }

    /// Convert to the UI-facing [`rw_core::RestorePoint`] summary struct.
    pub fn to_core_restore_point(&self) -> RestorePoint {
        RestorePoint {
            id: self.id,
            label: self.title.clone(),
            size_bytes: self.standalone_size_bytes(),
            created: self.created_unix_secs() as i64,
            asset_count: self.assets.len(),
        }
    }
}

/// Ring-buffer retention and eviction manager for automatic and manual restore points.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorePointManager {
    config: RestorePointConfig,
    next_id: u64,
    last_auto_saved_ms: Option<u64>,
    /// Entries stored oldest-first.
    entries: Vec<RestorePointEntry>,
}

impl Default for RestorePointManager {
    fn default() -> Self {
        Self::new(RestorePointConfig::default())
    }
}

impl RestorePointManager {
    /// Create a new empty `RestorePointManager` with the given configuration.
    pub fn new(config: RestorePointConfig) -> Self {
        Self {
            config,
            next_id: 1,
            last_auto_saved_ms: None,
            entries: Vec::new(),
        }
    }

    /// Current configuration.
    pub fn config(&self) -> &RestorePointConfig {
        &self.config
    }

    /// Update the automatic snapshot interval in milliseconds (`0` disables automatic snapshots).
    pub fn set_interval_ms(&mut self, interval_ms: u64) {
        self.config.interval_ms = interval_ms;
    }

    /// Update the maximum retained restore point count and immediately evict excess entries.
    pub fn set_max_count(&mut self, max_count: usize) -> Vec<u64> {
        self.config.max_count = max_count;
        self.evict()
    }

    /// Update the byte budget and immediately evict excess entries.
    pub fn set_max_bytes(&mut self, max_bytes: usize) -> Vec<u64> {
        self.config.max_bytes = max_bytes;
        self.evict()
    }

    /// Set a baseline timestamp for automatic interval gating (e.g. when a project is loaded).
    pub fn set_auto_save_baseline(&mut self, now_ms: u64) {
        self.last_auto_saved_ms = Some(now_ms);
    }

    /// Returns `true` if an automatic restore point is due at `now_ms`.
    pub fn should_auto_save(&self, now_ms: u64) -> bool {
        if self.config.interval_ms == 0 {
            return false;
        }
        match self.last_auto_saved_ms {
            None => true,
            Some(last) => now_ms.saturating_sub(last) >= self.config.interval_ms,
        }
    }

    /// Number of retained restore points.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no restore points are retained.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up a restore point by ID.
    pub fn get(&self, id: u64) -> Option<&RestorePointEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// List retained restore points ordered newest-first (matching `web/restore-points.js:609`).
    pub fn list_newest_first(&self) -> Vec<&RestorePointEntry> {
        self.entries.iter().rev().collect()
    }

    /// Convert all retained restore points (newest-first) to [`rw_core::RestorePoint`] summaries.
    pub fn to_core_restore_points(&self) -> Vec<RestorePoint> {
        self.entries
            .iter()
            .rev()
            .map(RestorePointEntry::to_core_restore_point)
            .collect()
    }

    /// Compute total deduplicated byte usage across all retained restore points
    /// (`web/restore-points.js:605-624`).
    pub fn total_bytes(&self) -> usize {
        let mut counted_assets: HashSet<&str> = HashSet::new();
        let mut total = 0usize;
        for entry in &self.entries {
            total = total
                .saturating_add(entry.project_size)
                .saturating_add(entry.thumbnail_size);
            for (asset_id, &size) in &entry.assets {
                if counted_assets.insert(asset_id.as_str()) {
                    total = total.saturating_add(size);
                }
            }
        }
        total
    }

    /// Record a new snapshot at `now_ms`.
    ///
    /// Automatic snapshots immediately run TurboWarp's subgroup retention pass. Manual snapshots
    /// are never automatically deleted (`tw-restore-point-api.js:203-208`).
    ///
    /// Returns `(new_entry_id, evicted_ids)`.
    pub fn add_snapshot(&mut self, input: RestorePointInput, now_ms: u64) -> (u64, Vec<u64>) {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);

        let kind = input.kind;
        if kind == RestorePointKind::Automatic {
            self.last_auto_saved_ms = Some(now_ms);
        }

        self.entries.push(RestorePointEntry {
            id,
            title: input.title,
            created_ms: now_ms,
            kind,
            project_size: input.project_size,
            thumbnail_size: input.thumbnail_size,
            thumbnail_width: input.thumbnail_width,
            thumbnail_height: input.thumbnail_height,
            assets: input.assets,
        });

        let mut evicted = if kind == RestorePointKind::Automatic {
            self.prune_turbowarp_subgroups()
        } else {
            Vec::new()
        };
        if kind == RestorePointKind::Automatic {
            evicted.extend(self.evict());
        }
        (id, evicted)
    }

    /// Convenience helper: record an automatic snapshot only if [`Self::should_auto_save`] is true.
    pub fn try_add_auto_snapshot(
        &mut self,
        mut input: RestorePointInput,
        now_ms: u64,
    ) -> Option<(u64, Vec<u64>)> {
        if !self.should_auto_save(now_ms) {
            return None;
        }
        input.kind = RestorePointKind::Automatic;
        Some(self.add_snapshot(input, now_ms))
    }

    /// Delete a specific restore point by ID. Returns `true` if it existed.
    pub fn delete(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() != before
    }

    /// Delete all restore points.
    pub fn delete_all(&mut self) {
        self.entries.clear();
    }

    /// Evict automatic entries until the optional `max_count` / `max_bytes` safety limits are
    /// satisfied.
    ///
    /// Manual restore points are never evicted here, matching TurboWarp's retention rules. The
    /// default configuration (`max_count = 24`, `max_bytes = unlimited`) is exactly TurboWarp's
    /// automatic cap; [`Self::prune_turbowarp_subgroups`] additionally applies the per-title
    /// hourly subgroup rule.
    pub fn evict(&mut self) -> Vec<u64> {
        let mut evicted = Vec::new();
        loop {
            let automatic = self
                .entries
                .iter()
                .filter(|e| e.kind == RestorePointKind::Automatic)
                .count();
            if automatic <= self.config.max_count && self.total_bytes() <= self.config.max_bytes {
                break;
            }
            let Some(victim_idx) = self
                .entries
                .iter()
                .position(|e| e.kind == RestorePointKind::Automatic)
            else {
                break;
            };
            let removed = self.entries.remove(victim_idx);
            evicted.push(removed.id);
        }
        evicted
    }

    /// Apply TurboWarp's per-title hourly subgroup retention algorithm to automatic snapshots
    /// (`web/restore-points.js:194-278`). Manual snapshots are never deleted by this pass.
    pub fn prune_turbowarp_subgroups(&mut self) -> Vec<u64> {
        struct SubgroupMeta {
            total: usize,
            index: usize,
        }
        struct GroupMeta {
            total: usize,
            subgroups: HashMap<u64, SubgroupMeta>,
        }

        let mut groups: HashMap<String, GroupMeta> = HashMap::new();
        let mut auto_kept = 0usize;
        let mut keep_flags = vec![true; self.entries.len()];
        let mut evicted = Vec::new();

        // Scan newest-first, mirroring IndexedDB `openCursor(null, 'prev')`.
        for idx in (0..self.entries.len()).rev() {
            let entry = &self.entries[idx];
            if entry.kind != RestorePointKind::Automatic {
                continue;
            }

            let mut delete = false;
            if auto_kept >= self.config.max_count {
                delete = true;
            } else {
                let group = groups.entry(entry.title.clone()).or_insert_with(|| GroupMeta {
                    total: 0,
                    subgroups: HashMap::new(),
                });
                if group.total >= MAX_PER_GROUP {
                    delete = true;
                } else {
                    let subgroup_key = entry.created_unix_secs() / SUBGROUP_PERIOD_SECONDS;
                    let next_index = group.subgroups.len();
                    let subgroup =
                        group
                            .subgroups
                            .entry(subgroup_key)
                            .or_insert_with(|| SubgroupMeta {
                                total: 0,
                                index: next_index,
                            });
                    let subgroup_max = MAX_FOR_FIRST_SUBGROUP.saturating_sub(subgroup.index).max(1);
                    if subgroup.total >= subgroup_max {
                        delete = true;
                    } else {
                        auto_kept += 1;
                        group.total += 1;
                        subgroup.total += 1;
                    }
                }
            }

            if delete {
                keep_flags[idx] = false;
                evicted.push(entry.id);
            }
        }

        let mut i = 0;
        self.entries.retain(|_| {
            let keep = keep_flags[i];
            i += 1;
            keep
        });
        evicted
    }

    /// Return all asset IDs from `stored_assets` that are no longer referenced by any retained
    /// restore point (`web/restore-points.js:removeExtraneousData`).
    pub fn unreferenced_assets<'a>(&self, stored_assets: &'a [String]) -> Vec<&'a str> {
        let referenced: HashSet<&str> = self
            .entries
            .iter()
            .flat_map(|e| e.assets.keys().map(String::as_str))
            .collect();
        stored_assets
            .iter()
            .map(String::as_str)
            .filter(|id| !referenced.contains(id))
            .collect()
    }

    /// Serialize manager state and metadata to JSON.
    pub fn to_metadata_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// Deserialize manager state and metadata from JSON.
    pub fn from_metadata_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// Persist metadata JSON into a [`PlatformIo`] cache entry.
    pub fn save_to_platform(
        &self,
        io: &mut dyn PlatformIo,
        key: &str,
    ) -> Result<(), serde_json::Error> {
        let json = self.to_metadata_json()?;
        io.cache_put(key, json.as_bytes());
        Ok(())
    }

    /// Load metadata JSON from a [`PlatformIo`] cache entry.
    pub fn load_from_platform(
        io: &dyn PlatformIo,
        key: &str,
    ) -> Result<Option<Self>, serde_json::Error> {
        let Some(bytes) = io.cache_get(key) else {
            return Ok(None);
        };
        let parsed = serde_json::from_slice(&bytes)?;
        Ok(Some(parsed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MemoryPlatformIo;

    fn make_input(
        title: &str,
        kind: RestorePointKind,
        project_size: usize,
        assets: &[(&str, usize)],
    ) -> RestorePointInput {
        RestorePointInput {
            title: title.to_owned(),
            kind,
            project_size,
            thumbnail_size: 100,
            thumbnail_width: 480,
            thumbnail_height: 360,
            assets: assets.iter().map(|&(k, v)| (k.to_owned(), v)).collect(),
        }
    }

    #[test]
    fn interval_gating_defaults_to_5_minutes_and_supports_disable() {
        let mut mgr = RestorePointManager::default();
        assert_eq!(mgr.config().interval_ms, 300_000);

        // First auto-save is allowed immediately when no baseline exists.
        assert!(mgr.should_auto_save(10_000));
        let first = mgr.try_add_auto_snapshot(
            make_input("Demo", RestorePointKind::Automatic, 500, &[("a.svg", 200)]),
            10_000,
        );
        assert!(first.is_some());

        // Within 5 minutes -> gated out.
        assert!(!mgr.should_auto_save(10_000 + 299_999));
        assert!(
            mgr.try_add_auto_snapshot(
                make_input("Demo", RestorePointKind::Automatic, 500, &[("a.svg", 200)]),
                10_000 + 299_999
            )
            .is_none()
        );

        // Exactly 5 minutes later -> allowed.
        assert!(mgr.should_auto_save(10_000 + 300_000));
        assert!(
            mgr.try_add_auto_snapshot(
                make_input("Demo", RestorePointKind::Automatic, 500, &[("a.svg", 200)]),
                10_000 + 300_000
            )
            .is_some()
        );

        // Interval = 0 disables auto-saving.
        mgr.set_interval_ms(0);
        assert!(!mgr.should_auto_save(10_000_000));
    }

    #[test]
    fn automatic_cap_uses_turbowarp_subgroups_and_preserves_manual() {
        let mut mgr = RestorePointManager::new(RestorePointConfig {
            interval_ms: DEFAULT_INTERVAL_MS,
            max_count: DEFAULT_MAX_COUNT,
            max_bytes: DEFAULT_MAX_BYTES,
        });

        let (m1, _) = mgr.add_snapshot(
            make_input("P", RestorePointKind::Manual, 100, &[("a.svg", 50)]),
            1_000,
        );
        let mut auto_ids = Vec::new();
        for i in 0..6 {
            let (id, _) = mgr.add_snapshot(
                make_input("P", RestorePointKind::Automatic, 100, &[("a.svg", 50)]),
                2_000 + i * 1_000,
            );
            auto_ids.push(id);
        }

        // TurboWarp keeps at most 4 automatic points in the first hourly subgroup
        // (`MAX_FOR_FIRST_SUBGROUP = 4`, tw-restore-point-api.js:197).
        assert_eq!(mgr.len(), 5);
        assert!(mgr.get(m1).is_some(), "manual snapshot must be preserved");
        assert!(mgr.get(auto_ids[0]).is_none());
        assert!(mgr.get(auto_ids[1]).is_none());
        assert!(mgr.get(auto_ids[5]).is_some());
    }

    #[test]
    fn optional_byte_budget_evicts_only_automatic_snapshots() {
        let mut mgr = RestorePointManager::new(RestorePointConfig {
            interval_ms: DEFAULT_INTERVAL_MS,
            max_count: DEFAULT_MAX_COUNT,
            max_bytes: 900,
        });

        // m1: 200 project + 100 thumb + 400 shared = 700B
        let (m1, ev1) = mgr.add_snapshot(
            make_input("P", RestorePointKind::Manual, 200, &[("shared.svg", 400)]),
            1_000,
        );
        assert!(ev1.is_empty());
        assert_eq!(mgr.total_bytes(), 700);

        // a1 would bring the total over the budget, so it evicts itself and the manual point
        // survives even though the configured byte budget is exceeded.
        let (a1, ev2) = mgr.add_snapshot(
            make_input("P", RestorePointKind::Automatic, 300, &[("shared.svg", 400)]),
            2_000,
        );
        assert_eq!(ev2, vec![a1]);
        assert!(mgr.get(m1).is_some());
        assert_eq!(mgr.len(), 1);

        // Unreferenced assets check identifies `unique.svg` for GC.
        let stored = vec!["shared.svg".to_string(), "unique.svg".to_string()];
        assert_eq!(mgr.unreferenced_assets(&stored), vec!["unique.svg"]);
    }

    #[test]
    fn metadata_json_and_platform_io_round_trip() {
        let mut io = MemoryPlatformIo::with_time(60_000);
        let mut mgr = RestorePointManager::default();
        mgr.add_snapshot(
            make_input("My Game", RestorePointKind::Manual, 1_024, &[("a.png", 512)]),
            io.now_ms(),
        );

        mgr.save_to_platform(&mut io, "rw:restore-points")
            .expect("save metadata");
        let loaded = RestorePointManager::load_from_platform(&io, "rw:restore-points")
            .expect("load metadata")
            .expect("entry present");
        assert_eq!(loaded, mgr);

        let core_points = loaded.to_core_restore_points();
        assert_eq!(core_points.len(), 1);
        assert_eq!(core_points[0].label, "My Game");
        assert_eq!(core_points[0].created, 60);
        assert_eq!(core_points[0].asset_count, 1);
    }

    #[test]
    fn turbowarp_subgroup_pruning_keeps_manual_and_caps_hourly_auto() {
        let mut mgr = RestorePointManager::new(RestorePointConfig {
            interval_ms: 1_000,
            max_count: 100,
            max_bytes: DEFAULT_MAX_BYTES,
        });

        let (manual_id, _) = mgr.add_snapshot(
            make_input("Proj", RestorePointKind::Manual, 100, &[]),
            100_000,
        );

        // Add 6 automatic snapshots in the same 1-hour subgroup (limit for first subgroup = 4).
        let mut auto_ids = Vec::new();
        let mut evicted = Vec::new();
        for i in 0..6 {
            let (id, removed) = mgr.add_snapshot(
                make_input("Proj", RestorePointKind::Automatic, 100, &[]),
                100_000 + (i as u64) * 10_000,
            );
            auto_ids.push(id);
            evicted.extend(removed);
        }

        assert_eq!(evicted.len(), 2);
        // Oldest 2 auto snapshots in the hour were pruned; newest 4 and manual remain.
        assert!(evicted.contains(&auto_ids[0]));
        assert!(evicted.contains(&auto_ids[1]));
        assert!(mgr.get(manual_id).is_some());
        assert_eq!(mgr.len(), 5);
    }

    #[test]
    fn manual_delete_operations_and_never_auto_evicted() {
        let mut mgr = RestorePointManager::new(RestorePointConfig {
            interval_ms: DEFAULT_INTERVAL_MS,
            max_count: 2,
            max_bytes: DEFAULT_MAX_BYTES,
        });

        let (m1, ev1) = mgr.add_snapshot(make_input("M1", RestorePointKind::Manual, 100, &[]), 1_000);
        let (m2, ev2) = mgr.add_snapshot(make_input("M2", RestorePointKind::Manual, 100, &[]), 2_000);
        let (m3, ev3) = mgr.add_snapshot(make_input("M3", RestorePointKind::Manual, 100, &[]), 3_000);

        // TurboWarp never automatically deletes manual restore points
        // (`tw-restore-point-api.js:203-208`), even when max_count is exceeded.
        assert!(ev1.is_empty() && ev2.is_empty() && ev3.is_empty());
        assert_eq!(
            mgr.list_newest_first()
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>(),
            vec![m3, m2, m1]
        );

        assert!(mgr.delete(m2));
        assert!(!mgr.delete(m2));
        assert_eq!(mgr.len(), 2);

        mgr.delete_all();
        assert!(mgr.is_empty());
        assert_eq!(mgr.total_bytes(), 0);
    }
}

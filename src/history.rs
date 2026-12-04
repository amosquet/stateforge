use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::codegen::sanitize_filename;
use crate::model::{Chart, Endpoint, Vec2};
use crate::settings::default_config_dir;

pub const SESSION_VERSION: u32 = 1;
pub const MAX_SNAPSHOTS_PER_CHART: usize = 30;
pub const MAX_AUTO_SNAPSHOTS_PER_CHART: usize = 15;
pub const REASON_AUTO_SNAPSHOT: &str = "Auto-snapshot";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedTabState {
    pub chart: Chart,
    pub file_path: Option<String>,
    pub dirty: bool,
    pub pan: Vec2,
    pub zoom: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub version: u32,
    pub saved_at_unix: u64,
    pub clean_shutdown: bool,
    pub active_tab_idx: usize,
    pub tabs: Vec<SavedTabState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotEntry {
    pub id: String,
    pub timestamp_unix: u64,
    pub reason: String,
    pub chart_name: String,
    pub state_count: usize,
    pub transition_count: usize,
    pub file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotFile {
    pub meta: SnapshotEntry,
    pub chart: Chart,
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn default_session_path() -> PathBuf {
    default_config_dir().join("session.json")
}

pub fn default_history_root() -> PathBuf {
    default_config_dir().join("history")
}

fn atomic_write(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, content).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn save_session_to(path: &Path, session: &SessionState) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(session).map_err(|e| e.to_string())?;
    atomic_write(path, &json)
}

pub fn load_session_from(path: &Path) -> Option<SessionState> {
    let raw = std::fs::read_to_string(path).ok()?;
    let mut session: SessionState = serde_json::from_str(&raw).ok()?;
    if session.tabs.is_empty() {
        return None;
    }
    for tab in &mut session.tabs {
        tab.chart.sanitize_loaded();
        if !tab.zoom.is_finite() || tab.zoom <= 0.0 {
            tab.zoom = 1.0;
        }
        tab.zoom = tab.zoom.clamp(0.25, 2.5);
    }
    if session.active_tab_idx >= session.tabs.len() {
        session.active_tab_idx = 0;
    }
    Some(session)
}

pub fn save_session(session: &SessionState) -> Result<(), String> {
    save_session_to(&default_session_path(), session)
}

pub fn load_session() -> Option<SessionState> {
    load_session_from(&default_session_path())
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn chart_history_key(file_path: Option<&Path>, chart_name: &str) -> String {
    if let Some(p) = file_path {
        let canonical = p.display().to_string();
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(chart_name);
        let prefix = sanitize_filename(stem);
        let hash = fnv1a_64(canonical.as_bytes());
        format!("{}_{:016x}", prefix, hash)
    } else {
        let prefix = sanitize_filename(chart_name);
        format!("unsaved_{}", prefix)
    }
}

pub fn record_snapshot_in(
    history_root: &Path,
    file_path: Option<&Path>,
    chart: &Chart,
    reason: &str,
    force: bool,
) -> Result<Option<SnapshotEntry>, String> {
    let key = chart_history_key(file_path, &chart.name);
    let dir = history_root.join(&key);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    if !force {
        if let Some(latest) = list_snapshots_in(history_root, file_path, &chart.name).first() {
            if let Ok(prev) = load_snapshot_in(history_root, file_path, &chart.name, &latest.id) {
                let prev_json = serde_json::to_string(&prev.chart).ok();
                let curr_json = serde_json::to_string(chart).ok();
                if prev_json.is_some() && prev_json == curr_json {
                    return Ok(None);
                }
            }
        }
    }

    let ts_ms = now_unix_millis();
    let ts_sec = (ts_ms / 1000) as u64;
    let mut id = format!("{:016}", ts_ms);
    let mut target = dir.join(format!("{}.json", id));
    let mut bump = 1u32;
    while target.exists() {
        id = format!("{:016}_{}", ts_ms, bump);
        target = dir.join(format!("{}.json", id));
        bump += 1;
    }

    let meta = SnapshotEntry {
        id: id.clone(),
        timestamp_unix: ts_sec,
        reason: reason.to_string(),
        chart_name: chart.name.clone(),
        state_count: chart.states.len(),
        transition_count: chart.transitions.len(),
        file_path: file_path.map(|p| p.display().to_string()),
    };
    let snap = SnapshotFile {
        meta: meta.clone(),
        chart: chart.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&snap).map_err(|e| e.to_string())?;
    atomic_write(&target, &bytes)?;

    prune_snapshots_dir(&dir, MAX_SNAPSHOTS_PER_CHART, MAX_AUTO_SNAPSHOTS_PER_CHART);
    Ok(Some(meta))
}

fn prune_snapshots_dir(dir: &Path, max_manual: usize, max_auto: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut manual_files: Vec<(String, PathBuf)> = Vec::new();
    let mut auto_files: Vec<(String, PathBuf)> = Vec::new();
    for path in rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
    {
        let Some(name) = path.file_name().and_then(|s| s.to_str()).map(String::from) else {
            continue;
        };
        let is_auto = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<SnapshotFile>(&raw).ok())
            .is_some_and(|s| s.meta.reason == REASON_AUTO_SNAPSHOT);
        if is_auto {
            auto_files.push((name, path));
        } else {
            manual_files.push((name, path));
        }
    }
    if manual_files.len() > max_manual {
        manual_files.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, old_path) in manual_files.into_iter().skip(max_manual) {
            let _ = std::fs::remove_file(old_path);
        }
    }
    if auto_files.len() > max_auto {
        auto_files.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, old_path) in auto_files.into_iter().skip(max_auto) {
            let _ = std::fs::remove_file(old_path);
        }
    }
}

pub fn maybe_record_periodic_snapshot_in(
    history_root: &Path,
    file_path: Option<&Path>,
    chart: &Chart,
    interval_secs: u64,
    now_unix: u64,
) -> Result<Option<SnapshotEntry>, String> {
    if interval_secs == 0 {
        return Ok(None);
    }
    if let Some(latest) = list_snapshots_in(history_root, file_path, &chart.name).first() {
        if now_unix.saturating_sub(latest.timestamp_unix) < interval_secs {
            return Ok(None);
        }
    }
    record_snapshot_in(history_root, file_path, chart, REASON_AUTO_SNAPSHOT, false)
}

pub fn maybe_record_periodic_snapshot(
    file_path: Option<&Path>,
    chart: &Chart,
    interval_secs: u64,
) -> Result<Option<SnapshotEntry>, String> {
    maybe_record_periodic_snapshot_in(
        &default_history_root(),
        file_path,
        chart,
        interval_secs,
        now_unix_secs(),
    )
}

pub fn list_snapshots_in(
    history_root: &Path,
    file_path: Option<&Path>,
    chart_name: &str,
) -> Vec<SnapshotEntry> {
    let key = chart_history_key(file_path, chart_name);
    let dir = history_root.join(key);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for entry in rd.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(snap) = serde_json::from_str::<SnapshotFile>(&raw) {
                entries.push(snap.meta);
            }
        }
    }
    entries.sort_by(|a, b| {
        b.timestamp_unix
            .cmp(&a.timestamp_unix)
            .then_with(|| b.id.cmp(&a.id))
    });
    entries
}

pub fn load_snapshot_in(
    history_root: &Path,
    file_path: Option<&Path>,
    chart_name: &str,
    snapshot_id: &str,
) -> Result<SnapshotFile, String> {
    let key = chart_history_key(file_path, chart_name);
    let path = history_root.join(key).join(format!("{}.json", snapshot_id));
    let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut snap: SnapshotFile = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    snap.chart.sanitize_loaded();
    Ok(snap)
}

pub fn record_snapshot(
    file_path: Option<&Path>,
    chart: &Chart,
    reason: &str,
    force: bool,
) -> Result<Option<SnapshotEntry>, String> {
    record_snapshot_in(&default_history_root(), file_path, chart, reason, force)
}

pub fn list_snapshots(file_path: Option<&Path>, chart_name: &str) -> Vec<SnapshotEntry> {
    list_snapshots_in(&default_history_root(), file_path, chart_name)
}

pub fn load_snapshot(
    file_path: Option<&Path>,
    chart_name: &str,
    snapshot_id: &str,
) -> Result<SnapshotFile, String> {
    load_snapshot_in(&default_history_root(), file_path, chart_name, snapshot_id)
}

/// Formats a Unix timestamp as a relative label + UTC date/time (e.g. "2m ago · 2026-12-03 23:05 UTC").
pub fn format_snapshot_time(ts_unix: u64, now_unix: u64) -> String {
    let diff = now_unix.saturating_sub(ts_unix);
    let rel = if diff < 10 {
        "just now".to_string()
    } else if diff < 60 {
        format!("{}s ago", diff)
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86_400)
    };
    let (y, m, d, hh, mm) = unix_to_utc_ymd_hm(ts_unix);
    format!("{} · {:04}-{:02}-{:02} {:02}:{:02} UTC", rel, y, m, d, hh, mm)
}

fn unix_to_utc_ymd_hm(ts: u64) -> (i64, u32, u32, u32, u32) {
    let days = (ts / 86_400) as i64;
    let rem = ts % 86_400;
    let hh = (rem / 3600) as u32;
    let mm = ((rem % 3600) / 60) as u32;
    // Howard Hinnant's civil_from_days algorithm (epoch 1970-01-01).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, hh, mm)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartDiffItem {
    pub category: &'static str,
    pub kind: DiffKind,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChartDiff {
    pub items: Vec<ChartDiffItem>,
}

impl ChartDiff {
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut added = 0;
        let mut modified = 0;
        let mut removed = 0;
        for item in &self.items {
            match item.kind {
                DiffKind::Added => added += 1,
                DiffKind::Modified => modified += 1,
                DiffKind::Removed => removed += 1,
            }
        }
        (added, modified, removed)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

fn endpoint_label(chart: &Chart, ep: Endpoint) -> String {
    match ep {
        Endpoint::State(id) => chart
            .state(id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| format!("State#{}", id)),
        Endpoint::Junction(id) => format!("Junction#{}", id),
    }
}

/// Computes a semantic diff from `base` (older snapshot) to `current` (newer chart).
pub fn diff_charts(base: &Chart, current: &Chart) -> ChartDiff {
    let mut items = Vec::new();

    if base.name != current.name {
        items.push(ChartDiffItem {
            category: "Chart",
            kind: DiffKind::Modified,
            title: "Chart renamed".to_string(),
            detail: format!("{} → {}", base.name, current.name),
        });
    }
    if base.decomposition != current.decomposition {
        items.push(ChartDiffItem {
            category: "Chart",
            kind: DiffKind::Modified,
            title: "Top-level decomposition".to_string(),
            detail: format!("{:?} → {:?}", base.decomposition, current.decomposition),
        });
    }

    // States
    let base_states: HashMap<_, _> = base.states.iter().map(|s| (s.id, s)).collect();
    let curr_states: HashMap<_, _> = current.states.iter().map(|s| (s.id, s)).collect();

    for st in &current.states {
        if let Some(old) = base_states.get(&st.id) {
            let mut changes = Vec::new();
            if old.name != st.name {
                changes.push(format!("renamed {} → {}", old.name, st.name));
            }
            if old.actions_text.trim() != st.actions_text.trim() {
                changes.push("actions updated".to_string());
            }
            if old.decomposition != st.decomposition {
                changes.push(format!(
                    "decomposition {:?} → {:?}",
                    old.decomposition, st.decomposition
                ));
            }
            if old.parent != st.parent {
                changes.push("parent changed".to_string());
            }
            if old.is_subchart != st.is_subchart {
                changes.push(if st.is_subchart {
                    "converted to subchart".to_string()
                } else {
                    "unwrapped subchart".to_string()
                });
            }
            if old.execution_order != st.execution_order {
                changes.push(format!(
                    "order #{} → #{}",
                    old.execution_order, st.execution_order
                ));
            }
            if changes.is_empty()
                && ((old.rect.x - st.rect.x).abs() > 1.0
                    || (old.rect.y - st.rect.y).abs() > 1.0
                    || (old.rect.w - st.rect.w).abs() > 1.0
                    || (old.rect.h - st.rect.h).abs() > 1.0)
            {
                changes.push("moved / resized".to_string());
            }
            if !changes.is_empty() {
                items.push(ChartDiffItem {
                    category: "State",
                    kind: DiffKind::Modified,
                    title: st.name.clone(),
                    detail: changes.join(", "),
                });
            }
        } else {
            items.push(ChartDiffItem {
                category: "State",
                kind: DiffKind::Added,
                title: st.name.clone(),
                detail: if st.actions_text.trim().is_empty() {
                    format!("{:?} state", st.decomposition)
                } else {
                    format!("{:?} state with actions", st.decomposition)
                },
            });
        }
    }
    for old in &base.states {
        if !curr_states.contains_key(&old.id) {
            items.push(ChartDiffItem {
                category: "State",
                kind: DiffKind::Removed,
                title: old.name.clone(),
                detail: "removed state".to_string(),
            });
        }
    }

    // Transitions
    let base_trs: HashMap<_, _> = base.transitions.iter().map(|t| (t.id, t)).collect();
    let curr_trs: HashMap<_, _> = current.transitions.iter().map(|t| (t.id, t)).collect();

    for tr in &current.transitions {
        let src_s = tr
            .source
            .map(|e| endpoint_label(current, e))
            .unwrap_or_else(|| "Default".to_string());
        let dst_s = endpoint_label(current, tr.target);
        let title = format!("{} → {}", src_s, dst_s);

        if let Some(old) = base_trs.get(&tr.id) {
            let mut changes = Vec::new();
            if old.label.trim() != tr.label.trim() {
                let a = if old.label.trim().is_empty() {
                    "(empty)"
                } else {
                    old.label.trim()
                };
                let b = if tr.label.trim().is_empty() {
                    "(empty)"
                } else {
                    tr.label.trim()
                };
                changes.push(format!("label '{}' → '{}'", a, b));
            }
            if old.source != tr.source || old.target != tr.target {
                changes.push("endpoints changed".to_string());
            }
            if old.priority != tr.priority {
                changes.push(format!("priority {} → {}", old.priority, tr.priority));
            }
            if old.is_inner != tr.is_inner {
                changes.push(if tr.is_inner {
                    "marked inner".to_string()
                } else {
                    "marked outer".to_string()
                });
            }
            if !changes.is_empty() {
                items.push(ChartDiffItem {
                    category: "Transition",
                    kind: DiffKind::Modified,
                    title,
                    detail: changes.join(", "),
                });
            }
        } else {
            items.push(ChartDiffItem {
                category: "Transition",
                kind: DiffKind::Added,
                title,
                detail: if tr.label.trim().is_empty() {
                    "unlabeled transition".to_string()
                } else {
                    tr.label.trim().to_string()
                },
            });
        }
    }
    for old in &base.transitions {
        if !curr_trs.contains_key(&old.id) {
            let src_s = old
                .source
                .map(|e| endpoint_label(base, e))
                .unwrap_or_else(|| "Default".to_string());
            let dst_s = endpoint_label(base, old.target);
            items.push(ChartDiffItem {
                category: "Transition",
                kind: DiffKind::Removed,
                title: format!("{} → {}", src_s, dst_s),
                detail: if old.label.trim().is_empty() {
                    "removed transition".to_string()
                } else {
                    old.label.trim().to_string()
                },
            });
        }
    }

    // Symbols
    let base_syms: HashMap<_, _> = base.symbols.iter().map(|s| (s.name.as_str(), s)).collect();
    let curr_syms: HashMap<_, _> = current.symbols.iter().map(|s| (s.name.as_str(), s)).collect();

    for sym in &current.symbols {
        if let Some(old) = base_syms.get(sym.name.as_str()) {
            let mut changes = Vec::new();
            if old.initial_value != sym.initial_value {
                changes.push(format!(
                    "value {:?} → {:?}",
                    old.initial_value, sym.initial_value
                ));
            }
            if old.data_type != sym.data_type {
                changes.push(format!("type {:?} → {:?}", old.data_type, sym.data_type));
            }
            if old.scope != sym.scope {
                changes.push(format!("scope {:?} → {:?}", old.scope, sym.scope));
            }
            if old.min != sym.min || old.max != sym.max {
                changes.push("min/max bounds updated".to_string());
            }
            if !changes.is_empty() {
                items.push(ChartDiffItem {
                    category: "Symbol",
                    kind: DiffKind::Modified,
                    title: sym.name.clone(),
                    detail: changes.join(", "),
                });
            }
        } else {
            items.push(ChartDiffItem {
                category: "Symbol",
                kind: DiffKind::Added,
                title: sym.name.clone(),
                detail: format!("{:?} {:?} = {:?}", sym.scope, sym.data_type, sym.initial_value),
            });
        }
    }
    for old in &base.symbols {
        if !curr_syms.contains_key(old.name.as_str()) {
            items.push(ChartDiffItem {
                category: "Symbol",
                kind: DiffKind::Removed,
                title: old.name.clone(),
                detail: format!("removed {:?} symbol", old.scope),
            });
        }
    }

    // Events
    let base_evs: HashMap<_, _> = base.events.iter().map(|e| (e.name.as_str(), e)).collect();
    let curr_evs: HashMap<_, _> = current.events.iter().map(|e| (e.name.as_str(), e)).collect();
    for ev in &current.events {
        if !base_evs.contains_key(ev.name.as_str()) {
            items.push(ChartDiffItem {
                category: "Event",
                kind: DiffKind::Added,
                title: ev.name.clone(),
                detail: "added event".to_string(),
            });
        }
    }
    for old in &base.events {
        if !curr_evs.contains_key(old.name.as_str()) {
            items.push(ChartDiffItem {
                category: "Event",
                kind: DiffKind::Removed,
                title: old.name.clone(),
                detail: "removed event".to_string(),
            });
        }
    }

    // Truth Tables
    let base_tts: HashMap<_, _> = base.truth_tables.iter().map(|t| (t.id, t)).collect();
    let curr_tts: HashMap<_, _> = current.truth_tables.iter().map(|t| (t.id, t)).collect();
    for tt in &current.truth_tables {
        if let Some(old) = base_tts.get(&tt.id) {
            if serde_json::to_string(old).ok() != serde_json::to_string(tt).ok() {
                items.push(ChartDiffItem {
                    category: "Truth Table",
                    kind: DiffKind::Modified,
                    title: tt.name.clone(),
                    detail: format!(
                        "{} conditions, {} decisions",
                        tt.conditions.len(),
                        tt.decisions.len()
                    ),
                });
            }
        } else {
            items.push(ChartDiffItem {
                category: "Truth Table",
                kind: DiffKind::Added,
                title: tt.name.clone(),
                detail: format!("{} conditions", tt.conditions.len()),
            });
        }
    }
    for old in &base.truth_tables {
        if !curr_tts.contains_key(&old.id) {
            items.push(ChartDiffItem {
                category: "Truth Table",
                kind: DiffKind::Removed,
                title: old.name.clone(),
                detail: "removed truth table".to_string(),
            });
        }
    }

    // Test Scenarios
    let base_scs: HashMap<_, _> = base.scenarios.iter().map(|s| (s.id, s)).collect();
    let curr_scs: HashMap<_, _> = current.scenarios.iter().map(|s| (s.id, s)).collect();
    for sc in &current.scenarios {
        if let Some(old) = base_scs.get(&sc.id) {
            if serde_json::to_string(old).ok() != serde_json::to_string(sc).ok() {
                items.push(ChartDiffItem {
                    category: "Scenario",
                    kind: DiffKind::Modified,
                    title: sc.name.clone(),
                    detail: format!(
                        "{} steps, {} assertions",
                        sc.steps.len(),
                        sc.assertions.len()
                    ),
                });
            }
        } else {
            items.push(ChartDiffItem {
                category: "Scenario",
                kind: DiffKind::Added,
                title: sc.name.clone(),
                detail: format!("{} steps", sc.steps.len()),
            });
        }
    }
    for old in &base.scenarios {
        if !curr_scs.contains_key(&old.id) {
            items.push(ChartDiffItem {
                category: "Scenario",
                kind: DiffKind::Removed,
                title: old.name.clone(),
                detail: "removed scenario".to_string(),
            });
        }
    }

    ChartDiff { items }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Decomposition, Rect, StateNode};

    fn test_state(id: u64, name: &str) -> StateNode {
        StateNode {
            id,
            name: name.to_string(),
            parent: None,
            rect: Rect::new(0.0, 0.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stateforge_history_test_{}_{}",
            tag,
            now_unix_millis()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn session_save_and_restore_roundtrip() {
        let dir = temp_dir("session");
        let path = dir.join("session.json");
        let mut c1 = Chart::blank();
        c1.name = "MotorCtrl".into();
        c1.states.push(test_state(1, "Idle"));
        let c2 = Chart::blank();

        let session = SessionState {
            version: SESSION_VERSION,
            saved_at_unix: 1_764_820_000,
            clean_shutdown: false,
            active_tab_idx: 1,
            tabs: vec![
                SavedTabState {
                    chart: c1.clone(),
                    file_path: Some("/tmp/motor.sf.json".into()),
                    dirty: true,
                    pan: Vec2::new(12.0, 34.0),
                    zoom: 1.25,
                },
                SavedTabState {
                    chart: c2,
                    file_path: None,
                    dirty: false,
                    pan: Vec2::new(40.0, 40.0),
                    zoom: 1.0,
                },
            ],
        };
        save_session_to(&path, &session).expect("save session");
        let loaded = load_session_from(&path).expect("load session");
        assert!(!loaded.clean_shutdown);
        assert_eq!(loaded.active_tab_idx, 1);
        assert_eq!(loaded.tabs.len(), 2);
        assert_eq!(loaded.tabs[0].chart.name, "MotorCtrl");
        assert_eq!(loaded.tabs[0].chart.states.len(), 1);
        assert!(loaded.tabs[0].dirty);
        assert_eq!(loaded.tabs[0].zoom, 1.25);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshots_record_dedup_list_load_and_prune() {
        let dir = temp_dir("snapshots");
        let file = PathBuf::from("/tmp/project/controller.sf.json");
        let mut chart = Chart::blank();
        chart.name = "Controller".into();

        // First snapshot recorded
        let first = record_snapshot_in(&dir, Some(&file), &chart, "Saved", false)
            .expect("record 1")
            .expect("should create snapshot");
        assert_eq!(first.state_count, 0);

        // Identical non-forced snapshot is deduplicated
        let dup = record_snapshot_in(&dir, Some(&file), &chart, "Saved", false).expect("record dup");
        assert!(dup.is_none());

        // Forced manual snapshot is recorded even if unchanged
        let manual = record_snapshot_in(&dir, Some(&file), &chart, "Manual snapshot", true)
            .expect("record manual")
            .expect("should force snapshot");
        assert_eq!(manual.reason, "Manual snapshot");

        // Mutated chart creates a new snapshot
        chart.states.push(test_state(1, "Run"));
        let third = record_snapshot_in(&dir, Some(&file), &chart, "Saved", false)
            .expect("record 3")
            .expect("should create snapshot");
        assert_eq!(third.state_count, 1);

        let list = list_snapshots_in(&dir, Some(&file), &chart.name);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].id, third.id);

        let restored = load_snapshot_in(&dir, Some(&file), &chart.name, &first.id).expect("load");
        assert_eq!(restored.chart.states.len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_snapshot_time_formats_utc_and_relative() {
        // 2026-12-03 00:00:00 UTC = 1796256000
        let s = format_snapshot_time(0, 125);
        assert_eq!(s, "2m ago · 1970-01-01 00:00 UTC");
    }

    #[test]
    fn periodic_snapshot_respects_interval_and_preserves_manual_saves() {
        let dir = temp_dir("periodic");
        let file = PathBuf::from("/tmp/project/periodic.sf.json");
        let mut chart = Chart::blank();
        chart.name = "Periodic".into();

        // Interval 0 (Off) never records
        let off = maybe_record_periodic_snapshot_in(&dir, Some(&file), &chart, 0, now_unix_secs())
            .expect("off");
        assert!(off.is_none());

        // First periodic snapshot records
        let first =
            maybe_record_periodic_snapshot_in(&dir, Some(&file), &chart, 300, now_unix_secs())
                .expect("first")
                .expect("should record");
        assert_eq!(first.reason, REASON_AUTO_SNAPSHOT);

        // Within interval: skipped even if mutated
        chart.states.push(test_state(1, "S1"));
        let too_soon = maybe_record_periodic_snapshot_in(
            &dir,
            Some(&file),
            &chart,
            300,
            first.timestamp_unix + 60,
        )
        .expect("too soon");
        assert!(too_soon.is_none());

        // After interval elapsed with changes: recorded
        let second = maybe_record_periodic_snapshot_in(
            &dir,
            Some(&file),
            &chart,
            300,
            first.timestamp_unix + 301,
        )
        .expect("second")
        .expect("should record after interval");
        assert_eq!(second.state_count, 1);

        // Manual save is never evicted by auto-snapshots
        let manual = record_snapshot_in(&dir, Some(&file), &chart, "Saved", true)
            .expect("manual")
            .expect("manual created");
        for i in 0..(MAX_AUTO_SNAPSHOTS_PER_CHART + 3) {
            chart.states.push(test_state((i + 10) as u64, &format!("A{}", i)));
            let _ = record_snapshot_in(&dir, Some(&file), &chart, REASON_AUTO_SNAPSHOT, true);
        }
        let all = list_snapshots_in(&dir, Some(&file), &chart.name);
        let auto_count = all.iter().filter(|e| e.reason == REASON_AUTO_SNAPSHOT).count();
        assert_eq!(auto_count, MAX_AUTO_SNAPSHOTS_PER_CHART);
        assert!(all.iter().any(|e| e.id == manual.id));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn semantic_chart_diff_detects_added_modified_and_removed_items() {
        use crate::model::{DataType, Symbol, SymbolScope, Transition, Value};

        let mut base = Chart::blank();
        base.name = "Demo".into();
        base.states.push(test_state(1, "Idle"));
        base.states.push(test_state(2, "OldState"));
        base.transitions.push(Transition {
            id: 10,
            source: Some(Endpoint::State(1)),
            target: Endpoint::State(2),
            label: "GO".into(),
            priority: 1,
            ctrl_offset: Vec2::new(0.0, 0.0),
            label_offset: Vec2::new(0.0, 0.0),
            is_inner: false,
            breakpoint: false,
        });
        base.symbols.push(Symbol {
            name: "gain".into(),
            scope: SymbolScope::Parameter,
            data_type: DataType::Float,
            initial_value: Value::Float(1.0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });

        let mut curr = base.clone();
        curr.states[0].actions_text = "entry: x = 1;".into();
        curr.states.retain(|s| s.id != 2);
        curr.states.push(test_state(3, "Running"));
        curr.transitions[0].label = "START [ready]".into();
        curr.symbols[0].initial_value = Value::Float(2.5);

        let diff = diff_charts(&base, &curr);
        let (added, modified, removed) = diff.counts();
        assert_eq!(added, 1); // Running
        assert_eq!(modified, 3); // Idle actions, transition label, gain value
        assert_eq!(removed, 1); // OldState
        assert!(diff
            .items
            .iter()
            .any(|i| i.category == "State" && i.kind == DiffKind::Added && i.title == "Running"));
        assert!(diff
            .items
            .iter()
            .any(|i| i.category == "State" && i.kind == DiffKind::Removed && i.title == "OldState"));
        assert!(diff
            .items
            .iter()
            .any(|i| i.category == "Symbol" && i.kind == DiffKind::Modified && i.title == "gain"));
    }
}

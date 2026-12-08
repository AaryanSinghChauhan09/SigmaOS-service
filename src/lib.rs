#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-service: systemd service record model.
//!
//! - `systemctl list-units` table parsing → ServiceRecord list.
//! - `systemctl show` Key=Value backend → structured ServiceRecord.
//! - State classification (active/deactivating/failed/inactive) and
//!   health summary.
//!
//! Env: SIGMAOS_SYSTEMCTL (default "systemctl").

use std::collections::BTreeMap;
use std::process::Command;

fn systemctl() -> String {
    std::env::var("SIGMAOS_SYSTEMCTL").unwrap_or_else(|_| "systemctl".into())
}

fn run(args: &[&str]) -> Option<String> {
    let out = Command::new(systemctl()).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

/// High-level service state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServiceState {
    /// Active and running.
    Active,
    /// Active but not running (exited oneshot, etc.).
    ActiveExit,
    /// Transitioning to active.
    Activating,
    /// Transitioning to inactive.
    Deactivating,
    /// Failed.
    Failed,
    /// Inactive.
    Inactive,
    /// Maintenance / other.
    Other,
}

impl ServiceState {
    /// Classify from ActiveState + SubState.
    pub fn classify(active: &str, sub: &str) -> Self {
        match (active, sub) {
            ("active", "running") | ("active", "exited") | ("active", "listening") => {
                if sub == "exited" {
                    Self::ActiveExit
                } else {
                    Self::Active
                }
            }
            ("activating", _) => Self::Activating,
            ("deactivating", _) => Self::Deactivating,
            ("failed", _) => Self::Failed,
            ("inactive", _) => Self::Inactive,
            _ => Self::Other,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::ActiveExit => "active-exit",
            Self::Activating => "activating",
            Self::Deactivating => "deactivating",
            Self::Failed => "failed",
            Self::Inactive => "inactive",
            Self::Other => "other",
        }
    }
}

/// A parsed service record.
#[derive(Debug, Clone, Default)]
pub struct ServiceRecord {
    pub unit: String,
    pub description: String,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub unit_file_state: String,
    pub main_pid: u32,
    pub exec_main_start_timestamp: u64,
    pub exec_main_status: i64,
    pub result: String,
    pub restart: String,
    pub memory_current: u64,
    pub cpu_usage_nsec: u64,
    pub tasks_current: u64,
    pub fragment_path: String,
}

impl ServiceRecord {
    /// High-level state.
    pub fn state(&self) -> ServiceState {
        ServiceState::classify(&self.active_state, &self.sub_state)
    }
    /// Whether the service is currently failed.
    pub fn is_failed(&self) -> bool {
        self.state() == ServiceState::Failed || self.active_state == "failed"
    }
    /// Memory in bytes (0 if unknown).
    pub fn memory_bytes(&self) -> u64 {
        self.memory_current
    }
}

/// Parse `systemctl show` Key=Value output into a record.
pub fn parse_show(unit: &str, text: &str) -> ServiceRecord {
    let mut m: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            m.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let get = |k: &str| m.get(k).cloned().unwrap_or_default();
    let num = |k: &str| get(k).parse::<u64>().unwrap_or(0);
    ServiceRecord {
        unit: unit.to_string(),
        description: get("Description"),
        load_state: get("LoadState"),
        active_state: get("ActiveState"),
        sub_state: get("SubState"),
        unit_file_state: get("UnitFileState"),
        main_pid: num("MainPID") as u32,
        exec_main_start_timestamp: num("ExecMainStartTimestamp"),
        exec_main_status: get("ExecMainStatus").parse().unwrap_or(0),
        result: get("Result"),
        restart: get("Restart"),
        memory_current: num("MemoryCurrent"),
        cpu_usage_nsec: num("CPUUsageNSec"),
        tasks_current: num("TasksCurrent"),
        fragment_path: get("FragmentPath"),
    }
}

/// Props to request for a full record.
pub const RECORD_PROPS: &str = "Id,Description,LoadState,ActiveState,SubState,\
     UnitFileState,MainPID,ExecMainStartTimestamp,ExecMainStatus,Result,Restart,\
     MemoryCurrent,CPUUsageNSec,TasksCurrent,FragmentPath";

/// Fetch a full record for one unit.
pub fn show(unit: &str) -> Option<ServiceRecord> {
    let text = run(&["show", unit, "-p", RECORD_PROPS])?;
    Some(parse_show(unit, &text))
}

/// Parse `systemctl list-units` output (plain, no legend).
/// Columns: UNIT LOAD ACTIVE SUB DESCRIPTION...
pub fn parse_unit_list(text: &str) -> Vec<ServiceRecord> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_start_matches('●').trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.split_whitespace();
        let (Some(unit), Some(load), Some(active), Some(sub)) =
            (it.next(), it.next(), it.next(), it.next())
        else {
            continue;
        };
        let description = it.collect::<Vec<_>>().join(" ");
        let mut rec = ServiceRecord {
            unit: unit.to_string(),
            description,
            load_state: load.to_string(),
            active_state: active.to_string(),
            sub_state: sub.to_string(),
            ..Default::default()
        };
        // Fill remaining via show for accuracy when needed; list rows
        // lack numeric props — leave defaults.
        rec.unit_file_state = String::new();
        out.push(rec);
    }
    out
}

/// Live unit list (`--type=service` by default; all types if `all`).
pub fn list_units(all: bool) -> Vec<ServiceRecord> {
    let mut args: Vec<&str> = vec!["list-units", "--no-legend", "--plain"];
    if !all {
        args.push("--type=service");
    }
    run(&args).map(|t| parse_unit_list(&t)).unwrap_or_default()
}

/// Summary counts by state.
pub fn summarize(units: &[ServiceRecord]) -> BTreeMap<ServiceState, usize> {
    let mut m = BTreeMap::new();
    for u in units {
        *m.entry(u.state()).or_insert(0) += 1;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_states() {
        assert_eq!(
            ServiceState::classify("active", "running"),
            ServiceState::Active
        );
        assert_eq!(
            ServiceState::classify("active", "exited"),
            ServiceState::ActiveExit
        );
        assert_eq!(
            ServiceState::classify("activating", "start"),
            ServiceState::Activating
        );
        assert_eq!(
            ServiceState::classify("failed", "failed"),
            ServiceState::Failed
        );
        assert_eq!(
            ServiceState::classify("inactive", "dead"),
            ServiceState::Inactive
        );
    }

    #[test]
    fn parse_list_table() {
        let text = "dbus.service loaded active running D-Bus System Message Bus\n\
                    cron.service loaded inactive dead Regular background program\n";
        let units = parse_unit_list(text);
        assert_eq!(units.len(), 2);
        assert_eq!(units[0].unit, "dbus.service");
        assert_eq!(units[0].description, "D-Bus System Message Bus");
        assert_eq!(units[1].active_state, "inactive");
        assert_eq!(units[1].state(), ServiceState::Inactive);
    }

    #[test]
    fn parse_show_record() {
        let text = "Id=dbus.service\nDescription=D-Bus System Message Bus\n\
                    LoadState=loaded\nActiveState=active\nSubState=running\n\
                    UnitFileState=enabled\nMainPID=951\nExecMainStatus=0\n\
                    Result=success\nRestart=no\nMemoryCurrent=4395008\n\
                    CPUUsageNSec=12345\nTasksCurrent=1\n\
                    FragmentPath=/usr/lib/systemd/system/dbus.service\n";
        let r = parse_show("dbus.service", text);
        assert_eq!(r.main_pid, 951);
        assert_eq!(r.memory_current, 4395008);
        assert_eq!(r.state(), ServiceState::Active);
        assert!(!r.is_failed());
        assert_eq!(r.fragment_path, "/usr/lib/systemd/system/dbus.service");
    }

    #[test]
    fn summarize_counts() {
        let units = parse_unit_list(
            "a.service loaded active running A\n\
             b.service loaded failed failed B\n\
             c.service loaded inactive dead C\n",
        );
        let s = summarize(&units);
        assert_eq!(s[&ServiceState::Active], 1);
        assert_eq!(s[&ServiceState::Failed], 1);
        assert_eq!(s[&ServiceState::Inactive], 1);
    }
}

//! Disk SMART health (`friday disk-health`, switch: `disk-health`): read-only
//! checks via `smartctl -H -A -j /dev/<name>` for disks in `/sys/block`, never
//! using sudo. Prints plain verdicts (`healthy`, `watch`, `back up now`, or
//! how to allow reading), and adds at most one line a week to the morning
//! brief when a disk needs watching or backing up.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const WEEK: i64 = 7 * 86_400;
const SMARTCTL_TIMEOUT_SECS: &str = "10";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Watch,
    BackUpNow,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Watch => "watch",
            Severity::BackUpNow => "back up now",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskVerdict {
    Healthy {
        device: String,
    },
    Findings {
        device: String,
        findings: Vec<Finding>,
    },
    NeedsHelp {
        device: String,
        how_to: String,
    },
    Unavailable {
        device: String,
        reason: String,
    },
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct State {
    #[serde(default)]
    last_check: i64,
    #[serde(default)]
    last_severity: Option<Severity>,
}

fn device_label(v: &serde_json::Value, fallback: Option<&str>) -> String {
    v["device"]["name"]
        .as_str()
        .or(fallback)
        .map(|s| s.strip_prefix("/dev/").unwrap_or(s))
        .filter(|s| !s.is_empty())
        .map(|s| format!("The disk {s}"))
        .unwrap_or_else(|| "This disk".to_string())
}

/// Parses `smartctl -H -A -j <dev>` JSON and returns any health findings.
pub fn assess(json: &str) -> Vec<Finding> {
    assess_with_name(json, None)
}

fn assess_with_name(json: &str, fallback_dev: Option<&str>) -> Vec<Finding> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let disk = device_label(&v, fallback_dev);
    let mut findings = Vec::new();

    if v["smart_status"]["passed"].as_bool() == Some(false) {
        findings.push(Finding {
            severity: Severity::BackUpNow,
            message: format!("{disk} failed its SMART health check. Back up what matters now."),
        });
    }

    if let Some(table) = v["ata_smart_attributes"]["table"].as_array() {
        for attr in table {
            let Some(id) = attr["id"].as_u64() else {
                continue;
            };
            let Some(raw) = attr["raw"]["value"].as_u64() else {
                continue;
            };
            match id {
                5 if raw >= 100 => findings.push(Finding {
                    severity: Severity::BackUpNow,
                    message: format!(
                        "{disk} has {raw} reallocated sectors. Back up what matters now."
                    ),
                }),
                5 if raw > 0 => findings.push(Finding {
                    severity: Severity::Watch,
                    message: format!("{disk} has {raw} reallocated sectors (worth watching)."),
                }),
                197 if raw > 0 => findings.push(Finding {
                    severity: Severity::Watch,
                    message: format!(
                        "{disk} has {raw} pending sectors waiting to be remapped (worth watching)."
                    ),
                }),
                _ => {}
            }
        }
    }

    if let Some(nvme) = v
        .get("nvme_smart_health_information_log")
        .and_then(|x| x.as_object())
    {
        if let Some(cw) = nvme
            .get("critical_warning")
            .and_then(|x| x.as_u64())
            .filter(|&c| c != 0)
        {
            findings.push(Finding {
                severity: Severity::BackUpNow,
                message: format!(
                    "{disk} reports a critical warning (code {cw}). Back up what matters now."
                ),
            });
        }
        if let Some(err) = nvme
            .get("media_errors")
            .and_then(|x| x.as_u64())
            .filter(|&e| e > 0)
        {
            findings.push(Finding {
                severity: Severity::Watch,
                message: format!("{disk} reported {err} media errors (worth watching)."),
            });
        }
        if let Some(used) = nvme
            .get("percentage_used")
            .and_then(|x| x.as_u64())
            .filter(|&u| u >= 90)
        {
            findings.push(Finding {
                severity: Severity::BackUpNow,
                message: format!(
                    "{disk} says it has used {used}% of its life. Back up what matters now."
                ),
            });
        }
        if let (Some(spare), Some(thresh)) = (
            nvme.get("available_spare").and_then(|x| x.as_u64()),
            nvme.get("available_spare_threshold")
                .and_then(|x| x.as_u64()),
        ) {
            if spare < thresh {
                findings.push(Finding {
                    severity: Severity::BackUpNow,
                    message: format!(
                        "{disk} has only {spare}% spare capacity left (below the {thresh}% threshold). Back up what matters now."
                    ),
                });
            }
        }
    }

    findings
}

fn is_physical_disk(name: &str) -> bool {
    if name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
    {
        return false;
    }
    name.starts_with("nvme") || name.starts_with("sd")
}

/// Lists physical block devices (`nvme*`, `sd*`) under `sys_block`.
pub fn list_devices_in(sys_block: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(sys_block) else {
        return Vec::new();
    };
    let mut devices: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            is_physical_disk(&name).then_some(name)
        })
        .collect();
    devices.sort();
    devices
}

fn permission_how_to(device: &str, missing_tool: bool) -> String {
    if missing_tool {
        format!(
            "smartctl is not installed (install smartmontools, then run once: sudo smartctl -H /dev/{device} to see it, or add your user to the disk group; FRIDAY never uses sudo itself)"
        )
    } else {
        format!(
            "run once: sudo smartctl -H /dev/{device} to see it, or add your user to the disk group; FRIDAY never uses sudo itself"
        )
    }
}

fn has_health_payload(v: &serde_json::Value) -> bool {
    v.get("smart_status").is_some()
        || v.get("ata_smart_attributes").is_some()
        || v.get("nvme_smart_health_information_log").is_some()
}

fn is_permission_error(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("permission denied")
        || lower.contains("operation not permitted")
        || lower.contains("eacces")
        || lower.contains("eperm")
}

fn first_smartctl_message(v: &serde_json::Value) -> Option<String> {
    v["smartctl"]["messages"]
        .as_array()?
        .iter()
        .filter_map(|m| m["string"].as_str())
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string)
}

fn read_device(device: &str, smartctl: &str) -> DiskVerdict {
    let dev_path = format!("/dev/{device}");
    let out = match Command::new("timeout")
        .args([SMARTCTL_TIMEOUT_SECS, smartctl, "-H", "-A", "-j", &dev_path])
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return DiskVerdict::NeedsHelp {
                device: device.to_string(),
                how_to: permission_how_to(device, true),
            };
        }
        Err(e) => {
            return DiskVerdict::Unavailable {
                device: device.to_string(),
                reason: e.to_string(),
            };
        }
    };

    let code = out.status.code();
    if code == Some(127) {
        return DiskVerdict::NeedsHelp {
            device: device.to_string(),
            how_to: permission_how_to(device, true),
        };
    }
    if code == Some(124) {
        return DiskVerdict::Unavailable {
            device: device.to_string(),
            reason: "smartctl timed out after 10 s".to_string(),
        };
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&stdout) {
        if has_health_payload(&v) {
            let findings = assess_with_name(&stdout, Some(device));
            return if findings.is_empty() {
                DiskVerdict::Healthy {
                    device: device.to_string(),
                }
            } else {
                DiskVerdict::Findings {
                    device: device.to_string(),
                    findings,
                }
            };
        }
        let msg = first_smartctl_message(&v).unwrap_or_default();
        if is_permission_error(&msg) || is_permission_error(&stderr) {
            return DiskVerdict::NeedsHelp {
                device: device.to_string(),
                how_to: permission_how_to(device, false),
            };
        }
        let reason = if !msg.is_empty() {
            msg
        } else if let Some(line) = stderr.lines().map(str::trim).find(|l| !l.is_empty()) {
            line.to_string()
        } else {
            "smartctl did not return health data".to_string()
        };
        return DiskVerdict::Unavailable {
            device: device.to_string(),
            reason,
        };
    }

    if is_permission_error(&stdout) || is_permission_error(&stderr) {
        return DiskVerdict::NeedsHelp {
            device: device.to_string(),
            how_to: permission_how_to(device, false),
        };
    }
    if stderr.contains("No such file or directory") && stderr.contains(smartctl) {
        return DiskVerdict::NeedsHelp {
            device: device.to_string(),
            how_to: permission_how_to(device, true),
        };
    }
    let reason = stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("smartctl could not read this disk")
        .to_string();
    DiskVerdict::Unavailable {
        device: device.to_string(),
        reason,
    }
}

fn read_from_with(sys_block: &Path, smartctl: &str) -> Vec<DiskVerdict> {
    list_devices_in(sys_block)
        .into_iter()
        .map(|d| read_device(&d, smartctl))
        .collect()
}

/// Checks every `nvme*` and `sd*` disk under `/sys/block`.
pub fn check_all() -> Vec<DiskVerdict> {
    read_from_with(Path::new("/sys/block"), "smartctl")
}

/// Plain-word report for `friday disk-health`.
pub fn render_cli(verdicts: &[DiskVerdict]) -> String {
    if verdicts.is_empty() {
        return "No nvme or sd disks found to check.".to_string();
    }
    let mut lines = Vec::new();
    for v in verdicts {
        match v {
            DiskVerdict::Healthy { device } => lines.push(format!("{device}: healthy")),
            DiskVerdict::Findings { device, findings } => {
                let label = findings
                    .iter()
                    .map(|f| f.severity)
                    .max()
                    .map_or("watch", Severity::label);
                lines.push(format!("{device}: {label}"));
                for f in findings {
                    lines.push(format!("  {}", f.message));
                }
            }
            DiskVerdict::NeedsHelp { device, how_to } => {
                lines.push(format!("{device}: needs permission"));
                lines.push(format!("  {how_to}"));
            }
            DiskVerdict::Unavailable { device, reason } => {
                lines.push(format!("{device}: could not check ({reason})"));
            }
        }
    }
    lines.join("\n")
}

/// Runs the disk health check and formats the output for `friday disk-health`.
pub fn cli_report() -> String {
    render_cli(&check_all())
}

fn state_file(dir: &Path) -> PathBuf {
    dir.join("disk-health.json")
}

fn load_state(dir: &Path) -> State {
    std::fs::read_to_string(state_file(dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_state(dir: &Path, s: &State) {
    let _ = std::fs::create_dir_all(dir);
    let path = state_file(dir);
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, serde_json::to_string(s).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Checks disks at most once a week and returns a brief line only when there
/// is a finding (`watch` or `back up now`). Clean disks say nothing.
pub fn brief_line(dir: &Path, now: i64) -> Option<String> {
    if !crate::features::on("disk-health") {
        return None;
    }
    brief_line_with(dir, now, check_all)
}

fn brief_line_with<F>(dir: &Path, now: i64, check: F) -> Option<String>
where
    F: FnOnce() -> Vec<DiskVerdict>,
{
    let st = load_state(dir);
    if st.last_check > 0 && st.last_check <= now && now - st.last_check < WEEK {
        return None;
    }
    let verdicts = check();
    let mut findings: Vec<Finding> = verdicts
        .into_iter()
        .filter_map(|v| match v {
            DiskVerdict::Findings { findings, .. } => Some(findings),
            _ => None,
        })
        .flatten()
        .collect();
    let worst = findings.iter().map(|f| f.severity).max();
    save_state(
        dir,
        &State {
            last_check: now,
            last_severity: worst,
        },
    );
    if findings.is_empty() {
        return None;
    }
    // Put "back up now" findings before "watch" ones while keeping disk order.
    findings.sort_by_key(|a| std::cmp::Reverse(a.severity));
    Some(
        findings
            .into_iter()
            .map(|f| f.message)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn tmp_dir(name: &str) -> PathBuf {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!(
            "friday-disk-health-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const SATA_HEALTHY: &str = r#"{
        "device": {"name": "/dev/sda", "type": "sat"},
        "smart_status": {"passed": true},
        "ata_smart_attributes": {
            "table": [
                {"id": 5, "name": "Reallocated_Sector_Ct", "raw": {"value": 0, "string": "0"}},
                {"id": 197, "name": "Current_Pending_Sector", "raw": {"value": 0, "string": "0"}}
            ]
        }
    }"#;

    const SATA_REALLOCATED_WATCH: &str = r#"{
        "device": {"name": "/dev/sda", "type": "sat"},
        "smart_status": {"passed": true},
        "ata_smart_attributes": {
            "table": [
                {"id": 5, "name": "Reallocated_Sector_Ct", "raw": {"value": 12, "string": "12"}},
                {"id": 197, "name": "Current_Pending_Sector", "raw": {"value": 0, "string": "0"}}
            ]
        }
    }"#;

    const SATA_REALLOCATED_CRITICAL: &str = r#"{
        "device": {"name": "/dev/sda", "type": "sat"},
        "smart_status": {"passed": true},
        "ata_smart_attributes": {
            "table": [
                {"id": 5, "name": "Reallocated_Sector_Ct", "raw": {"value": 120, "string": "120"}}
            ]
        }
    }"#;

    const NVME_WORN: &str = r#"{
        "device": {"name": "/dev/nvme0n1", "type": "nvme"},
        "smart_status": {"passed": true},
        "nvme_smart_health_information_log": {
            "critical_warning": 0,
            "available_spare": 100,
            "available_spare_threshold": 10,
            "percentage_used": 93,
            "media_errors": 0
        }
    }"#;

    const NVME_CRITICAL_WARNING: &str = r#"{
        "device": {"name": "/dev/nvme0n1", "type": "nvme"},
        "smart_status": {"passed": true},
        "nvme_smart_health_information_log": {
            "critical_warning": 4,
            "available_spare": 5,
            "available_spare_threshold": 10,
            "percentage_used": 40,
            "media_errors": 2
        }
    }"#;

    const SMART_STATUS_FAILED: &str = r#"{
        "device": {"name": "/dev/sdb", "type": "sat"},
        "smart_status": {"passed": false}
    }"#;

    #[test]
    fn sata_healthy_has_no_findings() {
        assert!(assess(SATA_HEALTHY).is_empty());
    }

    #[test]
    fn sata_reallocated_and_pending_sectors() {
        let watch = assess(SATA_REALLOCATED_WATCH);
        assert_eq!(watch.len(), 1);
        assert_eq!(watch[0].severity, Severity::Watch);
        assert!(watch[0].message.contains("sda"), "{}", watch[0].message);
        assert!(watch[0].message.contains("12 reallocated"), "{watch:?}");

        let urgent = assess(SATA_REALLOCATED_CRITICAL);
        assert_eq!(urgent.len(), 1);
        assert_eq!(urgent[0].severity, Severity::BackUpNow);
        assert!(
            urgent[0].message.contains("Back up what matters now."),
            "{urgent:?}"
        );

        let pending = assess(
            r#"{
            "device": {"name": "/dev/sda"},
            "smart_status": {"passed": true},
            "ata_smart_attributes": {
                "table": [
                    {"id": 197, "name": "Current_Pending_Sector", "raw": {"value": 3}}
                ]
            }
        }"#,
        );
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].severity, Severity::Watch);
        assert!(pending[0].message.contains("3 pending sectors"));
    }

    #[test]
    fn nvme_worn_is_back_up_now_with_plain_sentence() {
        let f = assess(NVME_WORN);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].severity, Severity::BackUpNow);
        assert_eq!(
            f[0].message,
            "The disk nvme0n1 says it has used 93% of its life. Back up what matters now."
        );
    }

    #[test]
    fn nvme_critical_warning_spare_and_media_errors() {
        let f = assess(NVME_CRITICAL_WARNING);
        assert_eq!(f.len(), 3, "{f:?}");
        assert!(f
            .iter()
            .any(|x| x.severity == Severity::BackUpNow && x.message.contains("critical warning")));
        assert!(f
            .iter()
            .any(|x| x.severity == Severity::Watch && x.message.contains("2 media errors")));
        assert!(f
            .iter()
            .any(|x| x.severity == Severity::BackUpNow && x.message.contains("5% spare capacity")));
    }

    #[test]
    fn smart_status_failed_is_back_up_now() {
        let f = assess(SMART_STATUS_FAILED);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].severity, Severity::BackUpNow);
        assert!(f[0].message.contains("sdb"));
        assert!(f[0].message.contains("Back up what matters now."));
    }

    #[test]
    fn lists_only_nvme_and_sd_devices() {
        let d = tmp_dir("sys");
        for name in ["nvme0n1", "sda", "loop0", "ram0", "zram0", "dm-0", "vda"] {
            std::fs::create_dir_all(d.join(name)).unwrap();
        }
        assert_eq!(list_devices_in(&d), vec!["nvme0n1", "sda"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reader_handles_healthy_findings_permission_denied_and_missing_tool() {
        let d = tmp_dir("reader");
        let sys = d.join("sys");
        std::fs::create_dir_all(sys.join("nvme0n1")).unwrap();
        std::fs::create_dir_all(sys.join("sda")).unwrap();
        std::fs::create_dir_all(sys.join("sdb")).unwrap();
        std::fs::create_dir_all(sys.join("loop0")).unwrap();

        let stub = d.join("smartctl");
        // Exit 8 on nvme0n1 (SMART failing/worn) to verify non-zero exit with
        // valid JSON is still assessed, exit 2 on sdb for permission denied.
        let script = format!(
            r#"#!/bin/sh
case "$4" in
  /dev/nvme0n1)
    cat <<'JSON'
{NVME_WORN}
JSON
    exit 8 ;;
  /dev/sda)
    cat <<'JSON'
{SATA_HEALTHY}
JSON
    exit 0 ;;
  /dev/sdb)
    echo '{{"smartctl":{{"exit_status":2,"messages":[{{"string":"Smartctl open device: /dev/sdb failed: Permission denied","severity":"error"}}]}} }}'
    exit 2 ;;
esac
exit 1
"#
        );
        std::fs::write(&stub, script).unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();

        let verdicts = read_from_with(&sys, stub.to_str().unwrap());
        assert_eq!(verdicts.len(), 3, "{verdicts:?}");
        assert!(matches!(
            &verdicts[0],
            DiskVerdict::Findings { device, findings } if device == "nvme0n1" && findings.len() == 1
        ));
        assert_eq!(
            verdicts[1],
            DiskVerdict::Healthy {
                device: "sda".to_string()
            }
        );
        assert!(matches!(
            &verdicts[2],
            DiskVerdict::NeedsHelp { device, how_to }
                if device == "sdb"
                    && how_to.contains("sudo smartctl -H /dev/sdb")
                    && how_to.contains("disk group")
                    && how_to.contains("never uses sudo")
        ));

        let rendered = render_cli(&verdicts);
        assert!(rendered.contains("nvme0n1: back up now"), "{rendered}");
        assert!(rendered.contains("sda: healthy"), "{rendered}");
        assert!(rendered.contains("sdb: needs permission"), "{rendered}");

        let missing = read_from_with(&sys, "smartctl-does-not-exist-xyz");
        assert_eq!(missing.len(), 3);
        assert!(missing
            .iter()
            .all(|v| matches!(v, DiskVerdict::NeedsHelp { how_to, .. } if how_to.contains("not installed"))));

        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn brief_line_is_at_most_weekly_and_silent_when_clean() {
        let d = tmp_dir("brief");
        let day = 86_400;
        let t0 = 1_700_000_000;

        // Clean disk: no brief line, state still records the check.
        let mut calls = 0;
        let clean = brief_line_with(&d, t0, || {
            calls += 1;
            vec![DiskVerdict::Healthy {
                device: "nvme0n1".into(),
            }]
        });
        assert!(clean.is_none());
        assert_eq!(calls, 1);

        // Next day: rate-limited, reader is not even called.
        let again = brief_line_with(&d, t0 + day, || {
            calls += 1;
            vec![DiskVerdict::Findings {
                device: "nvme0n1".into(),
                findings: assess(NVME_WORN),
            }]
        });
        assert!(again.is_none());
        assert_eq!(calls, 1);

        // A week later: finding is reported once.
        let week1 = brief_line_with(&d, t0 + WEEK, || {
            calls += 1;
            vec![DiskVerdict::Findings {
                device: "nvme0n1".into(),
                findings: assess(NVME_WORN),
            }]
        });
        assert_eq!(
            week1.as_deref(),
            Some("The disk nvme0n1 says it has used 93% of its life. Back up what matters now.")
        );
        assert_eq!(calls, 2);
        let saved: State =
            serde_json::from_str(&std::fs::read_to_string(state_file(&d)).unwrap()).unwrap();
        assert_eq!(saved.last_check, t0 + WEEK);
        assert_eq!(saved.last_severity, Some(Severity::BackUpNow));

        // Even "back up now" does not repeat within the week.
        assert!(brief_line_with(&d, t0 + WEEK + 3 * day, || {
            calls += 1;
            vec![DiskVerdict::Findings {
                device: "nvme0n1".into(),
                findings: assess(NVME_WORN),
            }]
        })
        .is_none());
        assert_eq!(calls, 2);

        // Repeats after another week.
        let week2 = brief_line_with(&d, t0 + 2 * WEEK, || {
            calls += 1;
            vec![DiskVerdict::Findings {
                device: "nvme0n1".into(),
                findings: assess(NVME_WORN),
            }]
        });
        assert!(week2.is_some());
        assert_eq!(calls, 3);

        let _ = std::fs::remove_dir_all(&d);
    }
}

use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

mod monitor_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use monitor_ui::MonitorWindow;

#[derive(Debug, PartialEq, Eq)]
struct ProcessInfo {
    pid: u32,
    name: String,
    resident_kib: u64,
}

fn parse_meminfo(contents: &str) -> Result<(u64, u64), String> {
    let mut total = None;
    let mut available = None;
    for line in contents.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let kib = value
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<u64>().ok());
        match key {
            "MemTotal" => total = kib,
            "MemAvailable" => available = kib,
            _ => {}
        }
    }
    let total = total.ok_or_else(|| "MemTotal is missing from /proc/meminfo".to_owned())?;
    let available =
        available.ok_or_else(|| "MemAvailable is missing from /proc/meminfo".to_owned())?;
    if available > total {
        return Err("MemAvailable exceeds MemTotal in /proc/meminfo".to_owned());
    }
    Ok((total, available))
}

fn process_info(pid_dir: &Path) -> Option<ProcessInfo> {
    let pid = pid_dir.file_name()?.to_str()?.parse().ok()?;
    let name = fs::read_to_string(pid_dir.join("comm"))
        .ok()?
        .trim()
        .to_owned();
    let status = fs::read_to_string(pid_dir.join("status")).ok()?;
    let resident_kib = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|value| value.split_whitespace().next())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    Some(ProcessInfo {
        pid,
        name,
        resident_kib,
    })
}

fn collect_snapshot() -> Result<(String, Vec<ProcessInfo>), String> {
    let meminfo = fs::read_to_string("/proc/meminfo")
        .map_err(|error| format!("cannot read memory data: {error}"))?;
    let (total_kib, available_kib) = parse_meminfo(&meminfo)?;
    let loadavg = fs::read_to_string("/proc/loadavg")
        .map_err(|error| format!("cannot read load average: {error}"))?;
    let load = loadavg
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" / ");
    let used_kib = total_kib - available_kib;
    let usage_percent = if total_kib == 0 {
        0
    } else {
        used_kib.saturating_mul(100) / total_kib
    };

    let mut processes = Vec::new();
    let proc_entries =
        fs::read_dir("/proc").map_err(|error| format!("cannot scan /proc: {error}"))?;
    for entry in proc_entries.flatten() {
        let path = entry.path();
        if !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()))
        {
            continue;
        }
        if let Some(process) = process_info(&path) {
            processes.push(process);
        }
    }
    processes.sort_by(|left, right| {
        right
            .resident_kib
            .cmp(&left.resident_kib)
            .then_with(|| left.name.cmp(&right.name))
    });
    processes.truncate(150);
    let summary = format!(
        "Memory: {:.1} / {:.1} GiB ({}%)    Load average: {}",
        used_kib as f64 / 1_048_576.0,
        total_kib as f64 / 1_048_576.0,
        usage_percent,
        load
    );
    Ok((summary, processes))
}

fn update_ui(ui: &MonitorWindow) {
    match collect_snapshot() {
        Ok((summary, processes)) => {
            let rows = processes
                .into_iter()
                .map(|process| {
                    format!(
                        "{:<7} {:<32} {:>8} MiB",
                        process.pid,
                        process.name,
                        process.resident_kib / 1024
                    )
                })
                .map(SharedString::from)
                .collect::<Vec<_>>();
            ui.set_summary(summary.into());
            ui.set_processes(ModelRc::from(Rc::new(VecModel::from(rows))));
        }
        Err(error) => {
            eprintln!("flowork-system-monitor: {error}");
            ui.set_summary(error.into());
            ui.set_processes(ModelRc::default());
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ui = MonitorWindow::new()?;
    update_ui(&ui);

    let ui_weak = ui.as_weak();
    ui.on_refresh_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            update_ui(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_secs(2), move || {
        if let Some(ui) = ui_weak.upgrade() {
            update_ui(&ui);
        }
    });

    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_memory_totals_and_available_memory() {
        let meminfo =
            "MemTotal:       1000000 kB\nMemFree:          10000 kB\nMemAvailable:    250000 kB\n";
        assert_eq!(parse_meminfo(meminfo).unwrap(), (1_000_000, 250_000));
    }

    #[test]
    fn rejects_incomplete_memory_data() {
        assert!(parse_meminfo("MemTotal: 1000 kB\n").is_err());
    }

    #[test]
    fn reads_process_name_and_resident_memory() {
        let directory = std::env::temp_dir().join(format!(
            "flowork-monitor-test-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        let process_dir = directory.join("1234");
        fs::create_dir_all(&process_dir).unwrap();
        fs::write(process_dir.join("comm"), "example\n").unwrap();
        fs::write(
            process_dir.join("status"),
            "Name:\texample\nVmRSS:\t256 kB\n",
        )
        .unwrap();
        assert_eq!(
            process_info(&process_dir),
            Some(ProcessInfo {
                pid: 1234,
                name: "example".to_owned(),
                resident_kib: 256
            })
        );
        fs::remove_dir_all(directory).unwrap();
    }
}

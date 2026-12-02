//! "Why is my computer slow?" (`friday slow`, switch: `slow-why`). One look
//! at what is true right now: how long programs have been waiting for the
//! processor, memory and disk (the kernel's pressure numbers), who waited
//! most, and the three programs using the most processor and memory. Program
//! names only, never what they are doing; nothing is changed or sent.

/// Waiting of at least this many percent of the last ten seconds is "struggling".
const STRUGGLING: f32 = 10.0;

#[derive(Debug, Default)]
pub struct Reading {
    pub cpu: Option<f32>,
    pub memory: Option<f32>,
    pub io: Option<f32>,
    pub memory_culprit: Option<(String, f32)>,
    pub io_culprit: Option<(String, f32)>,
    pub top_cpu: Vec<(String, f32)>,
    pub top_memory: Vec<(String, f32)>,
}

/// The `n` biggest by name from `ps -eo pcpu=,pmem=,comm=` lines: the numbers
/// of one program's processes (a browser has dozens) add up. `col` is 0 for
/// the processor and 1 for memory.
pub fn top_by(ps: &str, col: usize, n: usize) -> Vec<(String, f32)> {
    let mut sums: Vec<(String, f32)> = Vec::new();
    for line in ps.lines() {
        let mut it = line.split_whitespace();
        let (Some(a), Some(b)) = (it.next(), it.next()) else {
            continue;
        };
        let name = it.collect::<Vec<_>>().join(" ");
        let Ok(v) = [a, b][col].parse::<f32>() else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        match sums.iter_mut().find(|s| s.0 == name) {
            Some(s) => s.1 += v,
            None => sums.push((name, v)),
        }
    }
    sums.sort_by(|a, b| b.1.total_cmp(&a.1));
    sums.retain(|s| s.1 >= 1.0);
    sums.truncate(n);
    sums
}

fn list(v: &[(String, f32)]) -> String {
    v.iter()
        .map(|(n, p)| format!("{n} ({p:.0}%)"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn render(r: &Reading) -> String {
    let waits = [
        ("the processor", r.cpu),
        ("memory", r.memory),
        ("the disk", r.io),
    ];
    let worst = waits
        .iter()
        .filter_map(|(n, v)| v.map(|v| (*n, v)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let mut out = Vec::new();
    match worst {
        Some((what, v)) if v >= STRUGGLING => {
            out.push(format!(
                "Right now programs spend {v:.0}% of their time waiting for {what}: that is what feels slow."
            ));
            let who = match what {
                "memory" => &r.memory_culprit,
                "the disk" => &r.io_culprit,
                _ => &None,
            };
            if let Some((name, p)) = who {
                out.push(format!("{name} waited the most ({p:.0}%)."));
            }
        }
        Some(_) => out.push(
            "Nothing is waiting for the processor, memory or disk right now. If it felt slow a moment ago, it has passed; friday why shows what happened."
                .to_string(),
        ),
        None => out.push("This computer does not report how long programs wait, so I can only list what is busiest.".to_string()),
    }
    if !r.top_cpu.is_empty() {
        out.push(format!("Using the most processor: {}.", list(&r.top_cpu)));
    }
    if !r.top_memory.is_empty() {
        out.push(format!("Using the most memory: {}.", list(&r.top_memory)));
    }
    out.push("I only looked; nothing was closed or changed.".to_string());
    out.join("\n")
}

#[cfg(target_os = "linux")]
pub fn read() -> Reading {
    let psi = |f: &str| {
        std::fs::read_to_string(format!("/proc/pressure/{f}"))
            .ok()
            .and_then(|t| crate::pressure_watch::some_avg10(&t))
    };
    let tree = crate::pressure_watch::user_tree();
    let ps = std::process::Command::new("ps")
        .args(["-eo", "pcpu=,pmem=,comm="])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    Reading {
        cpu: psi("cpu"),
        memory: psi("memory"),
        io: psi("io"),
        memory_culprit: tree
            .as_deref()
            .and_then(|t| crate::pressure_watch::culprit(t, "memory")),
        io_culprit: tree
            .as_deref()
            .and_then(|t| crate::pressure_watch::culprit(t, "io")),
        top_cpu: top_by(&ps, 0, 3),
        top_memory: top_by(&ps, 1, 3),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn read() -> Reading {
    Reading::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_of_one_program_add_up_and_the_small_ones_are_left_out() {
        let ps = " 30.0  2.0 chrome\n 25.5  3.0 chrome\n  9.0  0.5 code\n  0.1  0.1 sh\n";
        let top = top_by(ps, 0, 3);
        assert_eq!(top[0].0, "chrome");
        assert!((top[0].1 - 55.5).abs() < 0.01);
        assert_eq!(top.len(), 2, "{top:?}");
        assert_eq!(top_by(ps, 1, 1)[0].0, "chrome");
    }

    #[test]
    fn it_names_what_is_waited_for_and_who_waited() {
        let busy = render(&Reading {
            memory: Some(34.0),
            cpu: Some(5.0),
            memory_culprit: Some(("Firefox".into(), 30.0)),
            top_cpu: vec![("firefox".into(), 70.0)],
            ..Reading::default()
        });
        assert!(
            busy.contains("34% of their time waiting for memory"),
            "{busy}"
        );
        assert!(busy.contains("Firefox waited the most"), "{busy}");
        assert!(
            busy.contains("Using the most processor: firefox (70%)"),
            "{busy}"
        );
        let calm = render(&Reading {
            cpu: Some(1.0),
            memory: Some(0.0),
            io: Some(0.0),
            ..Reading::default()
        });
        assert!(calm.contains("Nothing is waiting"), "{calm}");
        assert!(render(&Reading::default()).contains("does not report"));
    }
}

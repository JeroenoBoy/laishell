//! `m` — System monitor, btop-style: CPU (total, per core, history), memory and swap, GPU,
//! disks and disk I/O, network rates, temperatures, battery, and a process list that can be
//! sorted (`Space`), filtered (`/`) and signalled (`d` terminates, `Enter` for more).
//!
//! A worker thread takes a reading every `monitor.interval_ms` while the module is shown and
//! stops when it is hidden; the overlay polls [`CommandModule::live_generation`] to redraw.

use crate::modules::{
    BadgeStyle, CommandModule, Graph, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::monitor::{self, bytes, duration, rate, Proc, Sampler, Snapshot, HISTORY};
use crate::ui::components::{back_item, bit, chip_item, format_facts, format_keys, hero_item};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Overview,
    Processes,
    Cores,
    Process(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Cpu,
    Memory,
    Pid,
    Name,
}

impl Sort {
    const ALL: [Sort; 4] = [Sort::Cpu, Sort::Memory, Sort::Pid, Sort::Name];

    fn label(self) -> &'static str {
        match self {
            Sort::Cpu => "CPU",
            Sort::Memory => "Memory",
            Sort::Pid => "PID",
            Sort::Name => "Name",
        }
    }

    fn step(self, forward: bool) -> Sort {
        let i = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        let n = Self::ALL.len();
        Self::ALL[if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        }]
    }

    fn apply(self, procs: &mut [Proc]) {
        match self {
            Sort::Cpu => procs.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss.cmp(&a.rss))),
            Sort::Memory => procs.sort_by_key(|p| std::cmp::Reverse(p.rss)),
            Sort::Pid => procs.sort_by_key(|p| p.pid),
            Sort::Name => procs.sort_by_key(|p| (p.name.to_lowercase(), p.pid)),
        }
    }
}

#[derive(Default)]
struct Live {
    snapshot: Mutex<Snapshot>,
    generation: AtomicU64,
    /// Bumped to stop the running worker (each worker remembers the session it belongs to).
    session: AtomicU64,
    interval_ms: AtomicU64,
}

pub struct MonitorModule {
    stack: Mutex<Vec<View>>,
    sort: Mutex<Sort>,
    live: Arc<Live>,
    /// Framed header (hero card + chips) built by the last `items()` call.
    header: Mutex<Vec<ModuleItem>>,
}

impl Default for MonitorModule {
    fn default() -> Self {
        Self::new()
    }
}

fn pct(v: f64) -> String {
    format!("{v:.0}%")
}

/// Warning / danger colours only where a value is actually high.
fn load_style(v: f64) -> BadgeStyle {
    if v >= 90.0 {
        BadgeStyle::Danger
    } else if v >= 75.0 {
        BadgeStyle::Warning
    } else {
        BadgeStyle::Accent
    }
}

/// Row `tone` meta matching the badge style, so the lead glyph and bars follow the load.
fn tone_name(v: f64) -> &'static str {
    if v >= 90.0 {
        "danger"
    } else if v >= 75.0 {
        "warning"
    } else {
        "neutral"
    }
}

fn state_label(c: char) -> &'static str {
    match c {
        'R' => "Running",
        'S' => "Sleeping",
        'D' => "Waiting for disk",
        'Z' => "Zombie",
        'T' | 't' => "Stopped",
        'I' => "Idle",
        'X' => "Dead",
        _ => "Unknown",
    }
}

fn proc_row(p: &Proc, section: &str) -> ModuleItem {
    ModuleItem::new(format!("proc:{}", p.pid), p.name.clone())
        .with_subtitle(format!("{} · {} · {}", p.pid, p.user, p.cmd))
        .with_icon(if p.state == 'R' { "󰐊" } else { "󰘔" })
        .with_badge(
            format!("{:>5.1}%  {}", p.cpu, bytes(p.rss as f64)),
            if p.cpu >= 50.0 {
                BadgeStyle::Warning
            } else {
                BadgeStyle::Normal
            },
        )
        .with_section(section)
        .with_search(format!("{} {} {} {}", p.name, p.pid, p.user, p.cmd))
        .with_meta("pid", p.pid.to_string())
        .with_meta("name", p.name.clone())
        .with_meta("keys", format_keys(&[("↵", "details"), ("d", "terminate")]))
}

fn row(
    id: &str,
    title: impl Into<String>,
    sub: impl Into<String>,
    icon: &str,
    section: &str,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_section(section)
}

impl MonitorModule {
    pub fn new() -> Self {
        Self {
            stack: Mutex::new(vec![View::Overview]),
            sort: Mutex::new(Sort::Cpu),
            header: Mutex::new(Vec::new()),
            live: Arc::new(Live {
                interval_ms: AtomicU64::new(1000),
                ..Live::default()
            }),
        }
    }

    fn view(&self) -> View {
        self.stack
            .lock()
            .ok()
            .and_then(|s| s.last().copied())
            .unwrap_or(View::Overview)
    }

    fn push(&self, v: View) {
        if let Ok(mut s) = self.stack.lock() {
            if s.last() != Some(&v) {
                s.push(v);
            }
        }
    }

    fn sort(&self) -> Sort {
        self.sort.lock().map(|s| *s).unwrap_or(Sort::Cpu)
    }

    fn snapshot(&self) -> Snapshot {
        self.live
            .snapshot
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// Takes a first reading right away (so the page isn't empty), then keeps sampling on a
    /// worker thread until [`stop`](Self::stop) or the next start.
    fn start(&self) {
        let session = self.live.session.fetch_add(1, Ordering::SeqCst) + 1;
        let mut sampler = Sampler::new();
        let first = sampler.sample();
        if let Ok(mut s) = self.live.snapshot.lock() {
            *s = first;
        }
        let live = Arc::clone(&self.live);
        std::thread::spawn(move || {
            // A short first gap so rates and CPU use show up quickly.
            let mut wait = Duration::from_millis(350);
            loop {
                std::thread::sleep(wait);
                if live.session.load(Ordering::SeqCst) != session {
                    break;
                }
                let snap = sampler.sample();
                if let Ok(mut s) = live.snapshot.lock() {
                    *s = snap;
                }
                live.generation.fetch_add(1, Ordering::SeqCst);
                let base_ms = live.interval_ms.load(Ordering::SeqCst);
                wait = Duration::from_millis(crate::system::power::monitor_interval_ms(base_ms));
            }
        });
    }

    fn stop(&self) {
        self.live.session.fetch_add(1, Ordering::SeqCst);
    }

    fn overview(&self, s: &Snapshot, top: usize) -> Vec<ModuleItem> {
        let mut items = Vec::new();

        // The host, kernel, uptime and load live in the hero card above the list.

        let sec = "CPU";
        let avg_freq = if s.freqs.is_empty() {
            String::new()
        } else {
            format!(
                "{:.2} GHz · ",
                s.freqs.iter().sum::<f64>() / s.freqs.len() as f64 / 1000.0
            )
        };
        items.push(
            row(
                "cpu",
                if s.cpu_model.is_empty() {
                    "CPU".to_string()
                } else {
                    s.cpu_model.clone()
                },
                avg_freq.trim_end_matches(" · ").to_string(),
                "󰻠",
                sec,
            )
            .with_badge(pct(s.cpu), load_style(s.cpu))
            .with_graph(Graph::history(
                s.cpu_history.iter().copied(),
                Some(100.0),
                HISTORY,
            )),
        );
        let busiest = s.cores.iter().copied().fold(0.0, f64::max);
        items.push(
            row(
                "cores",
                format!("{} threads", s.cores.len()),
                "Load per thread · Enter for every core",
                "󰍛",
                sec,
            )
            .with_badge(format!("busiest {}", pct(busiest)), BadgeStyle::Normal)
            .with_graph(Graph::bars(s.cores.iter().copied(), Some(100.0)))
            .with_meta("open", "cores")
            .with_meta("keys", format_keys(&[("↵", "every core")])),
        );
        items.push(
            row(
                "tasks",
                format!("{} tasks", s.tasks),
                format!("{} running · Enter lists every process", s.running),
                "󰒋",
                sec,
            )
            .with_meta("open", "processes")
            .with_meta("keys", format_keys(&[("↵", "processes")])),
        );

        let sec = "Memory";
        let m = &s.mem;
        if m.total > 0 {
            let used = m.used as f64 / m.total as f64 * 100.0;
            items.push(
                row(
                    "mem",
                    format!("RAM {} / {}", bytes(m.used as f64), bytes(m.total as f64)),
                    format!(
                        "available {} · cache {}",
                        bytes(m.available as f64),
                        bytes(m.cached as f64),
                    ),
                    "󰍛",
                    sec,
                )
                .with_badge(pct(used), load_style(used))
                .with_graph(Graph::history(
                    s.mem_history.iter().copied(),
                    Some(100.0),
                    HISTORY,
                )),
            );
        }
        if m.swap_total > 0 {
            let used = m.swap_used as f64 / m.swap_total as f64 * 100.0;
            items.push(
                row(
                    "swap",
                    format!(
                        "Swap {} / {}",
                        bytes(m.swap_used as f64),
                        bytes(m.swap_total as f64)
                    ),
                    "Memory moved out to disk or zram",
                    "󰾴",
                    sec,
                )
                .with_badge(pct(used), load_style(used))
                .with_progress(used / 100.0)
                .with_meta("tone", tone_name(used)),
            );
        }

        for (i, g) in s.gpus.iter().enumerate() {
            let vram = match (g.vram_used, g.vram_total) {
                (Some(u), Some(t)) if t > 0 => {
                    format!("VRAM {} / {}", bytes(u as f64), bytes(t as f64))
                }
                _ => "Graphics".to_string(),
            };
            items.push(
                row(
                    &format!("gpu:{i}"),
                    format!("GPU · {}", g.name),
                    vram,
                    "󰢮",
                    "GPU",
                )
                .with_badge(pct(g.busy), load_style(g.busy))
                .with_progress(g.busy / 100.0)
                .with_meta("tone", tone_name(g.busy)),
            );
        }

        let sec = "Storage";
        for d in &s.disks {
            let used = d.used as f64 / d.total as f64 * 100.0;
            items.push(
                row(
                    &format!("disk:{}", d.mount),
                    d.mount.clone(),
                    format!(
                        "{} · {} · {} free",
                        d.device,
                        d.fs,
                        bytes(d.total.saturating_sub(d.used) as f64)
                    ),
                    "󰋊",
                    sec,
                )
                .with_badge(
                    format!("{} / {}", bytes(d.used as f64), bytes(d.total as f64)),
                    if used >= 92.0 {
                        BadgeStyle::Danger
                    } else if used >= 85.0 {
                        BadgeStyle::Warning
                    } else {
                        BadgeStyle::Normal
                    },
                )
                .with_progress(used / 100.0),
            );
        }
        items.push(
            row(
                "disk-io",
                format!("Read {} · Write {}", rate(s.disk_read), rate(s.disk_write)),
                "Every physical disk together · filled = read, dashed = write",
                "󰓅",
                sec,
            )
            .with_graph(
                Graph::history(s.disk_read_history.iter().copied(), None, HISTORY)
                    .with_line(s.disk_write_history.iter().copied()),
            ),
        );

        let sec = "Network";
        for n in &s.net {
            items.push(
                row(
                    &format!("net:{}", n.name),
                    n.name.clone(),
                    format!(
                        "↓ {}  ↑ {} since boot · filled = download, dashed = upload",
                        bytes(n.rx_total as f64),
                        bytes(n.tx_total as f64),
                    ),
                    if n.name.starts_with('w') {
                        "󰖩"
                    } else {
                        "󰈀"
                    },
                    sec,
                )
                .with_badge(
                    format!("↓ {}  ↑ {}", rate(n.rx_rate), rate(n.tx_rate)),
                    BadgeStyle::Normal,
                )
                .with_graph(
                    Graph::history(n.rx_history.iter().copied(), None, HISTORY)
                        .with_line(n.tx_history.iter().copied()),
                ),
            );
        }

        let sec = "Temperatures";
        for t in &s.sensors {
            let crit = t.critical.unwrap_or(100.0);
            let style = if t.celsius >= crit - 5.0 || t.celsius >= 95.0 {
                BadgeStyle::Danger
            } else if t.celsius >= crit - 15.0 || t.celsius >= 80.0 {
                BadgeStyle::Warning
            } else {
                BadgeStyle::Normal
            };
            let sub = match (t.label.is_empty(), t.critical) {
                (true, Some(c)) => format!("critical at {c:.0} °C"),
                (false, Some(c)) => format!("{} · critical at {c:.0} °C", t.label),
                (false, None) => t.label.clone(),
                (true, None) => "Sensor".to_string(),
            };
            items.push(
                row(&format!("temp:{}", t.chip), t.chip.clone(), sub, "󰔏", sec)
                    .with_badge(format!("{:.0} °C", t.celsius), style)
                    .with_progress(t.celsius / crit)
                    .with_meta(
                        "tone",
                        if style == BadgeStyle::Danger {
                            "danger"
                        } else if style == BadgeStyle::Warning {
                            "warning"
                        } else {
                            "neutral"
                        },
                    ),
            );
        }

        if let Some(b) = &s.battery {
            let mut parts = vec![b.status.clone()];
            if let Some(w) = b.watts {
                parts.push(format!("{w:.1} W"));
            }
            if let Some(t) = b.time_left {
                parts.push(format!(
                    "{} {}",
                    duration(t),
                    if b.status == "Charging" {
                        "to full"
                    } else {
                        "left"
                    }
                ));
            }
            if let Some(h) = b.health {
                parts.push(format!("health {h:.0}%"));
            }
            if let Some(c) = b.cycles {
                parts.push(format!("{c} cycles"));
            }
            items.push(
                row(
                    "battery",
                    format!("Battery · {}", b.name),
                    parts.join(" · "),
                    "󰁹",
                    "Battery",
                )
                .with_badge(
                    format!("{}%", b.percent),
                    if b.percent <= 10 && b.status == "Discharging" {
                        BadgeStyle::Danger
                    } else {
                        BadgeStyle::Accent
                    },
                )
                .with_progress(f64::from(b.percent) / 100.0),
            );
        }

        let sort = self.sort();
        let sec = format!("Top processes · by {}", sort.label());
        let mut procs = s.procs.clone();
        sort.apply(&mut procs);
        for p in procs.iter().take(top) {
            items.push(proc_row(p, &sec));
        }
        items.push(
            row(
                "all-procs",
                format!("All processes ({})", s.procs.len()),
                "Sort, filter, terminate",
                "󰒋",
                &sec,
            )
            .with_meta("open", "processes")
            .with_meta("keys", format_keys(&[("↵", "open"), ("s", "sort")])),
        );
        items
    }

    /// Framed hero card + quick-action chips above the list: live system health on the
    /// overview, the matching summary (and a back pill) on every sub-page.
    fn build_header(&self, s: &Snapshot) -> Vec<ModuleItem> {
        let sort = self.sort();
        let mut header = Vec::new();
        match self.view() {
            View::Overview => {
                let m = &s.mem;
                let mem_fact = if m.total > 0 {
                    format!("{} / {}", bytes(m.used as f64), bytes(m.total as f64))
                } else {
                    "—".to_string()
                };
                let load_fact = format!("{:.2} {:.2} {:.2}", s.load[0], s.load[1], s.load[2]);
                let temp_fact = s
                    .sensors
                    .iter()
                    .map(|t| t.celsius)
                    .reduce(f64::max)
                    .map(|c| format!("{c:.0} °C"))
                    .unwrap_or_else(|| "—".to_string());
                header.push(
                    hero_item(
                        "__hero",
                        if s.hostname.is_empty() {
                            "This computer".to_string()
                        } else {
                            s.hostname.clone()
                        },
                        format!(
                            "Linux {} · up {} · {} tasks",
                            s.kernel,
                            duration(s.uptime_secs),
                            s.tasks
                        ),
                        "󰍹",
                    )
                    .with_meta("eyebrow", "System monitor · live")
                    .with_meta("on", bit(s.cpu < 90.0))
                    .with_meta("tone", tone_name(s.cpu))
                    .with_meta(
                        "facts",
                        format_facts(&[
                            ("CPU", &pct(s.cpu)),
                            ("Memory", &mem_fact),
                            ("Load", &load_fact),
                            ("Temp", &temp_fact),
                        ]),
                    )
                    .with_badge(pct(s.cpu), load_style(s.cpu)),
                );
                header.push(chip_item(
                    "__chip:s",
                    's',
                    "Sort",
                    format!("By {}", sort.label()),
                    "󰒺",
                    false,
                ));
                header.push(chip_item(
                    "__chip:r",
                    'r',
                    "Refresh",
                    "Take a new reading",
                    "󰑓",
                    false,
                ));
                header.push(chip_item(
                    "__chip:p",
                    'p',
                    "Processes",
                    format!("All {}", s.procs.len()),
                    "󰒋",
                    false,
                ));
            }
            View::Processes => {
                let mut procs = s.procs.clone();
                sort.apply(&mut procs);
                let cpu: f64 = procs.iter().map(|p| p.cpu).sum();
                let rss: f64 = procs.iter().map(|p| p.rss as f64).sum();
                header.push(back_item("Overview"));
                header.push(
                    hero_item(
                        "__hero",
                        format!("{} processes", procs.len()),
                        format!(
                            "{} running · {} CPU · {} resident",
                            s.running,
                            pct(cpu),
                            bytes(rss)
                        ),
                        "󰒋",
                    )
                    .with_meta("eyebrow", "System monitor · Processes")
                    .with_meta("on", bit(true))
                    .with_meta(
                        "facts",
                        format_facts(&[
                            ("Processes", &procs.len().to_string()),
                            ("Running", &s.running.to_string()),
                            ("CPU", &pct(cpu)),
                            ("Resident", &bytes(rss)),
                        ]),
                    )
                    .with_badge(format!("By {}", sort.label()), BadgeStyle::Accent),
                );
                header.push(chip_item(
                    "__chip:s",
                    's',
                    "Sort",
                    format!("By {}", sort.label()),
                    "󰒺",
                    false,
                ));
                header.push(chip_item(
                    "__chip:r",
                    'r',
                    "Refresh",
                    "Take a new reading",
                    "󰑓",
                    false,
                ));
            }
            View::Cores => {
                let busiest = s.cores.iter().copied().fold(0.0, f64::max);
                let average = if s.cores.is_empty() {
                    0.0
                } else {
                    s.cores.iter().sum::<f64>() / s.cores.len() as f64
                };
                let freq = if s.freqs.is_empty() {
                    "—".to_string()
                } else {
                    format!(
                        "{:.2} GHz",
                        s.freqs.iter().sum::<f64>() / s.freqs.len() as f64 / 1000.0
                    )
                };
                header.push(back_item("Overview"));
                header.push(
                    hero_item(
                        "__hero",
                        format!("{} threads", s.cores.len()),
                        format!("Busiest {} · {} on average", pct(busiest), pct(average)),
                        "󰻠",
                    )
                    .with_meta("eyebrow", "System monitor · Cores")
                    .with_meta("on", bit(true))
                    .with_meta("tone", tone_name(busiest))
                    .with_meta(
                        "facts",
                        format_facts(&[
                            ("Threads", &s.cores.len().to_string()),
                            ("Busiest", &pct(busiest)),
                            ("Average", &pct(average)),
                            ("Clock", &freq),
                        ]),
                    )
                    .with_badge(pct(s.cpu), load_style(s.cpu)),
                );
                header.push(chip_item(
                    "__chip:r",
                    'r',
                    "Refresh",
                    "Take a new reading",
                    "󰑓",
                    false,
                ));
            }
            View::Process(pid) => {
                let p = s.procs.iter().find(|p| p.pid == pid);
                header.push(back_item("Overview"));
                let hero = match p {
                    Some(p) => hero_item("__hero", p.name.clone(), p.cmd.clone(), "󰘔")
                        .with_meta("eyebrow", format!("Process {pid}"))
                        .with_meta("on", bit(p.state == 'R'))
                        .with_meta(
                            "facts",
                            format_facts(&[
                                ("PID", &p.pid.to_string()),
                                ("User", &p.user),
                                ("CPU", &format!("{:.1}%", p.cpu)),
                                ("Memory", &bytes(p.rss as f64)),
                            ]),
                        )
                        .with_badge(state_label(p.state), BadgeStyle::Normal),
                    None => hero_item(
                        "__hero",
                        format!("Process {pid} has exited"),
                        "Esc goes back to the list",
                        "󰅚",
                    )
                    .with_meta("eyebrow", "Process")
                    .with_meta("on", "0")
                    .with_badge("Gone", BadgeStyle::Warning),
                };
                header.push(hero);
                header.push(chip_item(
                    "__chip:r",
                    'r',
                    "Refresh",
                    "Take a new reading",
                    "󰑓",
                    false,
                ));
            }
        }
        header
    }

    /// Single-key quick actions from the header chips (`header_items` with a `key` meta).
    fn trigger_shortcut(&self, key: char, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match key {
            's' => {
                let next = self.sort().step(true);
                if let Ok(mut s) = self.sort.lock() {
                    *s = next;
                }
                ModuleOutcome::Refresh(Some(format!("Sorted by {}", next.label())))
            }
            'p' => {
                self.push(View::Processes);
                ModuleOutcome::Refresh(None)
            }
            'r' => ModuleOutcome::Refresh(None),
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn processes(&self, s: &Snapshot) -> Vec<ModuleItem> {
        let sort = self.sort();
        let mut items = vec![row(
            "sort",
            "Sort by",
            "Space / Enter / h / l to change",
            "󰒺",
            "Processes",
        )
        .with_badge(sort.label(), BadgeStyle::Accent)
        .with_meta("keys", format_keys(&[("↵", "change"), ("h/l", "cycle")]))];
        let mut procs = s.procs.clone();
        sort.apply(&mut procs);
        let total_cpu: f64 = procs.iter().map(|p| p.cpu).sum();
        let sec = format!(
            "{} processes · {} CPU · {} resident",
            procs.len(),
            pct(total_cpu),
            bytes(procs.iter().map(|p| p.rss as f64).sum())
        );
        items.extend(procs.iter().map(|p| proc_row(p, &sec)));
        items
    }

    fn cores(s: &Snapshot) -> Vec<ModuleItem> {
        s.cores
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let sub = s
                    .freqs
                    .get(i)
                    .map(|f| format!("{:.2} GHz", f / 1000.0))
                    .unwrap_or_default();
                row(&format!("core:{i}"), format!("CPU {i}"), sub, "󰻠", "Cores")
                    .with_badge(pct(*c), load_style(*c))
                    .with_progress(c / 100.0)
                    .with_meta("tone", tone_name(*c))
            })
            .collect()
    }

    fn process(s: &Snapshot, pid: u32) -> Vec<ModuleItem> {
        let Some(p) = s.procs.iter().find(|p| p.pid == pid) else {
            return vec![row(
                "gone",
                format!("Process {pid} has exited"),
                "Esc goes back to the list",
                "󰅚",
                "Process",
            )];
        };
        let sec = "Process";
        let info = |id: &str, key: &str, value: String, icon: &str| {
            row(id, value.clone(), key, icon, sec)
                .with_meta("copy", value)
                .with_meta("keys", format_keys(&[("↵", "copy")]))
        };
        let mut items = vec![
            info("name", "Name", p.name.clone(), "󰘔"),
            info("pid", "PID · Enter copies", p.pid.to_string(), "󰆏"),
            info("user", "User", p.user.clone(), "󰀄"),
            info("state", "State", state_label(p.state).to_string(), "󰐊"),
            info("cpu", "CPU (whole machine)", format!("{:.1}%", p.cpu), "󰻠"),
            info("mem", "Resident memory", bytes(p.rss as f64), "󰍛"),
            info("threads", "Threads", p.threads.to_string(), "󰓁"),
            info("age", "Running for", duration(p.age_secs), "󰔟"),
        ];
        if let Some(parent) = s.procs.iter().find(|x| x.pid == p.ppid) {
            items.push(
                row(
                    "parent",
                    format!("{} ({})", parent.name, parent.pid),
                    "Parent · Enter opens it",
                    "󰁝",
                    sec,
                )
                .with_meta("goto", parent.pid.to_string())
                .with_meta("keys", format_keys(&[("↵", "open")])),
            );
        }
        items.push(info(
            "cmd",
            "Command line · Enter copies",
            p.cmd.clone(),
            "󰆍",
        ));
        let children: Vec<&Proc> = s.procs.iter().filter(|x| x.ppid == pid).collect();
        for c in children {
            items.push(proc_row(c, "Children").with_meta("goto", c.pid.to_string()));
        }

        let act = |id: &str, title: &str, sub: &str, icon: &str| {
            row(id, title, sub, icon, "Actions")
                .with_meta("pid", p.pid.to_string())
                .with_meta("keys", format_keys(&[("↵", "run")]))
        };
        items.push(act("term", "Terminate", "Ask it to quit (SIGTERM)", "󰅙"));
        items.push(act("kill", "Kill", "Stop it at once (SIGKILL)", "󰚌"));
        if matches!(p.state, 'T' | 't') {
            items.push(act("cont", "Resume", "Let it run again (SIGCONT)", "󰐊"));
        } else {
            items.push(act(
                "stop",
                "Pause",
                "Freeze it until resumed (SIGSTOP)",
                "󰏤",
            ));
        }
        items
    }

    fn confirm_signal(&self, pid: u32, name: &str, kill: bool) -> ModuleOutcome {
        ModuleOutcome::Confirm {
            prompt: format!(
                "{} {name} ({pid})? [y/N]",
                if kill { "Kill" } else { "Terminate" }
            ),
            action_id: format!("{}:{pid}:{name}", if kill { "KILL" } else { "TERM" }),
        }
    }
}

impl CommandModule for MonitorModule {
    fn id(&self) -> &str {
        "monitor"
    }

    fn name(&self) -> &str {
        "System Monitor"
    }

    fn description(&self) -> &str {
        "CPU, memory, disks, network, temperatures, battery & processes"
    }

    fn icon(&self) -> &str {
        "󰍹"
    }

    fn key(&self) -> char {
        'm'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["top", "btop", "htop", "stats", "sysmon"]
    }

    /// Every row is rebuilt on each reading, so the process list is capped (filtering with `/`
    /// still searches every process).
    fn max_results(&self) -> Option<usize> {
        Some(150)
    }

    fn on_open(&self) {
        if let Ok(mut s) = self.stack.lock() {
            *s = vec![View::Overview];
        }
        self.start();
    }

    fn on_hidden(&self) {
        self.stop();
    }

    fn go_back(&self) -> bool {
        let Ok(mut s) = self.stack.lock() else {
            return false;
        };
        if s.len() <= 1 {
            return false;
        }
        s.pop();
        true
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        let stack = self.stack.lock().ok()?.clone();
        let snap = self.live.snapshot.lock().ok()?;
        let parts: Vec<String> = stack
            .iter()
            .skip(1)
            .map(|v| match v {
                View::Overview => String::new(),
                View::Processes => "Processes".to_string(),
                View::Cores => "Cores".to_string(),
                View::Process(pid) => snap
                    .procs
                    .iter()
                    .find(|p| p.pid == *pid)
                    .map(|p| format!("{} ({pid})", p.name))
                    .unwrap_or_else(|| pid.to_string()),
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(" › "))
    }

    fn live_generation(&self) -> Option<u64> {
        Some(self.live.generation.load(Ordering::SeqCst))
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.view() {
            View::Overview => vec![
                ("j/k", "move"),
                ("Enter", "open"),
                ("s", "sort"),
                ("p", "processes"),
                ("d", "terminate"),
                ("Esc", "back"),
            ],
            View::Processes => vec![
                ("/", "filter"),
                ("s", "sort"),
                ("Enter", "details"),
                ("d", "terminate"),
                ("Esc", "back"),
            ],
            View::Cores => vec![("j/k", "move"), ("r", "refresh"), ("Esc", "back")],
            View::Process(_) => vec![("Enter", "run / copy"), ("d", "terminate"), ("Esc", "back")],
        }
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let cfg = &ctx.config.monitor;
        self.live
            .interval_ms
            .store(cfg.interval_ms.max(250), Ordering::SeqCst);
        let snap = self.snapshot();
        let items = match self.view() {
            View::Overview => self.overview(&snap, cfg.top_processes),
            View::Processes => self.processes(&snap),
            View::Cores => Self::cores(&snap),
            View::Process(pid) => Self::process(&snap, pid),
        };
        *self.header.lock().unwrap_or_else(|e| e.into_inner()) = self.build_header(&snap);
        items
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header
            .lock()
            .map(|h| h.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        if let Some(key) = item
            .id
            .strip_prefix("__chip:")
            .and_then(|k| k.chars().next())
        {
            return self.trigger_shortcut(key, ctx);
        }
        let pid: Option<u32> = item.meta.get("pid").and_then(|p| p.parse().ok());
        let name = item.meta.get("name").cloned().unwrap_or_default();

        // Sorting: Space anywhere a process list shows, Enter / h / l on the sort row.
        let sort_step = match (action, item.id.as_str()) {
            (ItemAction::Select | ItemAction::Increment, "sort") => Some(true),
            (ItemAction::Decrement, "sort") => Some(false),
            (ItemAction::Toggle, _) if !matches!(self.view(), View::Process(_)) => Some(true),
            _ => None,
        };
        if let Some(forward) = sort_step {
            let next = self.sort().step(forward);
            if let Ok(mut s) = self.sort.lock() {
                *s = next;
            }
            return ModuleOutcome::Refresh(Some(format!("Sorted by {}", next.label())));
        }

        match action {
            ItemAction::Refresh => ModuleOutcome::Refresh(None),
            ItemAction::Delete => match pid.or(match self.view() {
                View::Process(current) => Some(current),
                _ => None,
            }) {
                Some(pid) => {
                    let name = if name.is_empty() {
                        self.snapshot()
                            .procs
                            .iter()
                            .find(|p| p.pid == pid)
                            .map(|p| p.name.clone())
                            .unwrap_or_default()
                    } else {
                        name
                    };
                    self.confirm_signal(pid, &name, false)
                }
                None => ModuleOutcome::Stay(None),
            },
            ItemAction::Select => {
                if let Some(target) = item.meta.get("goto").and_then(|p| p.parse().ok()) {
                    self.push(View::Process(target));
                    return ModuleOutcome::Refresh(None);
                }
                match item.meta.get("open").map(String::as_str) {
                    Some("processes") => {
                        self.push(View::Processes);
                        return ModuleOutcome::Refresh(None);
                    }
                    Some("cores") => {
                        self.push(View::Cores);
                        return ModuleOutcome::Refresh(None);
                    }
                    _ => {}
                }
                if let View::Process(current) = self.view() {
                    let pname = self
                        .snapshot()
                        .procs
                        .iter()
                        .find(|p| p.pid == current)
                        .map(|p| p.name.clone())
                        .unwrap_or_default();
                    match item.id.as_str() {
                        "term" => return self.confirm_signal(current, &pname, false),
                        "kill" => return self.confirm_signal(current, &pname, true),
                        "stop" | "cont" => {
                            let sig = if item.id == "stop" { "STOP" } else { "CONT" };
                            return match monitor::signal(current, sig) {
                                Ok(()) => ModuleOutcome::Refresh(Some(format!(
                                    "{} {pname}",
                                    if sig == "STOP" { "Paused" } else { "Resumed" }
                                ))),
                                Err(e) => ModuleOutcome::Error(e),
                            };
                        }
                        _ => {}
                    }
                    if let Some(text) = item.meta.get("copy") {
                        return ModuleOutcome::CopyToClipboard {
                            text: text.clone(),
                            message: format!("Copied {text}"),
                        };
                    }
                }
                match pid {
                    Some(pid) => {
                        self.push(View::Process(pid));
                        ModuleOutcome::Refresh(None)
                    }
                    None => ModuleOutcome::Stay(None),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn confirm(&self, action_id: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let mut parts = action_id.splitn(3, ':');
        let (Some(sig), Some(pid), name) = (parts.next(), parts.next(), parts.next()) else {
            return ModuleOutcome::Stay(None);
        };
        let Ok(pid) = pid.parse::<u32>() else {
            return ModuleOutcome::Stay(None);
        };
        let name = name.unwrap_or_default();
        match monitor::signal(pid, sig) {
            Ok(()) => ModuleOutcome::Refresh(Some(format!(
                "{} {name} ({pid})",
                if sig == "KILL" {
                    "Killed"
                } else {
                    "Asked to quit:"
                }
            ))),
            Err(e) => ModuleOutcome::Error(format!("Could not signal {name}: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::item_role;

    /// Keys the overlay never hands to a module (movement, modes, counts).
    const RESERVED: &str = "jklhgGmq/:- 0123456789";

    fn p(pid: u32, name: &str, cpu: f64, rss: u64) -> Proc {
        Proc {
            pid,
            name: name.into(),
            cmd: String::new(),
            user: "me".into(),
            cpu,
            rss,
            state: 'S',
            threads: 1,
            ppid: 1,
            age_secs: 0,
        }
    }

    #[test]
    fn sorts_processes() {
        let mut list = vec![p(3, "b", 1.0, 10), p(1, "C", 5.0, 5), p(2, "a", 0.0, 50)];
        Sort::Cpu.apply(&mut list);
        assert_eq!(
            list.iter().map(|x| x.pid).collect::<Vec<_>>(),
            vec![1, 3, 2]
        );
        Sort::Memory.apply(&mut list);
        assert_eq!(
            list.iter().map(|x| x.pid).collect::<Vec<_>>(),
            vec![2, 3, 1]
        );
        Sort::Name.apply(&mut list);
        assert_eq!(
            list.iter().map(|x| x.pid).collect::<Vec<_>>(),
            vec![2, 3, 1]
        );
        Sort::Pid.apply(&mut list);
        assert_eq!(
            list.iter().map(|x| x.pid).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(Sort::Name.step(true), Sort::Cpu);
        assert_eq!(Sort::Cpu.step(false), Sort::Name);
    }

    #[test]
    fn chips_use_free_keys_and_are_handled() {
        let module = MonitorModule::new();
        let cfg = crate::config::Config::default();
        let mut state = crate::config::RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let header = module.build_header(&Snapshot::default());
        let chips: Vec<&ModuleItem> = header.iter().filter(|i| item_role(i) == "chip").collect();
        assert_eq!(chips.len(), 3);
        for chip in &chips {
            let key = chip.meta["key"].chars().next().unwrap();
            assert!(
                !RESERVED.contains(key),
                "chip key `{key}` shadows navigation"
            );
        }

        let sort = chips.iter().find(|c| c.id == "__chip:s").unwrap();
        assert!(matches!(
            module.activate(Some(sort), ItemAction::Select, &mut ctx),
            ModuleOutcome::Refresh(_)
        ));
        assert_eq!(module.sort(), Sort::Memory);

        let processes = chips.iter().find(|c| c.id == "__chip:p").unwrap();
        assert!(matches!(
            module.activate(Some(processes), ItemAction::Select, &mut ctx),
            ModuleOutcome::Refresh(_)
        ));
        assert_eq!(module.view(), View::Processes);

        // Sub-pages keep a back pill; their chips still sort and refresh.
        let header = module.build_header(&Snapshot::default());
        assert_eq!(header[0].meta["role"], "back");
        assert_eq!(header[0].title, "Overview");
        assert!(header.iter().any(|i| i.id == "__chip:s"));
        assert!(!header.iter().any(|i| i.id == "__chip:p"));
    }

    #[test]
    fn worker_stops_when_hidden() {
        let m = MonitorModule::new();
        m.on_open();
        assert!(m.snapshot().samples >= 1);
        let session = m.live.session.load(Ordering::SeqCst);
        m.on_hidden();
        assert_ne!(m.live.session.load(Ordering::SeqCst), session);
    }
}

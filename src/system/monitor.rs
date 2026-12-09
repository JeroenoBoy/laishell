//! Readings for the system monitor (`m`), all from `/proc` and `/sys` (plus `df` for disks):
//! CPU per core, memory and swap, disks and disk I/O, network rates, sensors, battery, GPU and
//! processes. A [`Sampler`] keeps the previous counters, so rates come from the difference.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::time::Instant;

/// Readings kept for the sparklines.
pub const HISTORY: usize = 60;

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub hostname: String,
    pub kernel: String,
    pub uptime_secs: u64,
    pub load: [f64; 3],
    pub tasks: u32,
    pub running: u32,
    pub cpu_model: String,
    /// Whole machine, 0–100.
    pub cpu: f64,
    /// Per logical core, 0–100.
    pub cores: Vec<f64>,
    /// Current frequency per core in MHz (empty without cpufreq).
    pub freqs: Vec<f64>,
    pub cpu_history: VecDeque<f64>,
    pub mem: Memory,
    pub mem_history: VecDeque<f64>,
    pub disks: Vec<Disk>,
    /// Bytes per second over every physical disk.
    pub disk_read: f64,
    pub disk_write: f64,
    pub disk_read_history: VecDeque<f64>,
    pub disk_write_history: VecDeque<f64>,
    pub net: Vec<Iface>,
    pub sensors: Vec<Sensor>,
    pub battery: Option<Battery>,
    pub gpus: Vec<Gpu>,
    pub procs: Vec<Proc>,
    /// How many readings went into this snapshot (rates need two).
    pub samples: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Memory {
    /// Bytes.
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub cached: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

#[derive(Debug, Clone)]
pub struct Disk {
    pub mount: String,
    pub device: String,
    pub fs: String,
    pub total: u64,
    pub used: u64,
}

#[derive(Debug, Clone)]
pub struct Iface {
    pub name: String,
    /// Bytes per second.
    pub rx_rate: f64,
    pub tx_rate: f64,
    /// Bytes since boot.
    pub rx_total: u64,
    pub tx_total: u64,
    pub rx_history: VecDeque<f64>,
    pub tx_history: VecDeque<f64>,
}

#[derive(Debug, Clone)]
pub struct Sensor {
    /// Chip (`coretemp`, `k10temp`, `nvme`, `amdgpu`, …).
    pub chip: String,
    /// Hottest reading's label (`Package id 0`, `Tctl`, `Composite`, …).
    pub label: String,
    pub celsius: f64,
    /// `temp*_crit` or `temp*_max` when the chip reports one.
    pub critical: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Battery {
    pub name: String,
    pub percent: u8,
    pub status: String,
    /// Watts drawn (discharging) or taken in (charging).
    pub watts: Option<f64>,
    /// Seconds until empty (discharging) or full (charging).
    pub time_left: Option<u64>,
    /// Full charge now vs. when new, 0–100.
    pub health: Option<f64>,
    pub cycles: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Gpu {
    pub name: String,
    /// 0–100.
    pub busy: f64,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    /// Full command line (the name in brackets for kernel threads).
    pub cmd: String,
    pub user: String,
    /// Share of the whole machine, 0–100.
    pub cpu: f64,
    /// Resident memory in bytes.
    pub rss: u64,
    pub state: char,
    pub threads: u32,
    pub ppid: u32,
    /// Seconds since the process started.
    pub age_secs: u64,
}

/// Keeps the counters between readings.
pub struct Sampler {
    prev_cpu: Vec<(u64, u64)>,
    prev_net: HashMap<String, (u64, u64)>,
    prev_disk: (u64, u64),
    prev_procs: HashMap<u32, u64>,
    prev_at: Option<Instant>,
    page_size: u64,
    clock_ticks: u64,
    users: HashMap<u32, String>,
    disks: Vec<Disk>,
    disks_at: Option<Instant>,
    static_info: (String, String, String),
    snapshot: Snapshot,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        let num = |name: &str, fallback: u64| {
            crate::system::run_cmd("getconf", &[name])
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(fallback)
        };
        Self {
            prev_cpu: Vec::new(),
            prev_net: HashMap::new(),
            prev_disk: (0, 0),
            prev_procs: HashMap::new(),
            prev_at: None,
            page_size: num("PAGESIZE", 4096),
            clock_ticks: num("CLK_TCK", 100),
            users: read_users(),
            disks: Vec::new(),
            disks_at: None,
            static_info: (
                read_trim("/proc/sys/kernel/hostname"),
                read_trim("/proc/sys/kernel/osrelease"),
                cpu_model(),
            ),
            snapshot: Snapshot::default(),
        }
    }

    /// Takes a reading and returns the updated snapshot.
    pub fn sample(&mut self) -> Snapshot {
        let now = Instant::now();
        let secs = self
            .prev_at
            .map(|t| now.duration_since(t).as_secs_f64())
            .filter(|s| *s > 0.0);
        let mut snap = std::mem::take(&mut self.snapshot);
        snap.samples += 1;
        (snap.hostname, snap.kernel, snap.cpu_model) = self.static_info.clone();

        let uptime = read_trim("/proc/uptime");
        let uptime_secs: f64 = uptime
            .split_whitespace()
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        snap.uptime_secs = uptime_secs as u64;
        let loadavg = read_trim("/proc/loadavg");
        let parts: Vec<&str> = loadavg.split_whitespace().collect();
        for (i, slot) in snap.load.iter_mut().enumerate() {
            *slot = parts.get(i).and_then(|v| v.parse().ok()).unwrap_or(0.0);
        }
        if let Some((r, t)) = parts.get(3).and_then(|v| v.split_once('/')) {
            snap.running = r.parse().unwrap_or(0);
            snap.tasks = t.parse().unwrap_or(0);
        }

        // CPU
        let cpu = read_cpu_times();
        let total_delta = match (cpu.first(), self.prev_cpu.first()) {
            (Some(c), Some(p)) => c.1.saturating_sub(p.1),
            _ => 0,
        };
        let busy = |cur: (u64, u64), prev: Option<&(u64, u64)>| -> f64 {
            let Some(prev) = prev else { return 0.0 };
            let total = cur.1.saturating_sub(prev.1);
            let idle = cur.0.saturating_sub(prev.0);
            if total == 0 {
                0.0
            } else {
                (total.saturating_sub(idle) as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
            }
        };
        if let Some(c) = cpu.first() {
            snap.cpu = busy(*c, self.prev_cpu.first());
        }
        snap.cores = cpu
            .iter()
            .enumerate()
            .skip(1)
            .map(|(i, c)| busy(*c, self.prev_cpu.get(i)))
            .collect();
        snap.freqs = read_freqs(snap.cores.len());
        self.prev_cpu = cpu;
        if self.prev_at.is_some() {
            push(&mut snap.cpu_history, snap.cpu);
        }

        // Memory
        snap.mem = read_memory();
        if snap.mem.total > 0 {
            push(
                &mut snap.mem_history,
                snap.mem.used as f64 / snap.mem.total as f64 * 100.0,
            );
        }

        // Disks: `df` every 10 s is plenty; I/O rates every reading.
        if self
            .disks_at
            .is_none_or(|t| now.duration_since(t).as_secs() >= 10)
        {
            self.disks = read_disks();
            self.disks_at = Some(now);
        }
        snap.disks = self.disks.clone();
        let io = read_disk_io();
        if let Some(s) = secs {
            snap.disk_read = io.0.saturating_sub(self.prev_disk.0) as f64 / s;
            snap.disk_write = io.1.saturating_sub(self.prev_disk.1) as f64 / s;
            push(&mut snap.disk_read_history, snap.disk_read);
            push(&mut snap.disk_write_history, snap.disk_write);
        }
        self.prev_disk = io;

        // Network
        let counters = read_net();
        let mut net = Vec::new();
        for (name, rx, tx) in counters {
            let (rx_rate, tx_rate) = match (secs, self.prev_net.get(&name)) {
                (Some(s), Some((prx, ptx))) => (
                    rx.saturating_sub(*prx) as f64 / s,
                    tx.saturating_sub(*ptx) as f64 / s,
                ),
                _ => (0.0, 0.0),
            };
            let old = snap.net.iter().find(|i| i.name == name);
            let mut rx_history = old.map(|i| i.rx_history.clone()).unwrap_or_default();
            let mut tx_history = old.map(|i| i.tx_history.clone()).unwrap_or_default();
            if secs.is_some() {
                push(&mut rx_history, rx_rate);
                push(&mut tx_history, tx_rate);
            }
            self.prev_net.insert(name.clone(), (rx, tx));
            net.push(Iface {
                name,
                rx_rate,
                tx_rate,
                rx_total: rx,
                tx_total: tx,
                rx_history,
                tx_history,
            });
        }
        snap.net = net;

        snap.sensors = read_sensors();
        snap.battery = read_battery();
        snap.gpus = read_gpus();

        // Processes: CPU share of the whole machine since the last reading.
        let mut procs = Vec::new();
        let mut ticks_now = HashMap::new();
        if let Ok(entries) = fs::read_dir("/proc") {
            for entry in entries.flatten() {
                let Some(pid) = entry
                    .file_name()
                    .to_str()
                    .and_then(|n| n.parse::<u32>().ok())
                else {
                    continue;
                };
                let Some(raw) = read_proc_stat(pid) else {
                    continue;
                };
                ticks_now.insert(pid, raw.ticks);
                let cpu = match self.prev_procs.get(&pid) {
                    Some(prev) if total_delta > 0 => {
                        raw.ticks.saturating_sub(*prev) as f64 / total_delta as f64 * 100.0
                    }
                    _ => 0.0,
                };
                let uid = entry.metadata().map(|m| m.uid()).unwrap_or(0);
                let user = match self.users.get(&uid) {
                    Some(u) => u.clone(),
                    None => uid.to_string(),
                };
                let started = raw.start_ticks as f64 / self.clock_ticks.max(1) as f64;
                procs.push(Proc {
                    pid,
                    cmd: String::new(),
                    name: raw.name,
                    user,
                    cpu: cpu.clamp(0.0, 100.0),
                    rss: raw.rss_pages * self.page_size,
                    state: raw.state,
                    threads: raw.threads,
                    ppid: raw.ppid,
                    age_secs: (uptime_secs - started).max(0.0) as u64,
                });
            }
        }
        // Command lines only for the processes anyone is likely to look at.
        procs.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss.cmp(&a.rss)));
        for p in procs.iter_mut().take(300) {
            p.cmd = read_cmdline(p.pid).unwrap_or_else(|| format!("[{}]", p.name));
        }
        self.prev_procs = ticks_now;
        snap.procs = procs;

        self.prev_at = Some(now);
        self.snapshot = snap.clone();
        snap
    }
}

fn push(hist: &mut VecDeque<f64>, v: f64) {
    if hist.len() >= HISTORY {
        hist.pop_front();
    }
    hist.push_back(v);
}

fn read_trim(path: &str) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn cpu_model() -> String {
    let raw = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    raw.lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            matches!(k.trim(), "model name" | "Model" | "Hardware").then(|| v.trim().to_string())
        })
        .map(|m| {
            m.replace("(R)", "")
                .replace("(TM)", "")
                .replace(" CPU", "")
                .split(" @ ")
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

/// `(idle, total)` jiffies: the `cpu` line first, then one per core.
fn read_cpu_times() -> Vec<(u64, u64)> {
    let raw = fs::read_to_string("/proc/stat").unwrap_or_default();
    raw.lines()
        .take_while(|l| l.starts_with("cpu"))
        .filter_map(|l| {
            let nums: Vec<u64> = l
                .split_whitespace()
                .skip(1)
                .filter_map(|v| v.parse().ok())
                .collect();
            if nums.len() < 4 {
                return None;
            }
            // guest time is already counted in user time
            let total: u64 = nums.iter().take(8).sum();
            Some((nums[3] + nums.get(4).copied().unwrap_or(0), total))
        })
        .collect()
}

fn read_freqs(cores: usize) -> Vec<f64> {
    (0..cores)
        .filter_map(|i| {
            fs::read_to_string(format!(
                "/sys/devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq"
            ))
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map(|khz| khz / 1000.0)
        })
        .collect()
}

fn read_memory() -> Memory {
    let raw = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut kb: HashMap<&str, u64> = HashMap::new();
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if let Some(n) = v.split_whitespace().next().and_then(|n| n.parse().ok()) {
                kb.insert(k, n);
            }
        }
    }
    let get = |k: &str| kb.get(k).copied().unwrap_or(0) * 1024;
    let total = get("MemTotal");
    let available = get("MemAvailable");
    Memory {
        total,
        used: total.saturating_sub(available),
        available,
        cached: get("Cached") + get("SReclaimable") + get("Buffers"),
        swap_total: get("SwapTotal"),
        swap_used: get("SwapTotal").saturating_sub(get("SwapFree")),
    }
}

/// Local, real filesystems (no tmpfs, overlays or snaps), one row per device.
fn read_disks() -> Vec<Disk> {
    let Ok(out) = crate::system::run_cmd("df", &["-P", "-l", "-B1", "-T"]) else {
        return Vec::new();
    };
    let skip_fs = [
        "tmpfs",
        "devtmpfs",
        "efivarfs",
        "overlay",
        "squashfs",
        "ramfs",
        "fuse.portal",
        "nsfs",
        "proc",
        "sysfs",
        "cgroup2",
    ];
    let mut disks: Vec<Disk> = Vec::new();
    for line in out.lines().skip(1) {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 7 {
            continue;
        }
        let (device, fs_type) = (p[0], p[1]);
        let mount = p[6..].join(" ");
        if skip_fs.contains(&fs_type)
            || !device.starts_with('/')
            || mount.starts_with("/nix/store")
            || mount.starts_with("/boot") && fs_type != "vfat"
        {
            continue;
        }
        let (Ok(total), Ok(used)) = (p[2].parse::<u64>(), p[3].parse::<u64>()) else {
            continue;
        };
        if total == 0 {
            continue;
        }
        // btrfs subvolumes and bind mounts: keep the shortest mount point per device.
        if let Some(d) = disks.iter_mut().find(|d| d.device == device) {
            if mount.len() < d.mount.len() {
                d.mount = mount;
            }
            continue;
        }
        disks.push(Disk {
            mount,
            device: device.to_string(),
            fs: fs_type.to_string(),
            total,
            used,
        });
    }
    disks.sort_by(|a, b| {
        (a.mount != "/")
            .cmp(&(b.mount != "/"))
            .then(a.mount.cmp(&b.mount))
    });
    disks
}

/// Bytes read and written since boot over whole disks (partitions would count twice).
fn read_disk_io() -> (u64, u64) {
    let raw = fs::read_to_string("/proc/diskstats").unwrap_or_default();
    let mut read = 0;
    let mut written = 0;
    for line in raw.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 10 {
            continue;
        }
        let name = p[2];
        if !is_whole_disk(name) {
            continue;
        }
        read += p[5].parse::<u64>().unwrap_or(0) * 512;
        written += p[9].parse::<u64>().unwrap_or(0) * 512;
    }
    (read, written)
}

fn is_whole_disk(name: &str) -> bool {
    let digits_after = |prefix: &str| {
        name.strip_prefix(prefix)
            .is_some_and(|r| !r.is_empty() && !r.contains('p'))
    };
    if let Some(rest) = name.strip_prefix("nvme") {
        return rest.contains('n') && !rest.contains('p');
    }
    if name.starts_with("mmcblk") {
        return digits_after("mmcblk");
    }
    (name.starts_with("sd") || name.starts_with("vd") || name.starts_with("xvd"))
        && name.chars().last().is_some_and(|c| c.is_ascii_alphabetic())
}

/// `(name, rx bytes, tx bytes)` for interfaces that are up (loopback and virtual bridges left out).
fn read_net() -> Vec<(String, u64, u64)> {
    let raw = fs::read_to_string("/proc/net/dev").unwrap_or_default();
    let mut out = Vec::new();
    for line in raw.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name == "lo"
            || name.starts_with("veth")
            || name.starts_with("br-")
            || name.starts_with("docker")
            || name.starts_with("virbr")
        {
            continue;
        }
        let up = read_trim(&format!("/sys/class/net/{name}/operstate"));
        if up != "up" && up != "unknown" {
            continue;
        }
        let nums: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        if nums.len() >= 9 {
            out.push((name.to_string(), nums[0], nums[8]));
        }
    }
    out
}

/// The hottest reading of each hwmon chip.
fn read_sensors() -> Vec<Sensor> {
    let mut out: Vec<Sensor> = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return out;
    };
    let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    dirs.sort();
    for dir in dirs {
        let chip = fs::read_to_string(dir.join("name"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        let mut best: Option<Sensor> = None;
        for f in files.flatten() {
            let fname = f.file_name().to_string_lossy().to_string();
            let Some(base) = fname
                .strip_suffix("_input")
                .filter(|b| b.starts_with("temp"))
            else {
                continue;
            };
            let read = |suffix: &str| {
                fs::read_to_string(dir.join(format!("{base}_{suffix}")))
                    .ok()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .map(|m| m / 1000.0)
            };
            let Some(c) = read("input").filter(|c| *c > 0.0 && *c < 150.0) else {
                continue;
            };
            if best.as_ref().is_some_and(|b| b.celsius >= c) {
                continue;
            }
            let label = fs::read_to_string(dir.join(format!("{base}_label")))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            best = Some(Sensor {
                chip: chip.clone(),
                label,
                celsius: c,
                critical: read("crit")
                    .or_else(|| read("max"))
                    .filter(|v| *v > 0.0 && *v < 200.0),
            });
        }
        if let Some(s) = best {
            // Several chips of one kind (one per NVMe drive): number them.
            let same = out.iter().filter(|o| o.chip.starts_with(&s.chip)).count();
            let mut s = s;
            if same > 0 {
                s.chip = format!("{} {}", s.chip, same + 1);
            }
            out.push(s);
        }
    }
    out
}

fn read_battery() -> Option<Battery> {
    let entries = fs::read_dir("/sys/class/power_supply").ok()?;
    for e in entries.flatten() {
        let path = e.path();
        let r = |f: &str| {
            fs::read_to_string(path.join(f))
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        let n = |f: &str| r(f).parse::<f64>().ok();
        if r("type") != "Battery" || r("scope") == "Device" {
            continue;
        }
        let percent = r("capacity").parse::<u8>().ok()?;
        let status = r("status");
        // µW, or µA × µV
        let watts = n("power_now")
            .map(|p| p / 1e6)
            .or_else(|| Some(n("current_now")? * n("voltage_now")? / 1e12))
            .filter(|w| *w > 0.05);
        // Energy in µWh, or charge in µAh (with current in µA).
        let (now, full, design, rate) = match (n("energy_now"), n("power_now")) {
            (Some(e), p) => (Some(e), n("energy_full"), n("energy_full_design"), p),
            (None, _) => (
                n("charge_now"),
                n("charge_full"),
                n("charge_full_design"),
                n("current_now"),
            ),
        };
        let time_left = match (now, full, rate.filter(|r| *r > 0.0)) {
            (Some(now), _, Some(rate)) if status == "Discharging" => {
                Some((now / rate * 3600.0) as u64)
            }
            (Some(now), Some(full), Some(rate)) if status == "Charging" => {
                Some(((full - now).max(0.0) / rate * 3600.0) as u64)
            }
            _ => None,
        };
        let health = match (full, design) {
            (Some(f), Some(d)) if d > 0.0 => Some((f / d * 100.0).min(100.0)),
            _ => None,
        };
        return Some(Battery {
            name: e.file_name().to_string_lossy().to_string(),
            percent,
            status,
            watts,
            time_left,
            health,
            cycles: r("cycle_count").parse().ok().filter(|c| *c > 0),
        });
    }
    None
}

/// GPUs whose driver reports a load (`amdgpu`, newer `i915`/`xe` don't; NVIDIA needs nvidia-smi).
fn read_gpus() -> Vec<Gpu> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return out;
    };
    let mut cards: Vec<_> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("card") && !n.contains('-'))
        .collect();
    cards.sort();
    for card in cards {
        let dev = format!("/sys/class/drm/{card}/device");
        let Some(busy) = fs::read_to_string(format!("{dev}/gpu_busy_percent"))
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
        else {
            continue;
        };
        let num = |f: &str| {
            fs::read_to_string(format!("{dev}/{f}"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
        };
        let driver = fs::read_link(format!("{dev}/driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| card.clone());
        out.push(Gpu {
            name: driver,
            busy,
            vram_used: num("mem_info_vram_used"),
            vram_total: num("mem_info_vram_total"),
        });
    }
    out
}

struct RawStat {
    name: String,
    state: char,
    ppid: u32,
    ticks: u64,
    threads: u32,
    start_ticks: u64,
    rss_pages: u64,
}

fn read_proc_stat(pid: u32) -> Option<RawStat> {
    let raw = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_proc_stat(&raw)
}

/// `/proc/<pid>/stat`; the name sits in parentheses and may itself contain spaces or `)`.
fn parse_proc_stat(raw: &str) -> Option<RawStat> {
    let open = raw.find('(')?;
    let close = raw.rfind(')')?;
    let name = raw[open + 1..close].to_string();
    let f: Vec<&str> = raw[close + 1..].split_whitespace().collect();
    // f[0] = state (field 3), so field n is f[n - 3].
    let get = |n: usize| {
        f.get(n - 3)
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    };
    Some(RawStat {
        name,
        state: f.first()?.chars().next()?,
        ppid: get(4) as u32,
        ticks: get(14) + get(15),
        threads: get(20) as u32,
        start_ticks: get(22),
        rss_pages: get(24),
    })
}

fn read_cmdline(pid: u32) -> Option<String> {
    let raw = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let text: String = String::from_utf8_lossy(&raw)
        .split('\0')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

fn read_users() -> HashMap<u32, String> {
    let raw = fs::read_to_string("/etc/passwd").unwrap_or_default();
    raw.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split(':').collect();
            Some((p.get(2)?.parse().ok()?, (*p.first()?).to_string()))
        })
        .collect()
}

/// Sends a signal (`TERM`, `KILL`, `STOP`, `CONT`) to a process.
pub fn signal(pid: u32, sig: &str) -> Result<(), String> {
    crate::system::run_cmd("kill", &[&format!("-{sig}"), &pid.to_string()]).map(|_| ())
}

// ── Formatting ─────────────────────────────────────────────────────────────────────────────

/// `1.2 GiB`, `340 MiB`, `12 KiB`, `0 B`.
pub fn bytes(n: f64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = n.max(0.0);
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 || v >= 100.0 {
        format!("{v:.0} {}", UNITS[u])
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

pub fn rate(n: f64) -> String {
    format!("{}/s", bytes(n))
}

/// `3d 4h`, `5h 12m`, `7m 3s`.
pub fn duration(secs: u64) -> String {
    let (d, h, m, s) = (
        secs / 86_400,
        secs % 86_400 / 3600,
        secs % 3600 / 60,
        secs % 60,
    );
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// One block character per value, scaled to `max` (or to the largest value when `max` is 0).
pub fn sparkline<'a>(values: impl IntoIterator<Item = &'a f64>, max: f64) -> String {
    let values: Vec<f64> = values.into_iter().copied().collect();
    let top = if max > 0.0 {
        max
    } else {
        values.iter().copied().fold(0.0, f64::max)
    };
    values
        .iter()
        .map(|v| {
            if top <= 0.0 {
                BLOCKS[0]
            } else {
                let i = (v / top * (BLOCKS.len() - 1) as f64).round() as usize;
                BLOCKS[i.min(BLOCKS.len() - 1)]
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_with_odd_names() {
        let raw = "1234 (Web Content (x)) S 1 1234 1234 0 -1 4194560 100 0 0 0 250 50 0 0 20 0 \
                   31 0 5000 123456789 4096 18446744073709551615";
        let s = parse_proc_stat(raw).unwrap();
        assert_eq!(s.name, "Web Content (x)");
        assert_eq!(s.state, 'S');
        assert_eq!(s.ppid, 1);
        assert_eq!(s.ticks, 300);
        assert_eq!(s.threads, 31);
        assert_eq!(s.start_ticks, 5000);
        assert_eq!(s.rss_pages, 4096);
    }

    #[test]
    fn whole_disks_only() {
        for d in ["sda", "nvme0n1", "mmcblk0", "vdb"] {
            assert!(is_whole_disk(d), "{d}");
        }
        for p in ["sda1", "nvme0n1p2", "mmcblk0p1", "loop0", "dm-0", "zram0"] {
            assert!(!is_whole_disk(p), "{p}");
        }
    }

    #[test]
    fn formats() {
        assert_eq!(bytes(0.0), "0 B");
        assert_eq!(bytes(1536.0), "1.5 KiB");
        assert_eq!(bytes(300.0 * 1024.0 * 1024.0), "300 MiB");
        assert_eq!(duration(90_061), "1d 1h");
        assert_eq!(duration(125), "2m 5s");
        assert_eq!(sparkline(&[0.0, 50.0, 100.0], 100.0), "▁▅█");
        assert_eq!(sparkline(&[0.0, 0.0], 0.0), "▁▁");
    }

    #[test]
    fn samples_this_machine() {
        let mut s = Sampler::new();
        s.sample();
        let snap = s.sample();
        assert_eq!(snap.samples, 2);
        assert!(!snap.cores.is_empty());
        assert!(snap.mem.total > 0);
        assert!(snap.procs.iter().any(|p| p.pid == std::process::id()));
    }
}

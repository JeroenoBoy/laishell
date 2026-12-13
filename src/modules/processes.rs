//! `j` — Process manager (`:kill <name|pid>`), in three tabs (`Tab` switches):
//! - **Apps**: processes grouped by the application they belong to (a terminal and everything
//!   started in it, a browser and its content processes…), with their total CPU and memory.
//!   `Enter` lists the group's processes, `d` ends the whole app.
//! - **Processes**: every process as a flat list.
//! - **Tree**: every process under its parent.
//!
//! `Space` changes the sort order, `Enter` on the first rows switches between your processes
//! and everyone's, `d` terminates (asks first). A process's page shows its details (priority,
//! working directory, open files, disk I/O, systemd unit) with Terminate, Kill, Pause / Resume,
//! End with children and priority (`h` / `l`).
//!
//! Readings come from the system monitor's sampler on a worker thread while the module shows.

use crate::modules::windows::AppLookup;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::monitor::{self, bytes, duration, Proc, Sampler, Snapshot};
use crate::ui::components::{back_item, bit, chip_item, format_facts, format_keys, hero_item};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TAB_APPS: &str = "Apps";
const TAB_PROCS: &str = "Processes";
const TAB_TREE: &str = "Tree";

#[derive(Debug, Clone, PartialEq, Eq)]
enum View {
    List,
    /// The processes of one app group (by group name).
    Group(String),
    Process(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Cpu,
    Memory,
    Name,
    Pid,
}

impl Sort {
    const ALL: [Sort; 4] = [Sort::Cpu, Sort::Memory, Sort::Name, Sort::Pid];

    fn label(self) -> &'static str {
        match self {
            Sort::Cpu => "CPU",
            Sort::Memory => "Memory",
            Sort::Name => "Name",
            Sort::Pid => "PID",
        }
    }

    fn next(self) -> Sort {
        let i = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    fn procs(self, list: &mut [&Proc]) {
        match self {
            Sort::Cpu => list.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss.cmp(&a.rss))),
            Sort::Memory => list.sort_by_key(|p| std::cmp::Reverse(p.rss)),
            Sort::Name => list.sort_by_key(|p| (p.name.to_lowercase(), p.pid)),
            Sort::Pid => list.sort_by_key(|p| p.pid),
        }
    }

    fn groups(self, list: &mut [Group]) {
        match self {
            Sort::Cpu => list.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss.cmp(&a.rss))),
            Sort::Memory => list.sort_by_key(|g| std::cmp::Reverse(g.rss)),
            Sort::Name => list.sort_by_key(|g| g.name.to_lowercase()),
            Sort::Pid => list.sort_by_key(|g| g.pids.iter().min().copied().unwrap_or(0)),
        }
    }
}

/// Processes that belong to one application.
#[derive(Debug, Clone, PartialEq)]
struct Group {
    name: String,
    /// The top process of the group (the first one, when several share the name).
    root: u32,
    pids: Vec<u32>,
    cpu: f64,
    rss: u64,
    user: String,
}

#[derive(Default)]
struct Live {
    snapshot: Mutex<Snapshot>,
    generation: AtomicU64,
    session: AtomicU64,
    interval_ms: AtomicU64,
}

pub struct ProcessesModule {
    stack: Mutex<Vec<View>>,
    sort: Mutex<Sort>,
    /// Everyone's processes instead of only your own.
    all_users: AtomicBool,
    apps: Mutex<Option<AppLookup>>,
    icon_cache: Mutex<HashMap<String, Option<String>>>,
    /// Per app group: `(root pid, app name, icon)` once resolved.
    group_apps: Mutex<HashMap<String, (u32, Option<AppMatch>)>>,
    live: Arc<Live>,
    /// Framed header (hero card + chips) built by the last `items()` call.
    header: Mutex<Vec<ModuleItem>>,
}

impl Default for ProcessesModule {
    fn default() -> Self {
        Self::new()
    }
}

/// An app found for a group: its name and icon.
type AppMatch = (String, Option<String>);

/// Command-line words that say nothing about which app it is.
const IGNORED_WORDS: &[&str] = &[
    "nix",
    "store",
    "bin",
    "lib",
    "usr",
    "share",
    "home",
    "resources",
    "wrapped",
    "exec",
    "java",
    "python",
    "python3",
    "node",
    "electron",
    "jar",
    "asar",
    "true",
    "false",
    "enable",
    "disable",
    "type",
    "renderer",
    "zygote",
    "utility",
    "gpu-process",
];

/// Processes that start "applications": their direct children become separate apps.
const SESSION_ROOTS: &[&str] = &[
    "systemd",
    "init",
    "Hyprland",
    ".Hyprland-wrapp",
    "hyprland",
    "uwsm",
    "sddm",
    "sddm-helper",
    "gdm",
    "gdm-session-wor",
    "greetd",
    "login",
    "sshd",
    "dbus-daemon",
    "dbus-broker",
    "laishell",
    ".laishell-wrapp",
];

fn is_kernel_thread(p: &Proc) -> bool {
    p.pid == 2 || p.ppid == 2
}

/// The top ancestor of `pid` below a session root (or a change of user): the app it belongs to.
fn app_root<'a>(p: &'a Proc, by_pid: &HashMap<u32, &'a Proc>) -> &'a Proc {
    let mut cur = p;
    for _ in 0..64 {
        let Some(parent) = by_pid.get(&cur.ppid) else {
            break;
        };
        if parent.pid <= 2
            || parent.user != cur.user
            || SESSION_ROOTS.contains(&parent.name.as_str())
        {
            break;
        }
        cur = parent;
    }
    cur
}

/// Process names as people know them: NixOS wraps programs as `.kitty-wrapped` (cut to 15
/// characters, so also `.zen-beta-wrapp`); those become `kitty` and `zen-beta`.
fn clean_name(name: &str) -> String {
    match name.strip_prefix('.') {
        Some(rest) => rest.find("-wrap").map_or(rest, |i| &rest[..i]).to_string(),
        None => name.to_string(),
    }
}

/// Groups processes into apps by their top ancestor's name; kernel threads form one group.
fn group_processes(procs: &[&Proc]) -> Vec<Group> {
    let by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, *p)).collect();
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for p in procs {
        let (name, root) = if is_kernel_thread(p) {
            ("Kernel threads".to_string(), 2)
        } else {
            let r = app_root(p, &by_pid);
            (clean_name(&r.name), r.pid)
        };
        let g = groups.entry(name.clone()).or_insert_with(|| Group {
            name,
            root,
            pids: Vec::new(),
            cpu: 0.0,
            rss: 0,
            user: p.user.clone(),
        });
        g.pids.push(p.pid);
        g.cpu += p.cpu;
        g.rss += p.rss;
    }
    groups.into_values().collect()
}

/// Rows for the Tree tab: `(depth, is last sibling, process)` in depth-first order.
fn tree_order<'a>(procs: &[&'a Proc], sort: Sort) -> Vec<(Vec<bool>, &'a Proc)> {
    let pids: std::collections::HashSet<u32> = procs.iter().map(|p| p.pid).collect();
    let mut children: HashMap<u32, Vec<&Proc>> = HashMap::new();
    let mut roots = Vec::new();
    for p in procs {
        if pids.contains(&p.ppid) && p.ppid != p.pid {
            children.entry(p.ppid).or_default().push(*p);
        } else {
            roots.push(*p);
        }
    }
    for list in children.values_mut() {
        sort.procs(list);
    }
    sort.procs(&mut roots);

    let mut out = Vec::new();
    // Stack of (process, the "is last" flags of its ancestors and itself).
    let mut stack: Vec<(&Proc, Vec<bool>)> = roots
        .iter()
        .rev()
        .enumerate()
        .map(|(i, p)| (*p, vec![i == 0]))
        .collect();
    while let Some((p, flags)) = stack.pop() {
        if let Some(kids) = children.get(&p.pid) {
            for (i, k) in kids.iter().rev().enumerate() {
                let mut f = flags.clone();
                f.push(i == 0);
                stack.push((*k, f));
            }
        }
        out.push((flags, p));
        if out.len() > 5000 {
            break;
        }
    }
    out
}

/// `│  ├─ ` style prefix from the "is last sibling" flags of every ancestor level.
fn tree_prefix(flags: &[bool]) -> String {
    let Some((last, parents)) = flags.split_last() else {
        return String::new();
    };
    let mut s = String::new();
    // The top level has no guide lines.
    for is_last in parents.iter().skip(1) {
        s.push_str(if *is_last { "   " } else { "│  " });
    }
    if !parents.is_empty() {
        s.push_str(if *last { "└─ " } else { "├─ " });
    }
    s
}

fn usage_badge(cpu: f64, rss: u64) -> (String, BadgeStyle) {
    (
        format!("{cpu:>5.1}%  {}", bytes(rss as f64)),
        if cpu >= 50.0 {
            BadgeStyle::Warning
        } else {
            BadgeStyle::Normal
        },
    )
}

fn proc_item(p: &Proc, tab: Option<&str>, title: String) -> ModuleItem {
    let (badge, style) = usage_badge(p.cpu, p.rss);
    let cmd = if p.cmd.is_empty() { &p.name } else { &p.cmd };
    let mut item = ModuleItem::new(format!("proc:{}:{}", tab.unwrap_or("-"), p.pid), title)
        .with_subtitle(format!("{} · {} · {cmd}", p.pid, p.user))
        .with_icon(match p.state {
            'R' => "󰐊",
            'T' | 't' => "󰏤",
            'Z' => "󰚌",
            _ => "󰘔",
        })
        .with_badge(badge, style)
        .with_search(format!("{} {} {} {}", p.name, p.pid, p.user, p.cmd))
        .with_meta("pid", p.pid.to_string())
        .with_meta("name", p.name.clone())
        .with_meta("keys", format_keys(&[("↵", "details"), ("d", "terminate")]));
    if let Some(tab) = tab {
        item = item.with_meta("tab", tab);
    }
    item
}

fn state_label(c: char) -> &'static str {
    match c {
        'R' => "Running",
        'S' => "Sleeping",
        'D' => "Waiting for disk",
        'Z' => "Zombie (exited, parent hasn't collected it)",
        'T' | 't' => "Paused",
        'I' => "Idle",
        _ => "Unknown",
    }
}

/// Details only the process page shows, read from `/proc` on demand.
#[derive(Debug, Default)]
struct Extra {
    nice: Option<i32>,
    exe: Option<String>,
    cwd: Option<String>,
    fds: Option<usize>,
    swap: Option<u64>,
    read_bytes: Option<u64>,
    write_bytes: Option<u64>,
    unit: Option<String>,
}

fn read_extra(pid: u32) -> Extra {
    let link = |name: &str| {
        fs::read_link(format!("/proc/{pid}/{name}"))
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    };
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    // Field 19 (nice) counted after the `)` that ends the command name: index 16.
    let nice = stat
        .rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().nth(16))
        .and_then(|v| v.parse().ok());
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let swap = status
        .lines()
        .find_map(|l| l.strip_prefix("VmSwap:"))
        .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
        .map(|kb| kb * 1024);
    let io = fs::read_to_string(format!("/proc/{pid}/io")).unwrap_or_default();
    let io_field = |key: &str| {
        io.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|v| v.trim().parse().ok())
    };
    let unit = fs::read_to_string(format!("/proc/{pid}/cgroup"))
        .ok()
        .and_then(|c| {
            c.lines()
                .next()
                .and_then(|l| l.rsplit('/').next())
                .map(str::to_string)
        })
        .filter(|u| u.ends_with(".scope") || u.ends_with(".service"));
    Extra {
        nice,
        exe: link("exe"),
        cwd: link("cwd"),
        fds: fs::read_dir(format!("/proc/{pid}/fd"))
            .ok()
            .map(|d| d.count()),
        swap,
        read_bytes: io_field("read_bytes:"),
        write_bytes: io_field("write_bytes:"),
        unit,
    }
}

/// `pid` and every process below it, children first (so parents can't respawn them).
fn with_descendants(pid: u32, procs: &[Proc]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut frontier = vec![pid];
    while let Some(p) = frontier.pop() {
        out.push(p);
        frontier.extend(procs.iter().filter(|x| x.ppid == p).map(|x| x.pid));
        if out.len() > 4096 {
            break;
        }
    }
    out.reverse();
    out
}

fn signal_all(pids: &[u32], sig: &str) -> (usize, Vec<String>) {
    let mut ok = 0;
    let mut errors = Vec::new();
    for pid in pids {
        match monitor::signal(*pid, sig) {
            Ok(()) => ok += 1,
            Err(e) => errors.push(e),
        }
    }
    (ok, errors)
}

impl ProcessesModule {
    pub fn new() -> Self {
        Self {
            stack: Mutex::new(vec![View::List]),
            sort: Mutex::new(Sort::Cpu),
            all_users: AtomicBool::new(false),
            apps: Mutex::new(None),
            icon_cache: Mutex::new(HashMap::new()),
            group_apps: Mutex::new(HashMap::new()),
            header: Mutex::new(Vec::new()),
            live: Arc::new(Live {
                interval_ms: AtomicU64::new(1500),
                ..Live::default()
            }),
        }
    }

    fn view(&self) -> View {
        self.stack
            .lock()
            .ok()
            .and_then(|s| s.last().cloned())
            .unwrap_or(View::List)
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

    fn me() -> String {
        std::env::var("USER").unwrap_or_default()
    }

    /// The processes in scope (yours, or everyone's).
    fn visible<'a>(&self, s: &'a Snapshot) -> Vec<&'a Proc> {
        let all = self.all_users.load(Ordering::SeqCst);
        let me = Self::me();
        s.procs
            .iter()
            .filter(|p| all || me.is_empty() || p.user == me)
            .collect()
    }

    fn start(&self) {
        let session = self.live.session.fetch_add(1, Ordering::SeqCst) + 1;
        let mut sampler = Sampler::new();
        let first = sampler.sample();
        if let Ok(mut s) = self.live.snapshot.lock() {
            *s = first;
        }
        let live = Arc::clone(&self.live);
        std::thread::spawn(move || {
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
                wait = Duration::from_millis(live.interval_ms.load(Ordering::SeqCst).max(500));
            }
        });
    }

    /// Icon of the app called `name` (from its `.desktop` file), cached per name.
    fn app_icon(&self, name: &str) -> Option<String> {
        if let Some(hit) = self.icon_cache.lock().ok()?.get(name) {
            return hit.clone();
        }
        let icon = {
            let apps = self.apps.lock().ok()?;
            apps.as_ref()?.find_loose(name).and_then(|a| a.icon.clone())
        };
        if let Ok(mut cache) = self.icon_cache.lock() {
            cache.insert(name.to_string(), icon.clone());
        }
        icon
    }

    /// The application behind an app group, as `(name, icon)`: by the group's name, then by
    /// words in its command line (`…/obsidian/resources/app.asar`), then by its largest
    /// processes (an app started through `xdg-open` or a wrapper). Cached per group.
    fn group_app(
        &self,
        g: &Group,
        by_pid: &HashMap<u32, &Proc>,
    ) -> Option<(String, Option<String>)> {
        if let Some((root, hit)) = self.group_apps.lock().ok()?.get(&g.name) {
            if *root == g.root {
                return hit.clone();
            }
        }
        let found = {
            let apps = self.apps.lock().ok()?;
            let apps = apps.as_ref()?;
            let pick = |a: &crate::modules::windows::AppInfo| (a.name.clone(), a.icon.clone());
            apps.find_loose(&g.name).map(pick).or_else(|| {
                if g.root <= 2 {
                    return None;
                }
                let cmdline =
                    std::fs::read(format!("/proc/{}/cmdline", g.root)).unwrap_or_default();
                let text = String::from_utf8_lossy(&cmdline).to_lowercase();
                let from_cmd = text
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
                    .filter(|w| w.len() >= 4 && !IGNORED_WORDS.contains(w))
                    .find_map(|w| apps.find(w).map(pick));
                from_cmd.or_else(|| {
                    let mut members: Vec<&&Proc> =
                        g.pids.iter().filter_map(|p| by_pid.get(p)).collect();
                    members.sort_by_key(|p| std::cmp::Reverse(p.rss));
                    members
                        .iter()
                        .take(3)
                        .find_map(|p| apps.find_loose(&clean_name(&p.name)).map(pick))
                })
            })
        };
        if let Ok(mut m) = self.group_apps.lock() {
            m.insert(g.name.clone(), (g.root, found.clone()));
        }
        found
    }

    /// App groups as shown in the Apps tab: named after the app they resolve to, and merged
    /// when several resolve to the same one (IntelliJ's launcher and its java backend).
    fn app_groups(&self, procs: &[&Proc]) -> Vec<(Group, Option<String>)> {
        let by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, *p)).collect();
        let mut merged: BTreeMap<String, (Group, Option<String>)> = BTreeMap::new();
        for g in group_processes(procs) {
            let (name, icon) = match self.group_app(&g, &by_pid) {
                Some((name, icon)) => (name, icon),
                None => (g.name.clone(), None),
            };
            match merged.get_mut(&name) {
                Some((m, m_icon)) => {
                    m.pids.extend(g.pids);
                    m.cpu += g.cpu;
                    m.rss += g.rss;
                    if m_icon.is_none() {
                        *m_icon = icon;
                    }
                }
                None => {
                    merged.insert(name.clone(), (Group { name, ..g }, icon));
                }
            }
        }
        merged.into_values().collect()
    }

    /// Gives every process row an icon: its own app's if it is one (firefox started from a
    /// terminal), else the icon of the app it belongs to (nvim inside kitty).
    fn add_icons(&self, items: &mut [ModuleItem], procs: &[&Proc]) {
        let procs_by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, *p)).collect();
        let mut by_pid: HashMap<u32, String> = HashMap::new();
        for g in group_processes(procs) {
            let group_icon = self.group_app(&g, &procs_by_pid).and_then(|(_, icon)| icon);
            for pid in g.pids {
                let own = procs_by_pid
                    .get(&pid)
                    .filter(|p| !is_kernel_thread(p))
                    .and_then(|p| self.app_icon(&clean_name(&p.name)));
                if let Some(icon) = own.or_else(|| group_icon.clone()) {
                    by_pid.insert(pid, icon);
                }
            }
        }
        for item in items.iter_mut() {
            if item.icon_name.is_some() {
                continue;
            }
            if let Some(icon) = item
                .meta
                .get("pid")
                .and_then(|p| p.parse::<u32>().ok())
                .and_then(|p| by_pid.get(&p))
            {
                item.icon_name = Some(icon.clone());
            }
        }
    }

    /// The two control rows every tab starts with.
    fn controls(&self, tab: &str, count: usize) -> Vec<ModuleItem> {
        let all = self.all_users.load(Ordering::SeqCst);
        vec![
            ModuleItem::new(format!("sort:{tab}"), "Sort by")
                .with_subtitle("Space (anywhere) or Enter changes it")
                .with_icon("󰒺")
                .with_badge(self.sort().label(), BadgeStyle::Accent)
                .with_meta("tab", tab)
                .with_meta("control", "sort")
                .with_section(format!("{count} shown"))
                .with_meta("keys", format_keys(&[("↵", "change"), ("Space", "change")])),
            ModuleItem::new(format!("scope:{tab}"), "Showing")
                .with_subtitle("Enter switches between your processes and everyone's")
                .with_icon("󰀄")
                .with_badge(if all { "All users" } else { "Yours" }, BadgeStyle::Accent)
                .with_meta("tab", tab)
                .with_meta("control", "scope")
                .with_section(format!("{count} shown"))
                .with_meta("keys", format_keys(&[("↵", "switch"), ("a", "switch")])),
        ]
    }

    /// Framed hero card + quick-action chips: totals, sort and scope of the list, or the
    /// summary of the app group / process being inspected (with a back pill).
    fn build_header(&self, s: &Snapshot) -> Vec<ModuleItem> {
        let sort = self.sort();
        let all = self.all_users.load(Ordering::SeqCst);
        let scope = if all { "All users" } else { "Yours" };
        let sort_chip = || {
            chip_item(
                "__chip:s",
                's',
                "Sort",
                format!("By {}", self.sort().label()),
                "󰒺",
                false,
            )
        };
        let refresh_chip = || {
            chip_item(
                "__chip:r",
                'r',
                "Refresh",
                "Re-read processes",
                "󰑓",
                false,
            )
        };
        let mut header = Vec::new();
        match self.view() {
            View::List => {
                let procs = self.visible(s);
                let apps = self.app_groups(&procs).len();
                let running = procs.iter().filter(|p| p.state == 'R').count();
                header.push(
                    hero_item(
                        "__hero",
                        format!("{} processes", procs.len()),
                        format!("{apps} apps · {running} running · {scope}"),
                        "󰒋",
                    )
                    .with_meta("eyebrow", "Process manager · live")
                    .with_meta("on", bit(true))
                    .with_meta(
                        "facts",
                        format_facts(&[
                            ("Processes", &procs.len().to_string()),
                            ("Apps", &apps.to_string()),
                            ("Sort", sort.label()),
                            ("Scope", scope),
                        ]),
                    )
                    .with_badge(format!("By {}", sort.label()), BadgeStyle::Accent),
                );
                header.push(sort_chip());
                header.push(chip_item(
                    "__chip:a",
                    'a',
                    "Scope",
                    scope,
                    "󰀄",
                    all,
                ));
                header.push(refresh_chip());
            }
            View::Group(name) => {
                header.push(back_item("Processes"));
                match self
                    .app_groups(&self.visible(s))
                    .into_iter()
                    .find(|(g, _)| g.name == name)
                {
                    Some((g, _)) => header.push(
                        hero_item(
                            "__hero",
                            g.name.clone(),
                            format!("Owned by {} · d ends the whole app", g.user),
                            "󰀻",
                        )
                            .with_meta("eyebrow", "App")
                            .with_meta("on", bit(true))
                            .with_meta(
                                "facts",
                                format_facts(&[
                                    ("Processes", &g.pids.len().to_string()),
                                    ("CPU", &format!("{:.1}%", g.cpu)),
                                    ("Memory", &bytes(g.rss as f64)),
                                    ("User", &g.user),
                                ]),
                            )
                            .with_badge(
                                format!(
                                    "{} process{}",
                                    g.pids.len(),
                                    if g.pids.len() == 1 { "" } else { "es" }
                                ),
                                BadgeStyle::Accent,
                            ),
                    ),
                    None => header.push(
                        hero_item(
                            "__hero",
                            format!("{name} is no longer running"),
                            "Esc goes back to the app list",
                            "󰅚",
                        )
                        .with_meta("eyebrow", "App")
                        .with_meta("on", "0")
                        .with_badge("Gone", BadgeStyle::Warning),
                    ),
                }
                header.push(sort_chip());
                header.push(refresh_chip());
            }
            View::Process(pid) => {
                header.push(back_item("Processes"));
                let hero = match s.procs.iter().find(|p| p.pid == pid) {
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
                        "Esc goes back to the process list",
                        "󰅚",
                    )
                    .with_meta("eyebrow", "Process")
                    .with_meta("on", "0")
                    .with_badge("Gone", BadgeStyle::Warning),
                };
                header.push(hero);
                header.push(refresh_chip());
            }
        }
        header
    }

    /// Single-key quick actions from the header chips (`header_items` with a `key` meta).
    fn trigger_shortcut(&self, key: char, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match key {
            's' => {
                let next = self.sort().next();
                if let Ok(mut s) = self.sort.lock() {
                    *s = next;
                }
                ModuleOutcome::Refresh(Some(format!("Sorted by {}", next.label())))
            }
            'a' => {
                let all = !self.all_users.load(Ordering::SeqCst);
                self.all_users.store(all, Ordering::SeqCst);
                ModuleOutcome::Refresh(Some(
                    if all {
                        "Showing everyone's processes"
                    } else {
                        "Showing your processes"
                    }
                    .to_string(),
                ))
            }
            'r' => ModuleOutcome::Refresh(None),
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn list_items(&self, s: &Snapshot) -> Vec<ModuleItem> {
        let sort = self.sort();
        let procs = self.visible(s);
        let mut items = Vec::new();

        // Apps
        let mut groups = self.app_groups(&procs);
        let icons: HashMap<String, Option<String>> = groups
            .iter()
            .map(|(g, icon)| (g.name.clone(), icon.clone()))
            .collect();
        let mut groups: Vec<Group> = groups.drain(..).map(|(g, _)| g).collect();
        sort.groups(&mut groups);
        items.extend(self.controls(TAB_APPS, groups.len()));
        for g in &groups {
            let (badge, style) = usage_badge(g.cpu, g.rss);
            let display = g.name.clone();
            let n = g.pids.len();
            items.push(
                ModuleItem::new(format!("app:{}", g.name), display.clone())
                    .with_subtitle(format!(
                        "{n} process{} · {} · Enter lists them · d ends the app",
                        if n == 1 { "" } else { "es" },
                        g.user
                    ))
                    .with_icon("󰘔")
                    .with_icon_name(icons.get(&g.name).cloned().flatten())
                    .with_badge(badge, style)
                    .with_section("Applications")
                    .with_search(format!("{display} {}", g.user))
                    .with_meta("tab", TAB_APPS)
                    .with_meta("tab_icon", "󰀻")
                    .with_meta("group", g.name.clone())
                    .with_meta("keys", format_keys(&[("↵", "list"), ("d", "end app")])),
            );
        }

        // Flat list
        let mut flat = procs.clone();
        sort.procs(&mut flat);
        items.extend(self.controls(TAB_PROCS, flat.len()));
        items.extend(flat.iter().map(|p| {
            proc_item(p, Some(TAB_PROCS), p.name.clone())
                .with_section("Processes")
                .with_meta("tab_icon", "󰒓")
        }));

        // Tree
        items.extend(self.controls(TAB_TREE, procs.len()));
        for (flags, p) in tree_order(&procs, sort) {
            items.push(
                proc_item(
                    p,
                    Some(TAB_TREE),
                    format!("{}{}", tree_prefix(&flags), p.name),
                )
                .with_section("Process tree")
                .with_meta("tab_icon", "󰙅"),
            );
        }
        self.add_icons(&mut items, &procs);
        items
    }

    fn group_items(&self, s: &Snapshot, name: &str) -> Vec<ModuleItem> {
        let procs = self.visible(s);
        let groups = self.app_groups(&procs);
        let Some((g, _)) = groups.iter().find(|(g, _)| g.name == name) else {
            return vec![
                ModuleItem::new("gone", format!("{name} is no longer running"))
                    .with_subtitle("Esc goes back")
                    .with_icon("󰅚"),
            ];
        };
        let mut members: Vec<&Proc> = procs
            .iter()
            .copied()
            .filter(|p| g.pids.contains(&p.pid))
            .collect();
        self.sort().procs(&mut members);
        let (badge, _) = usage_badge(g.cpu, g.rss);
        let mut items = vec![ModuleItem::new("end-app", "End the whole app")
            .with_subtitle(format!(
                "Ask all {} processes to quit (SIGTERM) · d works on any row",
                g.pids.len()
            ))
            .with_icon("󰅙")
            .with_badge(badge, BadgeStyle::Normal)
            .with_section("Actions")
            .with_meta("group", g.name.clone())
            .with_meta("keys", format_keys(&[("↵", "run"), ("d", "end app")]))];
        items.extend(
            members
                .iter()
                .map(|p| proc_item(p, None, p.name.clone()).with_section("Processes")),
        );
        self.add_icons(&mut items, &procs);
        items
    }

    fn process_items(&self, s: &Snapshot, pid: u32) -> Vec<ModuleItem> {
        let Some(p) = s.procs.iter().find(|p| p.pid == pid) else {
            return vec![ModuleItem::new("gone", format!("Process {pid} has exited"))
                .with_subtitle("Esc goes back")
                .with_icon("󰅚")];
        };
        let extra = read_extra(pid);
        let sec = "Process";
        let info = |id: &str, key: &str, value: String, icon: &str| {
            ModuleItem::new(id, value.clone())
                .with_subtitle(key)
                .with_icon(icon)
                .with_section(sec)
                .with_meta("copy", value)
                .with_meta("keys", format_keys(&[("↵", "copy")]))
        };
        let mut items = vec![
            info("name", "Name · Enter copies", p.name.clone(), "󰘔"),
            info("pid", "PID", p.pid.to_string(), "󰆏"),
            info("user", "User", p.user.clone(), "󰀄"),
            info("state", "State", state_label(p.state).to_string(), "󰐊"),
            info("cpu", "CPU (whole machine)", format!("{:.1}%", p.cpu), "󰻠"),
            info("mem", "Resident memory", bytes(p.rss as f64), "󰍛"),
        ];
        if let Some(swap) = extra.swap.filter(|s| *s > 0) {
            items.push(info("swap", "Swapped out", bytes(swap as f64), "󰾴"));
        }
        items.push(info("threads", "Threads", p.threads.to_string(), "󰓁"));
        items.push(info("age", "Running for", duration(p.age_secs), "󰔟"));
        if let Some(nice) = extra.nice {
            items.push(
                ModuleItem::new("nice", format!("{nice}"))
                    .with_subtitle("Priority (nice) · l lowers it · h raises it (needs root)")
                    .with_icon("󰔡")
                    .with_badge(
                        match nice {
                            n if n < 0 => "High",
                            0 => "Normal",
                            _ => "Low",
                        },
                        BadgeStyle::Accent,
                    )
                    .with_section(sec)
                    .with_meta("nice", nice.to_string())
                    .with_meta("keys", format_keys(&[("h/l", "priority")])),
            );
        }
        if let (Some(r), Some(w)) = (extra.read_bytes, extra.write_bytes) {
            items.push(info(
                "io",
                "Disk read / written",
                format!("{} / {}", bytes(r as f64), bytes(w as f64)),
                "󰋊",
            ));
        }
        if let Some(fds) = extra.fds {
            items.push(info("fds", "Open files", fds.to_string(), "󰈔"));
        }
        if let Some(unit) = extra.unit {
            items.push(info("unit", "systemd unit", unit, "󰒓"));
        }
        if let Some(exe) = extra.exe {
            items.push(info("exe", "Executable", exe, "󰆍"));
        }
        if let Some(cwd) = extra.cwd {
            items.push(
                info(
                    "cwd",
                    "Working directory · Enter opens it",
                    cwd.clone(),
                    "󰉋",
                )
                .with_meta("open", cwd),
            );
        }
        if !p.cmd.is_empty() {
            items.push(info(
                "cmd",
                "Command line · Enter copies",
                p.cmd.clone(),
                "󰘳",
            ));
        }
        if let Some(parent) = s.procs.iter().find(|x| x.pid == p.ppid) {
            items.push(
                ModuleItem::new("parent", format!("{} ({})", parent.name, parent.pid))
                    .with_subtitle("Parent · Enter opens it")
                    .with_icon("󰁝")
                    .with_section(sec)
                    .with_meta("goto", parent.pid.to_string())
                    .with_meta("keys", format_keys(&[("↵", "open")])),
            );
        }
        for c in s.procs.iter().filter(|x| x.ppid == pid) {
            items.push(
                proc_item(c, None, c.name.clone())
                    .with_section("Children")
                    .with_meta("goto", c.pid.to_string()),
            );
        }

        let act = |id: &str, title: &str, sub: &str, icon: &str| {
            ModuleItem::new(id, title)
                .with_subtitle(sub)
                .with_icon(icon)
                .with_section("Actions")
                .with_meta("keys", format_keys(&[("↵", "run")]))
        };
        items.push(act("term", "Terminate", "Ask it to quit (SIGTERM)", "󰅙"));
        items.push(act("kill", "Kill", "Stop it at once (SIGKILL)", "󰚌"));
        if s.procs.iter().any(|x| x.ppid == pid) {
            items.push(act(
                "term-tree",
                "End with its children",
                "SIGTERM to it and every process below it",
                "󰙅",
            ));
        }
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

    fn confirm_pids(&self, sig: &str, pids: &[u32], what: &str) -> ModuleOutcome {
        if pids.is_empty() {
            return ModuleOutcome::Stay(None);
        }
        let verb = if sig == "KILL" { "Kill" } else { "Terminate" };
        let list: Vec<String> = pids.iter().map(u32::to_string).collect();
        ModuleOutcome::Confirm {
            prompt: format!("{verb} {what}? [y/N]"),
            action_id: format!("{sig}:{}:{what}", list.join(",")),
        }
    }

    /// Asks to terminate every process of an app group.
    fn end_group(&self, group: &str, snap: &Snapshot) -> ModuleOutcome {
        let pids = self
            .app_groups(&self.visible(snap))
            .into_iter()
            .find(|(g, _)| g.name == group)
            .map(|(g, _)| g.pids)
            .unwrap_or_default();
        let n = pids.len();
        self.confirm_pids(
            "TERM",
            &pids,
            &format!("{group} ({n} process{})", if n == 1 { "" } else { "es" }),
        )
    }

    fn renice(pid: u32, nice: i32) -> ModuleOutcome {
        let nice = nice.clamp(-20, 19);
        match crate::system::run_cmd("renice", &["-n", &nice.to_string(), "-p", &pid.to_string()]) {
            Ok(_) => ModuleOutcome::Refresh(Some(format!("Priority → {nice}"))),
            Err(e) if nice < 0 || e.contains("ermission") => ModuleOutcome::Error(format!(
                "Could not raise the priority ({e}); only root can go below the current value"
            )),
            Err(e) => ModuleOutcome::Error(e),
        }
    }
}

impl CommandModule for ProcessesModule {
    fn id(&self) -> &str {
        "processes"
    }

    fn name(&self) -> &str {
        "Processes"
    }

    fn description(&self) -> &str {
        "Apps & processes: sort, tree, terminate, pause, priority (:kill <name>)"
    }

    fn icon(&self) -> &str {
        "󰒋"
    }

    fn key(&self) -> char {
        'j'
    }

    fn aliases(&self) -> Vec<&str> {
        vec![
            "ps",
            "procs",
            "tasks",
            "taskmanager",
            "task-manager",
            "jobs",
        ]
    }

    fn max_results(&self) -> Option<usize> {
        Some(400)
    }

    fn on_open(&self) {
        if let Ok(mut s) = self.stack.lock() {
            *s = vec![View::List];
        }
        if let Ok(mut apps) = self.apps.lock() {
            if apps.is_none() {
                *apps = Some(AppLookup::new());
            }
        }
        self.start();
    }

    fn on_hidden(&self) {
        self.live.session.fetch_add(1, Ordering::SeqCst);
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
                View::List => String::new(),
                View::Group(name) => name.clone(),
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
            View::List => vec![
                ("Tab", "apps / list / tree"),
                ("/", "filter"),
                ("s", "sort"),
                ("a", "scope"),
                ("Enter", "open"),
                ("d", "terminate"),
                ("Esc", "back"),
            ],
            View::Group(_) => vec![
                ("Enter", "details"),
                ("s", "sort"),
                ("d", "terminate"),
                ("Esc", "back"),
            ],
            View::Process(_) => vec![
                ("Enter", "run / copy"),
                ("h/l", "priority"),
                ("d", "terminate"),
                ("Esc", "back"),
            ],
        }
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        self.live
            .interval_ms
            .store(ctx.config.monitor.interval_ms.max(500), Ordering::SeqCst);
        let snap = self.snapshot();
        let items = match self.view() {
            View::List => self.list_items(&snap),
            View::Group(name) => self.group_items(&snap, &name),
            View::Process(pid) => self.process_items(&snap, pid),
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
        if let Some(key) = item.id.strip_prefix("__chip:").and_then(|k| k.chars().next()) {
            return self.trigger_shortcut(key, ctx);
        }
        let pid: Option<u32> = item.meta.get("pid").and_then(|p| p.parse().ok());
        let snap = self.snapshot();

        let control = item.meta.get("control").map(String::as_str);
        if (action == ItemAction::Toggle && !matches!(self.view(), View::Process(_)))
            || (action == ItemAction::Select && control == Some("sort"))
        {
            let next = self.sort().next();
            if let Ok(mut s) = self.sort.lock() {
                *s = next;
            }
            return ModuleOutcome::Refresh(Some(format!("Sorted by {}", next.label())));
        }
        if action == ItemAction::Select && control == Some("scope") {
            let all = !self.all_users.load(Ordering::SeqCst);
            self.all_users.store(all, Ordering::SeqCst);
            return ModuleOutcome::Refresh(Some(
                if all {
                    "Showing everyone's processes"
                } else {
                    "Showing your processes"
                }
                .to_string(),
            ));
        }

        match action {
            ItemAction::Refresh => ModuleOutcome::Refresh(None),
            ItemAction::Delete => {
                if let Some(group) = item.meta.get("group") {
                    return self.end_group(group, &snap);
                }
                let target = pid.or(match self.view() {
                    View::Process(p) => Some(p),
                    _ => None,
                });
                match target {
                    Some(p) => {
                        let name = snap
                            .procs
                            .iter()
                            .find(|x| x.pid == p)
                            .map(|x| x.name.clone())
                            .unwrap_or_default();
                        self.confirm_pids("TERM", &[p], &format!("{name} ({p})"))
                    }
                    None => ModuleOutcome::Stay(None),
                }
            }
            ItemAction::Increment | ItemAction::Decrement if item.id == "nice" => {
                let (View::Process(p), Some(nice)) = (
                    self.view(),
                    item.meta.get("nice").and_then(|n| n.parse::<i32>().ok()),
                ) else {
                    return ModuleOutcome::Stay(None);
                };
                let step = if action == ItemAction::Increment {
                    1
                } else {
                    -1
                };
                Self::renice(p, nice + step)
            }
            ItemAction::Select => {
                if let Some(target) = item.meta.get("goto").and_then(|p| p.parse().ok()) {
                    self.push(View::Process(target));
                    return ModuleOutcome::Refresh(None);
                }
                if let Some(group) = item.meta.get("group") {
                    if item.id == "end-app" {
                        return self.end_group(group, &snap);
                    }
                    self.push(View::Group(group.clone()));
                    return ModuleOutcome::Refresh(None);
                }
                if let View::Process(current) = self.view() {
                    let name = snap
                        .procs
                        .iter()
                        .find(|x| x.pid == current)
                        .map(|x| x.name.clone())
                        .unwrap_or_default();
                    let what = format!("{name} ({current})");
                    match item.id.as_str() {
                        "term" => return self.confirm_pids("TERM", &[current], &what),
                        "kill" => return self.confirm_pids("KILL", &[current], &what),
                        "term-tree" => {
                            let pids = with_descendants(current, &snap.procs);
                            let n = pids.len();
                            return self.confirm_pids(
                                "TERM",
                                &pids,
                                &format!("{name} and {} process(es) below it", n - 1),
                            );
                        }
                        "stop" | "cont" => {
                            let sig = if item.id == "stop" { "STOP" } else { "CONT" };
                            return match monitor::signal(current, sig) {
                                Ok(()) => ModuleOutcome::Refresh(Some(format!(
                                    "{} {name}",
                                    if sig == "STOP" { "Paused" } else { "Resumed" }
                                ))),
                                Err(e) => ModuleOutcome::Error(e),
                            };
                        }
                        _ => {}
                    }
                    if let Some(dir) = item.meta.get("open") {
                        return match crate::system::spawn_detached("xdg-open", [dir]) {
                            Ok(()) => ModuleOutcome::Close(None),
                            Err(e) => ModuleOutcome::Error(e),
                        };
                    }
                    if let Some(text) = item.meta.get("copy") {
                        return ModuleOutcome::CopyToClipboard {
                            text: text.clone(),
                            message: format!("Copied {text}"),
                        };
                    }
                    return ModuleOutcome::Stay(None);
                }
                match pid {
                    Some(p) => {
                        self.push(View::Process(p));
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
        let (Some(sig), Some(pids), what) = (parts.next(), parts.next(), parts.next()) else {
            return ModuleOutcome::Stay(None);
        };
        let pids: Vec<u32> = pids.split(',').filter_map(|p| p.parse().ok()).collect();
        let what = what.unwrap_or_default();
        let (ok, errors) = signal_all(&pids, sig);
        // Leave a process page whose process was just ended.
        if let View::Process(p) = self.view() {
            if pids.contains(&p) {
                self.go_back();
            }
        }
        let verb = if sig == "KILL" {
            "Killed"
        } else {
            "Asked to quit:"
        };
        match (ok, errors.first()) {
            (0, Some(e)) => ModuleOutcome::Error(format!("Could not signal {what}: {e}")),
            (_, Some(e)) => ModuleOutcome::Refresh(Some(format!(
                "{verb} {what} ({} failed: {e})",
                errors.len()
            ))),
            _ => ModuleOutcome::Refresh(Some(format!("{verb} {what}"))),
        }
    }

    /// `:kill firefox`, `:kill 1234`, `:pkill kitty` (exact name first, then a name match).
    fn run_command(&self, args: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let target = args
            .trim()
            .split_once(char::is_whitespace)
            .map(|(_, rest)| rest.trim())
            .unwrap_or("");
        if target.is_empty() {
            return ModuleOutcome::Stay(None);
        }
        let snap = if self.snapshot().procs.is_empty() {
            Sampler::new().sample()
        } else {
            self.snapshot()
        };
        if let Ok(pid) = target.parse::<u32>() {
            let name = snap
                .procs
                .iter()
                .find(|p| p.pid == pid)
                .map(|p| p.name.clone());
            return match name {
                Some(n) => self.confirm_pids("TERM", &[pid], &format!("{n} ({pid})")),
                None => ModuleOutcome::Error(format!("No process {pid}")),
            };
        }
        let lower = target.to_lowercase();
        let me = Self::me();
        let mine = |p: &&Proc| me.is_empty() || p.user == me;
        let mut pids: Vec<u32> = snap
            .procs
            .iter()
            .filter(mine)
            .filter(|p| p.name.to_lowercase() == lower)
            .map(|p| p.pid)
            .collect();
        if pids.is_empty() {
            pids = snap
                .procs
                .iter()
                .filter(mine)
                .filter(|p| p.name.to_lowercase().contains(&lower))
                .map(|p| p.pid)
                .collect();
        }
        if pids.is_empty() {
            return ModuleOutcome::Error(format!("None of your processes match `{target}`"));
        }
        let n = pids.len();
        self.confirm_pids(
            "TERM",
            &pids,
            &format!(
                "{n} process{} matching {target}",
                if n == 1 { "" } else { "es" }
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::item_role;

    /// Keys the overlay never hands to a module (movement, modes, counts).
    const RESERVED: &str = "jklhgGmq/:- 0123456789";

    fn p(pid: u32, ppid: u32, name: &str, user: &str) -> Proc {
        Proc {
            pid,
            name: name.into(),
            cmd: String::new(),
            user: user.into(),
            cpu: 1.0,
            rss: 100,
            state: 'S',
            threads: 1,
            ppid,
            age_secs: 0,
        }
    }

    fn sample() -> Vec<Proc> {
        vec![
            p(1, 0, "systemd", "root"),
            p(2, 0, "kthreadd", "root"),
            p(3, 2, "kworker/0:1", "root"),
            p(100, 1, "systemd", "me"),
            p(200, 100, "kitty", "me"),
            p(201, 200, "zsh", "me"),
            p(202, 201, "nvim", "me"),
            p(300, 100, "kitty", "me"),
            p(400, 100, "firefox", "me"),
            p(401, 400, "Isolated Web Co", "me"),
            p(500, 202, "sudo", "root"),
        ]
    }

    #[test]
    fn groups_processes_by_application() {
        let procs = sample();
        let refs: Vec<&Proc> = procs.iter().collect();
        let groups = group_processes(&refs);
        let find = |n: &str| groups.iter().find(|g| g.name == n).unwrap();
        // Both terminals and everything started in them form one "kitty" app.
        let mut kitty = find("kitty").pids.clone();
        kitty.sort();
        assert_eq!(kitty, vec![200, 201, 202, 300]);
        assert_eq!(find("firefox").pids.len(), 2);
        assert_eq!(find("Kernel threads").pids.len(), 2);
        // A change of user starts a new group.
        assert_eq!(find("sudo").pids, vec![500]);
        assert!((find("kitty").cpu - 4.0).abs() < f64::EPSILON);
    }

    #[test]
    fn wrapper_names_are_cleaned() {
        assert_eq!(clean_name(".kitty-wrapped"), "kitty");
        assert_eq!(clean_name(".zen-beta-wrapp"), "zen-beta");
        assert_eq!(clean_name(".telegram-deskt"), "telegram-deskt");
        assert_eq!(clean_name("firefox"), "firefox");
    }

    #[test]
    fn tree_lists_children_under_parents() {
        let procs = sample();
        let refs: Vec<&Proc> = procs.iter().filter(|p| p.user == "me").collect();
        let rows = tree_order(&refs, Sort::Pid);
        let names: Vec<String> = rows
            .iter()
            .map(|(f, p)| format!("{}{}", tree_prefix(f), p.name))
            .collect();
        assert_eq!(
            names,
            vec![
                "systemd",
                "├─ kitty",
                "│  └─ zsh",
                "│     └─ nvim",
                "├─ kitty",
                "└─ firefox",
                "   └─ Isolated Web Co",
            ]
        );
    }

    #[test]
    fn chips_use_free_keys_and_are_handled() {
        let m = ProcessesModule::new();
        let cfg = crate::config::Config::default();
        let mut state = crate::config::RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let snap = Snapshot {
            procs: sample(),
            ..Default::default()
        };
        let header = m.build_header(&snap);
        let chips: Vec<&ModuleItem> = header.iter().filter(|i| item_role(i) == "chip").collect();
        assert_eq!(chips.len(), 3);
        for chip in &chips {
            let key = chip.meta["key"].chars().next().unwrap();
            assert!(
                !RESERVED.contains(key),
                "chip key `{key}` shadows navigation"
            );
        }

        let scope = chips.iter().find(|c| c.id == "__chip:a").unwrap();
        assert!(matches!(
            m.activate(Some(scope), ItemAction::Select, &mut ctx),
            ModuleOutcome::Refresh(_)
        ));
        assert!(m.all_users.load(Ordering::SeqCst));

        let sort = chips.iter().find(|c| c.id == "__chip:s").unwrap();
        assert!(matches!(
            m.activate(Some(sort), ItemAction::Select, &mut ctx),
            ModuleOutcome::Refresh(_)
        ));
        assert_eq!(m.sort(), Sort::Memory);
    }

    #[test]
    fn group_header_has_a_back_pill_and_the_group_facts() {
        let m = ProcessesModule::new();
        m.all_users.store(true, Ordering::SeqCst);
        let snap = Snapshot {
            procs: sample(),
            ..Default::default()
        };
        m.push(View::Group("kitty".to_string()));

        let header = m.build_header(&snap);
        assert_eq!(
            header[0].meta.get("role").map(String::as_str),
            Some("back")
        );
        assert_eq!(header[0].title, "Processes");
        assert_eq!(
            header[1].meta.get("role").map(String::as_str),
            Some("hero")
        );
        assert_eq!(header[1].title, "kitty");
        let facts = header[1].meta.get("facts").cloned().unwrap_or_default();
        assert!(facts.contains("Processes\t4"), "{facts}");
        assert!(facts.contains("CPU\t"), "{facts}");
        let keys: Vec<&str> = header
            .iter()
            .filter_map(|i| i.meta.get("key"))
            .map(String::as_str)
            .collect();
        assert_eq!(keys, vec!["s", "r"]);
    }

    #[test]
    fn list_header_offers_sort_scope_and_refresh() {
        let m = ProcessesModule::new();
        m.all_users.store(true, Ordering::SeqCst);
        let snap = Snapshot {
            procs: sample(),
            ..Default::default()
        };
        let header = m.build_header(&snap);
        assert_eq!(
            header[0].meta.get("role").map(String::as_str),
            Some("hero")
        );
        let facts = header[0].meta.get("facts").cloned().unwrap_or_default();
        assert!(facts.contains("Sort\t"), "{facts}");
        assert!(facts.contains("Scope\tAll users"), "{facts}");
        let keys: Vec<&str> = header
            .iter()
            .filter_map(|i| i.meta.get("key"))
            .map(String::as_str)
            .collect();
        assert_eq!(keys, vec!["s", "a", "r"]);
    }

    #[test]
    fn descendants_come_before_their_parent() {
        let procs = sample();
        let pids = with_descendants(200, &procs);
        assert_eq!(pids.last(), Some(&200));
        assert!(pids.contains(&500));
        let pos = |x: u32| pids.iter().position(|p| *p == x).unwrap();
        assert!(pos(202) < pos(201));
    }
}

//! `c` — Containers: every Docker container grouped by compose project, with start / stop /
//! restart / pause / remove, live log following inside the overlay (or in a terminal), a shell,
//! new containers via `docker run`, and images, volumes, networks and prune pages.
//!
//! Docker commands that change something run on a worker thread so the overlay never freezes
//! (an image pull can take minutes); the overlay polls [`CommandModule::live_generation`] and
//! reloads the list when a job finishes or new log lines arrive.

use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::docker::{self, ComposeProject, Container, LogStream, PruneKind};
use crate::ui::components::{
    back_item, bit, chip_item, detail_item, format_facts, format_keys, hero_item, panel_item,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Log lines shown at once (the stream keeps more; `/` filters across what is shown).
const LOG_ROWS: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
enum LogTarget {
    Container { id: String, name: String },
    Project(String),
}

impl LogTarget {
    fn label(&self) -> String {
        match self {
            LogTarget::Container { name, .. } => name.clone(),
            LogTarget::Project(p) => p.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum View {
    Overview,
    Containers,
    Projects,
    Container { id: String, name: String },
    Project(String),
    Logs(LogTarget),
    Images,
    Volumes,
    Networks,
    Cleanup,
}

impl View {
    fn crumb(&self) -> String {
        match self {
            View::Overview => String::new(),
            View::Containers => "All containers".to_string(),
            View::Projects => "Compose projects".to_string(),
            View::Container { name, .. } => name.clone(),
            View::Project(p) => p.clone(),
            View::Logs(_) => "Logs".to_string(),
            View::Images => "Images".to_string(),
            View::Volumes => "Volumes".to_string(),
            View::Networks => "Networks".to_string(),
            View::Cleanup => "Clean up".to_string(),
        }
    }
}

/// Results of background jobs, picked up by the overlay's poll.
#[derive(Default)]
struct Jobs {
    generation: AtomicU64,
    notices: Mutex<Vec<(String, bool)>>,
}

impl Jobs {
    fn finish(&self, res: Result<String, String>) {
        if let Ok(mut n) = self.notices.lock() {
            match res {
                Ok(m) => n.push((m, false)),
                Err(e) => n.push((e, true)),
            }
        }
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

pub struct DockerModule {
    /// Navigation stack; the last entry is the current view (never empty).
    stack: Mutex<Vec<View>>,
    logs: Mutex<Option<LogStream>>,
    /// Log view frozen with `t` (the stream keeps collecting, the list stops moving).
    paused: AtomicBool,
    jobs: Arc<Jobs>,
    /// Header items (back pill, hero card, chips, panel) of the page `items` last built.
    header: Mutex<Vec<ModuleItem>>,
}

impl Default for DockerModule {
    fn default() -> Self {
        Self::new()
    }
}

impl DockerModule {
    pub fn new() -> Self {
        Self {
            stack: Mutex::new(vec![View::Overview]),
            logs: Mutex::new(None),
            paused: AtomicBool::new(false),
            jobs: Arc::new(Jobs::default()),
            header: Mutex::new(Vec::new()),
        }
    }

    fn view(&self) -> View {
        self.stack
            .lock()
            .ok()
            .and_then(|s| s.last().cloned())
            .unwrap_or(View::Overview)
    }

    /// Title of the page `Esc` returns to (for the back pill).
    fn parent_title(&self) -> String {
        let Ok(s) = self.stack.lock() else {
            return "Docker".to_string();
        };
        match s.len().checked_sub(2).and_then(|i| s.get(i)) {
            Some(View::Overview) | None => "Docker".to_string(),
            Some(v) => v.crumb(),
        }
    }

    /// A header chip (`r`, `n`, `s`, `R`, `o`, `x`…): see the `__k:` items in the page builders.
    fn chip(&self, kind: &str, item: &ModuleItem, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let view = self.view();
        let meta = |k: &str| item.meta.get(k).cloned().unwrap_or_default();
        match kind {
            "refresh" => ModuleOutcome::Refresh(Some("Refreshed".to_string())),
            "new" => ModuleOutcome::Prompt {
                prompt: "docker run -d".to_string(),
                secret: false,
                context_id: "run".to_string(),
            },
            "pull" => ModuleOutcome::Prompt {
                prompt: "docker pull".to_string(),
                secret: false,
                context_id: "pull".to_string(),
            },
            "cleanup" => {
                self.push(View::Cleanup);
                ModuleOutcome::Refresh(None)
            }
            // Log view
            "pause" => self.activate(None, ItemAction::Toggle, ctx),
            "terminal" => self.activate(None, ItemAction::Increment, ctx),
            "refollow" => self.activate(None, ItemAction::Refresh, ctx),
            // Container / project detail
            "toggle" | "restart" | "logs" | "remove" => {
                if let Some(project) = item.meta.get("project") {
                    let proj = ModuleItem::new(format!("proj:{project}"), project.clone())
                        .with_meta("project", project.clone());
                    return match kind {
                        "toggle" => self.toggle_project(project),
                        "restart" => self.project_job(project.clone(), &["restart"]),
                        "logs" => self.open_logs(&proj),
                        _ => self.confirm_remove(&proj),
                    };
                }
                let ctr = ModuleItem::new(format!("ctr:{}", meta("id")), meta("name"))
                    .with_meta("id", meta("id"))
                    .with_meta("name", meta("name"))
                    .with_meta("state", meta("state"));
                match (kind, &view) {
                    ("toggle", _) => self.toggle_container(&ctr),
                    ("restart", _) => self.container_job("restart", meta("id"), meta("name")),
                    ("logs", _) => self.open_logs(&ctr),
                    _ => self.confirm_remove(&ctr),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn push(&self, v: View) {
        if let View::Logs(target) = &v {
            self.start_logs(target);
        }
        if let Ok(mut s) = self.stack.lock() {
            s.push(v);
        }
    }

    fn stop_logs(&self) {
        if let Ok(mut l) = self.logs.lock() {
            *l = None;
        }
        self.paused.store(false, Ordering::SeqCst);
    }

    fn start_logs(&self, target: &LogTarget) {
        self.stop_logs();
        let stream = match target {
            LogTarget::Container { id, .. } => LogStream::container(id),
            LogTarget::Project(name) => match docker::find_project(name) {
                Some(p) => LogStream::project(&p),
                None => Err(format!("Compose project {name} has no containers")),
            },
        };
        match stream {
            Ok(s) => {
                if let Ok(mut l) = self.logs.lock() {
                    *l = Some(s);
                }
            }
            Err(e) => self.jobs.finish(Err(e)),
        }
    }

    /// Runs `f` on a worker thread; its result appears in the statusline when it finishes.
    fn job(
        &self,
        start_msg: String,
        f: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> ModuleOutcome {
        let jobs = Arc::clone(&self.jobs);
        std::thread::spawn(move || jobs.finish(f()));
        ModuleOutcome::Stay(Some(start_msg))
    }

    fn container_job(&self, verb: &'static str, id: String, name: String) -> ModuleOutcome {
        let (doing, done) = match verb {
            "start" => ("Starting", "Started"),
            "stop" => ("Stopping", "Stopped"),
            "restart" => ("Restarting", "Restarted"),
            "pause" => ("Pausing", "Paused"),
            "unpause" => ("Resuming", "Resumed"),
            "kill" => ("Killing", "Killed"),
            _ => ("Running", "Done"),
        };
        self.job(format!("{doing} {name}…"), move || {
            docker::container_cmd(verb, &id).map(|_| format!("{done} {name}"))
        })
    }

    fn project_job(&self, name: String, args: &'static [&'static str]) -> ModuleOutcome {
        let Some(project) = docker::find_project(&name) else {
            return ModuleOutcome::Error(format!("Compose project {name} has no containers"));
        };
        let (doing, done) = match args.first().copied() {
            Some("up") if args.contains(&"--pull") => ("Pulling and recreating", "Updated"),
            Some("up") | Some("start") => ("Starting", "Started"),
            Some("stop") => ("Stopping", "Stopped"),
            Some("restart") => ("Restarting", "Restarted"),
            Some("down") => ("Taking down", "Took down"),
            _ => ("Running compose for", "Done:"),
        };
        self.job(format!("{doing} {name}…"), move || {
            docker::compose(&project, args).map(|_| format!("{done} {name}"))
        })
    }

    /// `t`: start a stopped project (`up -d` when the compose files still exist), else stop it.
    fn toggle_project(&self, name: &str) -> ModuleOutcome {
        let Some(project) = docker::find_project(name) else {
            return ModuleOutcome::Error(format!("Compose project {name} has no containers"));
        };
        if project.running() > 0 {
            self.project_job(name.to_string(), &["stop"])
        } else if docker::has_compose_files(&project) {
            self.project_job(name.to_string(), &["up", "-d"])
        } else {
            self.project_job(name.to_string(), &["start"])
        }
    }

    fn toggle_container(&self, item: &ModuleItem) -> ModuleOutcome {
        let (Some(id), Some(name)) = (item.meta.get("id"), item.meta.get("name")) else {
            return ModuleOutcome::Stay(None);
        };
        let verb = match item.meta.get("state").map(String::as_str) {
            Some("running" | "restarting") => "stop",
            Some("paused") => "unpause",
            _ => "start",
        };
        self.container_job(verb, id.clone(), name.clone())
    }

    fn open_logs(&self, item: &ModuleItem) -> ModuleOutcome {
        if let Some(p) = item
            .meta
            .get("project")
            .filter(|_| item.id.starts_with("proj:"))
        {
            self.push(View::Logs(LogTarget::Project(p.clone())));
        } else if let (Some(id), Some(name)) = (item.meta.get("id"), item.meta.get("name")) {
            self.push(View::Logs(LogTarget::Container {
                id: id.clone(),
                name: name.clone(),
            }));
        } else {
            return ModuleOutcome::Stay(None);
        }
        ModuleOutcome::Refresh(Some("Following logs · t pauses, Esc stops".to_string()))
    }

    /// `d` on a container / project / image / volume / network row: ask first.
    fn confirm_remove(&self, item: &ModuleItem) -> ModuleOutcome {
        let m = |k: &str| item.meta.get(k).cloned().unwrap_or_default();
        let (prompt, action_id) = match item.id.split_once(':').map(|(k, _)| k) {
            Some("ctr") => {
                let running = matches!(m("state").as_str(), "running" | "restarting" | "paused");
                (
                    if running {
                        format!(
                            "Remove {}? It is running and will be stopped first",
                            m("name")
                        )
                    } else {
                        format!("Remove container {}?", m("name"))
                    },
                    format!("rm:{}", m("id")),
                )
            }
            Some("proj") => (
                format!(
                    "Take down {}? Removes its containers and networks, keeps volumes",
                    m("project")
                ),
                format!("down:{}", m("project")),
            ),
            Some("img") => (
                format!("Remove image {}?", item.title),
                format!("rmi:{}", m("ref")),
            ),
            Some("vol") => (
                format!("Delete volume {}? Its data is lost", m("name")),
                format!("rmv:{}", m("name")),
            ),
            Some("net") => (
                format!("Remove network {}?", m("name")),
                format!("rmn:{}", m("name")),
            ),
            _ => return ModuleOutcome::Stay(None),
        };
        ModuleOutcome::Confirm { prompt, action_id }
    }

    fn terminal(
        &self,
        ctx: &ModuleContext<'_>,
        title: &str,
        cmd: String,
        msg: String,
    ) -> ModuleOutcome {
        match docker::open_in_terminal(&ctx.config.terminal, title, &cmd) {
            Ok(()) => ModuleOutcome::Close(Some(msg)),
            Err(e) => ModuleOutcome::Error(e),
        }
    }
}

// ── Item builders ──────────────────────────────────────────────────────────────────────────

fn state_badge(c: &Container) -> (&'static str, BadgeStyle) {
    match (c.state.as_str(), c.health()) {
        ("running", Some("unhealthy")) => ("Unhealthy", BadgeStyle::Warning),
        ("running", Some("starting")) => ("Starting", BadgeStyle::Accent),
        ("running", _) => ("Running", BadgeStyle::Active),
        ("paused", _) => ("Paused", BadgeStyle::Warning),
        ("restarting", _) => ("Restarting", BadgeStyle::Warning),
        ("created", _) => ("Created", BadgeStyle::Normal),
        ("dead", _) => ("Dead", BadgeStyle::Danger),
        ("removing", _) => ("Removing", BadgeStyle::Normal),
        _ => ("Stopped", BadgeStyle::Normal),
    }
}

/// `0.0.0.0:8080->80/tcp, :::8080->80/tcp` → `8080→80`.
fn short_ports(ports: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for p in ports.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let short = match p.split_once("->") {
            Some((host, inner)) => {
                let host_port = host.rsplit(':').next().unwrap_or(host);
                let inner = inner.trim_end_matches("/tcp");
                format!("{host_port}→{inner}")
            }
            None => p.trim_end_matches("/tcp").to_string(),
        };
        if !out.contains(&short) {
            out.push(short);
        }
    }
    out.join(" ")
}

fn container_item(c: &Container, section: &str, in_project: bool) -> ModuleItem {
    let (badge, style) = state_badge(c);
    let title = match (in_project, c.compose_service()) {
        (true, Some(svc)) => svc.to_string(),
        _ => c.name.clone(),
    };
    // Containers whose image tag was replaced only know the image id
    let image = match c.image.strip_prefix("sha256:") {
        Some(hash) => format!("image {}", &hash[..hash.len().min(12)]),
        None => c.image.clone(),
    };
    let mut sub = vec![image, c.status.clone()];
    if !in_project {
        if let Some(p) = c.compose_project() {
            sub.insert(0, format!("󰡨 {p}"));
        }
    }
    let ports = short_ports(&c.ports);
    if !ports.is_empty() {
        sub.push(ports);
    }
    ModuleItem::new(format!("ctr:{}", c.id), title)
        .with_subtitle(sub.join(" · "))
        .with_icon(if c.is_running() { "󰆧" } else { "󰆦" })
        .with_badge(badge, style)
        .with_section(section)
        .with_search(format!(
            "{} {} {} {} {}",
            c.name,
            c.image,
            c.state,
            c.compose_project().unwrap_or_default(),
            c.short_id()
        ))
        .with_meta(
            "keys",
            format_keys(&[
                ("↵", "open"),
                ("t", "start/stop"),
                ("l", "logs"),
                ("h", "restart"),
                ("d", "remove"),
            ]),
        )
        .with_meta("id", c.id.clone())
        .with_meta("name", c.name.clone())
        .with_meta("state", c.state.clone())
}

fn project_item(p: &ComposeProject, section: &str) -> ModuleItem {
    let running = p.running();
    let total = p.containers.len();
    let (badge, style) = if running == 0 {
        ("Stopped", BadgeStyle::Normal)
    } else if running == total {
        ("Running", BadgeStyle::Active)
    } else {
        ("Partly running", BadgeStyle::Warning)
    };
    let mut sub = vec![format!("{running}/{total} running")];
    if let Some(dir) = &p.working_dir {
        sub.push(tilde(dir));
    }
    ModuleItem::new(format!("proj:{}", p.name), p.name.clone())
        .with_subtitle(sub.join(" · "))
        .with_icon("󰡨")
        .with_badge(badge, style)
        .with_section(section)
        .with_search(format!(
            "{} compose project {}",
            p.name,
            p.working_dir.as_deref().unwrap_or_default()
        ))
        .with_meta(
            "keys",
            format_keys(&[
                ("↵", "open"),
                ("t", "start/stop"),
                ("l", "logs"),
                ("h", "restart"),
                ("d", "down"),
            ]),
        )
        .with_meta("project", p.name.clone())
        .with_meta("running", running.to_string())
}

fn tilde(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&home) => {
            format!("~{}", &path[home.len()..])
        }
        _ => path.to_string(),
    }
}

/// A page: header items (back pill, hero card, chips, panel) and the list rows below them.
type Page = (Vec<ModuleItem>, Vec<ModuleItem>);

const ICON_DOCKER: &str = "󰡨";
const ICON_CONTAINER: &str = "󰆧";
const ICON_STOPPED: &str = "󰆦";
const ICON_IMAGE: &str = "󰋩";
const ICON_VOLUME: &str = "󰋊";
const ICON_NETWORK: &str = "󰛳";
const ICON_REFRESH: &str = "󰑓";
const ICON_LOGS: &str = "󰦪";
const ICON_START: &str = "󰐊";
const ICON_STOP: &str = "󰓛";
const ICON_TRASH: &str = "󰆴";
const ICON_NEW: &str = "󰐕";
const ICON_CLEAN: &str = "󰃢";

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn action(id: &str, title: &str, sub: &str, icon: &str, section: &str) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_section(section)
        .with_meta("keys", format_keys(&[("↵", "run")]))
}

fn detail(key: &str, value: &str, icon: &str) -> ModuleItem {
    detail_item(format!("detail:{key}"), key, value, icon, "Details")
        .with_search(format!("{key} {value}"))
        .with_meta("copy", value)
}

fn info(id: &str, title: &str, sub: &str) -> ModuleItem {
    ModuleItem::new(id, title).with_subtitle(sub).with_icon("󰋼")
}

/// `Refresh` chip shared by every page.
fn refresh_chip() -> ModuleItem {
    chip_item(
        "__k:refresh",
        'r',
        "Refresh",
        "Reload from Docker",
        ICON_REFRESH,
        false,
    )
}

/// Hero card with an eyebrow, status badge and facts strip.
fn hero(
    title: impl Into<String>,
    sub: impl Into<String>,
    icon: &str,
    eyebrow: &str,
    badge: (&str, BadgeStyle),
    facts: &[(&str, &str)],
) -> ModuleItem {
    hero_item("__hero", title, sub, icon)
        .with_meta("eyebrow", eyebrow)
        .with_meta("on", "1")
        .with_meta("facts", format_facts(facts))
        .with_badge(badge.0, badge.1)
}

/// Header + no rows for a page that cannot show anything (Docker down, a failed query, nothing yet).
fn panel_page(back: Option<&str>, icon: &str, title: &str, sub: &str, chips: bool) -> Page {
    let mut header = Vec::new();
    if let Some(parent) = back {
        header.push(back_item(parent));
    }
    let mut panel = panel_item("__panel", title, sub, icon);
    if chips {
        panel = panel.with_meta("keys", format_keys(&[("r", "refresh")]));
    }
    header.push(panel);
    if chips {
        header.push(refresh_chip());
    }
    (header, Vec::new())
}

fn overview_page() -> Page {
    if let Some(reason) = docker::unavailable_reason() {
        return panel_page(
            None,
            ICON_DOCKER,
            "Docker is not available",
            &format!("{reason} · press r to try again"),
            true,
        );
    }
    let containers = match docker::list_containers() {
        Ok(c) => c,
        Err(e) => {
            return panel_page(None, ICON_DOCKER, "Could not list containers", &e, true);
        }
    };
    let total = containers.len();
    let running = containers.iter().filter(|c| c.is_running()).count();
    let unhealthy = containers
        .iter()
        .filter(|c| c.is_running() && c.health() == Some("unhealthy"))
        .count();
    let (projects, _) = docker::group_by_project(containers);
    let projects_up = projects.iter().filter(|p| p.running() > 0).count();
    let image_count = docker::count(&["image", "ls", "-q"]);

    let status = if unhealthy > 0 {
        format!("{unhealthy} unhealthy")
    } else if running > 0 {
        "Healthy".to_string()
    } else {
        "Idle".to_string()
    };
    let (badge, badge_style) = if unhealthy > 0 {
        (status.clone(), BadgeStyle::Warning)
    } else if running > 0 {
        (format!("{running} running"), BadgeStyle::Active)
    } else {
        ("Idle".to_string(), BadgeStyle::Normal)
    };
    let sub = if total == 0 {
        "No containers yet · press n to start one".to_string()
    } else {
        format!(
            "{} · {}",
            plural(total, "container", "containers"),
            plural(projects.len(), "compose project", "compose projects")
        )
    };
    let hero_card = hero(
        "Docker",
        sub,
        ICON_DOCKER,
        if running > 0 {
            "Docker · Running"
        } else {
            "Docker · Idle"
        },
        (&badge, badge_style),
        &[
            ("Running", &running.to_string()),
            ("Stopped", &(total - running).to_string()),
            ("Images", &image_count.to_string()),
            ("Status", &status),
        ],
    )
    .with_meta("connected", bit(running > 0 && unhealthy == 0))
    .with_meta("tone", if unhealthy > 0 { "warning" } else { "" });

    let header = vec![
        hero_card,
        refresh_chip(),
        chip_item(
            "__k:new",
            'n',
            "New container",
            "docker run -d",
            ICON_NEW,
            false,
        ),
        chip_item(
            "__k:cleanup",
            'x',
            "Clean up",
            "Prune unused data",
            ICON_CLEAN,
            false,
        ),
    ];

    // A submenu row: what it holds, with a badge when something is running.
    let page = |id: &str, title: &str, sub: String, icon: &str, up: usize| {
        let it = action(id, title, &sub, icon, "Docker")
            .with_meta("keys", format_keys(&[("↵", "open")]));
        if up > 0 {
            it.with_badge(format!("{up} running"), BadgeStyle::Active)
        } else {
            it
        }
    };

    let mut items = vec![
        page(
            "__containers",
            "Containers",
            format!(
                "{} · start, stop, logs, shell",
                plural(total, "container", "containers")
            ),
            ICON_CONTAINER,
            running,
        )
        .with_search("containers all ps list"),
        page(
            "__projects",
            "Compose projects",
            format!(
                "{} · up, down, restart, logs",
                plural(projects.len(), "project", "projects")
            ),
            ICON_DOCKER,
            projects_up,
        )
        .with_search("compose projects stacks namespaces"),
        page(
            "__images",
            "Images",
            format!(
                "{} · pull, run, remove",
                plural(image_count, "image", "images")
            ),
            ICON_IMAGE,
            0,
        ),
        page(
            "__volumes",
            "Volumes",
            plural(docker::count(&["volume", "ls", "-q"]), "volume", "volumes"),
            ICON_VOLUME,
            0,
        ),
        page(
            "__networks",
            "Networks",
            plural(
                docker::count(&["network", "ls", "-q"]),
                "network",
                "networks",
            ),
            ICON_NETWORK,
            0,
        ),
    ];

    items.push(
        action(
            "__new",
            "New container…",
            "docker run -d with your options, e.g. --name web -p 8080:80 nginx",
            ICON_NEW,
            "Actions",
        )
        .with_meta("keys", format_keys(&[("↵", "run"), ("n", "new")]))
        .with_search("new create run container docker run"),
    );
    items.push(
        action(
            "__cleanup",
            "Clean up",
            "Prune stopped containers, unused images, volumes, networks and build cache",
            ICON_CLEAN,
            "Actions",
        )
        .with_meta("keys", format_keys(&[("↵", "open"), ("x", "clean up")]))
        .with_search("clean up prune remove unused images containers volumes networks cache"),
    );
    (header, items)
}

fn containers_page(back: &str) -> Page {
    let containers = match docker::list_containers() {
        Ok(c) => c,
        Err(e) => {
            return panel_page(
                Some(back),
                ICON_CONTAINER,
                "Could not list containers",
                &e,
                true,
            )
        }
    };
    if containers.is_empty() {
        let (mut header, items) = panel_page(
            Some(back),
            ICON_CONTAINER,
            "No containers yet",
            "Press n to run one, or start one from Images",
            true,
        );
        header.push(chip_item(
            "__k:new",
            'n',
            "New container",
            "docker run -d",
            ICON_NEW,
            false,
        ));
        return (header, items);
    }
    let running = containers.iter().filter(|c| c.is_running()).count();
    let paused = containers.iter().filter(|c| c.is_paused()).count();
    let stopped = containers.len() - running - paused;
    let projects = containers
        .iter()
        .filter_map(|c| c.compose_project())
        .collect::<std::collections::BTreeSet<_>>()
        .len();

    let (running_badge, running_style) = if running > 0 {
        (format!("{running} running"), BadgeStyle::Active)
    } else {
        ("None running".to_string(), BadgeStyle::Normal)
    };
    let header = vec![
        back_item(back),
        hero(
            "Containers",
            plural(containers.len(), "container", "containers"),
            ICON_CONTAINER,
            "Docker · Containers",
            (&running_badge, running_style),
            &[
                ("Running", &running.to_string()),
                ("Stopped", &stopped.to_string()),
                ("Paused", &paused.to_string()),
                ("Projects", &projects.to_string()),
            ],
        )
        .with_meta("connected", bit(running > 0)),
        refresh_chip(),
        chip_item(
            "__k:new",
            'n',
            "New container",
            "docker run -d",
            ICON_NEW,
            false,
        ),
    ];

    // `list_containers` already sorts running ones first
    let items = containers
        .iter()
        .map(|c| {
            let section = if c.is_running() || c.is_paused() {
                "Running"
            } else {
                "Stopped"
            };
            container_item(c, section, false)
        })
        .collect();
    (header, items)
}

fn projects_page(back: &str) -> Page {
    let containers = match docker::list_containers() {
        Ok(c) => c,
        Err(e) => {
            return panel_page(
                Some(back),
                ICON_DOCKER,
                "Could not list containers",
                &e,
                true,
            )
        }
    };
    let (projects, _) = docker::group_by_project(containers);
    if projects.is_empty() {
        return panel_page(
            Some(back),
            ICON_DOCKER,
            "No compose projects",
            "Projects appear here once docker compose has created their containers",
            true,
        );
    }
    let up = projects
        .iter()
        .filter(|p| p.running() == p.containers.len())
        .count();
    let partial = projects
        .iter()
        .filter(|p| p.running() > 0 && p.running() < p.containers.len())
        .count();
    let down = projects.iter().filter(|p| p.running() == 0).count();
    let services: usize = projects.iter().map(|p| p.containers.len()).sum();

    let header = vec![
        back_item(back),
        hero(
            "Compose projects",
            plural(projects.len(), "project", "projects"),
            ICON_DOCKER,
            "Docker · Compose",
            if partial > 0 {
                ("Partly running", BadgeStyle::Warning)
            } else if up > 0 {
                ("Running", BadgeStyle::Active)
            } else {
                ("Stopped", BadgeStyle::Normal)
            },
            &[
                ("Up", &up.to_string()),
                ("Partial", &partial.to_string()),
                ("Down", &down.to_string()),
                ("Services", &services.to_string()),
            ],
        )
        .with_meta("connected", bit(up > 0 && partial == 0))
        .with_meta("tone", if partial > 0 { "warning" } else { "" }),
        refresh_chip(),
    ];
    let items = projects
        .iter()
        .map(|p| {
            project_item(
                p,
                if p.running() > 0 {
                    "Running"
                } else {
                    "Stopped"
                },
            )
        })
        .collect();
    (header, items)
}

/// Back pill, container hero card and the `s` / `R` / `o` / `x` chips for one container.
fn container_menu(id: &str, back: &str) -> Page {
    let Some(c) = docker::list_containers()
        .ok()
        .and_then(|l| l.into_iter().find(|c| c.id == id))
    else {
        return panel_page(
            Some(back),
            ICON_CONTAINER,
            "This container no longer exists",
            "Press Esc to go back",
            false,
        );
    };
    let a = "Actions";
    let mut items = Vec::new();
    let with = |it: ModuleItem| {
        it.with_meta("id", c.id.clone())
            .with_meta("name", c.name.clone())
            .with_meta("state", c.state.clone())
    };
    if c.is_running() {
        items.push(with(action(
            "__stop",
            "Stop",
            "Send SIGTERM, then SIGKILL after 10 s",
            ICON_STOP,
            a,
        )));
        items.push(with(action(
            "__restart",
            "Restart",
            "Stop and start again",
            "󰑓",
            a,
        )));
        items.push(with(action(
            "__pause",
            "Pause",
            "Freeze every process in the container",
            "󰏤",
            a,
        )));
    } else if c.is_paused() {
        items.push(with(action(
            "__unpause",
            "Resume",
            "Unfreeze the container",
            ICON_START,
            a,
        )));
        items.push(with(action(
            "__stop",
            "Stop",
            "Send SIGTERM, then SIGKILL after 10 s",
            ICON_STOP,
            a,
        )));
    } else {
        items.push(with(action(
            "__start",
            "Start",
            "Start the container",
            ICON_START,
            a,
        )));
    }
    items.push(with(action(
        "__logs",
        "Follow logs",
        "Live output here · Enter on a line copies it",
        ICON_LOGS,
        a,
    )));
    items.push(with(action(
        "__logs_term",
        "Follow logs in a terminal",
        "docker logs -f in your terminal",
        "󰆍",
        a,
    )));
    if c.is_running() {
        items.push(with(action(
            "__shell",
            "Open a shell",
            "docker exec -it with bash, or sh",
            "󰞷",
            a,
        )));
    }
    items.push(with(action(
        "__inspect",
        "Inspect",
        "Full docker inspect output in a terminal",
        "󰈈",
        a,
    )));
    items.push(with(action(
        "__remove",
        "Remove",
        if c.is_running() || c.is_paused() {
            "Stop and delete the container (asks first)"
        } else {
            "Delete the container (asks first)"
        },
        ICON_TRASH,
        a,
    )));

    let (badge, badge_style) = state_badge(&c);
    items.push(detail("Status", &format!("{badge} · {}", c.status), "󰋼"));
    items.push(detail("Image", &c.image, ICON_IMAGE));
    items.push(detail("ID", c.short_id(), "󰻾"));
    items.push(detail("Name", &c.name, ICON_CONTAINER));
    if !c.ports.is_empty() {
        items.push(detail("Ports", &c.ports, ICON_NETWORK));
    }
    items.push(detail("Created", &c.created, "󰃰"));
    if let Some(p) = c.compose_project() {
        let svc = c.compose_service().unwrap_or_default();
        items.push(detail("Compose", &format!("{p} › {svc}"), ICON_DOCKER));
    }

    // Header: hero + chips
    let ports = short_ports(&c.ports);
    let image = match c.image.strip_prefix("sha256:") {
        Some(hash) => format!("image {}", &hash[..hash.len().min(12)]),
        None => c.image.clone(),
    };
    let (uptime_key, uptime) = if c.is_running() {
        (
            "Uptime",
            c.status
                .strip_prefix("Up ")
                .unwrap_or(&c.status)
                .to_string(),
        )
    } else {
        ("Last state", c.status.clone())
    };
    let mut sub = vec![c.short_id().to_string()];
    if let Some(p) = c.compose_project() {
        sub.push(format!("compose {p}"));
    }
    let tone = match (c.state.as_str(), c.health()) {
        ("dead", _) | ("running", Some("unhealthy")) => "warning",
        _ => "",
    };
    let hero_card = hero(
        c.name.clone(),
        sub.join(" · "),
        if c.is_running() {
            ICON_CONTAINER
        } else {
            ICON_STOPPED
        },
        "Container",
        (badge, badge_style),
        &[
            ("Status", badge),
            ("Image", &image),
            ("Ports", if ports.is_empty() { "None" } else { &ports }),
            (uptime_key, &uptime),
        ],
    )
    .with_meta("on", bit(c.is_running() || c.is_paused()))
    .with_meta("connected", bit(c.is_running() && tone.is_empty()))
    .with_meta("tone", tone);

    let mut header = vec![back_item(back), hero_card];
    header.push(with(chip_item(
        "__k:toggle",
        's',
        if c.is_running() {
            "Stop"
        } else if c.is_paused() {
            "Resume"
        } else {
            "Start"
        },
        if c.is_running() {
            "Send SIGTERM"
        } else if c.is_paused() {
            "Unfreeze"
        } else {
            "Start the container"
        },
        if c.is_running() {
            ICON_STOP
        } else {
            ICON_START
        },
        c.is_running(),
    )));
    if c.is_running() {
        header.push(with(chip_item(
            "__k:restart",
            'R',
            "Restart",
            "Stop and start again",
            ICON_REFRESH,
            false,
        )));
    }
    header.push(with(chip_item(
        "__k:logs",
        'o',
        "Logs",
        "Follow live output",
        ICON_LOGS,
        false,
    )));
    header.push(
        with(chip_item(
            "__k:remove",
            'x',
            "Remove",
            "Asks first",
            ICON_TRASH,
            false,
        ))
        .with_meta("tone", "danger"),
    );
    (header, items)
}

fn project_menu(name: &str, back: &str) -> Page {
    let Some(p) = docker::find_project(name) else {
        return panel_page(
            Some(back),
            ICON_DOCKER,
            "This project has no containers any more",
            "Press Esc to go back",
            false,
        );
    };
    let a = "Project";
    let files = docker::has_compose_files(&p);
    let mut items = Vec::new();
    let running = p.running();
    if running < p.containers.len() {
        items.push(action(
            "__up",
            "Start",
            if files {
                "docker compose up -d"
            } else {
                "docker compose start (the compose file is gone)"
            },
            ICON_START,
            a,
        ));
    }
    if running > 0 {
        items.push(action(
            "__stop",
            "Stop",
            "docker compose stop",
            ICON_STOP,
            a,
        ));
        items.push(action(
            "__restart",
            "Restart",
            "docker compose restart",
            "󰑓",
            a,
        ));
    }
    if files {
        items.push(action(
            "__pull",
            "Pull and recreate",
            "docker compose up -d --pull always",
            "󰚰",
            a,
        ));
    }
    items.push(
        action(
            "__logs",
            "Follow logs",
            "All services, live here",
            ICON_LOGS,
            a,
        )
        .with_meta("project", p.name.clone()),
    );
    items.push(action(
        "__logs_term",
        "Follow logs in a terminal",
        "docker compose logs -f in your terminal",
        "󰆍",
        a,
    ));
    items.push(action(
        "__down",
        "Down",
        "Remove the containers and networks, keep volumes (asks first)",
        ICON_TRASH,
        a,
    ));
    items.push(action(
        "__down_v",
        "Down and delete volumes",
        "Also deletes the project's volumes and their data (asks first)",
        "󰩺",
        a,
    ));
    for c in &p.containers {
        items.push(container_item(c, "Services", true));
    }
    for f in &p.config_files {
        items.push(detail("Compose file", &tilde(f), "󰈙"));
    }

    let total = p.containers.len();
    let (badge, badge_style) = if running == 0 {
        ("Stopped", BadgeStyle::Normal)
    } else if running == total {
        ("Running", BadgeStyle::Active)
    } else {
        ("Partly running", BadgeStyle::Warning)
    };
    let dir = p
        .working_dir
        .as_deref()
        .map(tilde)
        .unwrap_or_else(|| "—".to_string());
    let hero_card = hero(
        p.name.clone(),
        format!("{running}/{total} services running"),
        ICON_DOCKER,
        "Compose project",
        (badge, badge_style),
        &[
            ("Status", badge),
            ("Services", &total.to_string()),
            ("Running", &running.to_string()),
            ("Directory", &dir),
        ],
    )
    .with_meta("on", bit(running > 0))
    .with_meta("connected", bit(running == total))
    .with_meta(
        "tone",
        if running > 0 && running < total {
            "warning"
        } else {
            ""
        },
    );

    let with = |it: ModuleItem| it.with_meta("project", p.name.clone());
    let mut header = vec![back_item(back), hero_card];
    header.push(with(chip_item(
        "__k:toggle",
        's',
        if running > 0 { "Stop" } else { "Start" },
        if running > 0 {
            "docker compose stop"
        } else {
            "docker compose up"
        },
        if running > 0 { ICON_STOP } else { ICON_START },
        running > 0,
    )));
    if running > 0 {
        header.push(with(chip_item(
            "__k:restart",
            'R',
            "Restart",
            "docker compose restart",
            ICON_REFRESH,
            false,
        )));
    }
    header.push(with(chip_item(
        "__k:logs",
        'o',
        "Logs",
        "All services, live",
        ICON_LOGS,
        false,
    )));
    header.push(
        with(chip_item(
            "__k:remove",
            'x',
            "Down",
            "Asks first",
            ICON_TRASH,
            false,
        ))
        .with_meta("tone", "danger"),
    );
    (header, items)
}

/// `2026-12-08T17:09:42.123456789Z rest` → (`17:09:42`, `rest`) in local time.
fn split_timestamp(line: &str) -> (Option<String>, &str) {
    let (first, rest) = line.split_once(' ').unwrap_or((line, ""));
    match chrono::DateTime::parse_from_rfc3339(first) {
        Ok(ts) => (
            Some(
                ts.with_timezone(&chrono::Local)
                    .format("%H:%M:%S")
                    .to_string(),
            ),
            rest,
        ),
        Err(_) => (None, line),
    }
}

fn log_page(stream: Option<&LogStream>, target: &LogTarget, paused: bool, back: &str) -> Page {
    let (kind, label) = match target {
        LogTarget::Container { name, .. } => ("Container", name.clone()),
        LogTarget::Project(p) => ("Compose project", p.clone()),
    };
    let Some(stream) = stream else {
        let header = vec![
            back_item(back),
            hero(
                label,
                "Not following · press r to start following again",
                ICON_LOGS,
                "Logs",
                ("Stopped", BadgeStyle::Normal),
                &[
                    ("Target", kind),
                    ("Lines", "0"),
                    ("Mode", "Not following"),
                    ("Window", &format!("last {LOG_ROWS}")),
                ],
            )
            .with_meta("on", "0"),
            chip_item(
                "__k:refollow",
                'r',
                "Follow",
                "Start again",
                ICON_REFRESH,
                false,
            ),
        ];
        return (header, Vec::new());
    };
    let lines = stream.snapshot();
    let total_lines = lines.len();
    let mut items: Vec<ModuleItem> = Vec::new();
    let skip = lines.len().saturating_sub(LOG_ROWS);
    for (n, raw) in lines.into_iter().skip(skip) {
        // Compose prefixes each line with `service-1  | `
        let (service, body) = match target {
            LogTarget::Project(_) => match raw.split_once(" | ") {
                Some((svc, rest)) => (Some(svc.trim().to_string()), rest.to_string()),
                None => (None, raw.clone()),
            },
            LogTarget::Container { .. } => (None, raw.clone()),
        };
        let (time, text) = split_timestamp(&body);
        let mut shown = String::new();
        if let Some(t) = &time {
            shown.push_str(t);
            shown.push_str("  ");
        }
        if let Some(s) = &service {
            shown.push_str(s);
            shown.push_str("  ");
        }
        shown.push_str(text);
        items.push(
            ModuleItem::new(format!("log:{n}"), shown)
                .with_search(body.clone())
                .with_meta("style", "log")
                .with_meta("copy", text.to_string()),
        );
    }
    let ended = stream.has_ended();
    if ended {
        items.push(info(
            "__ended",
            "The log stream ended",
            "The container stopped or was removed · press r to follow again",
        ));
    } else if items.is_empty() {
        items.push(info(
            "__waiting",
            "Waiting for output…",
            "New lines appear here as they are written",
        ));
    }

    let (mode, badge_style) = if ended {
        ("Ended", BadgeStyle::Normal)
    } else if paused {
        ("Paused", BadgeStyle::Warning)
    } else {
        ("Following", BadgeStyle::Active)
    };
    let shown = total_lines.min(LOG_ROWS);
    let hero_card = hero(
        label,
        if paused {
            "Paused · new lines are kept, t resumes"
        } else {
            "Live output · Enter copies a line · / filters"
        },
        ICON_LOGS,
        if ended {
            "Logs · Ended"
        } else {
            "Logs · Live"
        },
        (mode, badge_style),
        &[
            ("Target", kind),
            ("Lines", &total_lines.to_string()),
            ("Mode", mode),
            ("Window", &format!("last {shown}")),
        ],
    )
    .with_meta("on", bit(!ended))
    .with_meta("scanning", bit(!ended && !paused))
    .with_meta("tone", if paused { "warning" } else { "" });

    let header = vec![
        back_item(back),
        hero_card,
        chip_item(
            "__k:pause",
            't',
            if paused { "Resume" } else { "Pause" },
            if paused {
                "Follow new lines"
            } else {
                "Freeze the list"
            },
            if paused { ICON_START } else { "󰏤" },
            paused,
        ),
        chip_item(
            "__k:terminal",
            'o',
            "Terminal",
            "Open in your terminal",
            "󰆍",
            false,
        ),
        chip_item(
            "__k:refollow",
            'r',
            "Re-follow",
            "Restart the stream",
            ICON_REFRESH,
            false,
        ),
    ];
    (header, items)
}

fn images_page(back: &str) -> Page {
    let list = match docker::list_images() {
        Ok(l) => l,
        Err(e) => return panel_page(Some(back), ICON_IMAGE, "Could not list images", &e, true),
    };
    let mut items = vec![action(
        "__pull",
        "Pull an image…",
        "docker pull, e.g. postgres:17",
        "󰇚",
        "Images",
    )
    .with_meta("keys", format_keys(&[("↵", "pull"), ("p", "pull")]))
    .with_search("pull download image")];

    let in_use = list.iter().filter(|i| i.containers > 0).count();
    let dangling = list.iter().filter(|i| i.is_dangling()).count();
    let unused = list.len() - in_use;

    for img in list {
        let reference = img.reference();
        let mut sub = vec![img.size.clone(), img.created.clone()];
        if img.containers > 0 {
            sub.push(format!(
                "{} container{}",
                img.containers,
                if img.containers == 1 { "" } else { "s" }
            ));
        }
        let mut it = ModuleItem::new(format!("img:{}", img.id), reference.clone())
            .with_subtitle(sub.join(" · "))
            .with_icon(ICON_IMAGE)
            .with_section(if img.is_dangling() {
                "Dangling"
            } else {
                "Images"
            })
            .with_search(format!("{reference} {}", img.id))
            .with_meta(
                "keys",
                format_keys(&[("↵", "run"), ("l", "pull again"), ("d", "remove")]),
            )
            .with_meta(
                "ref",
                if img.is_dangling() {
                    img.id.clone()
                } else {
                    reference
                },
            );
        if img.containers > 0 {
            it = it.with_badge("In use", BadgeStyle::Active);
        }
        items.push(it);
    }

    let (use_badge, use_style) = if in_use > 0 {
        (format!("{in_use} in use"), BadgeStyle::Active)
    } else {
        ("None in use".to_string(), BadgeStyle::Normal)
    };
    let header = vec![
        back_item(back),
        hero(
            "Images",
            "Enter runs an image · l pulls it again · d removes it",
            ICON_IMAGE,
            "Docker · Images",
            (&use_badge, use_style),
            &[
                ("Images", &(in_use + unused).to_string()),
                ("In use", &in_use.to_string()),
                ("Unused", &unused.to_string()),
                ("Dangling", &dangling.to_string()),
            ],
        ),
        refresh_chip(),
        chip_item("__k:pull", 'p', "Pull image", "docker pull", "󰇚", false),
    ];
    (header, items)
}

fn volumes_page(back: &str) -> Page {
    let list = match docker::list_volumes() {
        Ok(l) => l,
        Err(e) => return panel_page(Some(back), ICON_VOLUME, "Could not list volumes", &e, true),
    };
    if list.is_empty() {
        return panel_page(
            Some(back),
            ICON_VOLUME,
            "No volumes",
            "Volumes appear here once a container stores data in one",
            true,
        );
    }
    let compose = list.iter().filter(|v| v.compose_project.is_some()).count();
    let drivers = list
        .iter()
        .map(|v| v.driver.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let header = vec![
        back_item(back),
        hero(
            "Volumes",
            "Enter copies the name · d deletes (asks first)",
            ICON_VOLUME,
            "Docker · Volumes",
            ("Persistent", BadgeStyle::Normal),
            &[
                ("Volumes", &list.len().to_string()),
                ("Compose", &compose.to_string()),
                ("Standalone", &(list.len() - compose).to_string()),
                ("Drivers", &drivers.to_string()),
            ],
        ),
        refresh_chip(),
    ];
    let items = list
        .into_iter()
        .map(|v| {
            let section = match &v.compose_project {
                Some(p) => format!("Compose · {p}"),
                None => "Volumes".to_string(),
            };
            ModuleItem::new(format!("vol:{}", v.name), v.name.clone())
                .with_subtitle(format!("{} driver", v.driver))
                .with_icon(ICON_VOLUME)
                .with_section(section)
                .with_meta("keys", format_keys(&[("↵", "copy name"), ("d", "remove")]))
                .with_meta("name", v.name.clone())
                .with_meta("copy", v.name)
        })
        .collect();
    (header, items)
}

fn networks_page(back: &str) -> Page {
    let list = match docker::list_networks() {
        Ok(l) => l,
        Err(e) => {
            return panel_page(
                Some(back),
                ICON_NETWORK,
                "Could not list networks",
                &e,
                true,
            )
        }
    };
    let builtin = list.iter().filter(|n| n.is_builtin()).count();
    let drivers = list
        .iter()
        .map(|n| n.driver.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let header = vec![
        back_item(back),
        hero(
            "Networks",
            "Enter copies the name · d removes (asks first)",
            ICON_NETWORK,
            "Docker · Networks",
            ("Bridge & overlay", BadgeStyle::Normal),
            &[
                ("Networks", &list.len().to_string()),
                ("Custom", &(list.len() - builtin).to_string()),
                ("Built in", &builtin.to_string()),
                ("Drivers", &drivers.to_string()),
            ],
        ),
        refresh_chip(),
    ];
    let items = list
        .into_iter()
        .map(|n| {
            let mut it = ModuleItem::new(format!("net:{}", n.id), n.name.clone())
                .with_subtitle(format!("{} · {} · {}", n.driver, n.scope, n.id))
                .with_icon(ICON_NETWORK)
                .with_section(if n.is_builtin() {
                    "Built in"
                } else {
                    "Networks"
                })
                .with_meta(
                    "keys",
                    if n.is_builtin() {
                        format_keys(&[("↵", "copy name")])
                    } else {
                        format_keys(&[("↵", "copy name"), ("d", "remove")])
                    },
                )
                .with_meta("name", n.name.clone())
                .with_meta("copy", n.name.clone());
            if n.is_builtin() {
                it = it.with_meta("builtin", "1");
            }
            it
        })
        .collect();
    (header, items)
}

fn cleanup_page(back: &str) -> Page {
    let mut items: Vec<ModuleItem> = PruneKind::ALL
        .into_iter()
        .map(|k| {
            let mut it = ModuleItem::new(format!("prune:{}", k.id()), k.title())
                .with_subtitle(k.description())
                .with_icon(k.icon())
                .with_section("Prune")
                .with_meta("keys", format_keys(&[("↵", "prune")]))
                .with_search(format!("prune {} {}", k.title(), k.description()));
            if k.is_destructive() {
                it = it.with_badge("Deletes data", BadgeStyle::Warning);
            }
            it
        })
        .collect();
    let usage = docker::disk_usage();
    for (kind, size, reclaimable) in &usage {
        items.push(
            ModuleItem::new(format!("df:{kind}"), kind.clone())
                .with_subtitle(format!("{size} in total · {reclaimable} reclaimable"))
                .with_icon(ICON_VOLUME)
                .with_section("Disk usage"),
        );
    }
    let mut facts: Vec<(&str, &str)> = usage
        .iter()
        .take(4)
        .map(|(kind, _, reclaimable)| (kind.as_str(), reclaimable.as_str()))
        .collect();
    if facts.is_empty() {
        facts.push(("Disk usage", "Unavailable"));
    }
    let header = vec![
        back_item(back),
        hero(
            "Clean up",
            "Reclaimable space per kind · Enter prunes (asks first)",
            ICON_CLEAN,
            "Docker · Disk usage",
            ("Reclaimable", BadgeStyle::Accent),
            &facts,
        ),
        refresh_chip(),
    ];
    (header, items)
}

// ── Module ─────────────────────────────────────────────────────────────────────────────────

impl CommandModule for DockerModule {
    fn id(&self) -> &str {
        "containers"
    }

    fn name(&self) -> &str {
        "Containers"
    }

    fn description(&self) -> &str {
        "Docker containers, compose projects, logs, images & cleanup"
    }

    fn icon(&self) -> &str {
        "󰡨"
    }

    fn key(&self) -> char {
        'c'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["docker", "container", "ctr", "compose"]
    }

    fn on_open(&self) {
        self.stop_logs();
        if let Ok(mut s) = self.stack.lock() {
            *s = vec![View::Overview];
        }
    }

    fn on_hidden(&self) {
        self.stop_logs();
        // Coming back shows the list again rather than a dead log view.
        if let Ok(mut s) = self.stack.lock() {
            if matches!(s.last(), Some(View::Logs(_))) {
                s.pop();
            }
        }
    }

    fn go_back(&self) -> bool {
        let Ok(mut s) = self.stack.lock() else {
            return false;
        };
        if s.len() <= 1 {
            return false;
        }
        if matches!(s.pop(), Some(View::Logs(_))) {
            drop(s);
            self.stop_logs();
        }
        true
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        let s = self.stack.lock().ok()?;
        let parts: Vec<String> = s.iter().skip(1).map(View::crumb).collect();
        (!parts.is_empty()).then(|| parts.join(" › "))
    }

    fn live_generation(&self) -> Option<u64> {
        let jobs = self.jobs.generation.load(Ordering::SeqCst);
        let logs = if self.paused.load(Ordering::SeqCst) {
            0
        } else {
            self.logs
                .lock()
                .ok()
                .and_then(|l| l.as_ref().map(LogStream::generation))
                .unwrap_or(0)
        };
        Some(jobs.wrapping_mul(1 << 32).wrapping_add(logs))
    }

    fn take_notice(&self) -> Option<(String, bool)> {
        let mut n = self.jobs.notices.lock().ok()?;
        if n.is_empty() {
            None
        } else {
            Some(n.remove(0))
        }
    }

    fn follows_tail(&self) -> bool {
        matches!(self.view(), View::Logs(_))
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.view() {
            View::Overview => vec![
                ("j/k", "move"),
                ("Enter", "open"),
                ("n", "new"),
                ("x", "clean up"),
                ("/", "filter"),
                ("r", "refresh"),
                ("Esc", "back"),
            ],
            View::Containers | View::Projects | View::Project(_) => vec![
                ("Enter", "actions"),
                ("t", "start/stop"),
                ("l", "logs"),
                ("h", "restart"),
                ("d", "remove"),
                ("r", "refresh"),
            ],
            View::Container { .. } => vec![
                ("Enter", "run / copy"),
                ("s/t", "start/stop"),
                ("R", "restart"),
                ("o/l", "logs"),
                ("x", "remove"),
                ("Esc", "back"),
            ],
            View::Logs(_) => vec![
                ("G", "follow"),
                ("t", "pause"),
                ("/", "filter"),
                ("Enter", "copy line"),
                ("o/l", "in terminal"),
                ("Esc", "back"),
            ],
            View::Images => vec![
                ("Enter", "run"),
                ("l", "pull again"),
                ("d", "remove"),
                ("r", "refresh"),
                ("Esc", "back"),
            ],
            View::Volumes | View::Networks => vec![
                ("Enter", "copy name"),
                ("d", "remove"),
                ("r", "refresh"),
                ("Esc", "back"),
            ],
            View::Cleanup => vec![("Enter", "prune"), ("r", "refresh"), ("Esc", "back")],
        }
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let back = self.parent_title();
        let (header, items) = match self.view() {
            View::Overview => overview_page(),
            View::Containers => containers_page(&back),
            View::Projects => projects_page(&back),
            View::Container { id, .. } => container_menu(&id, &back),
            View::Project(name) => project_menu(&name, &back),
            View::Logs(target) => {
                let guard = self.logs.lock().ok();
                let paused = self.paused.load(Ordering::SeqCst);
                log_page(
                    guard.as_ref().and_then(|g| g.as_ref()),
                    &target,
                    paused,
                    &back,
                )
            }
            View::Images => images_page(&back),
            View::Volumes => volumes_page(&back),
            View::Networks => networks_page(&back),
            View::Cleanup => cleanup_page(&back),
        };
        *self.header.lock().unwrap_or_else(|e| e.into_inner()) = header;
        items
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header.lock().map(|h| h.clone()).unwrap_or_default()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let view = self.view();

        if action == ItemAction::Refresh {
            if let View::Logs(target) = &view {
                self.start_logs(target);
                return ModuleOutcome::Refresh(Some("Following logs again".to_string()));
            }
            return ModuleOutcome::Refresh(Some("Refreshed".to_string()));
        }

        // Header chips (single-key shortcuts above the list) arrive as `Select` on a `__k:` item.
        if let Some(kind) = item
            .filter(|_| action == ItemAction::Select)
            .and_then(|i| i.id.strip_prefix("__k:").map(|k| (i, k)))
        {
            return self.chip(kind.1, kind.0, ctx);
        }

        // Log view: t pauses, Enter copies, l opens a terminal.
        if let View::Logs(target) = &view {
            return match action {
                ItemAction::Toggle => {
                    let was = self.paused.fetch_xor(true, Ordering::SeqCst);
                    ModuleOutcome::Refresh(Some(
                        if was {
                            "Following again"
                        } else {
                            "Paused · new lines are kept, t resumes"
                        }
                        .to_string(),
                    ))
                }
                ItemAction::Select => match item.and_then(|i| i.meta.get("copy")) {
                    Some(text) => ModuleOutcome::CopyToClipboard {
                        text: text.clone(),
                        message: "Copied the log line".to_string(),
                    },
                    None => ModuleOutcome::Stay(None),
                },
                ItemAction::Increment => {
                    let cmd = match target {
                        LogTarget::Container { id, .. } => docker::logs_shell_cmd(id),
                        LogTarget::Project(p) => match docker::find_project(p) {
                            Some(p) => {
                                docker::compose_shell_cmd(&p, &["logs", "-f", "--tail", "500"])
                            }
                            None => return ModuleOutcome::Error(format!("{p} has no containers")),
                        },
                    };
                    let label = target.label();
                    self.terminal(
                        ctx,
                        &format!("logs · {label}"),
                        cmd,
                        format!("Opened logs of {label}"),
                    )
                }
                _ => ModuleOutcome::Stay(None),
            };
        }

        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        let id = item.id.as_str();
        let meta = |k: &str| item.meta.get(k).cloned().unwrap_or_default();

        // Rows that look the same everywhere: containers and projects.
        if id.starts_with("ctr:") {
            return match action {
                ItemAction::Select => {
                    self.push(View::Container {
                        id: meta("id"),
                        name: meta("name"),
                    });
                    ModuleOutcome::Refresh(None)
                }
                ItemAction::Toggle => self.toggle_container(item),
                ItemAction::Increment => self.open_logs(item),
                ItemAction::Decrement => self.container_job("restart", meta("id"), meta("name")),
                ItemAction::Delete => self.confirm_remove(item),
                _ => ModuleOutcome::Stay(None),
            };
        }
        if id.starts_with("proj:") {
            let name = meta("project");
            return match action {
                ItemAction::Select => {
                    self.push(View::Project(name));
                    ModuleOutcome::Refresh(None)
                }
                ItemAction::Toggle => self.toggle_project(&name),
                ItemAction::Increment => self.open_logs(item),
                ItemAction::Decrement => self.project_job(name, &["restart"]),
                ItemAction::Delete => self.confirm_remove(item),
                _ => ModuleOutcome::Stay(None),
            };
        }

        match view {
            View::Overview => match (action, id) {
                (ItemAction::Select, "__new") => ModuleOutcome::Prompt {
                    prompt: "docker run -d".to_string(),
                    secret: false,
                    context_id: "run".to_string(),
                },
                (ItemAction::Select, "__containers") => {
                    self.push(View::Containers);
                    ModuleOutcome::Refresh(None)
                }
                (ItemAction::Select, "__projects") => {
                    self.push(View::Projects);
                    ModuleOutcome::Refresh(None)
                }
                (ItemAction::Select, "__images") => {
                    self.push(View::Images);
                    ModuleOutcome::Refresh(None)
                }
                (ItemAction::Select, "__volumes") => {
                    self.push(View::Volumes);
                    ModuleOutcome::Refresh(None)
                }
                (ItemAction::Select, "__networks") => {
                    self.push(View::Networks);
                    ModuleOutcome::Refresh(None)
                }
                (ItemAction::Select, "__cleanup") => {
                    self.push(View::Cleanup);
                    ModuleOutcome::Refresh(None)
                }
                _ => ModuleOutcome::Stay(None),
            },

            View::Container { id: cid, name } => {
                if let Some(text) = item.meta.get("copy") {
                    return if action == ItemAction::Select {
                        ModuleOutcome::CopyToClipboard {
                            text: if item.id == "detail:ID" { cid } else { text.clone() },
                            message: format!("Copied {}", item.subtitle.to_lowercase()),
                        }
                    } else {
                        ModuleOutcome::Stay(None)
                    };
                }
                // Shortcuts work from any row of the menu, like on the list.
                match action {
                    ItemAction::Toggle => return self.toggle_container(item),
                    ItemAction::Increment => return self.open_logs(item),
                    ItemAction::Delete => return self.confirm_remove(&ModuleItem {
                        id: format!("ctr:{cid}"),
                        ..item.clone()
                    }),
                    ItemAction::Select => {}
                    _ => return ModuleOutcome::Stay(None),
                }
                match id {
                    "__start" => self.container_job("start", cid, name),
                    "__stop" => self.container_job("stop", cid, name),
                    "__restart" => self.container_job("restart", cid, name),
                    "__pause" => self.container_job("pause", cid, name),
                    "__unpause" => self.container_job("unpause", cid, name),
                    "__logs" => self.open_logs(item),
                    "__logs_term" => self.terminal(
                        ctx,
                        &format!("logs · {name}"),
                        docker::logs_shell_cmd(&cid),
                        format!("Opened logs of {name}"),
                    ),
                    "__shell" => self.terminal(
                        ctx,
                        &name,
                        docker::exec_shell_cmd(&cid),
                        format!("Opened a shell in {name}"),
                    ),
                    "__inspect" => self.terminal(
                        ctx,
                        &format!("inspect · {name}"),
                        format!(
                            "docker inspect {} | ${{PAGER:-less}}",
                            docker::shell_quote(&cid)
                        ),
                        format!("Inspecting {name}"),
                    ),
                    "__remove" => self.confirm_remove(&ModuleItem {
                        id: format!("ctr:{cid}"),
                        ..item.clone()
                    }),
                    _ => ModuleOutcome::Stay(None),
                }
            }

            View::Project(name) => {
                if let Some(text) = item.meta.get("copy") {
                    return match action {
                        ItemAction::Select => ModuleOutcome::CopyToClipboard {
                            text: text.clone(),
                            message: "Copied the path".to_string(),
                        },
                        _ => ModuleOutcome::Stay(None),
                    };
                }
                let proj_item = ModuleItem::new(format!("proj:{name}"), name.clone())
                    .with_meta("project", name.clone());
                match action {
                    ItemAction::Toggle => return self.toggle_project(&name),
                    ItemAction::Increment => return self.open_logs(&proj_item),
                    ItemAction::Delete => return self.confirm_remove(&proj_item),
                    ItemAction::Select => {}
                    _ => return ModuleOutcome::Stay(None),
                }
                match id {
                    "__up" => self.toggle_project(&name),
                    "__stop" => self.project_job(name, &["stop"]),
                    "__restart" => self.project_job(name, &["restart"]),
                    "__pull" => self.project_job(name, &["up", "-d", "--pull", "always"]),
                    "__logs" => self.open_logs(&proj_item),
                    "__logs_term" => match docker::find_project(&name) {
                        Some(p) => self.terminal(
                            ctx,
                            &format!("logs · {name}"),
                            docker::compose_shell_cmd(&p, &["logs", "-f", "--tail", "500"]),
                            format!("Opened logs of {name}"),
                        ),
                        None => ModuleOutcome::Error(format!("{name} has no containers")),
                    },
                    "__down" => self.confirm_remove(&proj_item),
                    "__down_v" => ModuleOutcome::Confirm {
                        prompt: format!(
                            "Take down {name} and DELETE its volumes? Their data is lost"
                        ),
                        action_id: format!("downv:{name}"),
                    },
                    _ => ModuleOutcome::Stay(None),
                }
            }

            View::Images => match (action, id) {
                (ItemAction::Select, "__pull") => ModuleOutcome::Prompt {
                    prompt: "docker pull".to_string(),
                    secret: false,
                    context_id: "pull".to_string(),
                },
                (ItemAction::Select, _) if id.starts_with("img:") => ModuleOutcome::Prompt {
                    prompt: format!(
                        "Run {} with options (e.g. --name web -p 8080:80, add -- cmd), Enter for none:",
                        item.title
                    ),
                    secret: false,
                    context_id: format!("run-image:{}", meta("ref")),
                },
                (ItemAction::Increment, _) if id.starts_with("img:") && !item.title.starts_with("sha256:") => {
                    let reference = meta("ref");
                    self.job(format!("Pulling {reference}…"), move || {
                        docker::pull_image(&reference).map(|_| format!("Pulled {reference}"))
                    })
                }
                (ItemAction::Delete, _) if id.starts_with("img:") => self.confirm_remove(item),
                _ => ModuleOutcome::Stay(None),
            },

            View::Volumes | View::Networks => match action {
                ItemAction::Select => match item.meta.get("copy") {
                    Some(t) => ModuleOutcome::CopyToClipboard {
                        text: t.clone(),
                        message: format!("Copied {t}"),
                    },
                    None => ModuleOutcome::Stay(None),
                },
                ItemAction::Delete if item.meta.contains_key("builtin") => ModuleOutcome::Error(
                    format!("{} is built in and cannot be removed", item.title),
                ),
                ItemAction::Delete => self.confirm_remove(item),
                _ => ModuleOutcome::Stay(None),
            },

            View::Cleanup => match (action, id.strip_prefix("prune:").and_then(PruneKind::from_id)) {
                (ItemAction::Select | ItemAction::Delete, Some(kind)) => ModuleOutcome::Confirm {
                    prompt: format!("Prune {}? {}", kind.title().to_lowercase(), kind.description()),
                    action_id: format!("prune:{}", kind.id()),
                },
                _ => ModuleOutcome::Stay(None),
            },

            View::Logs(_) | View::Containers | View::Projects => ModuleOutcome::Stay(None),
        }
    }

    fn run_command(&self, args: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let mut words = args.split_whitespace();
        let tool = words.next().unwrap_or_default();
        let verb = words.next().unwrap_or_default().to_lowercase();
        let rest = words.collect::<Vec<_>>().join(" ");

        if tool == "compose" {
            let Some(_) = COMPOSE_ACTIONS.iter().find(|(v, _)| *v == verb) else {
                return ModuleOutcome::Error(usage("compose", COMPOSE_ACTIONS));
            };
            let p = match docker::resolve_project(&rest) {
                Ok(p) => p,
                Err(e) => return ModuleOutcome::Error(e),
            };
            let name = p.name.clone();
            let item = ModuleItem::new(format!("proj:{name}"), name.clone())
                .with_meta("project", name.clone());
            return match verb.as_str() {
                "up" => {
                    if docker::has_compose_files(&p) {
                        self.project_job(name, &["up", "-d"])
                    } else {
                        self.project_job(name, &["start"])
                    }
                }
                "start" => self.project_job(name, &["start"]),
                "stop" => self.project_job(name, &["stop"]),
                "restart" => self.project_job(name, &["restart"]),
                "pull" => self.project_job(name, &["up", "-d", "--pull", "always"]),
                "logs" => self.open_logs(&item),
                "down" => self.confirm_remove(&item),
                _ => ModuleOutcome::Confirm {
                    prompt: format!("Take down {name} and DELETE its volumes? Their data is lost"),
                    action_id: format!("downv:{name}"),
                },
            };
        }

        // `:docker …`
        match verb.as_str() {
            "run" => {
                return match docker::split_args(&rest) {
                    Ok(a) if !a.is_empty() => self.job(
                        "Creating the container (pulling if needed)…".to_string(),
                        move || {
                            docker::run_container(&a).map(|id| format!("Started container {id}"))
                        },
                    ),
                    Ok(_) => ModuleOutcome::Error("Usage: :docker run <options> <image>".into()),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            "pull" if !rest.is_empty() => {
                return self.job(format!("Pulling {rest}…"), move || {
                    docker::pull_image(&rest).map(|_| format!("Pulled {rest}"))
                })
            }
            "prune" => {
                return match PruneKind::from_id(if rest.is_empty() { "system" } else { &rest }) {
                    Some(kind) => ModuleOutcome::Confirm {
                        prompt: format!(
                            "Prune {}? {}",
                            kind.title().to_lowercase(),
                            kind.description()
                        ),
                        action_id: format!("prune:{}", kind.id()),
                    },
                    None => ModuleOutcome::Error(format!(
                        "Prune what? {}",
                        PruneKind::ALL.map(PruneKind::id).join(" | ")
                    )),
                }
            }
            _ => {}
        }
        if !DOCKER_ACTIONS.iter().any(|(v, _)| *v == verb) {
            return ModuleOutcome::Error(usage("docker", DOCKER_ACTIONS));
        }
        let c = match docker::resolve_container(&rest) {
            Ok(c) => c,
            Err(e) => return ModuleOutcome::Error(e),
        };
        let item = container_item(&c, "", false);
        let (id, name) = (c.id.clone(), c.name.clone());
        match verb.as_str() {
            "toggle" => self.toggle_container(&item),
            "start" | "stop" | "restart" | "pause" | "unpause" | "kill" => {
                let verb: &'static str = DOCKER_ACTIONS
                    .iter()
                    .find(|(v, _)| *v == verb)
                    .map(|(v, _)| *v)
                    .unwrap_or("start");
                self.container_job(verb, id, name)
            }
            "rm" => self.confirm_remove(&item),
            "logs" => self.open_logs(&item),
            "shell" if c.is_running() => self.terminal(
                ctx,
                &name,
                docker::exec_shell_cmd(&id),
                format!("Opened a shell in {name}"),
            ),
            "shell" => ModuleOutcome::Error(format!("{name} is not running")),
            _ => self.terminal(
                ctx,
                &format!("inspect · {name}"),
                format!(
                    "docker inspect {} | ${{PAGER:-less}}",
                    docker::shell_quote(&id)
                ),
                format!("Inspecting {name}"),
            ),
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let input = input.trim();
        match context_id {
            "pull" => {
                if input.is_empty() {
                    return ModuleOutcome::Stay(Some("Cancelled".to_string()));
                }
                let reference = input.to_string();
                self.job(format!("Pulling {reference}…"), move || {
                    docker::pull_image(&reference).map(|_| format!("Pulled {reference}"))
                })
            }
            "run" => {
                if input.is_empty() {
                    return ModuleOutcome::Stay(Some("Cancelled".to_string()));
                }
                match docker::split_args(input) {
                    Ok(args) => self.job(
                        "Creating the container (pulling if needed)…".to_string(),
                        move || {
                            docker::run_container(&args).map(|id| format!("Started container {id}"))
                        },
                    ),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            ctx_id => {
                let Some(reference) = ctx_id.strip_prefix("run-image:") else {
                    return ModuleOutcome::Stay(None);
                };
                let (opts, cmd) = match input.split_once(" -- ") {
                    Some((o, c)) => (o, c),
                    None => match input.strip_prefix("-- ") {
                        Some(c) => ("", c),
                        None => (input, ""),
                    },
                };
                let parsed = docker::split_args(opts).and_then(|mut args| {
                    args.push(reference.to_string());
                    args.extend(docker::split_args(cmd)?);
                    Ok(args)
                });
                match parsed {
                    Ok(args) => {
                        let reference = reference.to_string();
                        self.job(
                            format!("Starting a container from {reference}…"),
                            move || {
                                docker::run_container(&args)
                                    .map(|id| format!("Started {id} from {reference}"))
                            },
                        )
                    }
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
        }
    }

    fn confirm(&self, action_id: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let Some((kind, arg)) = action_id.split_once(':') else {
            return ModuleOutcome::Stay(None);
        };
        let arg = arg.to_string();
        // Leaving the menu of a container / project that is about to disappear.
        let leave_menu = |this: &Self| {
            if let Ok(mut s) = this.stack.lock() {
                let subject_gone = match s.last() {
                    Some(View::Container { id, .. }) => kind == "rm" && *id == arg,
                    Some(View::Project(p)) => kind.starts_with("down") && *p == arg,
                    _ => false,
                };
                if subject_gone && s.len() > 1 {
                    s.pop();
                }
            }
        };
        match kind {
            "rm" => {
                leave_menu(self);
                let short: String = arg.chars().take(12).collect();
                let out = self.job(format!("Removing {short}…"), move || {
                    docker::remove_container(&arg, true)
                        .map(|_| format!("Removed container {short}"))
                });
                refresh_with(out)
            }
            "down" | "downv" => {
                let Some(project) = docker::find_project(&arg) else {
                    return ModuleOutcome::Error(format!("{arg} has no containers"));
                };
                leave_menu(self);
                let volumes = kind == "downv";
                let out = self.job(format!("Taking down {arg}…"), move || {
                    let args: &[&str] = if volumes {
                        &["down", "--volumes", "--remove-orphans"]
                    } else {
                        &["down", "--remove-orphans"]
                    };
                    docker::compose(&project, args).map(|_| format!("Took down {arg}"))
                });
                refresh_with(out)
            }
            "rmi" => self.job(format!("Removing {arg}…"), move || {
                docker::remove_image(&arg, false).map(|_| format!("Removed image {arg}"))
            }),
            "rmv" => self.job(format!("Deleting volume {arg}…"), move || {
                docker::remove_volume(&arg).map(|_| format!("Deleted volume {arg}"))
            }),
            "rmn" => self.job(format!("Removing network {arg}…"), move || {
                docker::remove_network(&arg).map(|_| format!("Removed network {arg}"))
            }),
            "prune" => match PruneKind::from_id(&arg) {
                Some(k) => self.job(
                    format!("Pruning {}…", k.title().to_lowercase()),
                    move || docker::prune(k),
                ),
                None => ModuleOutcome::Stay(None),
            },
            _ => ModuleOutcome::Stay(None),
        }
    }
}

/// `:docker <action> <container>` actions (also used for completion).
pub const DOCKER_ACTIONS: &[(&str, &str)] = &[
    ("start", "Start a container"),
    ("stop", "Stop a container"),
    ("restart", "Restart a container"),
    ("toggle", "Start a stopped container, stop a running one"),
    ("pause", "Freeze a container"),
    ("unpause", "Resume a paused container"),
    ("kill", "Kill a container right away"),
    ("logs", "Follow a container's logs"),
    ("shell", "Open a shell in a container (terminal)"),
    ("inspect", "docker inspect in a terminal"),
    ("rm", "Remove a container (asks first)"),
];

/// `:docker` actions that take something other than a container name.
pub const DOCKER_OTHER: &[(&str, &str)] = &[
    ("run", "docker run -d <options> <image>"),
    ("pull", "Pull an image"),
    ("prune", "Prune unused data (asks first)"),
];

/// `:compose <action> <project>` actions.
pub const COMPOSE_ACTIONS: &[(&str, &str)] = &[
    ("up", "Start a project (up -d)"),
    ("start", "Start a project's existing containers"),
    ("stop", "Stop a project"),
    ("restart", "Restart a project"),
    ("pull", "Pull and recreate a project"),
    ("logs", "Follow a project's logs"),
    ("down", "Remove a project's containers (asks first)"),
    ("down-v", "Down and delete its volumes (asks first)"),
];

fn usage(tool: &str, actions: &[(&str, &str)]) -> String {
    let mut verbs: Vec<&str> = actions.iter().map(|(v, _)| *v).collect();
    if tool == "docker" {
        verbs.extend(DOCKER_OTHER.iter().map(|(v, _)| *v));
    }
    format!("Usage: :{tool} <{}> <name>", verbs.join(" | "))
}

/// A job started from a menu we just left: reload so the list shows again.
fn refresh_with(out: ModuleOutcome) -> ModuleOutcome {
    match out {
        ModuleOutcome::Stay(msg) => ModuleOutcome::Refresh(msg),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_shortened() {
        assert_eq!(
            short_ports("0.0.0.0:8080->80/tcp, :::8080->80/tcp, 5432/tcp"),
            "8080→80 5432"
        );
        assert_eq!(short_ports(""), "");
    }

    #[test]
    fn timestamps_are_split() {
        let (t, rest) = split_timestamp("2026-12-08T17:09:42.123456789Z hello world");
        assert!(t.is_some());
        assert_eq!(rest, "hello world");
        let (t, rest) = split_timestamp("no timestamp here");
        assert!(t.is_none());
        assert_eq!(rest, "no timestamp here");
    }

    #[test]
    fn breadcrumb_follows_the_stack() {
        let m = DockerModule::new();
        assert_eq!(m.breadcrumb_suffix(), None);
        if let Ok(mut s) = m.stack.lock() {
            s.push(View::Project("web".into()));
            s.push(View::Container {
                id: "abc".into(),
                name: "web-db-1".into(),
            });
        }
        assert_eq!(m.breadcrumb_suffix().as_deref(), Some("web › web-db-1"));
        assert!(m.go_back());
        assert!(m.go_back());
        assert!(!m.go_back());
    }
}

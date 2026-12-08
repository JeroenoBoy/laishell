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
        }
    }

    fn view(&self) -> View {
        self.stack
            .lock()
            .ok()
            .and_then(|s| s.last().cloned())
            .unwrap_or(View::Overview)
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

fn action(id: &str, title: &str, sub: &str, icon: &str, section: &str) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_section(section)
}

fn detail(key: &str, value: &str, icon: &str) -> ModuleItem {
    ModuleItem::new(format!("detail:{key}"), value)
        .with_subtitle(key)
        .with_icon(icon)
        .with_section("Details")
        .with_search(format!("{key} {value}"))
        .with_meta("copy", value)
}

fn info(id: &str, title: &str, sub: &str) -> ModuleItem {
    ModuleItem::new(id, title).with_subtitle(sub).with_icon("󰋼")
}

fn overview_items() -> Vec<ModuleItem> {
    if let Some(reason) = docker::unavailable_reason() {
        return vec![info(
            "__unavailable",
            "Docker is not available",
            &format!("{reason} · press r to try again"),
        )];
    }
    let containers = match docker::list_containers() {
        Ok(c) => c,
        Err(e) => return vec![info("__unavailable", "Could not list containers", &e)],
    };
    let total = containers.len();
    let running = containers.iter().filter(|c| c.is_running()).count();
    let (projects, _) = docker::group_by_project(containers);
    let projects_up = projects.iter().filter(|p| p.running() > 0).count();
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    // A submenu row: what it holds, with a badge when something is running.
    let page = |id: &str, title: &str, sub: String, icon: &str, up: usize| {
        let it = action(id, title, &sub, icon, "Docker");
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
            "󰆧",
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
            "󰡨",
            projects_up,
        )
        .with_search("compose projects stacks namespaces"),
        page(
            "__images",
            "Images",
            format!(
                "{} · pull, run, remove",
                plural(docker::count(&["image", "ls", "-q"]), "image", "images")
            ),
            "󰋩",
            0,
        ),
        page(
            "__volumes",
            "Volumes",
            plural(docker::count(&["volume", "ls", "-q"]), "volume", "volumes"),
            "󰋊",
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
            "󰛳",
            0,
        ),
    ];

    items.push(
        action(
            "__new",
            "New container…",
            "docker run -d with your options, e.g. --name web -p 8080:80 nginx",
            "󰐕",
            "Actions",
        )
        .with_search("new create run container docker run"),
    );
    items.push(
        action(
            "__cleanup",
            "Clean up",
            "Prune stopped containers, unused images, volumes, networks and build cache",
            "󰃢",
            "Actions",
        )
        .with_search("clean up prune remove unused images containers volumes networks cache"),
    );
    items
}

fn containers_items() -> Vec<ModuleItem> {
    let containers = match docker::list_containers() {
        Ok(c) => c,
        Err(e) => return vec![info("__err", "Could not list containers", &e)],
    };
    if containers.is_empty() {
        return vec![info(
            "__empty",
            "No containers yet",
            "Use New container on the previous page, or run one from Images",
        )];
    }
    // `list_containers` already sorts running ones first
    containers
        .iter()
        .map(|c| {
            let section = if c.is_running() || c.is_paused() {
                "Running"
            } else {
                "Stopped"
            };
            container_item(c, section, false)
        })
        .collect()
}

fn projects_items() -> Vec<ModuleItem> {
    let containers = match docker::list_containers() {
        Ok(c) => c,
        Err(e) => return vec![info("__err", "Could not list containers", &e)],
    };
    let (projects, _) = docker::group_by_project(containers);
    if projects.is_empty() {
        return vec![info(
            "__empty",
            "No compose projects",
            "Projects appear here once docker compose has created their containers",
        )];
    }
    projects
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
        .collect()
}

fn container_menu(id: &str) -> Vec<ModuleItem> {
    let Some(c) = docker::list_containers()
        .ok()
        .and_then(|l| l.into_iter().find(|c| c.id == id))
    else {
        return vec![info(
            "__gone",
            "This container no longer exists",
            "Press Esc to go back",
        )];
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
            "󰓛",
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
            "󰐊",
            a,
        )));
        items.push(with(action(
            "__stop",
            "Stop",
            "Send SIGTERM, then SIGKILL after 10 s",
            "󰓛",
            a,
        )));
    } else {
        items.push(with(action(
            "__start",
            "Start",
            "Start the container",
            "󰐊",
            a,
        )));
    }
    items.push(with(action(
        "__logs",
        "Follow logs",
        "Live output here · Enter on a line copies it",
        "󰦪",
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
        "󰆴",
        a,
    )));

    let (badge, _) = state_badge(&c);
    items.push(detail("Status", &format!("{badge} · {}", c.status), "󰋼"));
    items.push(detail("Image", &c.image, "󰋩"));
    items.push(detail("ID", c.short_id(), "󰻾"));
    items.push(detail("Name", &c.name, "󰆧"));
    if !c.ports.is_empty() {
        items.push(detail("Ports", &c.ports, "󰛳"));
    }
    items.push(detail("Created", &c.created, "󰃰"));
    if let Some(p) = c.compose_project() {
        let svc = c.compose_service().unwrap_or_default();
        items.push(detail("Compose", &format!("{p} › {svc}"), "󰡨"));
    }
    items
}

fn project_menu(name: &str) -> Vec<ModuleItem> {
    let Some(p) = docker::find_project(name) else {
        return vec![info(
            "__gone",
            "This project has no containers any more",
            "Press Esc to go back",
        )];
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
            "󰐊",
            a,
        ));
    }
    if running > 0 {
        items.push(action("__stop", "Stop", "docker compose stop", "󰓛", a));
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
        action("__logs", "Follow logs", "All services, live here", "󰦪", a)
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
        "󰆴",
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
    if !p.config_files.is_empty() {
        for f in &p.config_files {
            items.push(detail("Compose file", &tilde(f), "󰈙"));
        }
    }
    items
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

fn log_items(stream: Option<&LogStream>, target: &LogTarget) -> Vec<ModuleItem> {
    let Some(stream) = stream else {
        return vec![info(
            "__nolog",
            "Not following",
            "Press r to start following again",
        )];
    };
    let lines = stream.snapshot();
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
    if stream.has_ended() {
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
    items
}

fn images_items() -> Vec<ModuleItem> {
    let mut items = vec![action(
        "__pull",
        "Pull an image…",
        "docker pull, e.g. postgres:17",
        "󰇚",
        "Images",
    )
    .with_search("pull download image")];
    match docker::list_images() {
        Ok(list) => {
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
                    .with_icon("󰋩")
                    .with_section(if img.is_dangling() {
                        "Dangling"
                    } else {
                        "Images"
                    })
                    .with_search(format!("{reference} {}", img.id))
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
        }
        Err(e) => items.push(info("__err", "Could not list images", &e)),
    }
    items
}

fn volumes_items() -> Vec<ModuleItem> {
    match docker::list_volumes() {
        Ok(list) if list.is_empty() => vec![info("__empty", "No volumes", "")],
        Ok(list) => list
            .into_iter()
            .map(|v| {
                let section = match &v.compose_project {
                    Some(p) => format!("Compose · {p}"),
                    None => "Volumes".to_string(),
                };
                ModuleItem::new(format!("vol:{}", v.name), v.name.clone())
                    .with_subtitle(format!("{} driver · Enter copies the name", v.driver))
                    .with_icon("󰋊")
                    .with_section(section)
                    .with_meta("name", v.name.clone())
                    .with_meta("copy", v.name)
            })
            .collect(),
        Err(e) => vec![info("__err", "Could not list volumes", &e)],
    }
}

fn networks_items() -> Vec<ModuleItem> {
    match docker::list_networks() {
        Ok(list) => list
            .into_iter()
            .map(|n| {
                let mut it = ModuleItem::new(format!("net:{}", n.id), n.name.clone())
                    .with_subtitle(format!("{} · {} · {}", n.driver, n.scope, n.id))
                    .with_icon("󰛳")
                    .with_section(if n.is_builtin() {
                        "Built in"
                    } else {
                        "Networks"
                    })
                    .with_meta("name", n.name.clone())
                    .with_meta("copy", n.name.clone());
                if n.is_builtin() {
                    it = it.with_meta("builtin", "1");
                }
                it
            })
            .collect(),
        Err(e) => vec![info("__err", "Could not list networks", &e)],
    }
}

fn cleanup_items() -> Vec<ModuleItem> {
    let mut items: Vec<ModuleItem> = PruneKind::ALL
        .into_iter()
        .map(|k| {
            let mut it = ModuleItem::new(format!("prune:{}", k.id()), k.title())
                .with_subtitle(k.description())
                .with_icon(k.icon())
                .with_section("Prune")
                .with_search(format!("prune {} {}", k.title(), k.description()));
            if k.is_destructive() {
                it = it.with_badge("Deletes data", BadgeStyle::Warning);
            }
            it
        })
        .collect();
    for (kind, size, reclaimable) in docker::disk_usage() {
        items.push(
            ModuleItem::new(format!("df:{kind}"), kind.clone())
                .with_subtitle(format!("{size} in total · {reclaimable} reclaimable"))
                .with_icon("󰋊")
                .with_section("Disk usage"),
        );
    }
    items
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
                ("t", "start/stop"),
                ("l", "logs"),
                ("Esc", "back"),
            ],
            View::Logs(_) => vec![
                ("G", "follow"),
                ("t", "pause"),
                ("/", "filter"),
                ("Enter", "copy line"),
                ("l", "in terminal"),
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
        match self.view() {
            View::Overview => overview_items(),
            View::Containers => containers_items(),
            View::Projects => projects_items(),
            View::Container { id, .. } => container_menu(&id),
            View::Project(name) => project_menu(&name),
            View::Logs(target) => {
                let guard = self.logs.lock().ok();
                log_items(guard.as_ref().and_then(|g| g.as_ref()), &target)
            }
            View::Images => images_items(),
            View::Volumes => volumes_items(),
            View::Networks => networks_items(),
            View::Cleanup => cleanup_items(),
        }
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

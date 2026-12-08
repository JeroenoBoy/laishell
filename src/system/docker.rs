//! Docker CLI wrapper used by the Containers module.
//!
//! Everything goes through the `docker` binary (no socket access), so it works with rootless
//! Docker, remote `DOCKER_HOST`s and Docker contexts exactly like the user's terminal does.

use crate::system::run_cmd;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    /// `running`, `exited`, `paused`, `created`, `restarting`, `dead`, `removing`.
    pub state: String,
    /// Human status, e.g. `Up 3 hours (healthy)` / `Exited (0) 2 days ago`.
    pub status: String,
    pub ports: String,
    pub created: String,
    pub labels: HashMap<String, String>,
}

impl Container {
    pub fn is_running(&self) -> bool {
        matches!(self.state.as_str(), "running" | "restarting")
    }

    pub fn is_paused(&self) -> bool {
        self.state == "paused"
    }

    pub fn compose_project(&self) -> Option<&str> {
        self.labels
            .get("com.docker.compose.project")
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }

    pub fn compose_service(&self) -> Option<&str> {
        self.labels
            .get("com.docker.compose.service")
            .map(String::as_str)
    }

    pub fn health(&self) -> Option<&'static str> {
        let s = self.status.to_lowercase();
        if s.contains("(unhealthy)") {
            Some("unhealthy")
        } else if s.contains("(healthy)") {
            Some("healthy")
        } else if s.contains("health: starting") {
            Some("starting")
        } else {
            None
        }
    }

    pub fn short_id(&self) -> &str {
        &self.id[..self.id.len().min(12)]
    }
}

#[derive(Debug, Clone)]
pub struct ComposeProject {
    pub name: String,
    pub working_dir: Option<String>,
    pub config_files: Vec<String>,
    pub containers: Vec<Container>,
}

impl ComposeProject {
    pub fn running(&self) -> usize {
        self.containers.iter().filter(|c| c.is_running()).count()
    }
}

#[derive(Debug, Clone)]
pub struct Image {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
    pub created: String,
    /// How many containers (any state) use this image.
    pub containers: usize,
}

impl Image {
    pub fn reference(&self) -> String {
        if self.repository == "<none>" {
            self.id.clone()
        } else if self.tag == "<none>" {
            self.repository.clone()
        } else {
            format!("{}:{}", self.repository, self.tag)
        }
    }

    pub fn is_dangling(&self) -> bool {
        self.repository == "<none>"
    }
}

#[derive(Debug, Clone)]
pub struct Volume {
    pub name: String,
    pub driver: String,
    pub compose_project: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Network {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
}

impl Network {
    /// Docker's default networks cannot be removed.
    pub fn is_builtin(&self) -> bool {
        matches!(self.name.as_str(), "bridge" | "host" | "none")
    }
}

fn docker(args: &[&str]) -> Result<String, String> {
    run_cmd("docker", args).map_err(|e| e.trim().to_string())
}

/// `None` when Docker works, otherwise a readable reason (not installed, daemon down, no access).
pub fn unavailable_reason() -> Option<String> {
    match Command::new("docker")
        .args(["version", "--format", "{{.Server.Version}}"])
        .stdin(Stdio::null())
        .output()
    {
        Err(_) => Some("The docker command was not found".to_string()),
        Ok(out) if out.status.success() => None,
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).to_lowercase();
            Some(if err.contains("permission denied") {
                "No permission to talk to Docker (add yourself to the docker group)".to_string()
            } else if err.contains("cannot connect") || err.contains("is the docker daemon") {
                "The Docker daemon is not running".to_string()
            } else {
                String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .next()
                    .unwrap_or("Docker is not available")
                    .to_string()
            })
        }
    }
}

fn parse_labels(raw: &str) -> HashMap<String, String> {
    // `a=b,c=d`. Label values may themselves contain commas (compose `config_files`), so a piece
    // without `=` is glued back onto the previous value.
    let mut out: HashMap<String, String> = HashMap::new();
    let mut last: Option<String> = None;
    for piece in raw.split(',') {
        match piece.split_once('=') {
            Some((k, v)) if !k.contains(' ') && !k.contains('/') => {
                out.insert(k.to_string(), v.to_string());
                last = Some(k.to_string());
            }
            _ => {
                if let Some(v) = last.as_ref().and_then(|k| out.get_mut(k)) {
                    v.push(',');
                    v.push_str(piece);
                }
            }
        }
    }
    out
}

fn json_lines(out: &str) -> impl Iterator<Item = Value> + '_ {
    out.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
}

fn s(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub fn list_containers() -> Result<Vec<Container>, String> {
    let out = docker(&["ps", "-a", "--no-trunc", "--format", "{{json .}}"])?;
    let mut list: Vec<Container> = json_lines(&out)
        .map(|v| Container {
            id: s(&v, "ID"),
            name: s(&v, "Names"),
            image: s(&v, "Image"),
            state: s(&v, "State").to_lowercase(),
            status: s(&v, "Status"),
            ports: s(&v, "Ports"),
            created: s(&v, "RunningFor"),
            labels: parse_labels(&s(&v, "Labels")),
        })
        .collect();
    list.sort_by(|a, b| {
        b.is_running()
            .cmp(&a.is_running())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(list)
}

/// Splits containers into compose projects (sorted, running projects first) and standalone ones.
pub fn group_by_project(containers: Vec<Container>) -> (Vec<ComposeProject>, Vec<Container>) {
    let mut projects: BTreeMap<String, ComposeProject> = BTreeMap::new();
    let mut standalone = Vec::new();
    for c in containers {
        let Some(name) = c.compose_project().map(str::to_string) else {
            standalone.push(c);
            continue;
        };
        let entry = projects
            .entry(name.clone())
            .or_insert_with(|| ComposeProject {
                name,
                working_dir: None,
                config_files: Vec::new(),
                containers: Vec::new(),
            });
        if entry.working_dir.is_none() {
            entry.working_dir = c
                .labels
                .get("com.docker.compose.project.working_dir")
                .cloned();
        }
        if entry.config_files.is_empty() {
            if let Some(files) = c.labels.get("com.docker.compose.project.config_files") {
                entry.config_files = files
                    .split(',')
                    .map(str::trim)
                    .filter(|f| !f.is_empty())
                    .map(str::to_string)
                    .collect();
            }
        }
        entry.containers.push(c);
    }
    let mut projects: Vec<ComposeProject> = projects.into_values().collect();
    projects.sort_by(|a, b| {
        (b.running() > 0)
            .cmp(&(a.running() > 0))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    for p in &mut projects {
        p.containers.sort_by(|a, b| {
            a.compose_service()
                .unwrap_or(&a.name)
                .cmp(b.compose_service().unwrap_or(&b.name))
        });
    }
    (projects, standalone)
}

pub fn find_project(name: &str) -> Option<ComposeProject> {
    let (projects, _) = group_by_project(list_containers().ok()?);
    projects.into_iter().find(|p| p.name == name)
}

/// Containers and compose projects for `:docker` / `:compose` completion. Completions are
/// rebuilt on every keystroke, so the list is cached for a few seconds instead of asking Docker
/// each time.
#[derive(Debug, Clone, Default)]
pub struct NameSnapshot {
    /// `(name, state, compose project)`
    pub containers: Vec<(String, String, Option<String>)>,
    /// `(project, running, total)`
    pub projects: Vec<(String, usize, usize)>,
}

pub fn name_snapshot() -> Arc<NameSnapshot> {
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<(Instant, Arc<NameSnapshot>)>> = Mutex::new(None);
    if let Ok(guard) = CACHE.lock() {
        if let Some((at, snap)) = guard.as_ref() {
            if at.elapsed() < Duration::from_secs(4) {
                return Arc::clone(snap);
            }
        }
    }
    let containers = list_containers().unwrap_or_default();
    let snap = Arc::new(NameSnapshot {
        containers: containers
            .iter()
            .map(|c| {
                (
                    c.name.clone(),
                    c.state.clone(),
                    c.compose_project().map(str::to_string),
                )
            })
            .collect(),
        projects: group_by_project(containers)
            .0
            .iter()
            .map(|p| (p.name.clone(), p.running(), p.containers.len()))
            .collect(),
    });
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((Instant::now(), Arc::clone(&snap)));
    }
    snap
}

/// Finds the container a typed name means: exact name, compose service, id prefix, then a
/// unique name prefix or substring.
pub fn resolve_container(query: &str) -> Result<Container, String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Err("Which container? e.g. :docker stop web".to_string());
    }
    let all = list_containers()?;
    let pick = |hits: Vec<&Container>| -> Option<Result<Container, String>> {
        match hits.as_slice() {
            [] => None,
            [one] => Some(Ok((*one).clone())),
            many => Some(Err(format!(
                "“{query}” matches {}: {}",
                many.len(),
                many.iter()
                    .take(4)
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    };
    let tiers: [&dyn Fn(&Container) -> bool; 5] = [
        &|c| c.name.to_lowercase() == q,
        &|c| c.compose_service().is_some_and(|s| s.to_lowercase() == q),
        &|c| q.len() >= 3 && c.id.starts_with(&q),
        &|c| c.name.to_lowercase().starts_with(&q),
        &|c| c.name.to_lowercase().contains(&q),
    ];
    for tier in tiers {
        if let Some(res) = pick(all.iter().filter(|c| tier(c)).collect()) {
            return res;
        }
    }
    Err(format!("No container matches “{query}”"))
}

/// Like [`resolve_container`] for compose projects.
pub fn resolve_project(query: &str) -> Result<ComposeProject, String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Err("Which project? e.g. :compose up shop".to_string());
    }
    let (projects, _) = group_by_project(list_containers()?);
    for tier in [0, 1, 2] {
        let hits: Vec<&ComposeProject> = projects
            .iter()
            .filter(|p| {
                let n = p.name.to_lowercase();
                match tier {
                    0 => n == q,
                    1 => n.starts_with(&q),
                    _ => n.contains(&q),
                }
            })
            .collect();
        match hits.as_slice() {
            [] => continue,
            [one] => return Ok((*one).clone()),
            many => {
                return Err(format!(
                    "“{query}” matches {}: {}",
                    many.len(),
                    many.iter()
                        .take(4)
                        .map(|p| p.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            }
        }
    }
    Err(format!("No compose project matches “{query}”"))
}

/// Number of lines `docker <args>` prints (e.g. `image ls -q`); 0 when it fails.
pub fn count(args: &[&str]) -> usize {
    docker(args)
        .map(|out| out.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0)
}

pub fn list_images() -> Result<Vec<Image>, String> {
    let out = docker(&["image", "ls", "--format", "{{json .}}"])?;
    // Count containers per image (by reference and by id) for the "in use" badge.
    let mut usage: HashMap<String, usize> = HashMap::new();
    if let Ok(ps) = docker(&["ps", "-a", "--format", "{{.Image}}"]) {
        for img in ps.lines().map(str::trim).filter(|l| !l.is_empty()) {
            *usage.entry(img.to_string()).or_default() += 1;
        }
    }
    let mut list: Vec<Image> = json_lines(&out)
        .map(|v| {
            let mut img = Image {
                id: s(&v, "ID"),
                repository: s(&v, "Repository"),
                tag: s(&v, "Tag"),
                size: s(&v, "Size"),
                created: s(&v, "CreatedSince"),
                containers: 0,
            };
            let reference = img.reference();
            let bare = if img.tag == "latest" {
                usage.get(&img.repository).copied().unwrap_or(0)
            } else {
                0
            };
            img.containers = usage.get(&reference).copied().unwrap_or(0)
                + usage.get(&img.id).copied().unwrap_or(0)
                + bare;
            img
        })
        .collect();
    list.sort_by(|a, b| {
        a.is_dangling().cmp(&b.is_dangling()).then_with(|| {
            a.reference()
                .to_lowercase()
                .cmp(&b.reference().to_lowercase())
        })
    });
    Ok(list)
}

pub fn list_volumes() -> Result<Vec<Volume>, String> {
    let out = docker(&["volume", "ls", "--format", "{{json .}}"])?;
    let mut list: Vec<Volume> = json_lines(&out)
        .map(|v| {
            let labels = parse_labels(&s(&v, "Labels"));
            Volume {
                name: s(&v, "Name"),
                driver: s(&v, "Driver"),
                compose_project: labels.get("com.docker.compose.project").cloned(),
            }
        })
        .collect();
    list.sort_by(|a, b| {
        a.compose_project
            .cmp(&b.compose_project)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(list)
}

pub fn list_networks() -> Result<Vec<Network>, String> {
    let out = docker(&["network", "ls", "--format", "{{json .}}"])?;
    let mut list: Vec<Network> = json_lines(&out)
        .map(|v| Network {
            id: s(&v, "ID"),
            name: s(&v, "Name"),
            driver: s(&v, "Driver"),
            scope: s(&v, "Scope"),
        })
        .collect();
    list.sort_by(|a, b| {
        b.is_builtin()
            .cmp(&a.is_builtin())
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(list)
}

// ── Container actions ──────────────────────────────────────────────────────────────────────

pub fn container_cmd(verb: &str, id: &str) -> Result<(), String> {
    docker(&[verb, id]).map(|_| ())
}

pub fn remove_container(id: &str, force: bool) -> Result<(), String> {
    if force {
        docker(&["rm", "-f", id]).map(|_| ())
    } else {
        docker(&["rm", id]).map(|_| ())
    }
}

/// `docker run -d <args>`; returns the new container's short id.
pub fn run_container(args: &[String]) -> Result<String, String> {
    if args.is_empty() {
        return Err("Give at least an image, e.g. `nginx:latest -p 8080:80`".to_string());
    }
    let mut full: Vec<&str> = vec!["run", "-d"];
    full.extend(args.iter().map(String::as_str));
    let id = docker(&full)?;
    Ok(id.trim().chars().take(12).collect())
}

pub fn pull_image(reference: &str) -> Result<(), String> {
    docker(&["pull", "--quiet", reference]).map(|_| ())
}

pub fn remove_image(id: &str, force: bool) -> Result<(), String> {
    if force {
        docker(&["image", "rm", "-f", id]).map(|_| ())
    } else {
        docker(&["image", "rm", id]).map(|_| ())
    }
}

pub fn remove_volume(name: &str) -> Result<(), String> {
    docker(&["volume", "rm", name]).map(|_| ())
}

pub fn remove_network(name: &str) -> Result<(), String> {
    docker(&["network", "rm", name]).map(|_| ())
}

// ── Compose ────────────────────────────────────────────────────────────────────────────────

/// Builds `docker compose -p <project> [-f files…] <args>` for a project. Config files are only
/// passed when they still exist, so `stop`/`down` keep working after a compose file was moved.
fn compose_args(project: &ComposeProject, args: &[&str]) -> Vec<String> {
    let mut full = vec![
        "compose".to_string(),
        "-p".to_string(),
        project.name.clone(),
    ];
    let files: Vec<&String> = project
        .config_files
        .iter()
        .filter(|f| std::path::Path::new(f).is_file())
        .collect();
    if !files.is_empty() && files.len() == project.config_files.len() {
        if let Some(dir) = &project.working_dir {
            full.push("--project-directory".to_string());
            full.push(dir.clone());
        }
        for f in files {
            full.push("-f".to_string());
            full.push(f.clone());
        }
    }
    full.extend(args.iter().map(|a| a.to_string()));
    full
}

pub fn has_compose_files(project: &ComposeProject) -> bool {
    !project.config_files.is_empty()
        && project
            .config_files
            .iter()
            .all(|f| std::path::Path::new(f).is_file())
}

pub fn compose(project: &ComposeProject, args: &[&str]) -> Result<(), String> {
    let full = compose_args(project, args);
    let refs: Vec<&str> = full.iter().map(String::as_str).collect();
    docker(&refs).map(|_| ())
}

/// Shell command (for a terminal) running `docker compose … <args>`.
pub fn compose_shell_cmd(project: &ComposeProject, args: &[&str]) -> String {
    let mut parts = vec!["docker".to_string()];
    parts.extend(compose_args(project, args));
    parts
        .iter()
        .map(|p| shell_quote(p))
        .collect::<Vec<_>>()
        .join(" ")
}

// ── Prune ──────────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PruneKind {
    Containers,
    DanglingImages,
    AllImages,
    Volumes,
    Networks,
    BuildCache,
    System,
    SystemAll,
}

impl PruneKind {
    pub const ALL: [PruneKind; 8] = [
        PruneKind::Containers,
        PruneKind::DanglingImages,
        PruneKind::AllImages,
        PruneKind::Volumes,
        PruneKind::Networks,
        PruneKind::BuildCache,
        PruneKind::System,
        PruneKind::SystemAll,
    ];

    pub fn id(self) -> &'static str {
        match self {
            PruneKind::Containers => "containers",
            PruneKind::DanglingImages => "dangling-images",
            PruneKind::AllImages => "all-images",
            PruneKind::Volumes => "volumes",
            PruneKind::Networks => "networks",
            PruneKind::BuildCache => "build-cache",
            PruneKind::System => "system",
            PruneKind::SystemAll => "system-all",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }

    pub fn title(self) -> &'static str {
        match self {
            PruneKind::Containers => "Stopped containers",
            PruneKind::DanglingImages => "Dangling images",
            PruneKind::AllImages => "All unused images",
            PruneKind::Volumes => "Unused volumes",
            PruneKind::Networks => "Unused networks",
            PruneKind::BuildCache => "Build cache",
            PruneKind::System => "Everything unused",
            PruneKind::SystemAll => "Everything unused, including images and volumes",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            PruneKind::Containers => "Removes every container that is not running",
            PruneKind::DanglingImages => "Removes untagged <none> images left behind by rebuilds",
            PruneKind::AllImages => {
                "Removes every image no container uses (they can be pulled again)"
            }
            PruneKind::Volumes => "Removes volumes no container uses. Their data is lost",
            PruneKind::Networks => "Removes networks no container uses",
            PruneKind::BuildCache => "Removes the BuildKit build cache",
            PruneKind::System => {
                "Stopped containers, unused networks, dangling images and build cache"
            }
            PruneKind::SystemAll => {
                "Like above plus all unused images and anonymous volumes. Volume data is lost"
            }
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            PruneKind::Containers => "󰆧",
            PruneKind::DanglingImages | PruneKind::AllImages => "󰋩",
            PruneKind::Volumes => "󰋊",
            PruneKind::Networks => "󰛳",
            PruneKind::BuildCache => "󰃢",
            PruneKind::System | PruneKind::SystemAll => "󰩺",
        }
    }

    /// Data loss that cannot be recovered by pulling or rebuilding.
    pub fn is_destructive(self) -> bool {
        matches!(self, PruneKind::Volumes | PruneKind::SystemAll)
    }

    fn args(self) -> &'static [&'static str] {
        match self {
            PruneKind::Containers => &["container", "prune", "-f"],
            PruneKind::DanglingImages => &["image", "prune", "-f"],
            PruneKind::AllImages => &["image", "prune", "-a", "-f"],
            // `-a`: named volumes too (since Engine 23 plain prune only removes anonymous ones)
            PruneKind::Volumes => &["volume", "prune", "-a", "-f"],
            PruneKind::Networks => &["network", "prune", "-f"],
            PruneKind::BuildCache => &["builder", "prune", "-f"],
            PruneKind::System => &["system", "prune", "-f"],
            PruneKind::SystemAll => &["system", "prune", "-a", "--volumes", "-f"],
        }
    }
}

/// Runs a prune; returns a one-line summary such as `Reclaimed 1.2GB`.
pub fn prune(kind: PruneKind) -> Result<String, String> {
    let out = docker(kind.args())?;
    let reclaimed = out
        .lines()
        .rev()
        .find_map(|l| {
            l.trim()
                .strip_prefix("Total reclaimed space:")
                .or_else(|| l.trim().strip_prefix("Total:"))
                .map(|v| v.trim().to_string())
        })
        .unwrap_or_else(|| "0B".to_string());
    let removed = out
        .lines()
        .filter(|l| {
            let t = l.trim();
            t.starts_with("sha256:")
                || t.starts_with("deleted: ")
                || t.starts_with("untagged: ")
                || (t.len() >= 12 && t.chars().all(|c| c.is_ascii_hexdigit()))
        })
        .count();
    Ok(if removed > 0 {
        format!(
            "{} pruned: {removed} removed, {reclaimed} reclaimed",
            kind.title()
        )
    } else {
        format!("{} pruned: {reclaimed} reclaimed", kind.title())
    })
}

/// `docker system df` as `(type, size, reclaimable)` rows.
pub fn disk_usage() -> Vec<(String, String, String)> {
    let Ok(out) = docker(&["system", "df", "--format", "{{json .}}"]) else {
        return Vec::new();
    };
    json_lines(&out)
        .map(|v| (s(&v, "Type"), s(&v, "Size"), s(&v, "Reclaimable")))
        .collect()
}

// ── Terminals ──────────────────────────────────────────────────────────────────────────────

pub fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Runs `cmd` in the user's terminal. The shell stays open afterwards (`; read`) when the command
/// ends, so an error or the last log lines remain readable.
pub fn open_in_terminal(terminal: &str, title: &str, cmd: &str) -> Result<(), String> {
    let script = format!(
        "printf '\\033]0;%s\\007' {}; {cmd}; printf '\\n[exited, press Enter to close]'; read _",
        shell_quote(title)
    );
    let term = terminal.trim();
    let term = if term.is_empty() { "kitty" } else { term };
    crate::system::spawn_shell_detached(&format!("{term} -e sh -c {}", shell_quote(&script)))
}

pub fn logs_shell_cmd(id: &str) -> String {
    format!("docker logs -f --tail 500 {}", shell_quote(id))
}

pub fn exec_shell_cmd(id: &str) -> String {
    let id = shell_quote(id);
    format!(
        "docker exec -it {id} sh -c 'if command -v bash >/dev/null; then exec bash; else exec sh; fi'"
    )
}

/// Splits a `docker run` argument line like a POSIX shell would (quotes and backslashes).
pub fn split_args(input: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = input.chars();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                in_word = true;
            }
            (None, '\\') => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                    in_word = true;
                }
            }
            (None, c) if c.is_whitespace() => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            (None, c) => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if quote.is_some() {
        return Err("Unclosed quote".to_string());
    }
    if in_word {
        out.push(cur);
    }
    Ok(out)
}

// ── Live log following ─────────────────────────────────────────────────────────────────────

const LOG_CAPACITY: usize = 2000;

/// A running `docker logs -f` (or `docker compose logs -f`) whose lines are collected on a
/// background thread. Dropping it kills the process.
pub struct LogStream {
    child: Arc<Mutex<Option<Child>>>,
    lines: Arc<Mutex<VecDeque<(u64, String)>>>,
    seq: Arc<AtomicU64>,
    ended: Arc<AtomicBool>,
}

impl LogStream {
    pub fn container(id: &str) -> Result<Self, String> {
        Self::spawn(&["logs", "-f", "--tail", "300", "--timestamps", id].map(str::to_string))
    }

    pub fn project(project: &ComposeProject) -> Result<Self, String> {
        Self::spawn(&compose_args(
            project,
            &["logs", "-f", "--tail", "100", "--no-color", "--timestamps"],
        ))
    }

    fn spawn(args: &[String]) -> Result<Self, String> {
        let mut child = Command::new("docker")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to run docker: {e}"))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let stream = Self {
            child: Arc::new(Mutex::new(Some(child))),
            lines: Arc::new(Mutex::new(VecDeque::new())),
            seq: Arc::new(AtomicU64::new(0)),
            ended: Arc::new(AtomicBool::new(false)),
        };
        let open_readers = Arc::new(AtomicU64::new(0));
        if let Some(out) = stdout {
            stream.reader(out, Arc::clone(&open_readers));
        }
        if let Some(err) = stderr {
            stream.reader(err, Arc::clone(&open_readers));
        }
        Ok(stream)
    }

    fn reader(&self, pipe: impl Read + Send + 'static, open: Arc<AtomicU64>) {
        open.fetch_add(1, Ordering::SeqCst);
        let lines = Arc::clone(&self.lines);
        let seq = Arc::clone(&self.seq);
        let ended = Arc::clone(&self.ended);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(pipe);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = strip_ansi(String::from_utf8_lossy(&buf).trim_end());
                        let n = seq.fetch_add(1, Ordering::SeqCst) + 1;
                        if let Ok(mut l) = lines.lock() {
                            l.push_back((n, line));
                            while l.len() > LOG_CAPACITY {
                                l.pop_front();
                            }
                        }
                    }
                }
            }
            if open.fetch_sub(1, Ordering::SeqCst) == 1 {
                ended.store(true, Ordering::SeqCst);
            }
        });
    }

    /// Increases whenever a line arrives (cheap change check for the overlay's poll).
    pub fn generation(&self) -> u64 {
        self.seq.load(Ordering::SeqCst) + u64::from(self.ended.load(Ordering::SeqCst))
    }

    pub fn has_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> Vec<(u64, String)> {
        self.lines
            .lock()
            .map(|l| l.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut l) = self.lines.lock() {
            l.clear();
        }
    }
}

impl Drop for LogStream {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
        }
    }
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\t' {
            out.push_str("  ");
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_keep_commas_in_values() {
        let l = parse_labels(
            "com.docker.compose.project=web,com.docker.compose.project.config_files=/a/x.yml,/a/y.yml,com.docker.compose.service=db",
        );
        assert_eq!(l["com.docker.compose.project"], "web");
        assert_eq!(
            l["com.docker.compose.project.config_files"],
            "/a/x.yml,/a/y.yml"
        );
        assert_eq!(l["com.docker.compose.service"], "db");
    }

    #[test]
    fn split_args_handles_quotes() {
        assert_eq!(
            split_args(r#"nginx -e "A=b c" --name 'my web' x\ y"#).unwrap(),
            vec!["nginx", "-e", "A=b c", "--name", "my web", "x y"]
        );
        assert!(split_args("a 'b").is_err());
        assert!(split_args("   ").unwrap().is_empty());
    }

    #[test]
    fn strips_ansi_colours() {
        assert_eq!(strip_ansi("\u{1b}[31mred\u{1b}[0m\tok"), "red  ok");
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("abc-1"), "abc-1");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}

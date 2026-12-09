//! `h` — GitHub (`:gh`): your open pull requests and issues through the `gh` CLI, in two tabs
//! (`Tab` switches). **Pull requests**: review requests first, then your own, then those of the
//! repositories in `github.repos`. **Issues**: assigned to you, opened by you, then the repos.
//!
//! `Enter` opens one with everything about it (checks, reviews, labels, description, recent
//! comments) and actions: open in the browser, copy the link or branch, comment, approve, mark
//! ready, close / reopen. `Space` opens a row straight in the browser, `r` fetches again.
//!
//! Lists are fetched on worker threads and kept for `github.cache_secs`.

use crate::config::{Config, GithubConfig};
use crate::modules::nix::text_rows;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::github::{self, ago, Item, Kind};
use crate::system::spawn_detached;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

// Nerd Font octicons: git-pull-request, issue-opened, branch.
const PR_ICON: &str = "\u{f407}";
const ISSUE_ICON: &str = "\u{f41b}";
const BRANCH_ICON: &str = "\u{e725}";

const TAB_PRS: &str = "Pull requests";
const TAB_ISSUES: &str = "Issues";

/// One section of a tab: heading and results (or why it failed).
type Section = (String, Result<Vec<Item>, String>);
/// `(heading, gh search qualifiers)` for each section of a tab.
type Searches = Vec<(String, Vec<String>)>;

#[derive(Default)]
struct Lists {
    loaded_at: Option<Instant>,
    loading: bool,
    prs: Vec<Section>,
    issues: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    kind: Kind,
    repo: String,
    number: u64,
}

enum Detail {
    Loading,
    Ready(Value),
    Failed(String),
}

#[derive(Default)]
struct Shared {
    lists: Mutex<Lists>,
    detail: Mutex<Option<(Target, Detail)>>,
    me: Mutex<Option<String>>,
    generation: AtomicU64,
    notices: Mutex<Vec<(String, bool)>>,
}

impl Shared {
    fn bump(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    fn notice(&self, msg: String, err: bool) {
        if let Ok(mut n) = self.notices.lock() {
            n.push((msg, err));
        }
        self.bump();
    }
}

pub struct GithubModule {
    /// The pull request or issue being shown (`None` = the lists).
    open: Mutex<Option<Target>>,
    shared: Arc<Shared>,
}

impl Default for GithubModule {
    fn default() -> Self {
        Self::new()
    }
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    let mut cur = v;
    for key in path {
        cur = &cur[*key];
    }
    cur.as_str().unwrap_or("")
}

fn logins(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    x["login"]
                        .as_str()
                        .or_else(|| x["name"].as_str())
                        .or_else(|| x["slug"].as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Check runs and commit statuses → `(name, label, style)`.
fn checks(v: &Value) -> Vec<(String, &'static str, BadgeStyle)> {
    let Some(list) = v.as_array() else {
        return Vec::new();
    };
    list.iter()
        .map(|c| {
            let name = c["name"]
                .as_str()
                .or_else(|| c["context"].as_str())
                .unwrap_or("check")
                .to_string();
            let outcome = c["conclusion"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| c["state"].as_str())
                .unwrap_or("")
                .to_uppercase();
            let (label, style) = match outcome.as_str() {
                "SUCCESS" => ("Passed", BadgeStyle::Active),
                "FAILURE" | "ERROR" | "TIMED_OUT" | "STARTUP_FAILURE" => {
                    ("Failed", BadgeStyle::Danger)
                }
                "CANCELLED" => ("Cancelled", BadgeStyle::Normal),
                "SKIPPED" | "NEUTRAL" => ("Skipped", BadgeStyle::Normal),
                "ACTION_REQUIRED" => ("Action needed", BadgeStyle::Warning),
                _ => ("Running", BadgeStyle::Warning),
            };
            (name, label, style)
        })
        .collect()
}

fn review_decision(s: &str) -> Option<(&'static str, BadgeStyle)> {
    match s {
        "APPROVED" => Some(("Approved", BadgeStyle::Active)),
        "CHANGES_REQUESTED" => Some(("Changes requested", BadgeStyle::Danger)),
        "REVIEW_REQUIRED" => Some(("Review required", BadgeStyle::Warning)),
        _ => None,
    }
}

fn list_row(item: &Item, kind: Kind, tab: &str, section: &str) -> ModuleItem {
    let mut sub = vec![
        format!("{}#{}", item.repository.name_with_owner, item.number),
        item.author.login.clone(),
        ago(&item.updated_at),
    ];
    if item.comments_count > 0 {
        sub.push(format!("{} comments", item.comments_count));
    }
    let labels: Vec<&str> = item.labels.iter().map(|l| l.name.as_str()).collect();
    if !labels.is_empty() {
        sub.push(labels.join(", "));
    }
    let mut row = ModuleItem::new(
        format!(
            "{}:{}#{}:{section}",
            kind.id(),
            item.repository.name_with_owner,
            item.number
        ),
        item.title.clone(),
    )
    .with_subtitle(sub.join(" · "))
    .with_icon(match kind {
        Kind::Pr if item.is_draft => "󰷬",
        Kind::Pr => PR_ICON,
        Kind::Issue => ISSUE_ICON,
    })
    .with_section(section)
    .with_search(format!(
        "{} {} {} {}",
        item.title,
        item.repository.name_with_owner,
        item.author.login,
        labels.join(" ")
    ))
    .with_meta("tab", tab)
    .with_meta(
        "tab_icon",
        match kind {
            Kind::Pr => PR_ICON,
            Kind::Issue => ISSUE_ICON,
        },
    )
    .with_meta("kind", kind.id())
    .with_meta("repo", item.repository.name_with_owner.clone())
    .with_meta("number", item.number.to_string())
    .with_meta("url", item.url.clone());
    if item.is_draft {
        row = row.with_badge("Draft", BadgeStyle::Normal);
    }
    row
}

/// The searches behind each tab, as `(heading, qualifiers)`.
fn searches(cfg: &GithubConfig) -> (Searches, Searches) {
    let q = |s: &[&str]| s.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let mut prs = vec![
        (
            "Review requested".to_string(),
            q(&["--review-requested=@me"]),
        ),
        ("Yours".to_string(), q(&["--author=@me"])),
        ("Assigned to you".to_string(), q(&["--assignee=@me"])),
    ];
    let mut issues = vec![
        ("Assigned to you".to_string(), q(&["--assignee=@me"])),
        ("Opened by you".to_string(), q(&["--author=@me"])),
    ];
    for repo in cfg.repos.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
        prs.push((
            repo.to_string(),
            vec!["--repo".to_string(), repo.to_string()],
        ));
        issues.push((
            repo.to_string(),
            vec!["--repo".to_string(), repo.to_string()],
        ));
    }
    (prs, issues)
}

impl GithubModule {
    pub fn new() -> Self {
        Self {
            open: Mutex::new(None),
            shared: Arc::new(Shared::default()),
        }
    }

    fn target(&self) -> Option<Target> {
        self.open.lock().ok().and_then(|o| o.clone())
    }

    /// Fetches every list on worker threads (one per search) unless a fetch is running.
    fn fetch_lists(&self, config: &Config, force: bool) {
        {
            let Ok(mut lists) = self.shared.lists.lock() else {
                return;
            };
            let fresh = lists
                .loaded_at
                .is_some_and(|t| t.elapsed().as_secs() < config.github.cache_secs);
            if lists.loading || (fresh && !force) {
                return;
            }
            lists.loading = true;
        }
        self.shared.bump();
        let shared = Arc::clone(&self.shared);
        let cfg = config.github.clone();
        std::thread::spawn(move || {
            if shared.me.lock().map(|m| m.is_none()).unwrap_or(false) {
                let me = github::whoami();
                if let Ok(mut slot) = shared.me.lock() {
                    *slot = me;
                }
            }
            let (pr_q, issue_q) = searches(&cfg);
            let run = |kind: Kind, list: Vec<(String, Vec<String>)>| {
                let handles: Vec<_> = list
                    .into_iter()
                    .map(|(name, q)| {
                        let limit = cfg.limit;
                        (
                            name,
                            std::thread::spawn(move || github::search(kind, &q, limit)),
                        )
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|(name, h)| {
                        let res = h
                            .join()
                            .unwrap_or_else(|_| Err("search crashed".to_string()));
                        (name, res)
                    })
                    .collect::<Vec<Section>>()
            };
            let prs = run(Kind::Pr, pr_q);
            let issues = run(Kind::Issue, issue_q);
            if let Some(Err(e)) = prs
                .iter()
                .chain(issues.iter())
                .map(|(_, r)| r)
                .find(|r| r.is_err())
            {
                shared.notice(format!("GitHub: {e}"), true);
            }
            if let Ok(mut lists) = shared.lists.lock() {
                lists.prs = prs;
                lists.issues = issues;
                lists.loading = false;
                lists.loaded_at = Some(Instant::now());
            }
            shared.bump();
        });
    }

    fn fetch_detail(&self, target: Target) {
        if let Ok(mut d) = self.shared.detail.lock() {
            *d = Some((target.clone(), Detail::Loading));
        }
        self.shared.bump();
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let res = github::view(target.kind, &target.repo, target.number);
            if let Ok(mut d) = shared.detail.lock() {
                // Only if nothing else was opened meanwhile.
                if d.as_ref().is_some_and(|(t, _)| *t == target) {
                    *d = Some((
                        target,
                        match res {
                            Ok(v) => Detail::Ready(v),
                            Err(e) => Detail::Failed(e),
                        },
                    ));
                }
            }
            shared.bump();
        });
    }

    fn open_target(&self, target: Target) -> ModuleOutcome {
        if let Ok(mut o) = self.open.lock() {
            *o = Some(target.clone());
        }
        self.fetch_detail(target);
        ModuleOutcome::Refresh(None)
    }

    fn list_items(&self) -> Vec<ModuleItem> {
        let Ok(lists) = self.shared.lists.lock() else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for (kind, tab, sections) in [
            (Kind::Pr, TAB_PRS, &lists.prs),
            (Kind::Issue, TAB_ISSUES, &lists.issues),
        ] {
            let tab_icon = if kind == Kind::Pr {
                PR_ICON
            } else {
                ISSUE_ICON
            };
            if lists.loading {
                items.push(
                    ModuleItem::new(format!("loading:{tab}"), "Fetching from GitHub…")
                        .with_subtitle("Through the gh CLI")
                        .with_icon("󰔟")
                        .with_meta("tab", tab)
                        .with_meta("tab_icon", tab_icon)
                        .with_section("GitHub"),
                );
            }
            let mut any = false;
            // Each one is listed once, under the first section it shows up in.
            let mut seen = std::collections::HashSet::new();
            for (name, res) in sections {
                match res {
                    Ok(list) => {
                        for it in list {
                            if !seen.insert((it.repository.name_with_owner.clone(), it.number)) {
                                continue;
                            }
                            any = true;
                            items.push(list_row(it, kind, tab, name));
                        }
                    }
                    Err(e) => items.push(
                        ModuleItem::new(format!("err:{tab}:{name}"), e.clone())
                            .with_subtitle("r tries again")
                            .with_icon("󰅚")
                            .with_badge("Error", BadgeStyle::Danger)
                            .with_meta("tab", tab)
                            .with_meta("tab_icon", tab_icon)
                            .with_section(name.as_str()),
                    ),
                }
            }
            if !any && !lists.loading && sections.iter().all(|(_, r)| r.is_ok()) {
                items.push(
                    ModuleItem::new(format!("empty:{tab}"), "Nothing open")
                        .with_subtitle("Add repositories to watch under github.repos")
                        .with_icon("󰄬")
                        .with_meta("tab", tab)
                        .with_meta("tab_icon", tab_icon)
                        .with_section("GitHub"),
                );
            }
        }
        items
    }

    fn detail_items(&self, target: &Target) -> Vec<ModuleItem> {
        let guard = self.shared.detail.lock();
        let detail = guard
            .as_ref()
            .ok()
            .and_then(|d| d.as_ref())
            .filter(|(t, _)| t == target)
            .map(|(_, d)| d);
        let v = match detail {
            Some(Detail::Ready(v)) => v,
            Some(Detail::Failed(e)) => {
                return vec![ModuleItem::new("failed", e.clone())
                    .with_subtitle("r tries again · Esc goes back")
                    .with_icon("󰅚")]
            }
            _ => {
                return vec![ModuleItem::new("loading", "Loading…")
                    .with_subtitle(format!("{}#{}", target.repo, target.number))
                    .with_icon("󰔟")]
            }
        };
        let me = self.shared.me.lock().ok().and_then(|m| m.clone());
        let is_pr = target.kind == Kind::Pr;
        let url = str_at(v, &["url"]).to_string();
        let state = str_at(v, &["state"]);
        let author = str_at(v, &["author", "login"]).to_string();
        let mine = me.as_deref() == Some(author.as_str());
        let draft = v["isDraft"].as_bool().unwrap_or(false);

        let sec = if is_pr { "Pull request" } else { "Issue" };
        let info = |id: &str, key: &str, value: String, icon: &str| {
            ModuleItem::new(id, value.clone())
                .with_subtitle(key)
                .with_icon(icon)
                .with_section(sec)
                .with_meta("copy", value)
        };
        let (state_label, state_style) = match (state, draft) {
            ("OPEN", true) => ("Draft", BadgeStyle::Normal),
            ("OPEN", _) => ("Open", BadgeStyle::Active),
            ("MERGED", _) => ("Merged", BadgeStyle::Accent),
            _ => ("Closed", BadgeStyle::Danger),
        };
        let mut items = vec![info(
            "title",
            &format!("{}#{} · Enter copies", target.repo, target.number),
            str_at(v, &["title"]).to_string(),
            if is_pr { PR_ICON } else { ISSUE_ICON },
        )
        .with_badge(state_label, state_style)];
        items.push(info(
            "author",
            &format!(
                "Opened by · {} · updated {}",
                ago(str_at(v, &["createdAt"])),
                ago(str_at(v, &["updatedAt"]))
            ),
            author.clone(),
            "󰀄",
        ));
        if is_pr {
            let head = str_at(v, &["headRefName"]).to_string();
            items.push(
                info(
                    "branch",
                    &format!("Branch → {} · Enter copies", str_at(v, &["baseRefName"])),
                    head,
                    BRANCH_ICON,
                )
                .with_meta("copy-what", "branch name"),
            );
            items.push(info(
                "changes",
                "Changes",
                format!(
                    "+{} −{} in {} files",
                    v["additions"].as_u64().unwrap_or(0),
                    v["deletions"].as_u64().unwrap_or(0),
                    v["changedFiles"].as_u64().unwrap_or(0)
                ),
                "󰦓",
            ));
            if let Some((label, style)) = review_decision(str_at(v, &["reviewDecision"])) {
                items.push(
                    info("review", "Review", label.to_string(), "󰈈").with_badge(label, style),
                );
            }
            if str_at(v, &["mergeable"]) == "CONFLICTING" {
                items.push(
                    info("conflicts", "Merge", "Has merge conflicts".to_string(), "󰞇")
                        .with_badge("Conflicts", BadgeStyle::Danger),
                );
            }
            let requested = logins(&v["reviewRequests"]);
            if !requested.is_empty() {
                items.push(info(
                    "requested",
                    "Reviewers asked",
                    requested.join(", "),
                    "󰀉",
                ));
            }
        }
        let labels: Vec<String> = v["labels"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|l| l["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if !labels.is_empty() {
            items.push(info("labels", "Labels", labels.join(", "), "󰓹"));
        }
        let assignees = logins(&v["assignees"]);
        if !assignees.is_empty() {
            items.push(info("assignees", "Assigned to", assignees.join(", "), "󰀄"));
        }

        if is_pr {
            let list = checks(&v["statusCheckRollup"]);
            let failed = list.iter().filter(|c| c.1 == "Failed").count();
            let heading = if list.is_empty() {
                String::new()
            } else if failed > 0 {
                format!("Checks · {failed} failed")
            } else {
                format!("Checks · {}", list.len())
            };
            for (i, (name, label, style)) in list.into_iter().enumerate() {
                items.push(
                    ModuleItem::new(format!("check:{i}"), name)
                        .with_icon("󰄬")
                        .with_badge(label, style)
                        .with_section(heading.as_str()),
                );
            }
        }

        let body = str_at(v, &["body"]).trim().to_string();
        if !body.is_empty() {
            items.extend(text_rows("body", &body, "󰦨", "Description", 90));
        }

        if let Some(comments) = v["comments"].as_array() {
            let shown = comments.len().min(5);
            let heading = if comments.len() > shown {
                format!("Latest {shown} of {} comments", comments.len())
            } else {
                "Comments".to_string()
            };
            for (i, c) in comments.iter().skip(comments.len() - shown).enumerate() {
                let who = str_at(c, &["author", "login"]);
                items.push(
                    ModuleItem::new(
                        format!("comment:{i}"),
                        format!("{who} · {}", ago(str_at(c, &["createdAt"]))),
                    )
                    .with_icon("󰆉")
                    .with_section(heading.as_str()),
                );
                let text = str_at(c, &["body"]).trim();
                items.extend(text_rows(
                    &format!("comment:{i}:text"),
                    text,
                    "",
                    &heading,
                    90,
                ));
            }
        }

        let act = |id: &str, title: &str, sub: &str, icon: &str| {
            ModuleItem::new(id, title)
                .with_subtitle(sub)
                .with_icon(icon)
                .with_section("Actions")
                .with_meta("url", url.clone())
        };
        items.push(act("open", "Open in browser", &url, "󰖟"));
        items.push(act(
            "copy-url",
            "Copy link",
            "To paste in a chat or commit",
            "󰆏",
        ));
        items.push(act("comment", "Comment", "Write a comment here", "󰆉"));
        let open = state == "OPEN";
        if is_pr && open && !mine {
            items.push(act("approve", "Approve", "Submit an approving review", "󰄬"));
        }
        if is_pr && open && draft && mine {
            items.push(act(
                "ready",
                "Ready for review",
                "Take it out of draft",
                "󰄬",
            ));
        }
        if state != "MERGED" {
            items.push(if open {
                act(
                    "close",
                    if is_pr {
                        "Close pull request"
                    } else {
                        "Close issue"
                    },
                    "Asks first",
                    "󰅙",
                )
            } else {
                act("reopen", "Reopen", "Asks first", "󰑐")
            });
        }
        items
    }

    /// Runs a `gh` write action on a worker thread, then refreshes the open page.
    fn run_write(
        &self,
        what: &'static str,
        target: Target,
        job: impl FnOnce(&Target) -> Result<(), String> + Send + 'static,
    ) -> ModuleOutcome {
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let t = target;
            match job(&t) {
                Ok(()) => shared.notice(format!("{what} {}#{}", t.repo, t.number), false),
                Err(e) => shared.notice(format!("Could not {}: {e}", what.to_lowercase()), true),
            }
            // Fetch the page again so the change shows, and the lists at the next look.
            if let Ok(v) = github::view(t.kind, &t.repo, t.number) {
                if let Ok(mut d) = shared.detail.lock() {
                    if d.as_ref().is_some_and(|(open, _)| *open == t) {
                        *d = Some((t.clone(), Detail::Ready(v)));
                    }
                }
            }
            if let Ok(mut lists) = shared.lists.lock() {
                lists.loaded_at = None;
            }
            shared.bump();
        });
        ModuleOutcome::Stay(Some(format!("{what}…")))
    }
}

fn open_url(url: &str) -> ModuleOutcome {
    if url.is_empty() {
        return ModuleOutcome::Stay(None);
    }
    match spawn_detached("xdg-open", [url]) {
        Ok(()) => ModuleOutcome::Close(None),
        Err(e) => ModuleOutcome::Error(e),
    }
}

fn target_of(item: &ModuleItem) -> Option<Target> {
    Some(Target {
        kind: Kind::from_id(item.meta.get("kind")?)?,
        repo: item.meta.get("repo")?.clone(),
        number: item.meta.get("number")?.parse().ok()?,
    })
}

impl CommandModule for GithubModule {
    fn id(&self) -> &str {
        "github"
    }

    fn name(&self) -> &str {
        "GitHub"
    }

    fn description(&self) -> &str {
        "Your pull requests, review requests & issues (gh CLI)"
    }

    fn icon(&self) -> &str {
        "\u{f09b}"
    }

    fn key(&self) -> char {
        'h'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["gh", "prs", "pr", "issues", "git"]
    }

    fn on_open(&self) {
        if let Ok(mut o) = self.open.lock() {
            *o = None;
        }
    }

    fn go_back(&self) -> bool {
        let Ok(mut o) = self.open.lock() else {
            return false;
        };
        o.take().is_some()
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        self.target().map(|t| format!("{}#{}", t.repo, t.number))
    }

    fn live_generation(&self) -> Option<u64> {
        Some(self.shared.generation.load(Ordering::SeqCst))
    }

    fn take_notice(&self) -> Option<(String, bool)> {
        let mut n = self.shared.notices.lock().ok()?;
        (!n.is_empty()).then(|| n.remove(0))
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.target().is_some() {
            vec![
                ("j/k", "move"),
                ("Enter", "run / copy"),
                ("Space", "browser"),
                ("r", "reload"),
                ("Esc", "back"),
            ]
        } else {
            vec![
                ("Tab", "PRs / issues"),
                ("/", "filter"),
                ("Enter", "open"),
                ("Space", "browser"),
                ("r", "refresh"),
                ("Esc", "back"),
            ]
        }
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        match self.target() {
            Some(t) => self.detail_items(&t),
            None => {
                self.fetch_lists(ctx.config, false);
                self.list_items()
            }
        }
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            match self.target() {
                Some(t) => self.fetch_detail(t),
                None => self.fetch_lists(ctx.config, true),
            }
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        let url = item.meta.get("url").cloned().unwrap_or_default();

        let Some(target) = self.target() else {
            return match (action, target_of(item)) {
                (ItemAction::Select, Some(t)) => self.open_target(t),
                (ItemAction::Toggle, Some(_)) => open_url(&url),
                _ => ModuleOutcome::Stay(None),
            };
        };

        match action {
            ItemAction::Toggle => open_url(&url),
            ItemAction::Select => match item.id.as_str() {
                "open" => open_url(&url),
                "copy-url" => ModuleOutcome::CopyToClipboard {
                    text: url.clone(),
                    message: format!("Copied {url}"),
                },
                "comment" => ModuleOutcome::Prompt {
                    prompt: format!("Comment on {}#{}:", target.repo, target.number),
                    secret: false,
                    context_id: "comment".to_string(),
                },
                "approve" => ModuleOutcome::Confirm {
                    prompt: format!("Approve {}#{}? [y/N]", target.repo, target.number),
                    action_id: "approve".to_string(),
                },
                "ready" => self.run_write("Marked ready", target, |t| {
                    github::mark_ready(&t.repo, t.number)
                }),
                "close" | "reopen" => ModuleOutcome::Confirm {
                    prompt: format!(
                        "{} {}#{}? [y/N]",
                        if item.id == "close" {
                            "Close"
                        } else {
                            "Reopen"
                        },
                        target.repo,
                        target.number
                    ),
                    action_id: item.id.clone(),
                },
                _ => match item.meta.get("copy") {
                    Some(text) => ModuleOutcome::CopyToClipboard {
                        text: text.clone(),
                        message: format!(
                            "Copied {}",
                            item.meta
                                .get("copy-what")
                                .cloned()
                                .unwrap_or_else(|| text.clone())
                        ),
                    },
                    None => ModuleOutcome::Stay(None),
                },
            },
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let (Some(target), "comment") = (self.target(), context_id) else {
            return ModuleOutcome::Stay(None);
        };
        let body = input.trim().to_string();
        if body.is_empty() {
            return ModuleOutcome::Stay(None);
        }
        self.run_write("Commented on", target, move |t| {
            github::comment(t.kind, &t.repo, t.number, &body)
        })
    }

    fn confirm(&self, action_id: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let Some(target) = self.target() else {
            return ModuleOutcome::Stay(None);
        };
        match action_id {
            "approve" => self.run_write("Approved", target, |t| github::approve(&t.repo, t.number)),
            "close" => self.run_write("Closed", target, |t| {
                github::set_open(t.kind, &t.repo, t.number, true)
            }),
            "reopen" => self.run_write("Reopened", target, |t| {
                github::set_open(t.kind, &t.repo, t.number, false)
            }),
            _ => ModuleOutcome::Stay(None),
        }
    }

    /// `:gh refresh`, `:gh owner/repo#12` or a GitHub link.
    fn run_command(&self, args: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let args = args.trim();
        if matches!(args, "refresh" | "reload" | "r") {
            if let Ok(mut o) = self.open.lock() {
                *o = None;
            }
            self.fetch_lists(ctx.config, true);
            return ModuleOutcome::Refresh(Some("Fetching from GitHub…".to_string()));
        }
        match github::parse_ref(args) {
            // `gh pr view` also opens issues' numbers poorly, so links to /issues/ are issues.
            Some((repo, number)) => self.open_target(Target {
                kind: if args.contains("/issues/") {
                    Kind::Issue
                } else {
                    Kind::Pr
                },
                repo,
                number,
            }),
            None => ModuleOutcome::Error(format!(
                "Use :gh refresh, :gh owner/repo#12 or a GitHub link (got `{args}`)"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_map_to_labels() {
        let v: Value = serde_json::json!([
            {"__typename":"CheckRun","name":"build","status":"COMPLETED","conclusion":"SUCCESS"},
            {"__typename":"CheckRun","name":"test","status":"IN_PROGRESS","conclusion":""},
            {"__typename":"StatusContext","context":"ci/lint","state":"FAILURE"}
        ]);
        let c = checks(&v);
        assert_eq!(c[0].1, "Passed");
        assert_eq!(c[1].1, "Running");
        assert_eq!((c[2].0.as_str(), c[2].1), ("ci/lint", "Failed"));
    }

    #[test]
    fn watched_repos_add_sections() {
        let cfg = GithubConfig {
            repos: vec!["a/b".into(), " ".into()],
            ..GithubConfig::default()
        };
        let (prs, issues) = searches(&cfg);
        assert_eq!(prs.len(), 4);
        assert_eq!(issues.last().map(|s| s.0.as_str()), Some("a/b"));
    }
}

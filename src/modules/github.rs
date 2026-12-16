//! `g` — GitHub (`:gh`): your open pull requests and issues through the `gh` CLI, in two tabs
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
use crate::ui::components::{
    back_item, bit, chip_item, detail_item, format_facts, format_keys, hero_item, panel_item,
};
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
    /// Showing the list of hidden repositories.
    showing_hidden: std::sync::atomic::AtomicBool,
    /// Repositories hidden with `d` (loaded from the cache on first use).
    hidden: Mutex<Option<Vec<String>>>,
    shared: Arc<Shared>,
    /// Header items (back pill, hero card, chips) of the page `items` last built.
    header: Mutex<Vec<ModuleItem>>,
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

fn list_row(item: &Item, kind: Kind, tab: &str, reason: &str) -> ModuleItem {
    let repo = &item.repository.name_with_owner;
    let mut sub = vec![
        format!("#{}", item.number),
        item.author.login.clone(),
        ago(&item.updated_at),
        reason.to_string(),
    ];
    if item.comments_count > 0 {
        sub.push(format!("{} comments", item.comments_count));
    }
    let labels: Vec<&str> = item.labels.iter().map(|l| l.name.as_str()).collect();
    if !labels.is_empty() {
        sub.push(labels.join(", "));
    }
    let mut row = ModuleItem::new(
        format!("{}:{repo}#{}", kind.id(), item.number),
        item.title.clone(),
    )
    .with_subtitle(sub.join(" · "))
    .with_icon(match kind {
        Kind::Pr if item.is_draft => "󰷬",
        Kind::Pr => PR_ICON,
        Kind::Issue => ISSUE_ICON,
    })
    .with_section(repo.as_str())
    .with_search(format!(
        "{} {repo} {} {} {reason}",
        item.title,
        item.author.login,
        labels.join(" ")
    ))
    .with_meta(
        "keys",
        format_keys(&[("↵", "inspect"), ("Space", "open"), ("d", "hide repo")]),
    )
    .with_meta("tab", tab)
    .with_meta(
        "tab_icon",
        match kind {
            Kind::Pr => PR_ICON,
            Kind::Issue => ISSUE_ICON,
        },
    )
    .with_meta("kind", kind.id())
    .with_meta("repo", repo.clone())
    .with_meta("number", item.number.to_string())
    .with_meta("url", item.url.clone());
    if item.is_draft {
        row = row.with_badge("Draft", BadgeStyle::Normal);
    } else if reason == "Review requested" {
        row = row.with_badge("Review", BadgeStyle::Accent);
    }
    row
}

/// One tab's results as `(item, why it is listed)`: each listed once (first reason wins), hidden
/// repositories and items older than `max_age` left out, sorted by repository then newest
/// first. Also returns how many were too old and how many sat in hidden repositories.
fn collect_rows<'a>(
    sections: &'a [Section],
    hidden: &[String],
    max_age: Option<chrono::Duration>,
) -> (Vec<(&'a Item, &'a str)>, usize, usize) {
    let cutoff = max_age.map(|age| chrono::Utc::now() - age);
    let mut seen = std::collections::HashSet::new();
    let (mut too_old, mut in_hidden) = (0, 0);
    let mut rows = Vec::new();
    for (reason, res) in sections {
        let Ok(list) = res else { continue };
        for it in list {
            if !seen.insert((it.repository.name_with_owner.to_lowercase(), it.number)) {
                continue;
            }
            if hidden.contains(&it.repository.name_with_owner.to_lowercase()) {
                in_hidden += 1;
                continue;
            }
            let updated = chrono::DateTime::parse_from_rfc3339(&it.updated_at).ok();
            if let (Some(cutoff), Some(t)) = (cutoff, updated) {
                if t < cutoff {
                    too_old += 1;
                    continue;
                }
            }
            rows.push((it, reason.as_str()));
        }
    }
    rows.sort_by(|(a, _), (b, _)| {
        a.repository
            .name_with_owner
            .to_lowercase()
            .cmp(&b.repository.name_with_owner.to_lowercase())
            .then(b.updated_at.cmp(&a.updated_at))
    });
    (rows, too_old, in_hidden)
}

fn hidden_path() -> std::path::PathBuf {
    crate::config::cache_dir().join("github-hidden.yaml")
}

/// Repositories hidden with `d` (kept in the cache directory).
fn load_hidden() -> Vec<String> {
    std::fs::read_to_string(hidden_path())
        .ok()
        .and_then(|s| serde_yaml::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_hidden(list: &[String]) {
    let path = hidden_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(yaml) = serde_yaml::to_string(list) {
        let _ = std::fs::write(path, yaml);
    }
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
            showing_hidden: std::sync::atomic::AtomicBool::new(false),
            hidden: Mutex::new(None),
            shared: Arc::new(Shared::default()),
            header: Mutex::new(Vec::new()),
        }
    }

    fn set_header(&self, header: Vec<ModuleItem>) {
        *self.header.lock().unwrap_or_else(|e| e.into_inner()) = header;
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

    fn list_items(&self, cfg: &GithubConfig) -> Vec<ModuleItem> {
        let hidden = self.hidden_repos(cfg);
        let Ok(lists) = self.shared.lists.lock() else {
            return Vec::new();
        };
        let mut counts = Counts::default();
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
            let tagged =
                |item: ModuleItem| item.with_meta("tab", tab).with_meta("tab_icon", tab_icon);
            if lists.loading {
                items.push(tagged(
                    ModuleItem::new(format!("loading:{tab}"), "Fetching from GitHub…")
                        .with_subtitle("Through the gh CLI")
                        .with_icon("󰔟")
                        .with_section("GitHub"),
                ));
            }
            for (name, res) in sections {
                if let Err(e) = res {
                    items.push(tagged(
                        ModuleItem::new(format!("err:{tab}:{name}"), e.clone())
                            .with_subtitle(format!("{name} · r tries again"))
                            .with_icon("󰅚")
                            .with_badge("Error", BadgeStyle::Danger)
                            .with_section("GitHub"),
                    ));
                }
            }

            let max_age = (kind == Kind::Issue && cfg.max_issue_age_days > 0)
                .then(|| chrono::Duration::days(i64::from(cfg.max_issue_age_days)));
            let (rows, too_old, hidden_count) = collect_rows(sections, &hidden, max_age);
            for (item, reason) in &rows {
                items.push(list_row(item, kind, tab, reason));
                counts.repos.insert(item.repository.name_with_owner.clone());
                match kind {
                    Kind::Pr => {
                        counts.prs += 1;
                        counts.drafts += usize::from(item.is_draft);
                        counts.reviews += usize::from(*reason == "Review requested");
                    }
                    Kind::Issue => counts.issues += 1,
                }
            }

            if rows.is_empty() && !lists.loading && sections.iter().all(|(_, r)| r.is_ok()) {
                items.push(tagged(
                    ModuleItem::new(format!("empty:{tab}"), "Nothing open")
                        .with_subtitle("Add repositories to watch under github.repos")
                        .with_icon("󰄬")
                        .with_section("GitHub"),
                ));
            }
            if too_old > 0 {
                items.push(tagged(
                    ModuleItem::new(
                        format!("old:{tab}"),
                        format!(
                            "{too_old} issue{} not updated in {} days",
                            if too_old == 1 { "" } else { "s" },
                            cfg.max_issue_age_days
                        ),
                    )
                    .with_subtitle("Hidden · github.max_issue_age_days changes this")
                    .with_icon("󰋺")
                    .with_section("Hidden"),
                ));
            }
            if !hidden.is_empty() {
                items.push(tagged(
                    ModuleItem::new(
                        format!("hidden:{tab}"),
                        format!(
                            "{} hidden repositor{}",
                            hidden.len(),
                            if hidden.len() == 1 { "y" } else { "ies" }
                        ),
                    )
                    .with_subtitle(format!(
                        "{hidden_count} here · Enter lists them to show one again"
                    ))
                    .with_icon("󰘓")
                    .with_section("Hidden")
                    .with_meta("open-hidden", "1"),
                ));
            }
        }
        let failed = lists
            .prs
            .iter()
            .chain(lists.issues.iter())
            .any(|(_, r)| r.is_err());
        let header = lists_header(
            &counts,
            lists.loading,
            failed,
            lists.loaded_at,
            self.shared.me.lock().ok().and_then(|m| m.clone()),
        );
        drop(lists);
        self.set_header(header);
        items
    }

    /// The hidden repositories, each to show again with Enter.
    fn hidden_items(&self, cfg: &GithubConfig) -> Vec<ModuleItem> {
        let runtime_count = self.runtime_hidden().len();
        let config_count = cfg.hidden_repos.len();
        self.set_header(vec![
            back_item("GitHub"),
            hero_item(
                "__hero",
                "Hidden repositories",
                "Enter or d shows a repository again",
                "󰘓",
            )
            .with_meta("eyebrow", "GitHub · Hidden")
            .with_meta("on", "1")
            .with_meta(
                "facts",
                format_facts(&[
                    ("Hidden here", &runtime_count.to_string()),
                    ("In config", &config_count.to_string()),
                    ("Total", &(runtime_count + config_count).to_string()),
                    (
                        "Status",
                        if runtime_count + config_count == 0 {
                            "None hidden"
                        } else {
                            "Filtering"
                        },
                    ),
                ]),
            ),
        ]);
        let runtime = self.runtime_hidden();
        let mut items: Vec<ModuleItem> = runtime
            .iter()
            .map(|r| {
                ModuleItem::new(format!("unhide:{r}"), r.clone())
                    .with_subtitle("Enter or d shows it again")
                    .with_icon("󰘓")
                    .with_section("Hidden here")
                    .with_meta(
                        "keys",
                        format_keys(&[("↵", "show again"), ("d", "show again")]),
                    )
                    .with_meta("unhide", r.clone())
            })
            .collect();
        items.extend(cfg.hidden_repos.iter().map(|r| {
            ModuleItem::new(format!("cfg:{r}"), r.clone())
                .with_subtitle("Hidden in config.yaml (github.hidden_repos)")
                .with_icon("󰘓")
                .with_section("Hidden in config.yaml")
        }));
        if items.is_empty() {
            items.push(
                ModuleItem::new("none", "No hidden repositories")
                    .with_subtitle("d on a pull request or issue hides its repository")
                    .with_icon("󰄬"),
            );
        }
        items
    }

    fn runtime_hidden(&self) -> Vec<String> {
        let Ok(mut slot) = self.hidden.lock() else {
            return Vec::new();
        };
        slot.get_or_insert_with(load_hidden).clone()
    }

    fn set_runtime_hidden(&self, list: Vec<String>) {
        save_hidden(&list);
        if let Ok(mut slot) = self.hidden.lock() {
            *slot = Some(list);
        }
    }

    /// Hidden in config.yaml or with `d`, lower-cased.
    fn hidden_repos(&self, cfg: &GithubConfig) -> Vec<String> {
        let mut all: Vec<String> = cfg
            .hidden_repos
            .iter()
            .chain(self.runtime_hidden().iter())
            .map(|r| r.trim().to_lowercase())
            .filter(|r| !r.is_empty())
            .collect();
        all.sort();
        all.dedup();
        all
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
                self.set_header(vec![
                    back_item("GitHub"),
                    panel_item("__panel", "Could not load this page", e.clone(), "󰅚")
                        .with_meta("keys", format_keys(&[("r", "try again")])),
                    refresh_chip(),
                ]);
                return vec![ModuleItem::new("failed", e.clone())
                    .with_subtitle("r tries again · Esc goes back")
                    .with_icon("󰅚")];
            }
            _ => {
                self.set_header(vec![
                    back_item("GitHub"),
                    hero_item(
                        "__hero",
                        format!("{}#{}", target.repo, target.number),
                        "Loading from GitHub…",
                        if target.kind == Kind::Pr {
                            PR_ICON
                        } else {
                            ISSUE_ICON
                        },
                    )
                    .with_meta("eyebrow", "GitHub · Loading")
                    .with_meta("scanning", "1")
                    .with_meta("on", "1"),
                    refresh_chip(),
                ]);
                return vec![ModuleItem::new("loading", "Loading…")
                    .with_subtitle(format!("{}#{}", target.repo, target.number))
                    .with_icon("󰔟")];
            }
        };
        let me = self.shared.me.lock().ok().and_then(|m| m.clone());
        let is_pr = target.kind == Kind::Pr;
        let url = str_at(v, &["url"]).to_string();
        let state = str_at(v, &["state"]);
        let author = str_at(v, &["author", "login"]).to_string();
        let mine = me.as_deref() == Some(author.as_str());
        let draft = v["isDraft"].as_bool().unwrap_or(false);

        let check_list = if is_pr {
            checks(&v["statusCheckRollup"])
        } else {
            Vec::new()
        };
        let (checks_label, checks_failed) = checks_summary(&check_list);
        let sec = if is_pr { "Pull request" } else { "Issue" };
        let info = |id: &str, key: &str, value: String, icon: &str| {
            detail_item(id, key, value.clone(), icon, sec).with_meta("copy", value)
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
            let list = check_list;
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
                .with_meta("keys", format_keys(&[("↵", "run")]))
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
        let review = review_decision(str_at(v, &["reviewDecision"]));
        let conflicts = is_pr && str_at(v, &["mergeable"]) == "CONFLICTING";
        let problem =
            checks_failed || conflicts || review.is_some_and(|(_, s)| s == BadgeStyle::Danger);
        let comment_count = v["comments"].as_array().map_or(0, Vec::len);
        let branch = if is_pr {
            format!(
                "{} → {}",
                str_at(v, &["headRefName"]),
                str_at(v, &["baseRefName"])
            )
        } else {
            format!("{comment_count} comments")
        };
        let (last_key, last_val) = if is_pr {
            ("Branch", branch)
        } else {
            ("Comments", branch)
        };
        let mut sub = vec![
            format!("{}#{}", target.repo, target.number),
            format!("opened {}", ago(str_at(v, &["createdAt"]))),
            format!("updated {}", ago(str_at(v, &["updatedAt"]))),
        ];
        if let Some((label, _)) = review {
            sub.push(label.to_string());
        }
        let mut header = vec![
            back_item("GitHub"),
            hero_item(
                "__hero",
                str_at(v, &["title"]).to_string(),
                sub.join(" · "),
                if is_pr { PR_ICON } else { ISSUE_ICON },
            )
            .with_meta("eyebrow", format!("{sec} · {state_label}"))
            .with_meta("on", bit(open))
            .with_meta("connected", bit(open && !problem && !draft))
            .with_meta("tone", if problem { "warning" } else { "" })
            .with_meta(
                "facts",
                format_facts(&[
                    ("Status", state_label),
                    (
                        if is_pr { "Checks" } else { "Labels" },
                        &if is_pr {
                            checks_label.clone()
                        } else {
                            labels.len().to_string()
                        },
                    ),
                    ("Author", &author),
                    (last_key, &last_val),
                ]),
            )
            .with_badge(state_label, state_style),
            chip_item(
                "__k:open",
                'o',
                "Open",
                "In your browser",
                ICON_BROWSER,
                false,
            )
            .with_meta("url", url.clone()),
            chip_item(
                "__k:comment",
                'c',
                "Comment",
                "Write a reply",
                ICON_COMMENT,
                false,
            ),
        ];
        if is_pr && open && !mine {
            header.push(chip_item(
                "__k:approve",
                'a',
                "Approve",
                "Submit a review",
                ICON_CHECK,
                false,
            ));
        }
        if state != "MERGED" {
            header.push(
                chip_item(
                    if open { "__k:close" } else { "__k:reopen" },
                    'x',
                    if open { "Close" } else { "Reopen" },
                    "Asks first",
                    if open { ICON_CLOSE } else { "󰑐" },
                    false,
                )
                .with_meta("tone", if open { "danger" } else { "" }),
            );
        }
        header.push(refresh_chip());
        self.set_header(header);
        items
    }

    /// A header chip: `r` refresh, `s` jump, and on a detail page `o` `c` `a` `x`.
    fn chip(&self, kind: &str, url: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        if kind == "refresh" {
            match self.target() {
                Some(t) => self.fetch_detail(t),
                None => self.fetch_lists(ctx.config, true),
            }
            return ModuleOutcome::Refresh(Some("Fetching from GitHub…".to_string()));
        }
        if kind == "jump" {
            return ModuleOutcome::Prompt {
                prompt: "Open (owner/repo#12 or a GitHub link):".to_string(),
                secret: false,
                context_id: "jump".to_string(),
            };
        }
        let Some(target) = self.target() else {
            return ModuleOutcome::Stay(None);
        };
        match kind {
            "open" => open_url(url),
            "comment" => ModuleOutcome::Prompt {
                prompt: format!("Comment on {}#{}:", target.repo, target.number),
                secret: false,
                context_id: "comment".to_string(),
            },
            "approve" => ModuleOutcome::Confirm {
                prompt: format!("Approve {}#{}? [y/N]", target.repo, target.number),
                action_id: "approve".to_string(),
            },
            "close" | "reopen" => ModuleOutcome::Confirm {
                prompt: format!(
                    "{} {}#{}? [y/N]",
                    if kind == "close" { "Close" } else { "Reopen" },
                    target.repo,
                    target.number
                ),
                action_id: kind.to_string(),
            },
            _ => ModuleOutcome::Stay(None),
        }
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

const ICON_GITHUB: &str = "\u{f09b}";
const ICON_REFRESH: &str = "󰑓";
const ICON_BROWSER: &str = "󰖟";
const ICON_COMMENT: &str = "󰆉";
const ICON_CHECK: &str = "󰄬";
const ICON_CLOSE: &str = "󰅙";
const ICON_JUMP: &str = "󰍉";

/// Tallies for the list page's hero card.
#[derive(Default)]
struct Counts {
    prs: usize,
    issues: usize,
    reviews: usize,
    drafts: usize,
    repos: std::collections::BTreeSet<String>,
}

fn since(t: Instant) -> String {
    match t.elapsed().as_secs() {
        0..=9 => "just now".to_string(),
        s @ 10..=59 => format!("{s}s ago"),
        s @ 60..=3599 => format!("{}m ago", s / 60),
        s => format!("{}h ago", s / 3600),
    }
}

fn refresh_chip() -> ModuleItem {
    chip_item(
        "__k:refresh",
        'r',
        "Refresh",
        "Fetch from GitHub again",
        ICON_REFRESH,
        false,
    )
}

/// Hero card (inbox summary) and chips for the pull request / issue lists.
fn lists_header(
    counts: &Counts,
    loading: bool,
    failed: bool,
    loaded_at: Option<Instant>,
    me: Option<String>,
) -> Vec<ModuleItem> {
    let status = if loading {
        "Syncing…".to_string()
    } else if failed {
        "Error".to_string()
    } else if let Some(t) = loaded_at {
        format!("Synced {}", since(t))
    } else {
        "Not loaded".to_string()
    };
    let (badge, style) = if loading {
        ("Syncing…".to_string(), BadgeStyle::Accent)
    } else if failed {
        ("Error".to_string(), BadgeStyle::Warning)
    } else if counts.reviews > 0 {
        (format!("{} to review", counts.reviews), BadgeStyle::Accent)
    } else {
        ("Up to date".to_string(), BadgeStyle::Active)
    };
    let sub = if counts.prs + counts.issues == 0 {
        if loading {
            "Asking GitHub through the gh CLI…".to_string()
        } else {
            "Nothing open · add repositories to watch under github.repos".to_string()
        }
    } else {
        let mut parts = Vec::new();
        if counts.reviews > 0 {
            parts.push(format!("{} awaiting your review", counts.reviews));
        }
        if counts.drafts > 0 {
            parts.push(format!("{} drafts", counts.drafts));
        }
        parts.push("Tab switches pull requests / issues".to_string());
        parts.join(" · ")
    };
    let hero = hero_item(
        "__hero",
        me.map_or_else(|| "GitHub".to_string(), |m| format!("@{m}")),
        sub,
        ICON_GITHUB,
    )
    .with_meta(
        "eyebrow",
        if loading {
            "GitHub · Syncing"
        } else {
            "GitHub"
        },
    )
    .with_meta("on", "1")
    .with_meta("scanning", if loading { "1" } else { "0" })
    .with_meta("tone", if failed { "warning" } else { "" })
    .with_meta(
        "facts",
        format_facts(&[
            ("PRs", &counts.prs.to_string()),
            ("Issues", &counts.issues.to_string()),
            ("Repos", &counts.repos.len().to_string()),
            ("Status", &status),
        ]),
    )
    .with_badge(badge, style);

    vec![
        hero,
        refresh_chip(),
        chip_item(
            "__k:jump",
            's',
            "Jump to",
            "owner/repo#12 or a link",
            ICON_JUMP,
            false,
        ),
    ]
}

/// Short summary of a pull request's checks, and whether any failed.
fn checks_summary(list: &[(String, &'static str, BadgeStyle)]) -> (String, bool) {
    if list.is_empty() {
        return ("None".to_string(), false);
    }
    let failed = list.iter().filter(|c| c.1 == "Failed").count();
    let running = list.iter().filter(|c| c.1 == "Running").count();
    if failed > 0 {
        (format!("{failed} failed"), true)
    } else if running > 0 {
        (format!("{running} running"), false)
    } else {
        (format!("{} passed", list.len()), false)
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
        'g'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["gh", "prs", "pr", "issues", "git"]
    }

    fn on_open(&self) {
        if let Ok(mut o) = self.open.lock() {
            *o = None;
        }
        self.showing_hidden.store(false, Ordering::SeqCst);
    }

    fn go_back(&self) -> bool {
        if let Ok(mut o) = self.open.lock() {
            if o.take().is_some() {
                return true;
            }
        }
        self.showing_hidden.swap(false, Ordering::SeqCst)
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.target() {
            Some(t) => Some(format!("{}#{}", t.repo, t.number)),
            None => self
                .showing_hidden
                .load(Ordering::SeqCst)
                .then(|| "Hidden repositories".to_string()),
        }
    }

    fn live_generation(&self) -> Option<u64> {
        Some(self.shared.generation.load(Ordering::SeqCst))
    }

    fn take_notice(&self) -> Option<(String, bool)> {
        let mut n = self.shared.notices.lock().ok()?;
        (!n.is_empty()).then(|| n.remove(0))
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header.lock().map(|h| h.clone()).unwrap_or_default()
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.target().is_some() {
            vec![
                ("j/k", "move"),
                ("Enter", "run / copy"),
                ("Space", "browser"),
                ("o", "open"),
                ("c", "comment"),
                ("r", "reload"),
                ("Esc", "back"),
            ]
        } else {
            vec![
                ("Tab", "PRs / issues"),
                ("/", "filter"),
                ("Enter", "open"),
                ("Space", "browser"),
                ("d", "hide repo"),
                ("s", "jump to"),
                ("r", "refresh"),
                ("Esc", "back"),
            ]
        }
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        match self.target() {
            Some(t) => self.detail_items(&t),
            None if self.showing_hidden.load(Ordering::SeqCst) => {
                self.hidden_items(&ctx.config.github)
            }
            None => {
                self.fetch_lists(ctx.config, false);
                self.list_items(&ctx.config.github)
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

        // Header chips (single keys above the list) arrive as `Select` on a `__k:` item.
        if action == ItemAction::Select {
            if let Some(kind) = item.id.strip_prefix("__k:") {
                return self.chip(kind, &url, ctx);
            }
        }

        if self.target().is_none() && self.showing_hidden.load(Ordering::SeqCst) {
            let Some(repo) = item.meta.get("unhide") else {
                return ModuleOutcome::Stay(None);
            };
            if !matches!(action, ItemAction::Select | ItemAction::Delete) {
                return ModuleOutcome::Stay(None);
            }
            let mut list = self.runtime_hidden();
            list.retain(|r| r != repo);
            self.set_runtime_hidden(list);
            return ModuleOutcome::Refresh(Some(format!("Showing {repo} again")));
        }

        let Some(target) = self.target() else {
            if action == ItemAction::Select && item.meta.contains_key("open-hidden") {
                self.showing_hidden.store(true, Ordering::SeqCst);
                return ModuleOutcome::Refresh(None);
            }
            return match (action, target_of(item)) {
                (ItemAction::Select, Some(t)) => self.open_target(t),
                (ItemAction::Toggle, Some(_)) => open_url(&url),
                (ItemAction::Delete, Some(t)) => {
                    let mut list = self.runtime_hidden();
                    if !list.iter().any(|r| r.eq_ignore_ascii_case(&t.repo)) {
                        list.push(t.repo.clone());
                        list.sort();
                    }
                    self.set_runtime_hidden(list);
                    ModuleOutcome::Refresh(Some(format!(
                        "Hid {} · the Hidden row at the bottom shows it again",
                        t.repo
                    )))
                }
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
        if context_id == "jump" {
            let input = input.trim();
            return match github::parse_ref(input) {
                Some((repo, number)) => self.open_target(Target {
                    kind: if input.contains("/issues/") {
                        Kind::Issue
                    } else {
                        Kind::Pr
                    },
                    repo,
                    number,
                }),
                None => ModuleOutcome::Error(format!(
                    "Expected owner/repo#12 or a GitHub link (got `{input}`)"
                )),
            };
        }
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

    fn item(repo: &str, n: u64, days_ago: i64) -> Item {
        Item {
            number: n,
            repository: github::Repo {
                name_with_owner: repo.into(),
            },
            updated_at: (chrono::Utc::now() - chrono::Duration::days(days_ago)).to_rfc3339(),
            ..Item::default()
        }
    }

    #[test]
    fn rows_are_deduped_sorted_by_repo_and_filtered() {
        let sections: Vec<Section> = vec![
            (
                "Yours".into(),
                Ok(vec![
                    item("b/two", 1, 1),
                    item("A/one", 2, 5),
                    item("c/old", 3, 400),
                ]),
            ),
            (
                "Assigned to you".into(),
                Ok(vec![
                    item("b/two", 1, 1),
                    item("a/one", 4, 2),
                    item("h/x", 5, 0),
                ]),
            ),
        ];
        let (rows, too_old, hidden) = collect_rows(
            &sections,
            &["h/x".to_string()],
            Some(chrono::Duration::days(183)),
        );
        let got: Vec<(String, u64, &str)> = rows
            .iter()
            .map(|(i, r)| (i.repository.name_with_owner.clone(), i.number, *r))
            .collect();
        assert_eq!(
            got,
            vec![
                ("a/one".to_string(), 4, "Assigned to you"),
                ("A/one".to_string(), 2, "Yours"),
                ("b/two".to_string(), 1, "Yours"),
            ]
        );
        assert_eq!((too_old, hidden), (1, 1));
        // Without an age limit the old one stays.
        assert_eq!(collect_rows(&sections, &[], None).0.len(), 5);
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

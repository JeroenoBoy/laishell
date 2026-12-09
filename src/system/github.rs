//! GitHub through the `gh` CLI (which keeps the login): searches for pull requests and issues,
//! one pull request or issue in full, and a few write actions (comment, close / reopen,
//! approve, ready for review).

use crate::system::run_cmd;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pr,
    Issue,
}

impl Kind {
    fn cli(self) -> &'static str {
        match self {
            Kind::Pr => "pr",
            Kind::Issue => "issue",
        }
    }

    pub fn id(self) -> &'static str {
        self.cli()
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s {
            "pr" => Some(Kind::Pr),
            "issue" => Some(Kind::Issue),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Login {
    #[serde(default)]
    pub login: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repo {
    #[serde(default)]
    pub name_with_owner: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Label {
    #[serde(default)]
    pub name: String,
}

/// One search result.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub number: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub repository: Repo,
    #[serde(default)]
    pub author: Login,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub labels: Vec<Label>,
    #[serde(default)]
    pub is_draft: bool,
    #[serde(default)]
    pub comments_count: u64,
}

/// Turns `gh` failures into something to act on.
fn friendly(err: String) -> String {
    if err.contains("Failed to run `gh`") {
        "The GitHub CLI (gh) is not installed".to_string()
    } else if err.contains("auth login") || err.contains("not logged") {
        "Not logged in to GitHub: run `gh auth login` in a terminal".to_string()
    } else {
        err.lines().next().unwrap_or(&err).to_string()
    }
}

/// `gh search prs|issues <qualifiers> --state open`.
pub fn search(kind: Kind, qualifiers: &[String], limit: usize) -> Result<Vec<Item>, String> {
    let fields = match kind {
        Kind::Pr => "number,title,repository,author,url,updatedAt,labels,isDraft,commentsCount",
        Kind::Issue => "number,title,repository,author,url,updatedAt,labels,commentsCount",
    };
    let sub = match kind {
        Kind::Pr => "prs",
        Kind::Issue => "issues",
    };
    let limit = limit.clamp(1, 100).to_string();
    let mut args = vec![
        "search", sub, "--state", "open", "--limit", &limit, "--json", fields,
    ];
    args.extend(qualifiers.iter().map(String::as_str));
    let out = run_cmd("gh", &args).map_err(friendly)?;
    let mut items: Vec<Item> = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(items)
}

/// Everything about one pull request or issue, as `gh … view --json` returns it.
pub fn view(kind: Kind, repo: &str, number: u64) -> Result<Value, String> {
    let fields = match kind {
        Kind::Pr => {
            "number,title,body,state,author,url,createdAt,updatedAt,labels,assignees,comments,\
             isDraft,reviewDecision,reviewRequests,reviews,statusCheckRollup,additions,\
             deletions,changedFiles,headRefName,baseRefName,mergeable"
        }
        Kind::Issue => {
            "number,title,body,state,author,url,createdAt,updatedAt,labels,assignees,comments"
        }
    };
    let n = number.to_string();
    let out = run_cmd(
        "gh",
        &[kind.cli(), "view", &n, "-R", repo, "--json", fields],
    )
    .map_err(friendly)?;
    serde_json::from_str(&out).map_err(|e| e.to_string())
}

pub fn comment(kind: Kind, repo: &str, number: u64, body: &str) -> Result<(), String> {
    let n = number.to_string();
    run_cmd(
        "gh",
        &[kind.cli(), "comment", &n, "-R", repo, "--body", body],
    )
    .map(|_| ())
    .map_err(friendly)
}

/// Closes (`close = true`) or reopens.
pub fn set_open(kind: Kind, repo: &str, number: u64, close: bool) -> Result<(), String> {
    let n = number.to_string();
    let verb = if close { "close" } else { "reopen" };
    run_cmd("gh", &[kind.cli(), verb, &n, "-R", repo])
        .map(|_| ())
        .map_err(friendly)
}

pub fn approve(repo: &str, number: u64) -> Result<(), String> {
    let n = number.to_string();
    run_cmd("gh", &["pr", "review", &n, "-R", repo, "--approve"])
        .map(|_| ())
        .map_err(friendly)
}

pub fn mark_ready(repo: &str, number: u64) -> Result<(), String> {
    let n = number.to_string();
    run_cmd("gh", &["pr", "ready", &n, "-R", repo])
        .map(|_| ())
        .map_err(friendly)
}

/// The logged-in user (for "is this mine?").
pub fn whoami() -> Option<String> {
    run_cmd("gh", &["api", "user", "--jq", ".login"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `owner/repo#12`, `owner/repo/pull/12` or a github.com URL → `(repo, number)`.
pub fn parse_ref(s: &str) -> Option<(String, u64)> {
    let s = s
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("github.com/")
        .trim_end_matches('/');
    if let Some((repo, n)) = s.split_once('#') {
        let n = n.parse().ok()?;
        return repo.contains('/').then(|| (repo.to_string(), n));
    }
    let parts: Vec<&str> = s.split('/').collect();
    match parts.as_slice() {
        [owner, name, "pull" | "pulls" | "issues", n, ..] => {
            Some((format!("{owner}/{name}"), n.parse().ok()?))
        }
        _ => None,
    }
}

/// `3m ago`, `5h ago`, `2d ago`, or the date for anything older than a month.
pub fn ago(timestamp: &str) -> String {
    let Ok(t) = chrono::DateTime::parse_from_rfc3339(timestamp) else {
        return String::new();
    };
    let secs = (chrono::Utc::now() - t.with_timezone(&chrono::Utc))
        .num_seconds()
        .max(0);
    match secs {
        s if s < 60 => "just now".to_string(),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86_400 => format!("{}h ago", s / 3600),
        s if s < 30 * 86_400 => format!("{}d ago", s / 86_400),
        _ => t.format("%Y-%m-%d").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_references_and_urls() {
        assert_eq!(parse_ref("cli/cli#42"), Some(("cli/cli".into(), 42)));
        assert_eq!(
            parse_ref("https://github.com/cli/cli/pull/7/files"),
            Some(("cli/cli".into(), 7))
        );
        assert_eq!(
            parse_ref("github.com/a/b/issues/3"),
            Some(("a/b".into(), 3))
        );
        assert_eq!(parse_ref("#3"), None);
        assert_eq!(parse_ref("hello"), None);
    }

    #[test]
    fn search_results_parse() {
        let raw = r#"[{"number":16,"title":"configure stomp","repository":{"name":"gw","nameWithOwner":"o/gw"},
            "author":{"login":"me"},"url":"u","updatedAt":"2026-12-09T18:20:15Z","labels":[{"name":"bug"}],
            "isDraft":true,"commentsCount":2}]"#;
        let items: Vec<Item> = serde_json::from_str(raw).unwrap();
        assert_eq!(items[0].repository.name_with_owner, "o/gw");
        assert!(items[0].is_draft);
        assert_eq!(items[0].labels[0].name, "bug");
    }
}

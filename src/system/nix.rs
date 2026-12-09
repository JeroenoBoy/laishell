//! Nixpkgs packages, NixOS options and flakes, searched through the Elasticsearch backend
//! behind search.nixos.org (the same one its web page uses). Requests go through `curl`.

use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

const BACKEND: &str = "https://search.nixos.org/backend";
/// Public read-only credentials the search.nixos.org page itself sends.
const AUTH: &str = "aWVSALXpZv:X8gPHnzL52wFEekuxsfQ9cSh";

/// Index aliases on the backend, e.g. `latest-53-nixos-unstable` and `latest-53-group-manual`.
#[derive(Debug, Clone, Default)]
pub struct Indexes {
    /// `(channel, alias)`, newest schema version per channel: `unstable` first, then releases
    /// newest first.
    pub channels: Vec<(String, String)>,
    pub flakes: Option<String>,
}

impl Indexes {
    pub fn alias(&self, channel: &str) -> Option<&str> {
        self.channels
            .iter()
            .find(|(c, _)| c == channel)
            .map(|(_, a)| a.as_str())
    }
}

/// A flake a package or option comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct FlakeRef {
    pub name: String,
    pub description: String,
    /// Flake reference for `nix run` / inputs, e.g. `github:hyprwm/hyprland`.
    pub url: String,
    /// Web page of the repository, when it has one.
    pub web: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Package {
    pub attr: String,
    pub pname: String,
    pub version: String,
    pub description: String,
    pub long_description: String,
    pub homepage: Vec<String>,
    pub programs: Vec<String>,
    pub licenses: Vec<String>,
    /// `pkgs/applications/…/default.nix:42`
    pub position: Option<String>,
    pub nixos_modules: Vec<String>,
    pub main_program: Option<String>,
    pub flake: Option<FlakeRef>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NixOption {
    pub name: String,
    pub description: String,
    pub kind: String,
    pub default: Option<String>,
    pub example: Option<String>,
    /// `nixos/modules/…/sshd.nix`
    pub source: Option<String>,
    pub flake: Option<FlakeRef>,
}

fn curl(path: &str, body: Option<&Value>) -> Result<String, String> {
    let url = format!("{BACKEND}/{path}");
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "--fail-with-body", "--max-time", "15", "-u", AUTH])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if body.is_some() {
        cmd.args([
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
        ]);
    }
    cmd.arg(&url);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not run curl: {e}"))?;
    if let (Some(body), Some(mut stdin)) = (body, child.stdin.take()) {
        stdin
            .write_all(body.to_string().as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "search.nixos.org did not answer".to_string()
        } else {
            format!("search.nixos.org: {err}")
        })
    }
}

/// Finds the current index aliases (their schema number goes up every few months).
pub fn discover() -> Result<Indexes, String> {
    parse_aliases(&curl("_cat/aliases?h=alias", None)?)
}

fn parse_aliases(text: &str) -> Result<Indexes, String> {
    // (version, channel, alias)
    let mut best: Vec<(u32, String, String)> = Vec::new();
    let mut flakes: Option<(u32, String)> = None;
    for alias in text.split_whitespace() {
        let Some(rest) = alias.strip_prefix("latest-") else {
            continue;
        };
        let Some((ver, name)) = rest.split_once('-') else {
            continue;
        };
        let Ok(ver) = ver.parse::<u32>() else {
            continue;
        };
        if name == "group-manual" {
            if flakes.as_ref().is_none_or(|(v, _)| ver > *v) {
                flakes = Some((ver, alias.to_string()));
            }
            continue;
        }
        let Some(channel) = name.strip_prefix("nixos-") else {
            continue;
        };
        match best.iter_mut().find(|(_, c, _)| c == channel) {
            Some(entry) if ver > entry.0 => *entry = (ver, channel.to_string(), alias.to_string()),
            Some(_) => {}
            None => best.push((ver, channel.to_string(), alias.to_string())),
        }
    }
    if best.is_empty() {
        return Err("search.nixos.org has no package index right now".to_string());
    }
    // Only channels on the newest schema are still updated.
    let newest = best.iter().map(|(v, _, _)| *v).max().unwrap_or(0);
    best.retain(|(v, _, _)| *v == newest);
    best.sort_by(|a, b| match (a.1.as_str(), b.1.as_str()) {
        ("unstable", _) => std::cmp::Ordering::Less,
        (_, "unstable") => std::cmp::Ordering::Greater,
        (x, y) => y.cmp(x),
    });
    Ok(Indexes {
        channels: best.into_iter().map(|(_, c, a)| (c, a)).collect(),
        flakes: flakes.map(|(_, a)| a),
    })
}

/// The search.nixos.org query: exact and prefix matches on names win, then words anywhere.
fn query(kind: &str, text: &str, size: usize) -> Value {
    let (fields, name_field): (&[&str], &str) = if kind == "package" {
        (
            &[
                "package_attr_name^9",
                "package_attr_name.*^5.4",
                "package_programs^9",
                "package_programs.*^5.4",
                "package_pname^6",
                "package_pname.*^3.6",
                "package_description^1.3",
                "package_description.*^0.78",
                "package_longDescription^1",
                "package_longDescription.*^0.6",
                "flake_name^0.5",
                "flake_name.*^0.3",
            ],
            "package_attr_name",
        )
    } else {
        (
            &[
                "option_name^6",
                "option_name.*^3.6",
                "option_description^1",
                "option_description.*^0.6",
                "flake_name^0.5",
                "flake_name.*^0.3",
            ],
            "option_name",
        )
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut queries = vec![json!({
        "multi_match": {
            "type": "cross_fields",
            "query": text,
            "analyzer": "whitespace",
            "auto_generate_synonyms_phrase_query": false,
            "operator": "and",
            "_name": "multi_match",
            "fields": fields,
        }
    })];
    for w in &words {
        queries.push(json!({
            "wildcard": { name_field: { "value": format!("*{w}*"), "case_insensitive": true } }
        }));
    }
    json!({
        "from": 0,
        "size": size,
        "sort": [{ "_score": "desc" }, { name_field: "asc" }],
        "_source": { "excludes": ["package_platforms", "package_maintainers", "package_teams"] },
        "query": {
            "bool": {
                "filter": [{ "term": { "type": { "value": kind } } }],
                "must": [{ "dis_max": { "tie_breaker": 0.7, "queries": queries } }],
            }
        }
    })
}

fn hits(raw: &str) -> Result<Vec<Value>, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("Bad answer: {e}"))?;
    Ok(v["hits"]["hits"]
        .as_array()
        .map(|a| a.iter().map(|h| h["_source"].clone()).collect())
        .unwrap_or_default())
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

fn opt_s(v: &Value) -> Option<String> {
    Some(s(v)).filter(|t| !t.is_empty())
}

fn list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn flake_ref(src: &Value) -> Option<FlakeRef> {
    let name = opt_s(&src["flake_name"])?;
    let r = &src["flake_resolved"];
    let (owner, repo) = (s(&r["owner"]), s(&r["repo"]));
    let (url, web) = match s(&r["type"]).as_str() {
        "github" => (
            format!("github:{owner}/{repo}"),
            Some(format!("https://github.com/{owner}/{repo}")),
        ),
        "gitlab" => (
            format!("gitlab:{owner}/{repo}"),
            Some(format!("https://gitlab.com/{owner}/{repo}")),
        ),
        "sourcehut" => (
            format!("sourcehut:{owner}/{repo}"),
            Some(format!("https://git.sr.ht/{owner}/{repo}")),
        ),
        _ => {
            let u = s(&r["url"]);
            let web = u
                .strip_prefix("git+")
                .unwrap_or(&u)
                .starts_with("http")
                .then(|| u.trim_start_matches("git+").to_string());
            (u, web)
        }
    };
    Some(FlakeRef {
        name,
        description: s(&src["flake_description"]),
        url,
        web,
    })
}

fn package(src: &Value) -> Package {
    Package {
        attr: s(&src["package_attr_name"]),
        pname: s(&src["package_pname"]),
        version: s(&src["package_pversion"]),
        description: strip_html(&s(&src["package_description"])),
        long_description: strip_html(&s(&src["package_longDescription"])),
        homepage: list(&src["package_homepage"]),
        programs: list(&src["package_programs"]),
        licenses: list(&src["package_license_set"]),
        position: opt_s(&src["package_position"]),
        nixos_modules: list(&src["package_nixos_modules"]),
        main_program: opt_s(&src["package_mainProgram"]),
        flake: flake_ref(src),
    }
}

fn option(src: &Value) -> NixOption {
    NixOption {
        name: s(&src["option_name"]),
        description: strip_html(&s(&src["option_description"])),
        kind: s(&src["option_type"]),
        default: opt_s(&src["option_default"]).map(|t| strip_html(&t)),
        example: opt_s(&src["option_example"]).map(|t| strip_html(&t)),
        source: opt_s(&src["option_source"]),
        flake: flake_ref(src),
    }
}

pub fn search_packages(index: &str, text: &str, size: usize) -> Result<Vec<Package>, String> {
    let raw = curl(
        &format!("{index}/_search"),
        Some(&query("package", text, size)),
    )?;
    Ok(hits(&raw)?.iter().map(package).collect())
}

pub fn search_options(index: &str, text: &str, size: usize) -> Result<Vec<NixOption>, String> {
    let raw = curl(
        &format!("{index}/_search"),
        Some(&query("option", text, size)),
    )?;
    Ok(hits(&raw)?.iter().map(option).collect())
}

/// Turns the rendered HTML of descriptions (`<rendered-html><p>…`) into plain text: paragraphs
/// become blank lines, list items get a bullet, entities are decoded.
pub fn strip_html(text: &str) -> String {
    if !text.contains('<') && !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let tag = rest[start + 1..start + end].trim().to_ascii_lowercase();
        let name = tag
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        match (tag.starts_with('/'), name) {
            (false, "li") => out.push_str("\n• "),
            (true, "p" | "pre" | "ul" | "ol" | "dl") | (false, "br") => out.push('\n'),
            (false, "p" | "pre") if !out.is_empty() && !out.ends_with('\n') => out.push('\n'),
            _ => {}
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    let decoded = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    // Collapse runs of blank lines.
    let mut lines: Vec<&str> = Vec::new();
    for line in decoded.lines().map(str::trim_end) {
        if line.trim().is_empty() && lines.last().is_none_or(|l| l.trim().is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

/// Nixpkgs branch a channel follows (`unstable` → `nixos-unstable`).
pub fn branch(channel: &str) -> String {
    format!("nixos-{channel}")
}

/// GitHub link to a file in nixpkgs, with `path:line` turned into an anchor.
pub fn source_url(channel: &str, position: &str) -> String {
    let (path, line) = match position.rsplit_once(':') {
        Some((p, l)) if l.chars().all(|c| c.is_ascii_digit()) && !l.is_empty() => (p, Some(l)),
        _ => (position, None),
    };
    let mut url = format!(
        "https://github.com/NixOS/nixpkgs/blob/{}/{path}",
        branch(channel)
    );
    if let Some(l) = line {
        url.push_str(&format!("#L{l}"));
    }
    url
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// search.nixos.org page for a result (`kind` is `packages`, `options` or `flakes`).
pub fn web_url(kind: &str, channel: &str, query: &str, show: Option<&str>) -> String {
    let mut url = format!(
        "https://search.nixos.org/{kind}?channel={}&query={}",
        encode(channel),
        encode(query)
    );
    if kind == "flakes" {
        url = format!("https://search.nixos.org/flakes?query={}", encode(query));
    }
    if let Some(s) = show {
        url.push_str(&format!("&show={}", encode(s)));
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_newest_alias_per_channel() {
        let idx = parse_aliases(
            ".kibana latest-45-nixos-unstable latest-48-nixos-25.11 latest-53-nixos-26.05 \
             latest-53-group-manual latest-52-group-manual latest-53-nixos-unstable \
             latest-53-nixos-26.11 latest-53-images",
        )
        .unwrap();
        let channels: Vec<&str> = idx.channels.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(channels, vec!["unstable", "26.11", "26.05"]);
        assert_eq!(idx.alias("unstable"), Some("latest-53-nixos-unstable"));
        assert_eq!(idx.flakes.as_deref(), Some("latest-53-group-manual"));
    }

    #[test]
    fn html_descriptions_become_text() {
        assert_eq!(
            strip_html(
                "<rendered-html><p>Whether to enable &lt;b&gt; the\nthing.</p>\n</rendered-html>"
            ),
            "Whether to enable <b> the\nthing."
        );
        assert_eq!(
            strip_html("<p>One</p><ul><li>a</li><li>b</li></ul><p>Two</p>"),
            "One\n\n• a\n• b\nTwo"
        );
        assert_eq!(strip_html("plain"), "plain");
    }

    #[test]
    fn links() {
        assert_eq!(
            source_url("unstable", "pkgs/a/default.nix:42"),
            "https://github.com/NixOS/nixpkgs/blob/nixos-unstable/pkgs/a/default.nix#L42"
        );
        assert_eq!(
            web_url("options", "26.05", "openssh enable", Some("services.openssh.enable")),
            "https://search.nixos.org/options?channel=26.05&query=openssh%20enable&show=services.openssh.enable"
        );
    }
}

/// Talks to search.nixos.org: `cargo test -- --ignored nix_live`.
#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore]
    fn nix_live_search() {
        let idx = discover().unwrap();
        let alias = idx.alias("unstable").unwrap();
        let pkgs = search_packages(alias, "firefox", 10).unwrap();
        assert_eq!(
            pkgs[0].attr,
            "firefox",
            "{:?}",
            pkgs.iter().map(|p| &p.attr).collect::<Vec<_>>()
        );
        let opts = search_options(alias, "openssh enable", 10).unwrap();
        assert!(opts.iter().any(|o| o.name == "services.openssh.enable"));
        let o = opts
            .iter()
            .find(|o| o.name == "services.openssh.enable")
            .unwrap();
        assert!(!o.description.contains('<'), "{}", o.description);
        let flakes = idx.flakes.as_deref().unwrap();
        let fp = search_packages(flakes, "hyprland", 10).unwrap();
        let f = fp.iter().find_map(|p| p.flake.clone()).unwrap();
        println!("{f:?}\n{}", o.description);
        for p in &pkgs[..3] {
            println!("{} {} — {}", p.attr, p.version, p.description);
        }
    }
}

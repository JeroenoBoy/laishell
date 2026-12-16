//! `N` — Nix search (`:nix <query>`): nixpkgs packages, NixOS options and flakes from
//! search.nixos.org. One search fills three tabs (`Tab` switches); `Enter` opens a result with
//! everything known about it plus actions: copy the attribute or option, `nix run` / `nix shell`
//! in a terminal, open the source, the homepage or the search.nixos.org page.
//!
//! Searches run on a worker thread; the overlay polls [`CommandModule::live_generation`].

use crate::config::Config;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::docker::{open_in_terminal, shell_quote};
use crate::system::nix::{self, FlakeRef, Indexes, NixOption, Package};
use crate::system::spawn_shell_detached;
use crate::ui::components::{
    back_item, chip_item, detail_item, format_facts, format_keys, hero_item, panel_item,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const RECENT_MAX: usize = 12;
const TAB_PACKAGES: &str = "Packages";
const TAB_OPTIONS: &str = "NixOS options";
const TAB_FLAKES: &str = "Flakes";

#[derive(Debug, Clone, PartialEq)]
enum View {
    Home,
    Results,
    Package { flake: bool, idx: usize },
    Option { flake: bool, idx: usize },
    Flake(String),
}

#[derive(Debug, Default)]
struct Results {
    query: String,
    channel: String,
    searching: bool,
    packages: Vec<Package>,
    options: Vec<NixOption>,
    flake_packages: Vec<Package>,
    flake_options: Vec<NixOption>,
    errors: Vec<String>,
}

#[derive(Default)]
struct Shared {
    results: Mutex<Results>,
    indexes: Mutex<Option<Indexes>>,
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
    }

    /// Cached index aliases; looked up once per run.
    fn indexes(&self) -> Result<Indexes, String> {
        if let Some(i) = self.indexes.lock().ok().and_then(|i| i.clone()) {
            return Ok(i);
        }
        let i = nix::discover()?;
        if let Ok(mut slot) = self.indexes.lock() {
            *slot = Some(i.clone());
        }
        Ok(i)
    }
}

pub struct NixModule {
    stack: Mutex<Vec<View>>,
    /// Channel chosen on the home page; `None` = `nix.channel` from config.yaml.
    channel: Mutex<Option<String>>,
    recent: Mutex<Vec<String>>,
    shared: Arc<Shared>,
    /// Header items (back pill, hero card, chips) of the page `items` last built.
    header: Mutex<Vec<ModuleItem>>,
}

impl Default for NixModule {
    fn default() -> Self {
        Self::new()
    }
}

fn info(id: &str, key: &str, value: &str, icon: &str, section: &str) -> ModuleItem {
    detail_item(id, key, value, icon, section).with_meta("copy", value)
}

fn action(id: &str, title: &str, sub: &str, icon: &str) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_section("Actions")
}

const ICON_NIX: &str = "󱄅";
const ICON_SEARCH: &str = "󰍉";
const ICON_PKG: &str = "󰏗";
const ICON_OPTION: &str = "󰒓";
const ICON_SHELL: &str = "󰆍";
const ICON_RUN: &str = "󰐊";
const ICON_WEB: &str = "󰖟";
const ICON_COPY: &str = "󰆏";
const ICON_REFRESH: &str = "󰑓";

/// Key hints for detail-page rows, from what Enter does on them (run, search, open or copy).
fn tag_keys(items: &mut [ModuleItem]) {
    for it in items {
        if it.meta.contains_key("view") || it.meta.contains_key("flake") {
            continue;
        }
        let what = if it.meta.contains_key("cmd") {
            "run"
        } else if it.meta.contains_key("search") {
            "search"
        } else if it.meta.get("url").is_some_and(|u| !u.is_empty()) {
            "open"
        } else if it.meta.contains_key("copy") {
            "copy"
        } else {
            continue;
        };
        it.meta
            .insert("keys".to_string(), format_keys(&[("↵", what)]));
    }
}

/// Long text as one row per line (lines wrapped at `width` characters), so nothing is cut off.
pub(crate) fn text_rows(
    prefix: &str,
    text: &str,
    icon: &str,
    section: &str,
    width: usize,
) -> Vec<ModuleItem> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        let indent: String = line.chars().take_while(|c| *c == ' ').collect();
        for word in line.split(' ').filter(|w| !w.is_empty()) {
            if !current.is_empty() && current.chars().count() + word.chars().count() + 1 > width {
                rows.push(std::mem::take(&mut current));
            }
            if current.is_empty() {
                current.push_str(&indent);
            } else {
                current.push(' ');
            }
            current.push_str(word);
        }
        rows.push(current);
    }
    while rows.last().is_some_and(|r| r.trim().is_empty()) {
        rows.pop();
    }
    rows.into_iter()
        .enumerate()
        .map(|(i, line)| {
            let title = if line.trim().is_empty() {
                " ".to_string()
            } else {
                line
            };
            ModuleItem::new(format!("{prefix}:{i}"), title)
                .with_icon(if i == 0 { icon } else { "" })
                .with_section(section)
                .with_meta("copy", text)
        })
        .collect()
}

fn short_type(kind: &str) -> String {
    let t = kind.trim();
    if t.chars().count() > 28 {
        let cut: String = t.chars().take(26).collect();
        format!("{cut}…")
    } else {
        t.to_string()
    }
}

fn first_line(text: &str) -> String {
    text.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .trim()
        .to_string()
}

impl NixModule {
    pub fn new() -> Self {
        Self {
            stack: Mutex::new(vec![View::Home]),
            channel: Mutex::new(None),
            recent: Mutex::new(Vec::new()),
            shared: Arc::new(Shared::default()),
            header: Mutex::new(Vec::new()),
        }
    }

    fn view(&self) -> View {
        self.stack
            .lock()
            .ok()
            .and_then(|s| s.last().cloned())
            .unwrap_or(View::Home)
    }

    fn set_gone_header(&self, title: &str) {
        self.set_header(vec![
            back_item(self.parent_title()),
            panel_item(
                "__panel",
                title,
                "Press Esc to go back and search again",
                ICON_NIX,
            ),
        ]);
    }

    fn set_header(&self, header: Vec<ModuleItem>) {
        *self.header.lock().unwrap_or_else(|e| e.into_inner()) = header;
    }

    /// Title of the page `Esc` returns to (for the back pill).
    fn parent_title(&self) -> String {
        let Ok(s) = self.stack.lock() else {
            return "Nix".to_string();
        };
        match s.len().checked_sub(2).and_then(|i| s.get(i)) {
            Some(View::Results) => "Results".to_string(),
            Some(View::Flake(n)) => n.clone(),
            Some(View::Package { .. }) => "Package".to_string(),
            Some(View::Option { .. }) => "Option".to_string(),
            _ => "Nix".to_string(),
        }
    }

    fn push(&self, v: View) {
        if let Ok(mut s) = self.stack.lock() {
            if s.last() != Some(&v) {
                s.push(v);
            }
        }
    }

    fn channel(&self, config: &Config) -> String {
        self.channel
            .lock()
            .ok()
            .and_then(|c| c.clone())
            .unwrap_or_else(|| config.nix.channel.clone())
    }

    /// Starts a search and shows its results page (filled in when the worker finishes).
    fn search(&self, query: &str, config: &Config) -> ModuleOutcome {
        let query = query.trim().to_string();
        if query.is_empty() {
            return ModuleOutcome::Stay(Some("Type something to search for".to_string()));
        }
        if let Ok(mut r) = self.recent.lock() {
            r.retain(|q| q != &query);
            r.insert(0, query.clone());
            r.truncate(RECENT_MAX);
        }
        let channel = self.channel(config);
        let size = config.nix.results.clamp(5, 200);
        if let Ok(mut r) = self.shared.results.lock() {
            *r = Results {
                query: query.clone(),
                channel: channel.clone(),
                searching: true,
                ..Results::default()
            };
        }
        if let Ok(mut s) = self.stack.lock() {
            *s = vec![View::Home, View::Results];
        }
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let outcome = run_search(&shared, &query, &channel, size);
            if let Ok(mut r) = shared.results.lock() {
                // A newer search replaced this one meanwhile.
                if r.query == query && r.channel == channel {
                    *r = outcome;
                }
            }
            shared.bump();
        });
        ModuleOutcome::Refresh(Some("Searching search.nixos.org…".to_string()))
    }

    fn home_items(&self, config: &Config) -> Vec<ModuleItem> {
        let channel = self.channel(config);
        let mut items = vec![
            ModuleItem::new("search", "Search…")
                .with_subtitle("Packages, NixOS options and flakes at once (:nix <query>)")
                .with_icon(ICON_SEARCH)
                .with_meta("keys", format_keys(&[("↵", "search"), ("s", "search")]))
                .with_section("Search"),
            ModuleItem::new("channel", "Channel")
                .with_subtitle("Which nixpkgs to search · h / l or Enter to change")
                .with_icon(ICON_NIX)
                .with_meta("keys", format_keys(&[("h/l", "change"), ("c", "next")]))
                .with_badge(channel.clone(), BadgeStyle::Accent)
                .with_section("Search"),
        ];
        let last_query = self
            .shared
            .results
            .lock()
            .ok()
            .filter(|r| !r.query.is_empty())
            .map(|r| r.query.clone());
        if let Some(q) = &last_query {
            items.push(
                ModuleItem::new("last", format!("Back to results for “{q}”"))
                    .with_icon("󰁯")
                    .with_meta("keys", format_keys(&[("↵", "open")]))
                    .with_section("Search"),
            );
        }
        let recent = self.recent.lock().map(|r| r.clone()).unwrap_or_default();
        for q in recent {
            items.push(
                ModuleItem::new(format!("recent:{q}"), q.clone())
                    .with_subtitle("Enter searches again · d forgets it")
                    .with_icon("󰋚")
                    .with_section("Recent searches")
                    .with_meta("keys", format_keys(&[("↵", "search"), ("d", "forget")]))
                    .with_meta("query", q),
            );
        }
        self.set_header(self.home_header(&channel, last_query.as_deref()));
        items
    }

    /// Hero card (channel, recent searches, index state) and the `s` / `c` chips for the home page.
    fn home_header(&self, channel: &str, last: Option<&str>) -> Vec<ModuleItem> {
        let recent = self.recent.lock().map_or(0, |r| r.len());
        let ready = self.shared.indexes.lock().is_ok_and(|i| i.is_some());
        let hero = hero_item(
            "__hero",
            "Nix search",
            "Packages, NixOS options and flakes from search.nixos.org",
            ICON_NIX,
        )
        .with_meta("eyebrow", format!("Nix · nixpkgs {channel}"))
        .with_meta("on", "1")
        .with_meta("connected", if ready { "1" } else { "0" })
        .with_meta("scanning", if ready { "0" } else { "1" })
        .with_meta(
            "facts",
            format_facts(&[
                ("Channel", channel),
                ("Recent", &recent.to_string()),
                ("Last search", last.unwrap_or("None")),
                ("Status", if ready { "Ready" } else { "Connecting…" }),
            ]),
        )
        .with_badge(channel.to_string(), BadgeStyle::Accent);
        vec![
            hero,
            chip_item(
                "__k:search",
                's',
                "Search",
                "Packages, options, flakes",
                ICON_SEARCH,
                false,
            ),
            chip_item(
                "__k:channel",
                'c',
                "Channel",
                format!("nixpkgs {channel} · next"),
                ICON_NIX,
                false,
            ),
        ]
    }

    fn result_items(&self) -> Vec<ModuleItem> {
        let Ok(r) = self.shared.results.lock() else {
            return Vec::new();
        };
        if r.searching {
            self.set_header(vec![
                back_item("Nix"),
                hero_item(
                    "__hero",
                    format!("“{}”", r.query),
                    format!("nixpkgs {} · packages, options and flakes", r.channel),
                    ICON_SEARCH,
                )
                .with_meta("eyebrow", "Nix · Searching")
                .with_meta("on", "1")
                .with_meta("scanning", "1")
                .with_meta(
                    "facts",
                    format_facts(&[
                        ("Packages", "…"),
                        ("Options", "…"),
                        ("Flakes", "…"),
                        ("Status", "Searching…"),
                    ]),
                )
                .with_badge("Searching…", BadgeStyle::Accent),
            ]);
            return vec![
                ModuleItem::new("searching", format!("Searching for “{}”…", r.query))
                    .with_subtitle(format!(
                        "nixpkgs {} · packages, options and flakes",
                        r.channel
                    ))
                    .with_icon("󰔟"),
            ];
        }
        let mut items = Vec::new();
        for (idx, p) in r.packages.iter().enumerate() {
            items.push(package_row(p, idx, false, TAB_PACKAGES, "󰏗"));
        }
        if !r.packages.is_empty() {
            items.push(more_row(
                "packages",
                &r.channel,
                &r.query,
                TAB_PACKAGES,
                "󰏗",
            ));
        }
        for (idx, o) in r.options.iter().enumerate() {
            items.push(option_row(o, idx, false, TAB_OPTIONS));
        }
        if !r.options.is_empty() {
            items.push(more_row("options", &r.channel, &r.query, TAB_OPTIONS, "󰒓"));
        }

        // Flakes: one row per flake, its matching packages and options inside.
        let mut flakes: Vec<(FlakeRef, usize, usize)> = Vec::new();
        let flake_refs = r
            .flake_packages
            .iter()
            .map(|p| (p.flake.clone(), true))
            .chain(r.flake_options.iter().map(|o| (o.flake.clone(), false)));
        for (f, is_pkg) in flake_refs {
            let Some(f) = f else { continue };
            match flakes.iter_mut().find(|(x, _, _)| x.name == f.name) {
                Some(entry) if is_pkg => entry.1 += 1,
                Some(entry) => entry.2 += 1,
                None => flakes.push((f, usize::from(is_pkg), usize::from(!is_pkg))),
            }
        }
        for (f, pkgs, opts) in &flakes {
            let mut counts = Vec::new();
            if *pkgs > 0 {
                counts.push(format!("{pkgs} pkg{}", if *pkgs == 1 { "" } else { "s" }));
            }
            if *opts > 0 {
                counts.push(format!(
                    "{opts} option{}",
                    if *opts == 1 { "" } else { "s" }
                ));
            }
            items.push(
                ModuleItem::new(format!("flake:{}", f.name), f.name.clone())
                    .with_subtitle(format!("{} · {}", f.url, f.description))
                    .with_icon("󱄅")
                    .with_badge(counts.join(" · "), BadgeStyle::Normal)
                    .with_search(format!("{} {} {}", f.name, f.url, f.description))
                    .with_meta("keys", format_keys(&[("↵", "open"), ("Space", "web")]))
                    .with_meta("tab", TAB_FLAKES)
                    .with_meta("tab_icon", "󱄅")
                    .with_meta("flake", f.name.clone())
                    .with_meta("copy", f.url.clone())
                    .with_meta("url", f.web.clone().unwrap_or_default()),
            );
        }
        if !flakes.is_empty() {
            items.push(more_row("flakes", &r.channel, &r.query, TAB_FLAKES, "󱄅"));
        }

        if items.is_empty() {
            let (title, sub) = if r.errors.is_empty() {
                (
                    format!("Nothing found for “{}”", r.query),
                    format!("nixpkgs {} · press Esc and try other words", r.channel),
                )
            } else {
                ("Search failed".to_string(), r.errors.join(" · "))
            };
            items.push(
                ModuleItem::new("empty", title)
                    .with_subtitle(sub)
                    .with_icon("󰅚"),
            );
        }

        let failed = !r.errors.is_empty();
        let (badge, style) = if failed {
            ("Failed".to_string(), BadgeStyle::Warning)
        } else {
            ("Done".to_string(), BadgeStyle::Active)
        };
        self.set_header(vec![
            back_item("Nix"),
            hero_item(
                "__hero",
                format!("“{}”", r.query),
                format!(
                    "nixpkgs {} · Tab switches packages / options / flakes",
                    r.channel
                ),
                ICON_SEARCH,
            )
            .with_meta("eyebrow", "Nix · Results")
            .with_meta("on", "1")
            .with_meta("tone", if failed { "warning" } else { "" })
            .with_meta(
                "facts",
                format_facts(&[
                    ("Packages", &r.packages.len().to_string()),
                    ("Options", &r.options.len().to_string()),
                    ("Flakes", &flakes.len().to_string()),
                ]),
            )
            .with_badge(badge, style),
            chip_item(
                "__k:again",
                'r',
                "Search again",
                format!("“{}”", r.query),
                ICON_REFRESH,
                false,
            ),
            chip_item(
                "__k:search",
                'n',
                "New search",
                "Another query",
                ICON_SEARCH,
                false,
            ),
        ]);
        items
    }

    fn package_detail(&self, flake: bool, idx: usize) -> Vec<ModuleItem> {
        let Ok(r) = self.shared.results.lock() else {
            return Vec::new();
        };
        let list = if flake {
            &r.flake_packages
        } else {
            &r.packages
        };
        let Some(p) = list.get(idx) else {
            self.set_gone_header("This package is no longer in the results");
            return Vec::new();
        };
        let mut items = Vec::new();
        let sec = "Package";
        let installable = match &p.flake {
            Some(f) => format!("{}#{}", f.url, p.attr),
            None => format!("nixpkgs#{}", p.attr),
        };
        let attr = if p.flake.is_some() {
            installable.clone()
        } else {
            format!("pkgs.{}", p.attr)
        };
        items.push(info("attr", "Attribute · Enter copies", &attr, "󰏗", sec));
        if !p.version.is_empty() {
            items.push(info("version", "Version", &p.version, "󰜢", sec));
        }
        if !p.programs.is_empty() {
            items.push(info(
                "programs",
                "Programs",
                &p.programs.join("  "),
                "󰆍",
                sec,
            ));
        }
        if !p.licenses.is_empty() {
            items.push(info("license", "License", &p.licenses.join(", "), "󰿃", sec));
        }
        for (i, h) in p.homepage.iter().enumerate() {
            items.push(
                info(&format!("home:{i}"), "Homepage · Enter opens", h, "󰖟", sec)
                    .with_meta("url", h.clone()),
            );
        }
        if let (Some(pos), None) = (&p.position, &p.flake) {
            items.push(
                info("source", "Source · Enter opens on GitHub", pos, "󰈮", sec)
                    .with_meta("url", nix::source_url(&r.channel, pos)),
            );
        }
        if let Some(f) = &p.flake {
            items.push(
                info("flake", "From flake", &f.url, "󱄅", sec)
                    .with_meta("url", f.web.clone().unwrap_or_default()),
            );
        }
        for m in &p.nixos_modules {
            items.push(
                ModuleItem::new(format!("module:{m}"), m.clone())
                    .with_subtitle("NixOS module · Enter searches its options")
                    .with_icon("󰒓")
                    .with_section(sec)
                    .with_meta("search", m.clone()),
            );
        }
        let desc = if p.long_description.is_empty() {
            p.description.clone()
        } else {
            format!("{}\n\n{}", p.description, p.long_description)
        };
        if !desc.trim().is_empty() {
            items.extend(text_rows("desc", &desc, "󰦨", "Description", 88));
        }

        items.push(
            action(
                "nix-shell",
                "Open nix-shell",
                &format!("{} · s", Self::shell_command(p)),
                "󱄅",
            )
            .with_meta("cmd", Self::shell_command(p)),
        );
        items.push(
            action(
                "copy-name",
                "Copy package name",
                &format!("{} · y", p.attr),
                "󰆏",
            )
            .with_meta("copy", p.attr.clone()),
        );
        let run_target = p
            .main_program
            .clone()
            .or_else(|| p.programs.first().cloned());
        if run_target.is_some() {
            items.push(
                action("run", "Run", &format!("nix run {installable}"), "󰐊")
                    .with_meta("cmd", format!("nix run {}", shell_quote(&installable))),
            );
        }
        items.push(
            action(
                "shell",
                "Try in a shell",
                &format!("nix shell {installable}"),
                "󰆍",
            )
            .with_meta("cmd", format!("nix shell {}", shell_quote(&installable))),
        );
        items.push(
            action("copy-installable", "Copy installable", &installable, "󰆏")
                .with_meta("copy", installable.clone()),
        );
        if p.flake.is_none() {
            items.push(
                action(
                    "web",
                    "Open on search.nixos.org",
                    "Full details in the browser · Space",
                    "󰖟",
                )
                .with_meta(
                    "url",
                    nix::web_url("packages", &r.channel, &p.attr, Some(&p.attr)),
                ),
            );
        }

        let homepage = p.homepage.first().cloned();
        let channel_fact = if p.flake.is_some() {
            "Flake".to_string()
        } else {
            r.channel.clone()
        };
        let programs = match p.programs.len() {
            0 => "None".to_string(),
            1 => p.programs[0].clone(),
            n => format!("{} +{}", p.programs[0], n - 1),
        };
        let licenses = if p.licenses.is_empty() {
            "Unknown".to_string()
        } else {
            p.licenses.join(", ")
        };
        let version = if p.version.is_empty() {
            "—".to_string()
        } else {
            p.version.clone()
        };
        let mut hero = hero_item(
            "__hero",
            p.attr.clone(),
            if p.description.is_empty() {
                p.pname.clone()
            } else {
                first_line(&p.description)
            },
            ICON_PKG,
        )
        .with_meta(
            "eyebrow",
            match &p.flake {
                Some(f) => format!("Package · {}", f.name),
                None => format!("Package · nixpkgs {}", r.channel),
            },
        )
        .with_meta("on", "1")
        .with_meta(
            "facts",
            format_facts(&[
                ("Version", &version),
                ("License", &licenses),
                ("Channel", &channel_fact),
                ("Programs", &programs),
            ]),
        );
        if !p.version.is_empty() {
            hero = hero.with_badge(p.version.clone(), BadgeStyle::Accent);
        }
        let mut header = vec![
            back_item(self.parent_title()),
            hero,
            chip_item(
                "__k:shell",
                's',
                "Shell",
                Self::shell_command(p),
                ICON_SHELL,
                false,
            )
            .with_meta("cmd", Self::shell_command(p)),
        ];
        if run_target.is_some() {
            header.push(
                chip_item(
                    "__k:run",
                    'r',
                    "Run",
                    format!("nix run {installable}"),
                    ICON_RUN,
                    false,
                )
                .with_meta("cmd", format!("nix run {}", shell_quote(&installable))),
            );
        }
        let home_url = homepage.or_else(|| {
            p.flake
                .is_none()
                .then(|| nix::web_url("packages", &r.channel, &p.attr, Some(&p.attr)))
        });
        if let Some(url) = home_url {
            header.push(
                chip_item(
                    "__k:homepage",
                    'o',
                    if p.homepage.is_empty() {
                        "Open page"
                    } else {
                        "Homepage"
                    },
                    url.clone(),
                    ICON_WEB,
                    false,
                )
                .with_meta("url", url),
            );
        }
        header.push(
            chip_item(
                "__k:copy",
                'y',
                "Copy name",
                p.attr.clone(),
                ICON_COPY,
                false,
            )
            .with_meta("copy", p.attr.clone()),
        );
        self.set_header(header);
        tag_keys(&mut items);
        items
    }

    fn option_detail(&self, flake: bool, idx: usize) -> Vec<ModuleItem> {
        let Ok(r) = self.shared.results.lock() else {
            return Vec::new();
        };
        let list = if flake { &r.flake_options } else { &r.options };
        let Some(o) = list.get(idx) else {
            self.set_gone_header("This option is no longer in the results");
            return Vec::new();
        };
        let mut items = Vec::new();
        let sec = "Option";
        items.push(info("name", "Name · Enter copies", &o.name, "󰒓", sec));
        if !o.kind.is_empty() {
            items.push(info("type", "Type", &o.kind, "󰊄", sec));
        }
        if let Some(src) = &o.source {
            let url = match &o.flake {
                Some(f) => f.web.clone().unwrap_or_default(),
                None => nix::source_url(&r.channel, src),
            };
            items.push(
                info("source", "Declared in · Enter opens", src, "󰈮", sec).with_meta("url", url),
            );
        }
        if let Some(f) = &o.flake {
            items.push(
                info("flake", "From flake", &f.url, "󱄅", sec)
                    .with_meta("url", f.web.clone().unwrap_or_default()),
            );
        }
        if !o.description.is_empty() {
            items.extend(text_rows("desc", &o.description, "󰦨", "Description", 88));
        }
        if let Some(d) = &o.default {
            items.extend(text_rows("default", d, "󰁔", "Default", 88));
        }
        if let Some(e) = &o.example {
            items.extend(text_rows("example", e, "󰙨", "Example", 88));
        }

        let value = o
            .example
            .clone()
            .or_else(|| o.default.clone())
            .unwrap_or_else(|| "…".to_string());
        let snippet = format!("{} = {};", o.name, value.trim_end().trim_end_matches(';'));
        items.push(
            action(
                "copy-snippet",
                "Copy as configuration",
                &first_line(&snippet),
                "󰆏",
            )
            .with_meta("copy", snippet.clone()),
        );
        if o.flake.is_none() {
            items.push(
                action(
                    "web",
                    "Open on search.nixos.org",
                    "Full details in the browser",
                    "󰖟",
                )
                .with_meta(
                    "url",
                    nix::web_url("options", &r.channel, &o.name, Some(&o.name)),
                ),
            );
        }

        let dash = |s: Option<&String>| {
            s.map(|t| first_line(t))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| "—".to_string())
        };
        let mut header = vec![
            back_item(self.parent_title()),
            hero_item(
                "__hero",
                o.name.clone(),
                first_line(&o.description),
                ICON_OPTION,
            )
            .with_meta(
                "eyebrow",
                match &o.flake {
                    Some(f) => format!("Option · {}", f.name),
                    None => format!("Option · nixpkgs {}", r.channel),
                },
            )
            .with_meta("on", "1")
            .with_meta(
                "facts",
                format_facts(&[
                    ("Type", if o.kind.is_empty() { "—" } else { &o.kind }),
                    ("Default", &dash(o.default.as_ref())),
                    ("Example", &dash(o.example.as_ref())),
                    (
                        "Channel",
                        if o.flake.is_some() {
                            "Flake"
                        } else {
                            &r.channel
                        },
                    ),
                ]),
            ),
            chip_item(
                "__k:snippet",
                'c',
                "Copy config",
                first_line(&snippet),
                ICON_COPY,
                false,
            )
            .with_meta("copy", snippet.clone()),
        ];
        if o.flake.is_none() {
            header.push(
                chip_item(
                    "__k:web",
                    'o',
                    "Open page",
                    "search.nixos.org",
                    ICON_WEB,
                    false,
                )
                .with_meta(
                    "url",
                    nix::web_url("options", &r.channel, &o.name, Some(&o.name)),
                ),
            );
        }
        self.set_header(header);
        tag_keys(&mut items);
        items
    }

    fn flake_detail(&self, name: &str) -> Vec<ModuleItem> {
        let Ok(r) = self.shared.results.lock() else {
            return Vec::new();
        };
        let flake = r
            .flake_packages
            .iter()
            .filter_map(|p| p.flake.as_ref())
            .chain(r.flake_options.iter().filter_map(|o| o.flake.as_ref()))
            .find(|f| f.name == name)
            .cloned();
        let Some(f) = flake else {
            self.set_gone_header("This flake is no longer in the results");
            return Vec::new();
        };
        let sec = "Flake";
        let mut items = vec![info(
            "url",
            "Flake reference · Enter copies",
            &f.url,
            "󱄅",
            sec,
        )];
        if let Some(web) = &f.web {
            items.push(
                info("repo", "Repository · Enter opens", web, "󰊤", sec)
                    .with_meta("url", web.clone()),
            );
        }
        if !f.description.is_empty() {
            items.extend(text_rows("desc", &f.description, "󰦨", sec, 88));
        }
        for (idx, p) in r.flake_packages.iter().enumerate() {
            if p.flake.as_ref().is_some_and(|x| x.name == name) {
                items.push(package_row(p, idx, true, "", "󰏗").with_section("Matching packages"));
            }
        }
        for (idx, o) in r.flake_options.iter().enumerate() {
            if o.flake.as_ref().is_some_and(|x| x.name == name) {
                items.push(option_row(o, idx, true, "").with_section("Matching options"));
            }
        }
        let input = format!("inputs.{}.url = \"{}\";", f.name, f.url);
        items.push(
            action("copy-input", "Copy as flake input", &input, "󰆏")
                .with_meta("copy", input.clone()),
        );
        items.push(
            action(
                "web",
                "Open on search.nixos.org",
                "Every package and option of this flake",
                "󰖟",
            )
            .with_meta("url", nix::web_url("flakes", &r.channel, &f.name, None)),
        );

        let pkg_count = r
            .flake_packages
            .iter()
            .filter(|p| p.flake.as_ref().is_some_and(|x| x.name == name))
            .count();
        let opt_count = r
            .flake_options
            .iter()
            .filter(|o| o.flake.as_ref().is_some_and(|x| x.name == name))
            .count();
        let page = nix::web_url("flakes", &r.channel, &f.name, None);
        let repo = f.web.clone().filter(|w| !w.is_empty()).unwrap_or(page);
        let header = vec![
            back_item(self.parent_title()),
            hero_item(
                "__hero",
                f.name.clone(),
                first_line(&f.description),
                ICON_NIX,
            )
            .with_meta("eyebrow", "Flake")
            .with_meta("on", "1")
            .with_meta(
                "facts",
                format_facts(&[
                    ("Packages", &pkg_count.to_string()),
                    ("Options", &opt_count.to_string()),
                    ("Reference", &f.url),
                    ("Channel", &r.channel),
                ]),
            ),
            chip_item(
                "__k:input",
                'c',
                "Copy input",
                format!("inputs.{}.url", f.name),
                ICON_COPY,
                false,
            )
            .with_meta("copy", input.clone()),
            chip_item("__k:web", 'o', "Open", repo.clone(), ICON_WEB, false).with_meta("url", repo),
        ];
        self.set_header(header);
        tag_keys(&mut items);
        items
    }

    /// The package a key acts on: the selected result row, or the package page being shown.
    fn package_for(&self, item: &ModuleItem) -> Option<Package> {
        let (flake, idx) = match self.view() {
            View::Package { flake, idx } => (flake, idx),
            View::Results if item.meta.get("view").map(String::as_str) == Some("package") => (
                item.meta.get("flake_item").map(String::as_str) == Some("1"),
                item.meta.get("idx")?.parse().ok()?,
            ),
            _ => return None,
        };
        let r = self.shared.results.lock().ok()?;
        let list = if flake {
            &r.flake_packages
        } else {
            &r.packages
        };
        list.get(idx).cloned()
    }

    /// `nix-shell -p <attr>` for nixpkgs; `nix shell <flake>#<attr>` for flake packages.
    fn shell_command(p: &Package) -> String {
        match &p.flake {
            Some(f) => format!(
                "nix shell {}",
                shell_quote(&format!("{}#{}", f.url, p.attr))
            ),
            None => format!("nix-shell -p {}", shell_quote(&p.attr)),
        }
    }

    /// `s`: a terminal in a shell with the package.
    fn open_shell(&self, p: &Package, config: &Config) -> ModuleOutcome {
        let cmd = Self::shell_command(p);
        match open_in_terminal(&config.terminal, &cmd, &cmd) {
            Ok(()) => ModuleOutcome::Close(Some(format!("Opening {cmd}"))),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    /// The package's page on search.nixos.org (nixpkgs only).
    fn package_url(&self, p: &Package) -> Option<String> {
        if p.flake.is_some() {
            return None;
        }
        let channel = self.shared.results.lock().ok()?.channel.clone();
        Some(nix::web_url("packages", &channel, &p.attr, Some(&p.attr)))
    }

    fn open_url(url: &str) -> ModuleOutcome {
        match spawn_shell_detached(&format!("xdg-open {}", shell_quote(url))) {
            Ok(()) => ModuleOutcome::Close(None),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    fn cycle_channel(&self, config: &Config, forward: bool) -> ModuleOutcome {
        let shared = Arc::clone(&self.shared);
        let indexes = match shared.indexes() {
            Ok(i) => i,
            Err(e) => return ModuleOutcome::Error(e),
        };
        let channels: Vec<&str> = indexes.channels.iter().map(|(c, _)| c.as_str()).collect();
        let current = self.channel(config);
        let pos = channels.iter().position(|c| *c == current);
        let n = channels.len();
        let next = match pos {
            Some(p) if forward => channels[(p + 1) % n],
            Some(p) => channels[(p + n - 1) % n],
            None => channels[0],
        };
        if let Ok(mut c) = self.channel.lock() {
            *c = Some(next.to_string());
        }
        ModuleOutcome::Refresh(Some(format!("Channel → nixpkgs {next}")))
    }
}

fn package_row(p: &Package, idx: usize, flake: bool, tab: &str, icon: &str) -> ModuleItem {
    let id = format!("pkg:{}:{idx}", if flake { "f" } else { "n" });
    let mut item = ModuleItem::new(id, p.attr.clone())
        .with_subtitle(if p.description.is_empty() {
            p.pname.clone()
        } else {
            p.description.clone()
        })
        .with_icon(icon)
        .with_search(format!(
            "{} {} {} {}",
            p.attr,
            p.pname,
            p.programs.join(" "),
            p.description
        ))
        .with_meta(
            "keys",
            format_keys(&[
                ("↵", "details"),
                ("s", "shell"),
                ("y", "copy"),
                ("Space", "web"),
            ]),
        )
        .with_meta("view", "package")
        .with_meta("flake_item", if flake { "1" } else { "0" })
        .with_meta("idx", idx.to_string())
        .with_meta("copy", p.attr.clone());
    if !p.version.is_empty() {
        item = item.with_badge(p.version.clone(), BadgeStyle::Normal);
    }
    if !tab.is_empty() {
        item = item.with_meta("tab", tab).with_meta("tab_icon", "󰏗");
    }
    item
}

fn option_row(o: &NixOption, idx: usize, flake: bool, tab: &str) -> ModuleItem {
    let id = format!("opt:{}:{idx}", if flake { "f" } else { "n" });
    let mut item = ModuleItem::new(id, o.name.clone())
        .with_subtitle(first_line(&o.description))
        .with_icon("󰒓")
        .with_search(format!("{} {}", o.name, o.description))
        .with_meta(
            "keys",
            format_keys(&[("↵", "details"), ("y", "copy"), ("Space", "web")]),
        )
        .with_meta("view", "option")
        .with_meta("flake_item", if flake { "1" } else { "0" })
        .with_meta("idx", idx.to_string())
        .with_meta("copy", o.name.clone());
    if !o.kind.is_empty() {
        item = item.with_badge(short_type(&o.kind), BadgeStyle::Normal);
    }
    if !tab.is_empty() {
        item = item.with_meta("tab", tab).with_meta("tab_icon", "󰒓");
    }
    item
}

fn more_row(kind: &str, channel: &str, query: &str, tab: &str, icon: &str) -> ModuleItem {
    ModuleItem::new(format!("more:{kind}"), "More on search.nixos.org")
        .with_subtitle("Every result, in the browser")
        .with_icon("󰖟")
        .with_meta("keys", format_keys(&[("↵", "open")]))
        .with_meta("tab", tab)
        .with_meta("tab_icon", icon)
        .with_meta("url", nix::web_url(kind, channel, query, None))
}

/// A finished search thread's results; its error is collected once.
fn take<T>(r: std::thread::Result<Result<Vec<T>, String>>, errors: &mut Vec<String>) -> Vec<T> {
    match r {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            if !errors.contains(&e) {
                errors.push(e);
            }
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}

fn run_search(shared: &Shared, query: &str, channel: &str, size: usize) -> Results {
    let mut out = Results {
        query: query.to_string(),
        channel: channel.to_string(),
        ..Results::default()
    };
    let indexes = match shared.indexes() {
        Ok(i) => i,
        Err(e) => {
            out.errors.push(e);
            return out;
        }
    };
    let Some(alias) = indexes.alias(channel).map(str::to_string) else {
        let known: Vec<&str> = indexes.channels.iter().map(|(c, _)| c.as_str()).collect();
        out.errors.push(format!(
            "No channel “{channel}” on search.nixos.org (there is {})",
            known.join(", ")
        ));
        return out;
    };
    let flakes = indexes.flakes.clone();
    std::thread::scope(|s| {
        let q = query;
        let a = alias.as_str();
        let pkgs = s.spawn(move || nix::search_packages(a, q, size));
        let opts = s.spawn(move || nix::search_options(a, q, size));
        let (fp, fo) = match flakes.as_deref() {
            Some(f) => (
                Some(s.spawn(move || nix::search_packages(f, q, size))),
                Some(s.spawn(move || nix::search_options(f, q, size))),
            ),
            None => (None, None),
        };
        let errors = &mut out.errors;
        out.packages = take(pkgs.join(), errors);
        out.options = take(opts.join(), errors);
        out.flake_packages = fp.map(|h| take(h.join(), errors)).unwrap_or_default();
        out.flake_options = fo.map(|h| take(h.join(), errors)).unwrap_or_default();
    });
    if !out.errors.is_empty() && !(out.packages.is_empty() && out.options.is_empty()) {
        shared.notice(out.errors.join(" · "), true);
    }
    out
}

impl CommandModule for NixModule {
    fn id(&self) -> &str {
        "nix"
    }

    fn name(&self) -> &str {
        "Nix Search"
    }

    fn description(&self) -> &str {
        "Nixpkgs packages, NixOS options & flakes (:nix <query>)"
    }

    fn icon(&self) -> &str {
        "󱄅"
    }

    fn key(&self) -> char {
        'N'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["nixpkgs", "nixos", "options", "flakes", "pkgs"]
    }

    fn on_open(&self) {
        if let Ok(mut s) = self.stack.lock() {
            s.truncate(1);
        }
        // Look up the index names early, so the first search and channel switch are quick.
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let _ = shared.indexes();
        });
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
        let r = self.shared.results.lock().ok()?;
        let parts: Vec<String> = stack
            .iter()
            .skip(1)
            .map(|v| match v {
                View::Home => String::new(),
                View::Results => format!("“{}”", r.query),
                View::Package { flake, idx } => {
                    let l = if *flake {
                        &r.flake_packages
                    } else {
                        &r.packages
                    };
                    l.get(*idx).map(|p| p.attr.clone()).unwrap_or_default()
                }
                View::Option { flake, idx } => {
                    let l = if *flake { &r.flake_options } else { &r.options };
                    l.get(*idx).map(|o| o.name.clone()).unwrap_or_default()
                }
                View::Flake(n) => n.clone(),
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(" › "))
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
        match self.view() {
            View::Home => vec![
                ("Enter", "search"),
                ("s", "search"),
                ("h/l/c", "channel"),
                ("d", "forget"),
                ("Esc", "back"),
            ],
            View::Results => vec![
                ("Tab", "packages / options / flakes"),
                ("/", "filter"),
                ("Enter", "details"),
                ("y", "copy name"),
                ("Space", "browser"),
                ("s", "nix-shell"),
                ("r", "search again"),
                ("n", "new search"),
                ("Esc", "back"),
            ],
            View::Package { .. } => vec![
                ("Enter", "copy / open / run"),
                ("s", "nix-shell"),
                ("r", "nix run"),
                ("o", "homepage"),
                ("y", "copy name"),
                ("Esc", "back"),
            ],
            _ => vec![
                ("j/k", "move"),
                ("Enter", "copy / open / run"),
                ("Ctrl-y", "copy"),
                ("Esc", "back"),
            ],
        }
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        match self.view() {
            View::Home => self.home_items(ctx.config),
            View::Results => self.result_items(),
            View::Package { flake, idx } => self.package_detail(flake, idx),
            View::Option { flake, idx } => self.option_detail(flake, idx),
            View::Flake(name) => self.flake_detail(&name),
        }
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
        let id = item.id.as_str();

        // Header chips that start a search or change the channel; the rest (`cmd`, `url`, `copy`
        // chips) act through the generic Select handling below.
        if action == ItemAction::Select {
            match id {
                "__k:search" => {
                    return ModuleOutcome::Prompt {
                        prompt: format!("Search nixpkgs {}:", self.channel(ctx.config)),
                        secret: false,
                        context_id: "search".to_string(),
                    }
                }
                "__k:channel" => return self.cycle_channel(ctx.config, true),
                "__k:again" => return self.activate(Some(item), ItemAction::Refresh, ctx),
                _ => {}
            }
        }

        // Home page
        if self.view() == View::Home {
            return match (action, id) {
                (ItemAction::Select | ItemAction::Toggle, "search") => ModuleOutcome::Prompt {
                    prompt: format!("Search nixpkgs {}:", self.channel(ctx.config)),
                    secret: false,
                    context_id: "search".to_string(),
                },
                (ItemAction::Select | ItemAction::Toggle | ItemAction::Increment, "channel") => {
                    self.cycle_channel(ctx.config, true)
                }
                (ItemAction::Decrement, "channel") => self.cycle_channel(ctx.config, false),
                (ItemAction::Select, "last") => {
                    self.push(View::Results);
                    ModuleOutcome::Refresh(None)
                }
                (ItemAction::Select, _) if item.meta.contains_key("query") => {
                    let q = item.meta["query"].clone();
                    self.search(&q, ctx.config)
                }
                (ItemAction::Delete, _) if item.meta.contains_key("query") => {
                    if let Ok(mut r) = self.recent.lock() {
                        r.retain(|q| Some(q) != item.meta.get("query"));
                    }
                    ModuleOutcome::Refresh(None)
                }
                _ => ModuleOutcome::Stay(None),
            };
        }

        // Package shortcuts on a result row and on a package's page:
        // y copies the name, Space opens it in the browser, s opens a nix-shell with it.
        if let Some(p) = self.package_for(item) {
            match action {
                ItemAction::Copy => {
                    return ModuleOutcome::CopyToClipboard {
                        message: format!("Copied {}", p.attr),
                        text: p.attr,
                    }
                }
                ItemAction::Shell => return self.open_shell(&p, ctx.config),
                ItemAction::Toggle if matches!(self.view(), View::Package { .. }) => {
                    return match self.package_url(&p) {
                        Some(url) => Self::open_url(&url),
                        None => ModuleOutcome::Stay(Some(
                            "Flake packages have no search.nixos.org page".to_string(),
                        )),
                    };
                }
                _ => {}
            }
        } else if action == ItemAction::Copy {
            // Options and flakes: y copies like Ctrl-y.
            return self.activate(Some(item), ItemAction::Increment, ctx);
        }

        match action {
            ItemAction::Refresh => {
                let q = self
                    .shared
                    .results
                    .lock()
                    .map(|r| r.query.clone())
                    .unwrap_or_default();
                if q.is_empty() {
                    ModuleOutcome::Stay(None)
                } else {
                    self.search(&q, ctx.config)
                }
            }
            // Ctrl-y / l: copy what the row stands for
            ItemAction::Increment => match item.meta.get("copy") {
                Some(text) => ModuleOutcome::CopyToClipboard {
                    text: text.clone(),
                    message: format!("Copied {}", first_line(text)),
                },
                None => ModuleOutcome::Stay(None),
            },
            // Space on a result: its page in the browser
            ItemAction::Toggle if self.view() == View::Results => {
                let url = match item.meta.get("view").map(String::as_str) {
                    Some(kind @ ("package" | "option")) => {
                        let r = self.shared.results.lock();
                        let channel = r.map(|r| r.channel.clone()).unwrap_or_default();
                        let name = item.meta.get("copy").cloned().unwrap_or_default();
                        if item.meta.get("flake_item").map(String::as_str) == Some("1") {
                            String::new()
                        } else {
                            nix::web_url(&format!("{kind}s"), &channel, &name, Some(&name))
                        }
                    }
                    _ => item.meta.get("url").cloned().unwrap_or_default(),
                };
                if url.is_empty() {
                    ModuleOutcome::Stay(Some("No web page for this one".to_string()))
                } else {
                    Self::open_url(&url)
                }
            }
            ItemAction::Select => {
                let flake = item.meta.get("flake_item").map(String::as_str) == Some("1");
                let idx = item.meta.get("idx").and_then(|i| i.parse().ok());
                match (item.meta.get("view").map(String::as_str), idx) {
                    (Some("package"), Some(idx)) => {
                        self.push(View::Package { flake, idx });
                        return ModuleOutcome::Refresh(None);
                    }
                    (Some("option"), Some(idx)) => {
                        self.push(View::Option { flake, idx });
                        return ModuleOutcome::Refresh(None);
                    }
                    _ => {}
                }
                if let Some(name) = item.meta.get("flake") {
                    self.push(View::Flake(name.clone()));
                    return ModuleOutcome::Refresh(None);
                }
                if let Some(q) = item.meta.get("search") {
                    let q = q.clone();
                    return self.search(&q, ctx.config);
                }
                if let Some(cmd) = item.meta.get("cmd") {
                    return match open_in_terminal(&ctx.config.terminal, &item.subtitle, cmd) {
                        Ok(()) => ModuleOutcome::Close(Some(format!("Running {}", item.subtitle))),
                        Err(e) => ModuleOutcome::Error(e),
                    };
                }
                if let Some(url) = item.meta.get("url").filter(|u| !u.is_empty()) {
                    return Self::open_url(url);
                }
                match item.meta.get("copy") {
                    Some(text) => ModuleOutcome::CopyToClipboard {
                        text: text.clone(),
                        message: format!("Copied {}", first_line(text)),
                    },
                    None => ModuleOutcome::Stay(None),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match context_id {
            "search" if input.trim().is_empty() => ModuleOutcome::Stay(Some("Cancelled".into())),
            "search" => self.search(input, ctx.config),
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn run_command(&self, args: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        self.search(args, ctx.config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_uses_nix_shell_for_nixpkgs_and_nix_shell_for_flakes() {
        let p = Package {
            attr: "ripgrep".into(),
            ..Package::default()
        };
        assert_eq!(NixModule::shell_command(&p), "nix-shell -p ripgrep");
        let f = Package {
            attr: "hyprland".into(),
            flake: Some(nix::FlakeRef {
                name: "hyprland".into(),
                description: String::new(),
                url: "github:hyprwm/hyprland".into(),
                web: None,
            }),
            ..Package::default()
        };
        assert_eq!(
            NixModule::shell_command(&f),
            "nix shell 'github:hyprwm/hyprland#hyprland'"
        );
    }

    #[test]
    fn long_text_wraps_into_rows() {
        let rows = text_rows("d", "one two three four\n\n  five", "x", "S", 9);
        let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, vec!["one two", "three", "four", " ", "  five"]);
        assert_eq!(rows[0].icon, "x");
        assert_eq!(rows[1].icon, "");
    }

    #[test]
    fn stack_steps_back_to_home() {
        let m = NixModule::new();
        m.push(View::Results);
        m.push(View::Package {
            flake: false,
            idx: 0,
        });
        assert!(m.go_back());
        assert_eq!(m.view(), View::Results);
        m.on_open();
        assert_eq!(m.view(), View::Home);
        assert!(!m.go_back());
    }
}

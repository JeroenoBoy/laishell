use crate::config::Config;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::system::{run_cmd, spawn_shell_detached};
use crate::ui::components::{bit, chip_item, format_facts, format_keys, hero_item, panel_item};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Most files kept in the index (newest first).
const INDEX_LIMIT: usize = 60_000;
/// Most results shown/kept for one query, to keep the overlay snappy.
const RESULT_LIMIT: usize = 120;
const REINDEX_AFTER: Duration = Duration::from_secs(120);

#[derive(Debug, Clone)]
struct Entry {
    path: String,
    is_dir: bool,
}

#[derive(Default)]
struct FileIndex {
    /// List items, built on the indexing thread so opening the finder costs nothing.
    items: Arc<Vec<ModuleItem>>,
    updated: Option<Instant>,
    scanning: bool,
    /// The hidden-files setting of the scan in flight, so a toggle restarts it.
    running: Option<bool>,
    /// Bumped per scan: a slower, older scan never overwrites a newer one.
    generation: u64,
    /// Entries in the index, and how many of them are dot-files (`hidden files` chip).
    total: usize,
    hidden: usize,
}

/// File finder: fuzzy search over an index of your home directory (newest files first).
pub struct FilesModule {
    index: Arc<Mutex<FileIndex>>,
    roots: Vec<String>,
    /// Index dot-files and dot-directories too (`a` chip).
    show_hidden: AtomicBool,
}

impl FilesModule {
    pub fn new(config: &Config) -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let roots: Vec<String> = if config.vim.file_roots.is_empty() {
            vec![home.clone()]
        } else {
            config
                .vim
                .file_roots
                .iter()
                .map(|r| {
                    if let Some(rest) = r.strip_prefix("~/") {
                        format!("{home}/{rest}")
                    } else if r == "~" {
                        home.clone()
                    } else {
                        r.clone()
                    }
                })
                .collect()
        };
        let module = Self {
            index: Arc::new(Mutex::new(FileIndex::default())),
            roots,
            show_hidden: AtomicBool::new(false),
        };
        module.reindex();
        module
    }

    /// Rebuilds the index on a worker thread (unless a scan with the same hidden-files setting
    /// is already running).
    fn reindex(&self) {
        let show_hidden = self.show_hidden.load(Ordering::SeqCst);
        let generation = {
            let Ok(mut idx) = self.index.lock() else {
                return;
            };
            if idx.running == Some(show_hidden) {
                return;
            }
            idx.generation += 1;
            idx.running = Some(show_hidden);
            idx.scanning = true;
            idx.generation
        };
        let index = Arc::clone(&self.index);
        let roots = self.roots.clone();
        std::thread::spawn(move || {
            let entries = scan(&roots, show_hidden);
            let (items, total, hidden) = build_items(&entries);
            if let Ok(mut idx) = index.lock() {
                // A newer scan started meanwhile: it owns the index once it lands.
                if idx.generation == generation {
                    idx.items = Arc::new(items);
                    idx.total = total;
                    idx.hidden = hidden;
                    idx.updated = Some(Instant::now());
                    idx.scanning = false;
                    idx.running = None;
                }
            }
        });
    }
}

fn scan(roots: &[String], show_hidden: bool) -> Vec<Entry> {
    let mut rows: Vec<(f64, Entry)> = Vec::new();
    // Dot-files and dot-directories are pruned as well, unless the hidden-files chip is on.
    let hidden = if show_hidden { "" } else { " -o -name '.*'" };
    for root in roots {
        let script = format!(
            "find {} -maxdepth 8 \\( -name .git -o -name node_modules -o -name target -o -name .cache \
             -o -name .cargo -o -name .rustup -o -name .npm -o -name __pycache__ -o -name .Trash \
             -o -name .steam -o -path '*/.local/share/Steam' -o -path '*/.local/share/Trash'{hidden} \
             \\) -prune \
             -o -printf '%T@\\t%y\\t%p\\n' 2>/dev/null | head -n 300000",
            shell_quote(root)
        );
        let Ok(out) = run_cmd("sh", &["-c", &script]) else {
            continue;
        };
        for line in out.lines() {
            let mut parts = line.splitn(3, '\t');
            let (Some(mtime), Some(kind), Some(path)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if path == root.as_str() || !(kind == "f" || kind == "d") {
                continue;
            }
            rows.push((
                mtime.parse::<f64>().unwrap_or(0.0),
                Entry {
                    path: path.to_string(),
                    is_dir: kind == "d",
                },
            ));
        }
    }
    rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    rows.truncate(INDEX_LIMIT);
    rows.into_iter().map(|(_, e)| e).collect()
}

/// Builds the list items, plus `(total, hidden)` counts for the header facts.
fn build_items(entries: &[Entry]) -> (Vec<ModuleItem>, usize, usize) {
    let home = std::env::var("HOME").unwrap_or_default();
    let hidden = entries
        .iter()
        .filter(|e| {
            e.path
                .rsplit('/')
                .next()
                .is_some_and(|n| n.starts_with('.'))
        })
        .count();
    let items = entries
        .iter()
        .map(|e| {
            let (dir, name) = e.path.rsplit_once('/').unwrap_or(("", &e.path));
            let shown_dir = if !home.is_empty() && dir.starts_with(&home) {
                format!("~{}", &dir[home.len()..])
            } else {
                dir.to_string()
            };
            // Shorter paths (fewer/shorter components) rank higher among equal matches
            let depth = e.path.matches('/').count() as i32;
            let bias = -(e.path.len() as i32 / 3 + depth * 6).min(120);
            let mut item = ModuleItem::new(
                e.path.clone(),
                if e.is_dir {
                    format!("{name}/")
                } else {
                    name.to_string()
                },
            )
            .with_subtitle(shown_dir)
            .with_icon(glyph_for(e))
            .with_search(format!("{name} {}", e.path))
            .with_meta("rank", bias.to_string())
            .with_meta("path", e.path.clone());
            if e.is_dir {
                item = item
                    .with_badge("Folder", BadgeStyle::Normal)
                    .with_meta("keys", format_keys(&[("↵", "open"), ("y", "copy")]));
            } else {
                item = item.with_meta(
                    "keys",
                    format_keys(&[("↵", "open"), ("Space", "folder"), ("y", "copy")]),
                );
            }
            item
        })
        .collect();
    (items, entries.len(), hidden)
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn glyph_for(entry: &Entry) -> &'static str {
    if entry.is_dir {
        return "󰉋";
    }
    let ext = entry
        .path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "avif" => "󰋩",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "󰈫",
        "mp3" | "flac" | "ogg" | "wav" | "opus" | "m4a" => "󰎆",
        "pdf" => "󰈦",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" => "󰗄",
        "rs" | "py" | "js" | "ts" | "go" | "c" | "h" | "cpp" | "java" | "lua" | "sh" | "nix"
        | "kt" | "gd" => "󰈮",
        "md" | "txt" | "org" | "rst" => "󰈙",
        _ => "󰈔",
    }
}

impl FilesModule {
    /// Labels for the roots, with the home directory as `~` (`~ · /mnt/data`).
    fn roots_label(&self) -> String {
        let home = std::env::var("HOME").unwrap_or_default();
        let labels: Vec<String> = self
            .roots
            .iter()
            .map(|r| {
                if !home.is_empty() && r == &home {
                    "~".to_string()
                } else if !home.is_empty() && r.starts_with(&home) {
                    format!("~{}", &r[home.len()..])
                } else {
                    r.clone()
                }
            })
            .collect();
        labels.join(" · ")
    }

    /// Framed hero card (roots, indexed files, hidden files, sort order) plus the hidden-files
    /// and re-index chips.
    fn header(&self) -> Vec<ModuleItem> {
        let (total, hidden, scanning, empty, updated) = match self.index.lock() {
            Ok(idx) => (
                idx.total,
                idx.hidden,
                idx.scanning,
                idx.items.is_empty(),
                idx.updated,
            ),
            Err(e) => {
                let idx = e.into_inner();
                (
                    idx.total,
                    idx.hidden,
                    idx.scanning,
                    idx.items.is_empty(),
                    idx.updated,
                )
            }
        };
        let show_hidden = self.show_hidden.load(Ordering::SeqCst);
        let indexing = empty && scanning;
        let roots = self.roots_label();
        let count = total.to_string();
        let hidden_fact = if !show_hidden {
            "skipped".to_string()
        } else if hidden > 0 {
            hidden.to_string()
        } else {
            "none".to_string()
        };
        let age_fact = match updated {
            None => "never".to_string(),
            Some(t) => match t.elapsed().as_secs() {
                s if s < 60 => "just now".to_string(),
                s if s < 3600 => format!("{}m ago", s / 60),
                s => format!("{}h ago", s / 3600),
            },
        };
        let hero = hero_item(
            "__hero",
            if roots.is_empty() {
                "No roots".to_string()
            } else {
                roots.clone()
            },
            if indexing {
                "Indexing files… this takes a few seconds the first time".to_string()
            } else {
                "/ to search · newest first · Enter opens".to_string()
            },
            "󰉋",
        )
        .with_meta("eyebrow", "File finder")
        .with_meta("on", bit(total > 0))
        .with_meta("scanning", bit(indexing))
        .with_meta(
            "facts",
            format_facts(&[
                ("Items", &count),
                ("Hidden", &hidden_fact),
                ("Sort", "Newest"),
                ("Updated", &age_fact),
            ]),
        )
        .with_badge(
            if indexing {
                "Indexing…".to_string()
            } else {
                format!("{total} entries")
            },
            if indexing {
                BadgeStyle::Accent
            } else {
                BadgeStyle::Normal
            },
        );

        let mut header = vec![
            hero,
            chip_item(
                "__chip:a",
                'a',
                "Hidden files",
                if show_hidden { "Shown" } else { "Skipped" },
                "󰈉",
                show_hidden,
            ),
            chip_item(
                "__chip:r",
                'r',
                "Re-index",
                "Rescan the roots",
                "󰑓",
                false,
            ),
        ];
        if indexing {
            header.push(
                panel_item(
                    "__panel:indexing",
                    "Indexing files…",
                    "The first scan takes a few seconds and runs in the background",
                    "󰑓",
                )
                .with_meta("keys", format_keys(&[("r", "restart")])),
            );
        }
        header
    }

    /// Single-key quick actions from the header chips (`header_items` with a `key` meta).
    fn trigger_shortcut(&self, key: char, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match key {
            'a' => {
                let show = !self.show_hidden.load(Ordering::SeqCst);
                self.show_hidden.store(show, Ordering::SeqCst);
                self.reindex();
                ModuleOutcome::Refresh(Some(
                    if show {
                        "Showing hidden files…"
                    } else {
                        "Hiding dot-files…"
                    }
                    .to_string(),
                ))
            }
            'r' => {
                self.reindex();
                ModuleOutcome::Refresh(Some("Re-indexing files…".to_string()))
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

impl CommandModule for FilesModule {
    fn id(&self) -> &str {
        "files"
    }

    fn name(&self) -> &str {
        "File Finder"
    }

    fn description(&self) -> &str {
        "Fuzzy-find files & folders, open with Enter (:find <query>)"
    }

    fn icon(&self) -> &str {
        "󰍉"
    }

    fn key(&self) -> char {
        'f'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["find", "file", "locate"]
    }

    fn view_mode(&self) -> ModuleViewMode {
        ModuleViewMode::List
    }

    fn auto_filter(&self, _config: &Config) -> bool {
        false
    }

    fn max_results(&self) -> Option<usize> {
        Some(RESULT_LIMIT)
    }

    fn on_open(&self) {
        let stale = self
            .index
            .lock()
            .map(|i| i.updated.is_none_or(|t| t.elapsed() > REINDEX_AFTER))
            .unwrap_or(false);
        if stale {
            self.reindex();
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("/", "search"),
            ("Enter", "open"),
            ("Space", "open folder"),
            ("y", "copy path"),
            ("a", "hidden"),
            ("r", "re-index"),
            ("Esc", "back"),
        ]
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header()
    }

    fn shared_items(&self, _ctx: &ModuleContext<'_>) -> Option<Arc<Vec<ModuleItem>>> {
        // Wait briefly for the very first index to finish.
        for _ in 0..40 {
            let ready = self
                .index
                .lock()
                .map(|i| i.updated.is_some() || !i.scanning)
                .unwrap_or(true);
            if ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let idx = self.index.lock().ok()?;
        Some(Arc::clone(&idx.items))
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        self.shared_items(ctx)
            .map(|items| items.as_ref().clone())
            .unwrap_or_default()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if let Some(key) = item
            .and_then(|i| i.id.strip_prefix("__chip:"))
            .and_then(|k| k.chars().next())
        {
            return self.trigger_shortcut(key, ctx);
        }
        match action {
            ItemAction::Refresh => {
                self.reindex();
                ModuleOutcome::Stay(Some("Re-indexing files…".to_string()))
            }
            ItemAction::Select | ItemAction::Toggle => {
                let Some(path) = item.and_then(|i| i.meta.get("path")) else {
                    return ModuleOutcome::Stay(None);
                };
                let target = if action == ItemAction::Toggle {
                    path.rsplit_once('/')
                        .map(|(d, _)| if d.is_empty() { "/" } else { d })
                        .unwrap_or(path.as_str())
                        .to_string()
                } else {
                    path.clone()
                };
                match spawn_shell_detached(&format!("xdg-open {}", shell_quote(&target))) {
                    Ok(()) => {
                        if ctx.config.vim.close_on_launch {
                            ModuleOutcome::Close(None)
                        } else {
                            ModuleOutcome::Stay(Some(format!("Opened {target}")))
                        }
                    }
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            ItemAction::Copy | ItemAction::Increment => match item.and_then(|i| i.meta.get("path")) {
                Some(path) => ModuleOutcome::CopyToClipboard {
                    text: path.clone(),
                    message: format!("Copied {path}"),
                },
                None => ModuleOutcome::Stay(None),
            },
            _ => ModuleOutcome::Stay(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(total: usize, hidden: usize, show_hidden: bool) -> FilesModule {
        let index = FileIndex {
            items: Arc::new(Vec::new()),
            total,
            hidden,
            ..FileIndex::default()
        };
        FilesModule {
            index: Arc::new(Mutex::new(index)),
            roots: vec!["/home/someone".to_string()],
            show_hidden: AtomicBool::new(show_hidden),
        }
    }

    #[test]
    fn header_reports_the_index_and_the_hidden_files_chip() {
        let hidden_off = module(120, 0, false);
        assert!(!hidden_off.auto_filter(&Config::default()));
        let header = hidden_off.header();
        let facts = header[0].meta.get("facts").cloned().unwrap_or_default();
        assert!(facts.contains("Items\t120"), "{facts}");
        assert!(facts.contains("Hidden\tskipped"), "{facts}");
        let chips: Vec<&ModuleItem> = header
            .iter()
            .filter(|i| i.meta.get("role").map(String::as_str) == Some("chip"))
            .collect();
        assert_eq!(
            chips
                .iter()
                .map(|c| c.meta.get("key").cloned().unwrap_or_default())
                .collect::<Vec<_>>(),
            vec!["a".to_string(), "r".to_string()]
        );
        assert_eq!(chips[0].meta.get("on").map(String::as_str), Some("0"));

        let hidden_on = module(120, 3, true);
        let header = hidden_on.header();
        let facts = header[0].meta.get("facts").cloned().unwrap_or_default();
        assert!(facts.contains("Hidden\t3"), "{facts}");
        let chip = &header[1];
        assert_eq!(chip.meta.get("on").map(String::as_str), Some("1"));
        assert_eq!(chip.subtitle, "Shown");
    }
}

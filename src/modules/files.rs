use crate::config::Config;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::system::{run_cmd, spawn_shell_detached};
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
}

/// File finder: fuzzy search over an index of your home directory (newest files first).
pub struct FilesModule {
    index: Arc<Mutex<FileIndex>>,
    roots: Vec<String>,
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
        };
        module.reindex();
        module
    }

    /// Rebuilds the index on a worker thread unless one is already running.
    fn reindex(&self) {
        {
            let Ok(mut idx) = self.index.lock() else {
                return;
            };
            if idx.scanning {
                return;
            }
            idx.scanning = true;
        }
        let index = Arc::clone(&self.index);
        let roots = self.roots.clone();
        std::thread::spawn(move || {
            let items = Arc::new(build_items(&scan(&roots)));
            if let Ok(mut idx) = index.lock() {
                idx.items = items;
                idx.updated = Some(Instant::now());
                idx.scanning = false;
            }
        });
    }
}

fn scan(roots: &[String]) -> Vec<Entry> {
    let mut rows: Vec<(f64, Entry)> = Vec::new();
    for root in roots {
        let script = format!(
            "find {} -maxdepth 8 \\( -name .git -o -name node_modules -o -name target -o -name .cache \
             -o -name .cargo -o -name .rustup -o -name .npm -o -name __pycache__ -o -name .Trash \
             -o -name .steam -o -path '*/.local/share/Steam' -o -path '*/.local/share/Trash' \\) -prune \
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

fn build_items(entries: &[Entry]) -> Vec<ModuleItem> {
    let home = std::env::var("HOME").unwrap_or_default();
    entries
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
                item = item.with_badge("Folder", BadgeStyle::Normal);
            }
            item
        })
        .collect()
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
        true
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
            ("type", "search"),
            ("Enter", "open"),
            ("Ctrl-o", "open folder"),
            ("Ctrl-y", "copy path"),
            ("Esc", "back"),
        ]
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
        if idx.items.is_empty() && idx.scanning {
            return Some(Arc::new(vec![ModuleItem::new(
                "__indexing",
                "Indexing files…",
            )
            .with_subtitle("This takes a few seconds the first time · press r to refresh")
            .with_icon("󰑓")]));
        }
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
            ItemAction::Increment => match item.and_then(|i| i.meta.get("path")) {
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

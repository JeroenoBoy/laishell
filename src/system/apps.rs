use crate::config::home_dir;
use crate::system::spawn_shell_detached;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct DesktopApp {
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub comment: String,
    pub exec: String,
    pub icon: Option<String>,
    pub terminal: bool,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    /// `StartupWMClass=`: the window class the app's windows report (used to match windows to apps).
    pub wm_class: Option<String>,
}

impl DesktopApp {
    pub fn search_haystack(&self) -> String {
        format!(
            "{} {} {} {} {}",
            self.name,
            self.generic_name,
            self.comment,
            self.keywords.join(" "),
            self.id
        )
    }
}

fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let home = home_dir();

    // User-local overrides take highest priority
    dirs.push(home.join(".local/share/applications"));
    dirs.push(home.join(".local/share/flatpak/exports/share/applications"));

    if let Ok(xdg) = std::env::var("XDG_DATA_DIRS") {
        for entry in xdg.split(':').filter(|s| !s.is_empty()) {
            dirs.push(PathBuf::from(entry).join("applications"));
        }
    }

    // Standard NixOS & Linux fallbacks
    let user = std::env::var("USER").unwrap_or_default();
    if !user.is_empty() {
        dirs.push(PathBuf::from(format!(
            "/etc/profiles/per-user/{user}/share/applications"
        )));
    }
    dirs.push(home.join(".nix-profile/share/applications"));
    dirs.push(PathBuf::from("/run/current-system/sw/share/applications"));
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs.push(PathBuf::from("/usr/local/share/applications"));
    dirs.push(PathBuf::from("/usr/share/applications"));

    let mut seen = HashSet::new();
    dirs.into_iter()
        .filter(|p| p.is_dir() && seen.insert(p.clone()))
        .collect()
}

/// Parsed desktop files by path, with the modification time they were parsed at.
type ParsedCache = HashMap<PathBuf, (SystemTime, Option<DesktopApp>)>;

/// Opening the launcher only re-reads desktop files that changed since they were last parsed.
static PARSED: Mutex<Option<ParsedCache>> = Mutex::new(None);

/// [`parse_desktop_file`] through [`PARSED`].
fn parsed_desktop_file(path: &Path, id: String, cache: &mut ParsedCache) -> Option<DesktopApp> {
    // Follows symlinks (NixOS profiles), so a rebuilt package counts as changed.
    let Ok(mtime) = fs::metadata(path).and_then(|m| m.modified()) else {
        return parse_desktop_file(path, id);
    };
    if let Some((at, app)) = cache.get(path) {
        if *at == mtime && app.as_ref().is_none_or(|a| a.id == id) {
            return app.clone();
        }
    }
    let app = parse_desktop_file(path, id);
    cache.insert(path.to_path_buf(), (mtime, app.clone()));
    app
}

pub fn discover_apps(launch_counts: &HashMap<String, u32>) -> Vec<DesktopApp> {
    let mut apps: Vec<DesktopApp> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut guard = PARSED.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);

    for dir in application_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(file_name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let id = file_name.to_string();
            if !seen_ids.insert(id.clone()) {
                continue;
            }
            if let Some(app) = parsed_desktop_file(&path, id, cache) {
                apps.push(app);
            }
        }
    }
    drop(guard);

    apps.sort_by(|a, b| {
        let ca = launch_counts.get(&a.id).copied().unwrap_or(0);
        let cb = launch_counts.get(&b.id).copied().unwrap_or(0);
        cb.cmp(&ca)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    apps
}

fn parse_desktop_file(path: &Path, id: String) -> Option<DesktopApp> {
    let raw = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut entry_type = String::new();
    let mut name = String::new();
    let mut generic_name = String::new();
    let mut comment = String::new();
    let mut exec = String::new();
    let mut icon = None;
    let mut terminal = false;
    let mut no_display = false;
    let mut hidden = false;
    let mut keywords = Vec::new();
    let mut categories = Vec::new();
    let mut wm_class = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, val)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();

        match key {
            "Type" => entry_type = val.to_string(),
            "Name" if name.is_empty() => name = val.to_string(),
            "GenericName" if generic_name.is_empty() => generic_name = val.to_string(),
            "Comment" if comment.is_empty() => comment = val.to_string(),
            "Exec" if exec.is_empty() => exec = val.to_string(),
            "Icon" if icon.is_none() => icon = Some(val.to_string()),
            "StartupWMClass" if wm_class.is_none() => wm_class = Some(val.to_string()),
            "Terminal" => terminal = val.eq_ignore_ascii_case("true"),
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            "Keywords" => {
                keywords = val
                    .split(';')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            "Categories" => {
                categories = val
                    .split(';')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            _ => {}
        }
    }

    if entry_type != "Application" || no_display || hidden || name.is_empty() || exec.is_empty() {
        return None;
    }

    Some(DesktopApp {
        id,
        name,
        generic_name,
        comment,
        exec,
        icon,
        terminal,
        keywords,
        categories,
        wm_class,
    })
}

/// Strips FreeDesktop `%f`, `%F`, `%u`, `%U`, `%i`, `%c`, `%k`, etc. field codes from `Exec=`.
pub fn clean_exec_command(exec: &str) -> String {
    let mut out = String::with_capacity(exec.len());
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            if let Some(&next) = chars.peek() {
                chars.next();
                if next == '%' {
                    out.push('%');
                }
                // Drop other field codes like %u, %U, %f, %F, %i, %c, %k
            }
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn launch_app(app: &DesktopApp, terminal: &str) -> Result<(), String> {
    let cleaned = clean_exec_command(&app.exec);
    if cleaned.is_empty() {
        return Err("Empty Exec command".to_string());
    }
    let cmd = if app.terminal {
        format!("{terminal} -e sh -c '{}'", cleaned.replace('\'', "'\\''"))
    } else {
        cleaned
    };
    spawn_shell_detached(&cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_desktop_field_codes() {
        assert_eq!(clean_exec_command("zen %u"), "zen");
        assert_eq!(
            clean_exec_command("kitty --single-instance %F"),
            "kitty --single-instance"
        );
        assert_eq!(clean_exec_command("app 100%%"), "app 100%");
    }
}

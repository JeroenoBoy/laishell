//! Hyprland config profiles and theme colours.
//!
//! laishell owns one generated file next to the user's Hyprland config (`hypr/laishell.lua`, or
//! `hypr/laishell.conf` for a hyprlang config). It loads the active profile and then sets
//! Hyprland's border, group and shadow colours from the active laishell theme. The user's main
//! config includes it with one line (see [`include_line`]), so a `hyprctl reload` starts from
//! the main config again and the chosen profile is applied on top: switching profiles never
//! leaves settings from the previous one behind.
//!
//! Without the include line, profiles are applied live (`hyprctl eval`) and theme colours are
//! sent again after every reload, so both still work until Hyprland reloads its config.

use crate::config::{expand_tilde, xdg_base, Config, HyprlandConfig, RuntimeState, ThemePalette};
use crate::system::hyprland::{hypr_ok, lua_str};
use crate::theme::NamedTheme;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Marks the active profile in the generated file, which is where it is remembered.
const PROFILE_MARK: &str = "laishell-profile:";
const THEME_MARK: &str = "laishell-theme:";

/// The language of the user's Hyprland config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `hyprland.lua` (Hyprland 0.55 and later).
    Lua,
    /// `hyprland.conf` (hyprlang).
    Conf,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Lua => "lua",
            Self::Conf => "conf",
        }
    }

    fn comment(self) -> &'static str {
        match self {
            Self::Lua => "--",
            Self::Conf => "#",
        }
    }
}

/// Where everything lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub format: Format,
    /// The user's main config (`hyprland.lua` / `hyprland.conf`).
    pub main: PathBuf,
    /// laishell's generated file.
    pub generated: PathBuf,
    pub profiles_dir: PathBuf,
}

pub fn hypr_dir() -> PathBuf {
    xdg_base("XDG_CONFIG_HOME", ".config").join("hypr")
}

pub fn paths(cfg: &HyprlandConfig) -> Paths {
    paths_in(&hypr_dir(), cfg)
}

fn paths_in(dir: &Path, cfg: &HyprlandConfig) -> Paths {
    let lua = dir.join("hyprland.lua");
    let format = if lua.exists() || !dir.join("hyprland.conf").exists() {
        Format::Lua
    } else {
        Format::Conf
    };
    let profiles_dir = match cfg.profiles_dir.trim() {
        "" => dir.join("profiles"),
        p => expand_tilde(p),
    };
    Paths {
        format,
        main: dir.join(format!("hyprland.{}", format.extension())),
        generated: dir.join(format!("laishell.{}", format.extension())),
        profiles_dir,
    }
}

/// The line that loads laishell's file from the main config. Missing files are skipped, so it
/// is safe to add before laishell has written anything.
pub fn include_line(paths: &Paths) -> String {
    let shown = home_relative(&paths.generated);
    match paths.format {
        Format::Lua => {
            let path = match shown.strip_prefix("~/") {
                Some(rest) => format!("os.getenv(\"HOME\") .. {}", lua_str(&format!("/{rest}"))),
                None => lua_str(&shown),
            };
            format!(
                "do local f = {path}; local h = io.open(f); if h then h:close(); dofile(f) end end"
            )
        }
        Format::Conf => format!("source = {shown}"),
    }
}

/// Whether the main config already loads the generated file.
pub fn is_included(paths: &Paths) -> bool {
    let Some(name) = paths.generated.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    fs::read_to_string(&paths.main).is_ok_and(|text| {
        text.lines().any(|line| {
            let line = line.trim_start();
            !line.starts_with(paths.format.comment()) && line.contains(name)
        })
    })
}

/// `/home/me/x` → `~/x`.
pub fn home_relative(path: &Path) -> String {
    let home = crate::config::home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

// ---------------------------------------------------------------------------------------------
// Profiles
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// File stem: what `:hyprland <name>` takes.
    pub name: String,
    pub path: PathBuf,
    /// The file's first comment line, if it starts with one.
    pub description: String,
}

/// Profiles in `dir` written in `format`, sorted by name.
pub fn list_profiles(dir: &Path, format: Format) -> Vec<Profile> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut list: Vec<Profile> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file() && p.extension().and_then(|e| e.to_str()) == Some(format.extension())
        })
        .filter_map(|path| {
            let name = path.file_stem()?.to_str()?.to_string();
            let text = fs::read_to_string(&path).unwrap_or_default();
            Some(Profile {
                description: description_of(&text, format),
                name,
                path,
            })
        })
        .collect();
    list.sort_by_key(|p| p.name.to_lowercase());
    list
}

/// The text of the first line when it is a comment (`-- Gaming: no gaps`), else empty.
pub fn description_of(text: &str, format: Format) -> String {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    first
        .trim()
        .strip_prefix(format.comment())
        .map(|rest| rest.trim_start_matches(['-', '#']).trim().to_string())
        .unwrap_or_default()
}

/// Profile names are file names: letters, digits, `-` and `_`.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The profile named in the generated file (`None` = default, only the main config).
pub fn active_profile(paths: &Paths) -> Option<String> {
    let text = fs::read_to_string(&paths.generated).ok()?;
    parse_active_profile(&text)
}

fn parse_active_profile(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.split_once(PROFILE_MARK)?.1.trim();
        (!rest.is_empty()).then(|| rest.to_string())
    })
}

/// Creates `<dir>/<name>.<ext>` with a short commented starting point.
pub fn create_profile(paths: &Paths, name: &str) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err("Use letters, digits, - and _ for profile names".into());
    }
    fs::create_dir_all(&paths.profiles_dir).map_err(|e| e.to_string())?;
    let path = paths
        .profiles_dir
        .join(format!("{name}.{}", paths.format.extension()));
    if path.exists() {
        return Err(format!("A profile named {name} already exists"));
    }
    fs::write(&path, profile_template(paths.format, name)).map_err(|e| e.to_string())?;
    Ok(path)
}

fn profile_template(format: Format, name: &str) -> String {
    match format {
        Format::Lua => format!(
            "-- {name}: what this profile changes\n\
             -- Loaded after hyprland.lua, so only list what differs from it.\n\n\
             hl.config({{\n    general = {{\n        gaps_in = 3,\n        gaps_out = 5,\n    }},\n}})\n"
        ),
        Format::Conf => format!(
            "# {name}: what this profile changes\n\
             # Loaded after hyprland.conf, so only list what differs from it.\n\n\
             general {{\n    gaps_in = 3\n    gaps_out = 5\n}}\n"
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// Theme colours
// ---------------------------------------------------------------------------------------------

/// Hyprland colours derived from a laishell palette, as `rgba(rrggbbaa)` strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeColors {
    pub name: String,
    pub active_border: (String, String),
    pub inactive_border: String,
    pub group_active: String,
    pub group_inactive: String,
    pub shadow: String,
    pub rounding: Option<u32>,
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa` → `rgba(rrggbbaa)`, with `alpha` used unless the colour
/// has its own.
fn rgba(hex: &str, alpha: &str) -> Option<String> {
    let h = hex.trim().trim_start_matches('#');
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let body = match h.len() {
        3 => {
            let mut s: String = h.chars().flat_map(|c| [c, c]).collect();
            s.push_str(alpha);
            s
        }
        6 => format!("{h}{alpha}"),
        8 => h.to_string(),
        _ => return None,
    };
    Some(format!("rgba({})", body.to_lowercase()))
}

pub fn theme_colors(name: &str, p: &ThemePalette, rounding: bool) -> Option<ThemeColors> {
    Some(ThemeColors {
        name: name.to_string(),
        active_border: (rgba(&p.accent, "ee")?, rgba(&p.accent2, "ee")?),
        inactive_border: rgba(&p.surface, "aa")?,
        group_active: rgba(&p.accent2, "aa")?,
        group_inactive: rgba(&p.surface, "66")?,
        shadow: rgba(&p.bg, "ee")?,
        rounding: rounding.then_some(p.radius),
    })
}

/// One `hl.config` call setting the theme colours (also what is sent live).
pub fn theme_lua(c: &ThemeColors) -> String {
    let (a, b) = &c.active_border;
    let rounding = c
        .rounding
        .map(|r| format!(" rounding = {r},"))
        .unwrap_or_default();
    format!(
        "hl.config({{\n\
         \x20   general = {{ col = {{ active_border = {{ colors = {{ \"{a}\", \"{b}\" }}, angle = 45 }}, inactive_border = \"{inactive}\" }} }},\n\
         \x20   group = {{\n\
         \x20       col = {{ border_active = {{ colors = {{ \"{b}\", \"{a}\" }}, angle = 45 }}, border_inactive = \"{inactive}\" }},\n\
         \x20       groupbar = {{ col = {{ active = \"{ga}\", inactive = \"{gi}\" }} }},\n\
         \x20   }},\n\
         \x20   decoration = {{ shadow = {{ color = \"{shadow}\" }},{rounding} }},\n\
         }})",
        inactive = c.inactive_border,
        ga = c.group_active,
        gi = c.group_inactive,
        shadow = c.shadow,
    )
}

/// The same colours as hyprlang `keyword` pairs.
pub fn theme_keywords(c: &ThemeColors) -> Vec<(&'static str, String)> {
    let (a, b) = &c.active_border;
    let mut list = vec![
        ("general:col.active_border", format!("{a} {b} 45deg")),
        ("general:col.inactive_border", c.inactive_border.clone()),
        ("group:col.border_active", format!("{b} {a} 45deg")),
        ("group:col.border_inactive", c.inactive_border.clone()),
        ("group:groupbar:col.active", c.group_active.clone()),
        ("group:groupbar:col.inactive", c.group_inactive.clone()),
        ("decoration:shadow:color", c.shadow.clone()),
    ];
    if let Some(r) = c.rounding {
        list.push(("decoration:rounding", r.to_string()));
    }
    list
}

fn theme_conf(c: &ThemeColors) -> String {
    let (a, b) = &c.active_border;
    let rounding = c
        .rounding
        .map(|r| format!("    rounding = {r}\n"))
        .unwrap_or_default();
    format!(
        "general {{\n    col.active_border = {a} {b} 45deg\n    col.inactive_border = {i}\n}}\n\
         group {{\n    col.border_active = {b} {a} 45deg\n    col.border_inactive = {i}\n    \
         groupbar {{\n        col.active = {ga}\n        col.inactive = {gi}\n    }}\n}}\n\
         decoration {{\n{rounding}    shadow {{\n        color = {s}\n    }}\n}}\n",
        i = c.inactive_border,
        ga = c.group_active,
        gi = c.group_inactive,
        s = c.shadow,
    )
}

// ---------------------------------------------------------------------------------------------
// The generated file
// ---------------------------------------------------------------------------------------------

/// The generated file's text: the profile first, then theme colours (so they win).
pub fn render(format: Format, profile: Option<&Profile>, theme: Option<&ThemeColors>) -> String {
    let c = format.comment();
    let mut out = format!(
        "{c} Generated by laishell (Hyprland module: profiles and theme colours).\n\
         {c} Changes here are overwritten. Edit the profile files instead.\n"
    );
    if let Some(p) = profile {
        out.push_str(&format!("\n{c} {PROFILE_MARK} {}\n", p.name));
        let path = p.path.display().to_string();
        match format {
            Format::Lua => out.push_str(&format!("dofile({})\n", lua_str(&path))),
            Format::Conf => out.push_str(&format!("source = {path}\n")),
        }
    }
    if let Some(t) = theme {
        out.push_str(&format!("\n{c} {THEME_MARK} {}\n", t.name));
        match format {
            Format::Lua => {
                out.push_str(&theme_lua(t));
                out.push('\n');
            }
            Format::Conf => out.push_str(&theme_conf(t)),
        }
    }
    out
}

/// Serialises writes from the UI thread and the theme sync thread.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn write_generated(paths: &Paths, text: &str) -> Result<(), String> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if fs::read_to_string(&paths.generated).is_ok_and(|old| old == text) {
        return Ok(());
    }
    if let Some(dir) = paths.generated.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = paths.generated.with_extension("tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &paths.generated).map_err(|e| e.to_string())
}

/// Whether theme colours go to Hyprland (module toggle first, then `hyprland.sync_theme`).
pub fn sync_enabled(config: &Config, state: &RuntimeState) -> bool {
    state.hypr_sync_theme.unwrap_or(config.hyprland.sync_theme)
}

fn colors_for(config: &Config, theme: &NamedTheme) -> Option<ThemeColors> {
    theme_colors(&theme.name, &theme.palette, config.hyprland.sync_rounding)
}

fn active_theme(config: &Config, state: &RuntimeState) -> NamedTheme {
    let name = state.active_theme.as_deref().unwrap_or(&config.theme);
    crate::theme::resolve_theme(config, name)
}

fn in_hyprland() -> bool {
    std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok_and(|s| !s.is_empty())
}

/// When colours were last sent live; reloads right after that are our own.
static LAST_LIVE: Mutex<Option<(Instant, ThemeColors)>> = Mutex::new(None);

fn send_theme_live(format: Format, colors: &ThemeColors) -> Result<(), String> {
    if !in_hyprland() {
        return Ok(());
    }
    match format {
        Format::Lua => hypr_ok(&["eval", &theme_lua(colors)])?,
        Format::Conf => {
            let batch = theme_keywords(colors)
                .into_iter()
                .map(|(k, v)| format!("keyword {k} {v}"))
                .collect::<Vec<_>>()
                .join(" ; ");
            // `--batch` prints one `ok` per command.
            let out = crate::system::run_cmd("hyprctl", &["--batch", &batch])?;
            if let Some(err) = out
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.eq_ignore_ascii_case("ok"))
            {
                return Err(err.to_string());
            }
        }
    }
    *LAST_LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), colors.clone()));
    Ok(())
}

/// Rewrites the generated file for `profile` and the current theme.
fn write_for(
    config: &Config,
    state: &RuntimeState,
    paths: &Paths,
    profile: Option<&Profile>,
) -> Result<Option<ThemeColors>, String> {
    let colors = sync_enabled(config, state)
        .then(|| colors_for(config, &active_theme(config, state)))
        .flatten();
    write_generated(paths, &render(paths.format, profile, colors.as_ref()))?;
    Ok(colors)
}

fn find_profile(paths: &Paths, name: &str) -> Option<Profile> {
    list_profiles(&paths.profiles_dir, paths.format)
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
}

/// The theme changed: rewrite the generated file and send the colours to Hyprland. Runs off
/// the UI thread; repeats with the same colours are skipped.
pub fn sync_theme(config: &Config, theme: &NamedTheme) {
    let state = RuntimeState::load();
    if !sync_enabled(config, &state) {
        return;
    }
    let Some(colors) = colors_for(config, theme) else {
        return;
    };
    let hypr = config.hyprland.clone();
    std::thread::spawn(move || {
        let paths = paths(&hypr);
        if !hypr_dir().exists() {
            return;
        }
        let profile = active_profile(&paths).and_then(|n| find_profile(&paths, &n));
        if let Err(e) = write_generated(
            &paths,
            &render(paths.format, profile.as_ref(), Some(&colors)),
        ) {
            eprintln!("laishell: hyprland theme file: {e}");
        }
        let unchanged = LAST_LIVE
            .lock()
            .ok()
            .and_then(|l| l.as_ref().map(|(_, c)| *c == colors))
            .unwrap_or(false);
        if !unchanged {
            if let Err(e) = send_theme_live(paths.format, &colors) {
                eprintln!("laishell: hyprland theme colours: {e}");
            }
        }
    });
}

/// Hyprland reloaded its config. Without the include line the theme colours are gone, so they
/// are sent again (skipped right after laishell's own reload, which already did).
pub fn after_hyprland_reload(config: &Config) {
    let state = RuntimeState::load();
    if !sync_enabled(config, &state) {
        return;
    }
    let paths = paths(&config.hyprland);
    if is_included(&paths) {
        return;
    }
    let recent = LAST_LIVE
        .lock()
        .ok()
        .and_then(|l| {
            l.as_ref()
                .map(|(at, _)| at.elapsed() < Duration::from_secs(2))
        })
        .unwrap_or(false);
    if recent {
        return;
    }
    let Some(colors) = colors_for(config, &active_theme(config, &state)) else {
        return;
    };
    std::thread::spawn(move || {
        if let Err(e) = send_theme_live(paths.format, &colors) {
            eprintln!("laishell: hyprland theme colours: {e}");
        }
    });
}

/// Reloads Hyprland's config.
pub fn reload() -> Result<(), String> {
    hypr_ok(&["reload"])
}

/// Switches to `name` (`None` = default: only the main config). Returns the status message.
pub fn switch_profile(
    config: &Config,
    state: &RuntimeState,
    name: Option<&str>,
) -> Result<String, String> {
    let paths = paths(&config.hyprland);
    let profile = match name {
        Some(n) => Some(find_profile(&paths, n).ok_or_else(|| format!("No profile named {n}"))?),
        None => None,
    };
    let included = is_included(&paths);
    if !included && paths.format == Format::Conf && profile.is_some() {
        return Err("Add the include line to hyprland.conf to use profiles".into());
    }
    let colors = write_for(config, state, &paths, profile.as_ref())?;
    let label = profile.as_ref().map_or("Default", |p| p.name.as_str());

    if included || profile.is_none() {
        // A reload starts from the main config, so nothing from the previous profile stays.
        reload()?;
        if let Some(c) = &colors {
            let _ = send_theme_live(paths.format, c);
        }
        return Ok(if included {
            format!("Hyprland profile → {label}")
        } else {
            "Hyprland reloaded with only the main config".to_string()
        });
    }

    // Lua without the include line: run the profile now. It stays until the next reload.
    let p = profile.as_ref().expect("checked above");
    hypr_ok(&[
        "eval",
        &format!("dofile({})", lua_str(&p.path.display().to_string())),
    ])?;
    if let Some(c) = &colors {
        let _ = send_theme_live(paths.format, c);
    }
    Ok(format!(
        "Applied {label} live · add the include line to keep it after a reload"
    ))
}

/// The theme toggle changed: rewrite the file and apply (or drop) the colours.
pub fn resync(config: &Config, state: &RuntimeState) -> Result<(), String> {
    let paths = paths(&config.hyprland);
    let profile = active_profile(&paths).and_then(|n| find_profile(&paths, &n));
    let colors = write_for(config, state, &paths, profile.as_ref())?;
    match colors {
        Some(c) => send_theme_live(paths.format, &c),
        // Only a reload brings back the colours from the user's own config.
        None => {
            if in_hyprland() {
                reload()?;
            }
            Ok(())
        }
    }
}

/// Deletes a profile; when it was active the default is restored first.
pub fn delete_profile(config: &Config, state: &RuntimeState, name: &str) -> Result<String, String> {
    let paths = paths(&config.hyprland);
    let profile = find_profile(&paths, name).ok_or_else(|| format!("No profile named {name}"))?;
    let was_active = active_profile(&paths).is_some_and(|a| a.eq_ignore_ascii_case(name));
    if was_active {
        write_for(config, state, &paths, None)?;
    }
    fs::remove_file(&profile.path).map_err(|e| e.to_string())?;
    if was_active && in_hyprland() {
        reload()?;
        return Ok(format!("Deleted {name} · back to the default config"));
    }
    Ok(format!("Deleted {name}"))
}

/// Profile names for `:hyprland` completion, from the folder the module was last built with.
static COMPLETION_PATHS: Mutex<Option<Paths>> = Mutex::new(None);

pub fn remember_paths(paths: Paths) {
    if let Ok(mut p) = COMPLETION_PATHS.lock() {
        *p = Some(paths);
    }
}

pub fn completion_profiles() -> Vec<Profile> {
    let paths = COMPLETION_PATHS.lock().ok().and_then(|p| p.clone());
    let paths = paths.unwrap_or_else(|| self::paths(&HyprlandConfig::default()));
    list_profiles(&paths.profiles_dir, paths.format)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("laishell-hyprconf-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn hex_colours_become_hyprland_rgba() {
        assert_eq!(rgba("#0066dd", "ee").as_deref(), Some("rgba(0066ddee)"));
        assert_eq!(rgba("#abc", "aa").as_deref(), Some("rgba(aabbccaa)"));
        assert_eq!(rgba("#11223344", "ee").as_deref(), Some("rgba(11223344)"));
        assert_eq!(rgba("#ABCDEF", "ff").as_deref(), Some("rgba(abcdefff)"));
        assert_eq!(rgba("red", "ee"), None);
        assert_eq!(rgba("#12345", "ee"), None);
    }

    #[test]
    fn theme_colours_come_from_the_palette() {
        let p = ThemePalette::default();
        let c = theme_colors("laios", &p, false).unwrap();
        assert_eq!(c.active_border.0, "rgba(0066ddee)");
        assert_eq!(c.active_border.1, "rgba(00bb88ee)");
        assert_eq!(c.rounding, None);
        assert_eq!(
            theme_colors("laios", &p, true).unwrap().rounding,
            Some(p.radius)
        );

        let lua = theme_lua(&c);
        assert!(lua.starts_with("hl.config({"));
        assert!(lua.contains(
            "active_border = { colors = { \"rgba(0066ddee)\", \"rgba(00bb88ee)\" }, angle = 45 }"
        ));
        assert!(!lua.contains("rounding"));

        let kw = theme_keywords(&c);
        assert!(kw.contains(&(
            "general:col.active_border",
            "rgba(0066ddee) rgba(00bb88ee) 45deg".to_string()
        )));
    }

    #[test]
    fn render_loads_the_profile_before_the_theme() {
        let profile = Profile {
            name: "gaming".into(),
            path: PathBuf::from("/h/.config/hypr/profiles/gaming.lua"),
            description: String::new(),
        };
        let c = theme_colors("nord", &ThemePalette::default(), false).unwrap();
        let text = render(Format::Lua, Some(&profile), Some(&c));
        let p = text
            .find("dofile(\"/h/.config/hypr/profiles/gaming.lua\")")
            .unwrap();
        let t = text.find("hl.config(").unwrap();
        assert!(p < t);
        assert_eq!(parse_active_profile(&text).as_deref(), Some("gaming"));
        assert!(text.contains("-- laishell-theme: nord"));

        let conf = render(Format::Conf, Some(&profile), Some(&c));
        assert!(conf.contains("source = /h/.config/hypr/profiles/gaming.lua"));
        assert!(conf.contains("col.active_border = rgba(0066ddee) rgba(00bb88ee) 45deg"));

        let empty = render(Format::Lua, None, None);
        assert_eq!(parse_active_profile(&empty), None);
        assert!(!empty.contains("dofile"));
    }

    #[test]
    fn descriptions_and_names() {
        assert_eq!(
            description_of("-- Gaming: no gaps, no blur\nhl.config({})", Format::Lua),
            "Gaming: no gaps, no blur"
        );
        assert_eq!(description_of("\n# Work\n", Format::Conf), "Work");
        assert_eq!(description_of("hl.config({})", Format::Lua), "");
        assert!(valid_name("gaming-2_low"));
        assert!(!valid_name("../x"));
        assert!(!valid_name("a b"));
        assert!(!valid_name(""));
    }

    #[test]
    fn detects_format_profiles_and_the_include_line() {
        let dir = tmpdir("detect");
        fs::write(dir.join("hyprland.conf"), "general {}\n").unwrap();
        let paths = paths_in(&dir, &HyprlandConfig::default());
        assert_eq!(paths.format, Format::Conf);
        assert_eq!(paths.generated, dir.join("laishell.conf"));
        assert!(!is_included(&paths));

        fs::write(dir.join("hyprland.lua"), "-- laishell.lua\nhl.config({})\n").unwrap();
        let paths = paths_in(&dir, &HyprlandConfig::default());
        assert_eq!(paths.format, Format::Lua);
        assert!(!is_included(&paths), "a commented mention does not count");
        fs::write(
            dir.join("hyprland.lua"),
            format!("hl.config({{}})\n{}\n", include_line(&paths)),
        )
        .unwrap();
        assert!(is_included(&paths));

        let created = create_profile(&paths, "work").unwrap();
        assert!(created.ends_with("profiles/work.lua"));
        assert!(create_profile(&paths, "work").is_err());
        assert!(create_profile(&paths, "bad name").is_err());
        fs::write(paths.profiles_dir.join("old.conf"), "# other format").unwrap();
        let list = list_profiles(&paths.profiles_dir, Format::Lua);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "work");
        assert_eq!(list[0].description, "work: what this profile changes");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lua_include_line_skips_a_missing_file() {
        let paths = Paths {
            format: Format::Lua,
            main: PathBuf::from("/x/hyprland.lua"),
            generated: PathBuf::from("/x/laishell.lua"),
            profiles_dir: PathBuf::from("/x/profiles"),
        };
        let line = include_line(&paths);
        assert!(line.contains("io.open(f)"));
        assert!(line.contains("\"/x/laishell.lua\""));
    }
}

use crate::config::{config_dir, xdg_base, Config, ThemePalette};
use crate::system::spawn_shell_detached;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct NamedTheme {
    pub name: String,
    pub description: String,
    pub palette: ThemePalette,
    pub is_custom: bool,
}

/// Returns all built-in themes merged with themes from `config.yaml` and `~/.config/laishell/themes/*.yaml`.
pub fn all_themes(config: &Config) -> Vec<NamedTheme> {
    let mut map: BTreeMap<String, NamedTheme> = BTreeMap::new();

    for t in builtin_themes() {
        map.insert(t.name.clone(), t);
    }

    // Generated from the current wallpaper by pywal.
    let t = pywal_theme();
    map.insert(t.name.clone(), t);

    // Load optional standalone theme files from ~/.config/laishell/themes/*.yaml
    let themes_dir = config_dir().join("themes");
    if let Ok(entries) = fs::read_dir(themes_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("yaml" | "yml")
            ) {
                if let (Some(stem), Ok(raw)) = (
                    path.file_stem().and_then(|s| s.to_str()),
                    fs::read_to_string(&path),
                ) {
                    if let Ok(palette) = serde_yaml::from_str::<ThemePalette>(&raw) {
                        map.insert(
                            stem.to_string(),
                            NamedTheme {
                                name: stem.to_string(),
                                description: "Custom file theme".to_string(),
                                palette,
                                is_custom: true,
                            },
                        );
                    }
                }
            }
        }
    }

    // Config-defined themes override built-in/file presets with the same name
    for (name, palette) in &config.themes {
        map.insert(
            name.clone(),
            NamedTheme {
                name: name.clone(),
                description: "Config theme".to_string(),
                palette: palette.clone(),
                is_custom: true,
            },
        );
    }

    map.into_values().collect()
}

pub fn resolve_theme(config: &Config, name: &str) -> NamedTheme {
    let themes = all_themes(config);
    themes
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .cloned()
        .or_else(|| themes.into_iter().find(|t| t.name == "laios"))
        .unwrap_or_else(|| NamedTheme {
            name: "laios".to_string(),
            description: "Default".to_string(),
            palette: ThemePalette::default(),
            is_custom: false,
        })
}

pub fn builtin_themes() -> Vec<NamedTheme> {
    let mut themes = vec![
        NamedTheme {
            name: "laios".to_string(),
            description: "Quickshell LaiOS palette (#111122, #222233, #ccccff)".to_string(),
            palette: ThemePalette::default(),
            is_custom: false,
        },
        NamedTheme {
            name: "catppuccin-mocha".to_string(),
            description: "Soothing pastel dark palette".to_string(),
            palette: ThemePalette {
                bg: "#1e1e2e".to_string(),
                bg_alt: "#181825".to_string(),
                surface: "#313244".to_string(),
                border: "#45475a".to_string(),
                fg: "#cdd6f4".to_string(),
                fg_muted: "#a6adc8".to_string(),
                accent: "#cba6f7".to_string(),
                accent2: "#89b4fa".to_string(),
                success: "#a6e3a1".to_string(),
                warning: "#f9e2af".to_string(),
                danger: "#f38ba8".to_string(),
                bar_opacity: 0.92,
                overlay_opacity: 0.80,
                radius: 10,
            },
            is_custom: false,
        },
        NamedTheme {
            name: "tokyo-night".to_string(),
            description: "Clean dark blue with neon indigo & cyan highlights".to_string(),
            palette: ThemePalette {
                bg: "#1a1b26".to_string(),
                bg_alt: "#16161e".to_string(),
                surface: "#24283b".to_string(),
                border: "#3b4261".to_string(),
                fg: "#c0caf5".to_string(),
                fg_muted: "#7aa2f7".to_string(),
                accent: "#7aa2f7".to_string(),
                accent2: "#7dcfff".to_string(),
                success: "#9ece6a".to_string(),
                warning: "#e0af68".to_string(),
                danger: "#f7768e".to_string(),
                bar_opacity: 0.92,
                overlay_opacity: 0.80,
                radius: 10,
            },
            is_custom: false,
        },
        NamedTheme {
            name: "nord".to_string(),
            description: "Arctic bluish-gray with frost highlights".to_string(),
            palette: ThemePalette {
                bg: "#2e3440".to_string(),
                bg_alt: "#242933".to_string(),
                surface: "#3b4252".to_string(),
                border: "#4c566a".to_string(),
                fg: "#eceff4".to_string(),
                fg_muted: "#9aa5ba".to_string(),
                accent: "#88c0d0".to_string(),
                accent2: "#81a1c1".to_string(),
                success: "#a3be8c".to_string(),
                warning: "#ebcb8b".to_string(),
                danger: "#bf616a".to_string(),
                bar_opacity: 0.92,
                overlay_opacity: 0.80,
                radius: 8,
            },
            is_custom: false,
        },
        NamedTheme {
            name: "rose-pine".to_string(),
            description: "All natural pine, faux fur and a bit of soho vibes".to_string(),
            palette: ThemePalette {
                bg: "#191724".to_string(),
                bg_alt: "#1f1d2e".to_string(),
                surface: "#26233a".to_string(),
                border: "#403d52".to_string(),
                fg: "#e0def4".to_string(),
                fg_muted: "#908caa".to_string(),
                accent: "#ebbcba".to_string(),
                accent2: "#c4a7e7".to_string(),
                success: "#9ccfd8".to_string(),
                warning: "#f6c177".to_string(),
                danger: "#eb6f92".to_string(),
                bar_opacity: 0.92,
                overlay_opacity: 0.80,
                radius: 10,
            },
            is_custom: false,
        },
        NamedTheme {
            name: "gruvbox-dark".to_string(),
            description: "Warm retro groove with amber & aqua accents".to_string(),
            palette: ThemePalette {
                bg: "#282828".to_string(),
                bg_alt: "#1d2021".to_string(),
                surface: "#3c3836".to_string(),
                border: "#504945".to_string(),
                fg: "#ebdbb2".to_string(),
                fg_muted: "#a89984".to_string(),
                accent: "#fabd2f".to_string(),
                accent2: "#8ec07c".to_string(),
                success: "#b8bb26".to_string(),
                warning: "#fe8019".to_string(),
                danger: "#fb4934".to_string(),
                bar_opacity: 0.94,
                overlay_opacity: 0.80,
                radius: 6,
            },
            is_custom: false,
        },
        NamedTheme {
            name: "kanagawa".to_string(),
            description: "Sumi ink dark tones inspired by Hokusai".to_string(),
            palette: ThemePalette {
                bg: "#1f1f28".to_string(),
                bg_alt: "#16161d".to_string(),
                surface: "#2a2a37".to_string(),
                border: "#363646".to_string(),
                fg: "#dcd7ba".to_string(),
                fg_muted: "#938aa9".to_string(),
                accent: "#7e9cd8".to_string(),
                accent2: "#957fb8".to_string(),
                success: "#98bb6c".to_string(),
                warning: "#e6c384".to_string(),
                danger: "#e82424".to_string(),
                bar_opacity: 0.93,
                overlay_opacity: 0.80,
                radius: 8,
            },
            is_custom: false,
        },
    ];
    themes.extend(extra_themes());
    themes
}

/// Compact constructor for presets: `[bg, bg_alt, surface, border, fg, fg_muted, accent, accent2, success, warning, danger]`.
fn preset(name: &str, description: &str, c: [&str; 11], radius: u32) -> NamedTheme {
    NamedTheme {
        name: name.to_string(),
        description: description.to_string(),
        palette: ThemePalette {
            bg: c[0].to_string(),
            bg_alt: c[1].to_string(),
            surface: c[2].to_string(),
            border: c[3].to_string(),
            fg: c[4].to_string(),
            fg_muted: c[5].to_string(),
            accent: c[6].to_string(),
            accent2: c[7].to_string(),
            success: c[8].to_string(),
            warning: c[9].to_string(),
            danger: c[10].to_string(),
            bar_opacity: 0.92,
            overlay_opacity: 0.80,
            radius,
        },
        is_custom: false,
    }
}

fn extra_themes() -> Vec<NamedTheme> {
    vec![
        preset(
            "dracula",
            "Dark purple with vivid pink, cyan and green accents",
            [
                "#282a36", "#21222c", "#44475a", "#6272a4", "#f8f8f2", "#bd93f9", "#bd93f9",
                "#8be9fd", "#50fa7b", "#f1fa8c", "#ff5555",
            ],
            10,
        ),
        preset(
            "onedark-vivid",
            "One Dark with saturated, high-chroma accents",
            [
                "#282c34", "#21252b", "#353b45", "#4b5263", "#abb2bf", "#7f848e", "#61afef",
                "#2bbac5", "#89ca78", "#e5c07b", "#ef596f",
            ],
            8,
        ),
        preset(
            "onedark",
            "Atom One Dark: balanced slate with soft blue and green",
            [
                "#282c34", "#21252b", "#3e4451", "#4b5263", "#abb2bf", "#5c6370", "#61afef",
                "#56b6c2", "#98c379", "#e5c07b", "#e06c75",
            ],
            8,
        ),
        preset(
            "solarized-dark",
            "Ethan Schoonover's low-contrast teal classic",
            [
                "#002b36", "#073642", "#0f4552", "#586e75", "#93a1a1", "#657b83", "#268bd2",
                "#2aa198", "#859900", "#b58900", "#dc322f",
            ],
            6,
        ),
        preset(
            "solarized-light",
            "Warm paper-white light variant of Solarized",
            [
                "#fdf6e3", "#eee8d5", "#e4dcc3", "#93a1a1", "#073642", "#657b83", "#268bd2",
                "#2aa198", "#859900", "#b58900", "#dc322f",
            ],
            6,
        ),
        preset(
            "everforest",
            "Comfortable green-tinted forest palette",
            [
                "#2d353b", "#232a2e", "#3d484d", "#475258", "#d3c6aa", "#859289", "#a7c080",
                "#83c092", "#a7c080", "#dbbc7f", "#e67e80",
            ],
            10,
        ),
        preset(
            "ayu-mirage",
            "Muted dusk blue with warm orange highlights",
            [
                "#1f2430", "#1a1f29", "#2d3640", "#3d4752", "#cccac2", "#707a8c", "#ffcc66",
                "#73d0ff", "#87d96c", "#ffa759", "#f28779",
            ],
            8,
        ),
        preset(
            "github-dark",
            "GitHub's dark default: neutral gray with blue links",
            [
                "#0d1117", "#010409", "#21262d", "#30363d", "#e6edf3", "#8b949e", "#58a6ff",
                "#79c0ff", "#3fb950", "#d29922", "#f85149",
            ],
            8,
        ),
        preset(
            "night-owl",
            "Deep navy tuned for late-night coding",
            [
                "#011627", "#010e1a", "#0b2942", "#1d3b53", "#d6deeb", "#5f7e97", "#82aaff",
                "#7fdbca", "#addb67", "#ecc48d", "#ef5350",
            ],
            8,
        ),
        preset(
            "monokai",
            "Classic high-contrast olive dark with neon accents",
            [
                "#272822", "#1e1f1c", "#3e3d32", "#49483e", "#f8f8f2", "#75715e", "#a6e22e",
                "#66d9ef", "#a6e22e", "#e6db74", "#f92672",
            ],
            6,
        ),
        preset(
            "oxocarbon",
            "IBM Carbon-inspired near-black with electric accents",
            [
                "#161616", "#0f0f0f", "#262626", "#393939", "#f2f4f8", "#878d96", "#78a9ff",
                "#33b1ff", "#42be65", "#f1c21b", "#ff7eb6",
            ],
            6,
        ),
        preset(
            "material-ocean",
            "Material Design ocean: deep blue-gray with teal",
            [
                "#0f111a", "#090b10", "#1a1c25", "#292d3e", "#a6accd", "#464b5d", "#82aaff",
                "#89ddff", "#c3e88d", "#ffcb6b", "#f07178",
            ],
            10,
        ),
        preset(
            "synthwave",
            "Neon magenta and cyan over night purple",
            [
                "#262335", "#241b2f", "#34294f", "#495495", "#ffffff", "#848bbd", "#ff7edb",
                "#36f9f6", "#72f1b8", "#fede5d", "#fe4450",
            ],
            10,
        ),
        // Taken from the CSS variables of https://scrumd.app. Cards are filled with `bg_alt`, which
        // must sit below `bg` for them to read as framed panels, so the neutrals step down one
        // shade from the site's (bg0_h / bg1 / bg2).
        preset(
            "scrumdapp",
            "Scrumdapp's warm gruvbox palette with blue & purple accents",
            [
                "#282828", "#1d2021", "#3c3836", "#504945", "#fbf1c7", "#a89984", "#83a598",
                "#d3869b", "#b8bb26", "#fabd2f", "#fb4934",
            ],
            8,
        ),
    ]
}

/// `$XDG_CACHE_HOME/wal/colors.json`, written by pywal (and pywal16 / wallust in pywal mode).
pub fn pywal_colors_path() -> PathBuf {
    xdg_base("XDG_CACHE_HOME", ".cache")
        .join("wal")
        .join("colors.json")
}

/// Colour files the `pywal` theme can read: pywal's own, and the one laishell generates from
/// each wallpaper it applies (`system::wallcolors`).
pub fn pywal_sources() -> [PathBuf; 2] {
    [
        pywal_colors_path(),
        crate::system::wallcolors::colors_path(),
    ]
}

/// The `pywal` theme, read fresh on every lookup from the most recently written colour file,
/// so a new wallpaper (or a manual `wal` run) restyles the shell on its own. Until any colours
/// exist, e.g. before the first wallpaper is set, it uses the default palette.
pub fn pywal_theme() -> NamedTheme {
    let newest = pywal_sources()
        .into_iter()
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .max_by_key(|(modified, _)| *modified);
    let palette = newest
        .as_ref()
        .and_then(|(_, p)| fs::read_to_string(p).ok())
        .and_then(|raw| pywal_palette(&raw));
    let description = if palette.is_some() {
        "Colours generated from your current wallpaper"
    } else {
        "Colours follow your wallpaper once one is set"
    };
    NamedTheme {
        name: "pywal".to_string(),
        description: description.to_string(),
        palette: palette.unwrap_or_default(),
        is_custom: false,
    }
}

/// Maps pywal's `colors.json` onto the shell palette. pywal only provides a background,
/// foreground and 16 terminal colours, so the in-between surface tones are mixed from bg/fg.
fn pywal_palette(raw: &str) -> Option<ThemePalette> {
    let json: serde_json::Value = serde_json::from_str(raw).ok()?;
    let color = |n: u8| -> Option<String> {
        json.get("colors")?
            .get(format!("color{n}"))?
            .as_str()
            .and_then(normalize_hex)
    };
    let special = |k: &str| -> Option<String> {
        json.get("special")?
            .get(k)?
            .as_str()
            .and_then(normalize_hex)
    };

    let bg = special("background").or_else(|| color(0))?;
    let fg = special("foreground").or_else(|| color(15))?;
    let accent = color(4).unwrap_or_else(|| fg.clone());

    Some(ThemePalette {
        bg_alt: mix_hex(&bg, "#000000", 0.25),
        surface: mix_hex(&bg, &fg, 0.12),
        border: mix_hex(&bg, &fg, 0.22),
        fg_muted: mix_hex(&bg, &fg, 0.62),
        accent2: color(6).unwrap_or_else(|| accent.clone()),
        success: color(2).unwrap_or_else(|| accent.clone()),
        warning: color(3).unwrap_or_else(|| accent.clone()),
        danger: color(1).unwrap_or_else(|| accent.clone()),
        accent,
        bg,
        fg,
        bar_opacity: 0.92,
        overlay_opacity: 0.80,
        radius: 10,
    })
}

fn parse_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let t = hex.trim().trim_start_matches('#');
    if t.len() != 6 {
        return None;
    }
    Some((
        u8::from_str_radix(&t[0..2], 16).ok()?,
        u8::from_str_radix(&t[2..4], 16).ok()?,
        u8::from_str_radix(&t[4..6], 16).ok()?,
    ))
}

fn normalize_hex(hex: &str) -> Option<String> {
    let (r, g, b) = parse_hex(hex)?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Linear blend from `a` (t = 0) to `b` (t = 1).
fn mix_hex(a: &str, b: &str, t: f64) -> String {
    let (Some(x), Some(y)) = (parse_hex(a), parse_hex(b)) else {
        return a.to_string();
    };
    let ch = |p: u8, q: u8| (p as f64 + (q as f64 - p as f64) * t).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        ch(x.0, y.0),
        ch(x.1, y.1),
        ch(x.2, y.2)
    )
}

fn hex_to_rgba(hex: &str, alpha: f64) -> String {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&trimmed[0..2], 16),
            u8::from_str_radix(&trimmed[2..4], 16),
            u8::from_str_radix(&trimmed[4..6], 16),
        ) {
            return format!("rgba({r}, {g}, {b}, {:.2})", alpha.clamp(0.0, 1.0));
        }
    }
    hex.to_string()
}

/// Generates complete GTK4 CSS from the active theme + config typography + optional `~/.config/laishell/custom.css`.
pub fn generate_css(config: &Config, theme: &NamedTheme) -> String {
    let p = &theme.palette;
    let bar_bg = hex_to_rgba(&p.bg, p.bar_opacity);
    let overlay_bg = hex_to_rgba(&p.bg, p.overlay_opacity);
    let surface_soft = hex_to_rgba(&p.surface, 0.78);
    let surface_tile = hex_to_rgba(&p.surface, 0.52);
    // Selection and icon chips: a light wash of the theme's own accent (never a computed hue).
    let fg_tile_sel = hex_to_rgba(&p.accent, 0.34);
    let sel_border = p.accent.clone();
    let chip_bg = hex_to_rgba(&p.accent, 0.28);
    let fg_border = hex_to_rgba(&p.fg, 0.48);
    let r = p.radius;
    let r_sm = (r * 3 / 4).max(6);
    let r_tile = (r + 4).max(14);
    let font = font_stack(&config.font_family);
    let font_size = config.font_size;
    let overlay_font_size = (font_size + 2).max(13);
    let bar_font_size = font_size.saturating_sub(1).max(9);

    let mut css = format!(
        r#"
window, .laishell-root {{
    background: transparent;
    color: {fg};
    font-family: {font}, monospace;
    font-size: {font_size}px;
}}

/* ================= TOP / BOTTOM BAR (Quickshell BarGroup style) ================= */
.bar-root-islands {{
    background: transparent;
}}

.bar-root-islands button,
.bar-container button {{
    min-height: 0;
    min-width: 0;
    padding: 0;
    margin: 0;
    box-shadow: none;
}}

.bar-island {{
    background-color: {bar_bg};
    border: 1px solid {border};
    border-radius: {r}px;
    padding: 0 7px;
    min-height: 0;
    font-size: {bar_font_size}px;
}}

/* Keep every bar label vertically centered: no stray padding or extra line spacing */
.bar-island label,
.bar-container label {{
    padding-top: 0;
    padding-bottom: 0;
    margin-top: 0;
    margin-bottom: 0;
    min-height: 0;
    line-height: 1;
}}

.bar-container {{
    background-color: {bar_bg};
    border: 1px solid {border};
    border-radius: {r}px;
    padding: 0 7px;
    min-height: 0;
    font-size: {bar_font_size}px;
}}

.bar-pill {{
    background: transparent;
    border-radius: 999px;
    padding: 0 5px;
    min-height: 0;
    color: {fg};
    transition: background-color 120ms ease;
}}

.bar-pill:hover {{
    background-color: {surface_soft};
}}

.bar-pill.timer-done {{
    color: {warning};
}}

.bar-button,
.bar-button:hover,
.bar-button:active,
.bar-button:focus,
.bar-button:focus-visible {{
    background: none;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
}}

.bar-button {{
    background: transparent;
    border: none;
    box-shadow: none;
    padding: 0;
    margin: 0;
    min-height: 0;
    min-width: 0;
    color: {fg};
}}

.bar-mode-pill {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    color: {fg};
    font-weight: 800;
    border-radius: {r_sm}px;
    padding: 0 6px;
    min-height: 0;
    transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}}

.bar-mode-pill:hover {{
    background-color: {accent};
    border-color: {accent};
    color: {bg};
}}

/* Quickshell WorkspaceItem pill aesthetic */
.bar-workspaces {{
    background: transparent;
    padding: 0 2px;
    min-height: 0;
}}

.bar-workspaces .ws-btn {{
    background-color: {fg_muted};
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    border-radius: 999px;
    color: {fg};
    padding: 1px 4px 0 4px;
    margin: 0 2px;
    min-height: 11px;
    min-width: 20px;
    font-size: 8px;
    font-weight: 700;
    transition: min-width 180ms ease, background-color 180ms ease, color 180ms ease;
}}

.bar-workspaces .ws-btn:focus,
.bar-workspaces .ws-btn:focus-visible,
.bar-workspaces .ws-btn:active {{
    background-image: none;
    box-shadow: none;
    outline: none;
}}

.bar-workspaces .ws-btn:hover {{
    background-color: {surface};
    color: {fg};
}}

.bar-workspaces .ws-btn.occupied {{
    background-color: {fg_muted};
    color: {fg};
}}

.bar-workspaces .ws-btn.active {{
    background-color: {fg};
    color: {bg};
    min-width: 40px;
    min-height: 11px;
    margin: 0 2px;
    font-weight: 700;
}}

.bar-active-window {{
    color: {fg_muted};
    padding: 0 4px;
}}

.bar-clock {{
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg};
    padding: 0 4px;
}}

.bar-separator {{
    color: alpha({border}, 0.8);
    padding: 0 2px;
}}

/* Battery alert tiers (warn <30%, low <15%, crit <10%) */
.bar-warn {{
    background-color: alpha({warning}, 0.24);
    border: 1px solid alpha({warning}, 0.6);
    color: {warning};
    border-radius: 999px;
    padding: 0 7px;
    font-weight: 700;
    font-feature-settings: "tnum";
}}

.bar-danger {{
    background-color: alpha({danger}, 0.24);
    border: 1px solid alpha({danger}, 0.65);
    color: {danger};
    border-radius: 999px;
    padding: 0 7px;
    font-weight: 700;
    font-feature-settings: "tnum";
}}

.bar-crit {{
    background-color: {danger};
    color: {bg};
    border-radius: 999px;
    padding: 0 9px;
    font-weight: 800;
    font-feature-settings: "tnum";
}}

.bar-muted {{
    color: {fg_muted};
}}

.bar-power-saver {{
    background-color: alpha({success}, 0.16);
    border: 1px solid alpha({success}, 0.45);
    color: {success};
    border-radius: 999px;
    padding: 0 7px;
    font-weight: 600;
}}

.bar-power-perf {{
    background-color: alpha({warning}, 0.2);
    border: 1px solid alpha({warning}, 0.55);
    color: {warning};
    border-radius: 999px;
    padding: 0 7px;
    font-weight: 600;
}}

/* ================= VIM COMMAND OVERLAY ================= */
.overlay-backdrop {{
    background-color: transparent;
}}

.overlay-scrim {{
    background-color: {overlay_bg};
}}

.overlay-panel {{
    background-color: transparent;
    border: none;
    border-radius: 0;
    font-size: {overlay_font_size}px;
}}

.overlay-topbar {{
    padding: 14px 28px 8px 28px;
}}

.mode-badge {{
    border-radius: 999px;
    padding: 4px 12px;
    min-height: 0;
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.4px;
    color: {bg};
    background-color: {fg};
}}

.mode-badge.mode-filter {{
    background-color: {accent2};
    color: {bg};
}}

.mode-badge.mode-command {{
    background-color: {accent};
    color: {bg};
}}

.mode-badge.mode-prompt {{
    background-color: {warning};
    color: {bg};
}}

.mode-badge.mode-confirm {{
    background-color: {danger};
    color: {bg};
}}

.crumb-link {{
    font-weight: 600;
    color: {fg_muted};
    transition: color 120ms ease;
}}

.crumb-link:hover {{
    color: {accent2};
}}

.crumb-current {{
    font-weight: 800;
    color: {fg};
}}

.crumb-sep {{
    color: alpha({border}, 0.85);
    font-weight: 700;
}}

.header-breadcrumb {{
    font-weight: 700;
    font-size: 14px;
    color: {fg};
    margin-left: 4px;
}}

.header-count {{
    color: {fg_muted};
    font-size: 12px;
    font-weight: 700;
    font-feature-settings: "tnum";
}}

/* Centered pill search / command bar */
.search-bar-wrap {{
    padding: 6px 24px 12px 24px;
}}

.search-pill {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: 999px;
    padding: 9px 18px;
    transition: background-color 140ms ease, border-color 140ms ease;
}}

.search-pill.inline {{
    padding: 6px 16px;
}}

.search-pill:hover {{
    border-color: {border};
}}

.search-pill.focused {{
    background-color: {bg};
    border-color: {accent};
    box-shadow: 0 0 0 2px alpha({accent}, 0.22);
}}

.search-pill-icon {{
    color: {accent2};
    font-size: 15px;
    font-weight: 800;
}}

.search-pill-text {{
    color: {fg};
    font-size: 14px;
    font-weight: 500;
}}

.search-pill-text.placeholder {{
    color: {fg_muted};
    font-weight: 400;
}}

/* Calculator Hero Banner (shown above the app grid) */
.calc-hero {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: {r_tile}px;
    padding: 14px 20px;
    margin: 4px 4px 10px 4px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.calc-hero.selected {{
    background-color: {fg_tile_sel};
    border-color: {sel_border};
}}

.calc-hero-icon {{
    font-size: 26px;
    color: {accent2};
}}

.calc-hero-value {{
    font-size: 22px;
    font-weight: 800;
    font-feature-settings: "tnum";
    color: {fg};
}}

.calc-hero-sub {{
    font-size: 12px;
    color: {fg_muted};
}}

/* App Launcher Icon Grid */
.app-tile {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: {r_tile}px;
    padding: 16px 10px 14px 10px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.app-tile:hover {{
    background-color: {surface_tile};
    border-color: {surface};
}}

.app-tile.selected {{
    background-color: {fg_tile_sel};
    border-color: {sel_border};
}}

.app-tile-glyph {{
    font-size: 38px;
    color: {fg};
}}

.app-tile-title {{
    font-size: 12px;
    font-weight: 600;
    color: {fg};
}}

/* Emoji board */
.emoji-tile {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: {r_sm}px;
    padding: 6px 0;
    transition: all 100ms ease;
}}

.emoji-tile:hover {{
    background-color: {surface_tile};
    border-color: {surface};
}}

.emoji-tile.selected {{
    background-color: {fg_tile_sel};
    border: 1px solid {sel_border};
}}

.emoji-glyph {{
    font-size: 28px;
}}

/* Leader menu: framed section cards flowing into which-key columns */
flowboxchild {{
    padding: 0;
    background: transparent;
}}

.leader-greeting-title {{
    font-size: 26px;
    font-weight: 800;
    color: {fg};
}}

.leader-greeting-sub {{
    font-size: 13px;
    color: {fg_muted};
}}

.leader-row {{
    background: transparent;
    border: 1px solid transparent;
    border-radius: {r_sm}px;
    padding: 9px 12px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.leader-row:hover {{
    background-color: alpha({fg}, 0.05);
}}

.leader-row.selected {{
    background-color: {fg_tile_sel};
    border-color: {sel_border};
}}

/* Single-letter shortcut drawn as a physical keycap */
.leader-key {{
    background-color: alpha({surface}, 0.85);
    color: {fg};
    border: 1px solid {fg_border};
    border-bottom-width: 3px;
    border-radius: 7px;
    font-size: 14px;
    font-weight: 800;
    min-width: 32px;
    min-height: 28px;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
}}

.leader-row.selected .leader-key {{
    background-color: {accent};
    color: {bg};
    border-color: {accent};
}}

.leader-row-icon {{
    font-size: 19px;
    min-width: 38px;
    min-height: 38px;
    border-radius: 999px;
    background-color: {chip_bg};
    color: {fg};
    transition: background-color 120ms ease, color 120ms ease;
}}

.leader-row:hover .leader-row-icon,
.leader-row.selected .leader-row-icon {{
    background-color: {accent};
    color: {bg};
}}

.leader-title {{
    font-size: 14px;
    font-weight: 700;
    color: {fg};
}}

.leader-desc {{
    color: {fg_muted};
    font-size: 12px;
}}

/* Vim-style relative line-number gutter */
.line-number {{
    min-width: 22px;
    font-size: 12px;
    font-feature-settings: "tnum";
    color: alpha({fg_muted}, 0.55);
}}

.line-number.current {{
    color: {fg};
    font-weight: 700;
}}

.item-title {{
    font-size: 14px;
    font-weight: 700;
    color: {fg};
}}

.item-subtitle {{
    color: {fg_muted};
    font-size: 12px;
}}

/* Wallpaper & Theme Thumbnail Cards */
.thumb-card {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: {r_tile}px;
    padding: 8px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.thumb-card:hover {{
    border-color: {border};
}}

.thumb-card.selected {{
    border-color: {sel_border};
    background-color: {fg_tile_sel};
}}

/* Category tabs (emoji board) */
.tab-bar {{
    padding: 2px 0 0 0;
}}

.tab-chip {{
    font-size: 20px;
    padding: 6px 12px;
    border: 2px solid transparent;
    border-radius: 999px;
    transition: all 120ms ease;
}}

.tab-chip:hover {{
    background-color: {surface_tile};
}}

.tab-chip.selected {{
    background-color: {fg_tile_sel};
    border-color: {sel_border};
}}

.tab-title {{
    font-size: 11px;
    font-weight: 700;
    color: {fg_muted};
    padding: 2px 0 4px 0;
}}

/* Display Settings: interactive 2D monitor arrangement stage & switcher */
.display-stage {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: {r_tile}px;
    margin: 4px 20px 2px 20px;
    padding: 12px 16px;
}}

.display-stage-header {{
    padding: 0 2px 6px 2px;
}}

.display-stage-index {{
    background-color: {accent};
    color: {bg};
    border-radius: 6px;
    min-width: 24px;
    min-height: 24px;
    padding: 0 6px;
    font-size: 12px;
    font-weight: 800;
    font-feature-settings: "tnum";
}}

.display-stage-title {{
    font-size: 16px;
    font-weight: 800;
    color: {fg};
}}

.display-stage-connector {{
    font-size: 12px;
    font-weight: 600;
    color: {fg_muted};
}}

.display-stage-hint {{
    font-size: 11px;
    font-weight: 600;
    color: {fg_muted};
}}

.display-stage-hint.active {{
    color: {accent2};
    font-weight: 700;
}}

.display-stage-btn {{
    background-color: alpha({surface}, 0.85);
    color: {fg};
    border: 1px solid {border};
    border-radius: 999px;
    padding: 4px 12px;
    min-height: 0;
    font-size: 12px;
    font-weight: 700;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.display-stage-btn:hover {{
    background-color: {fg_tile_sel};
    border-color: {sel_border};
}}

.display-stage-canvas {{
    border-radius: {r_sm}px;
}}

.display-stage-tabs {{
    padding-top: 8px;
}}

.display-stage-tab {{
    background-color: transparent;
    border: 1px solid {surface};
    border-radius: 999px;
    padding: 5px 11px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.display-stage-tab:hover {{
    background-color: {surface_tile};
    border-color: {border};
}}

.display-stage-tab.selected {{
    background-color: {fg_tile_sel};
    border-color: {sel_border};
}}

.display-stage-tab.disabled {{
    opacity: 0.65;
}}

.display-stage-tab-num {{
    background-color: {surface};
    color: {fg};
    border-radius: 999px;
    min-width: 20px;
    min-height: 20px;
    font-size: 11px;
    font-weight: 800;
    font-feature-settings: "tnum";
}}

.display-stage-tab.selected .display-stage-tab-num {{
    background-color: {accent};
    color: {bg};
}}

.display-stage-tab-name {{
    font-size: 13px;
    font-weight: 700;
    color: {fg};
}}

.display-stage-tab-meta {{
    font-size: 11px;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

/* Screenshot picker: frozen screens, mode bar and size label */
.shot-window {{
    background: transparent;
}}

.shot-toolbar {{
    background-color: {bar_bg};
    border: 1px solid {border};
    border-radius: {r_tile}px;
    padding: 8px;
    margin-top: 28px;
    box-shadow: 0 8px 28px alpha(black, 0.45);
}}

.shot-toolbar .ui-chip {{
    min-width: 150px;
}}

.shot-toolbar .ui-chip.on {{
    background-color: alpha({accent}, 0.24);
    border-color: {accent};
}}

.shot-size {{
    background-color: {bar_bg};
    border: 1px solid {border};
    border-radius: {r_sm}px;
    padding: 4px 10px;
    font-size: 12px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg};
}}

/* Multi-monitor Identify OSD badge */
.display-identify-window {{
    background: transparent;
}}

.display-identify-osd {{
    background-color: {bar_bg};
    border: 2px solid {accent};
    border-radius: {r_tile}px;
    padding: 16px 22px;
    box-shadow: 0 8px 28px alpha(black, 0.45);
}}

.display-identify-num {{
    background-color: {accent};
    color: {bg};
    border-radius: {r_sm}px;
    min-width: 44px;
    min-height: 44px;
    font-size: 24px;
    font-weight: 900;
    font-feature-settings: "tnum";
}}

.display-identify-name {{
    font-size: 20px;
    font-weight: 800;
    color: {fg};
}}

.display-identify-sub {{
    font-size: 13px;
    font-weight: 600;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

/* Section headings (emoji board) */
.section-title {{
    font-size: 12px;
    font-weight: 800;
    color: {fg_muted};
    padding: 10px 6px 4px 6px;
}}

.emoji-text {{
    font-size: 15px;
    font-weight: 600;
}}

/* Action chips above card grids (wallpaper shuffle / playback mode) */
.action-bar {{
    margin: 4px 0 6px 0;
}}

.action-chip {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: 999px;
    padding: 8px 18px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.action-chip:hover {{
    border-color: {border};
}}

.action-chip.selected {{
    border-color: {sel_border};
    background-color: {fg_tile_sel};
}}

.action-chip-icon {{
    font-size: 20px;
    color: {accent2};
}}

/* Now-playing media cards (bottom of the launcher) */
.media-bar {{
    padding: 8px 16px 12px 16px;
}}

.media-card {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: {r_tile}px;
    padding: 8px 12px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.media-card.playing {{
    border-color: alpha({accent}, 0.55);
}}

.media-card.selected {{
    border-color: {sel_border};
    background-color: {fg_tile_sel};
}}

.media-progress trough {{
    min-height: 4px;
    border-radius: 999px;
    background-color: {surface};
}}

.media-progress progress {{
    min-height: 4px;
    border-radius: 999px;
    background-color: {accent2};
}}

.media-time {{
    font-size: 10px;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

.media-art {{
    border-radius: {r_sm}px;
    background-color: {surface};
}}

.media-art-fallback {{
    font-size: 24px;
    color: {fg_muted};
}}

.media-title {{
    font-size: 13px;
    font-weight: 700;
    color: {fg};
}}

.media-artist {{
    font-size: 11px;
    color: {fg_muted};
}}

.media-btn {{
    background: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    min-height: 0;
    min-width: 0;
    padding: 6px 9px;
    color: {fg};
    font-size: 15px;
    transition: background-color 120ms ease;
}}

.media-btn:hover {{
    background-color: {surface_tile};
}}

/* Statusline */
.overlay-statusline {{
    background-color: {bg_alt};
    border-top: 1px solid {surface};
    padding: 8px 28px;
    font-size: 11px;
}}

.status-hints {{
    color: {fg_muted};
}}

/* Footer key hints rendered as tactile keycaps */
.keycap {{
    background-color: {surface};
    color: {fg};
    border: 1px solid {fg_border};
    border-bottom-width: 2px;
    border-radius: 5px;
    padding: 0 6px;
    font-size: 10px;
    font-weight: 800;
    min-width: 12px;
}}

/* Jump mode (`m`): EasyMotion-style label over each item on screen */
.jump-label {{
    background-color: {accent};
    color: {bg};
    border-radius: 5px;
    padding: 1px 6px;
    font-family: monospace;
    font-size: 13px;
    font-weight: 800;
    box-shadow: 0 2px 6px alpha(black, 0.35);
}}

.jump-label.partial {{
    background-color: {accent2};
}}

.status-message {{
    color: {accent2};
    font-weight: 700;
}}

.status-busy {{
    color: {fg};
    font-weight: 700;
}}

.status-error {{
    color: {danger};
    font-weight: 700;
}}

/* Confirmation modal (y/N) over the dimmed overlay */
.confirm-scrim {{
    background-color: alpha({bg}, 0.62);
}}

.confirm-card {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: {r_tile}px;
    padding: 22px 24px 18px 24px;
    box-shadow: 0 18px 48px alpha(black, 0.45);
}}

.confirm-icon {{
    font-size: 20px;
    min-width: 44px;
    min-height: 44px;
    border-radius: 999px;
    background-color: alpha({danger}, 0.16);
    color: {danger};
}}

.confirm-title {{
    font-size: 16px;
    font-weight: 800;
    color: {fg};
}}

.confirm-detail {{
    font-size: 13px;
    color: {fg_muted};
}}

.confirm-choice {{
    padding: 6px 14px;
    border-radius: {r_sm}px;
    border: 1px solid {surface};
    color: {fg_muted};
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.confirm-choice:hover {{
    background-color: alpha({fg}, 0.05);
}}

.confirm-choice.default {{
    border-color: {fg_border};
    background-color: {surface};
    color: {fg};
}}

.confirm-choice.yes {{
    color: {danger};
}}

/* Command overview (`?`): every key and `:` command of the active module */
.help-card {{
    background-color: {bg};
    border: 1px solid {surface};
    border-radius: {r_tile}px;
    padding: 18px 16px 16px 16px;
    margin: 24px;
    box-shadow: 0 18px 48px alpha(black, 0.45);
}}

.help-head {{
    padding: 0 6px;
}}

.help-icon {{
    font-size: 20px;
    min-width: 44px;
    min-height: 44px;
    border-radius: 999px;
    background-color: alpha({accent2}, 0.16);
    color: {accent2};
}}

.help-title {{
    font-size: 16px;
    font-weight: 800;
    color: {fg};
}}

.help-detail {{
    font-size: 12px;
    color: {fg_muted};
}}

.help-row {{
    padding: 6px 12px;
    min-height: 28px;
}}

.help-what {{
    font-size: 13px;
    font-weight: 600;
    color: {fg};
}}

.help-sep {{
    font-size: 11px;
    color: {fg_muted};
}}

.help-command {{
    font-family: monospace;
    font-size: 13px;
    font-weight: 700;
    color: {fg};
}}
"#,
        bg = p.bg,
        bg_alt = p.bg_alt,
        surface = p.surface,
        border = p.border,
        fg = p.fg,
        fg_muted = p.fg_muted,
        accent = p.accent,
        accent2 = p.accent2,
        success = p.success,
        warning = p.warning,
        danger = p.danger,
    );

    css.push_str(&components_css(theme));
    css.push_str(&lock_and_polkit_css(config, theme));
    css.push_str(&notification_css(theme));
    css.push_str(&weather_popover_css(theme));

    let custom_css_path = config_dir().join("custom.css");
    if let Ok(extra) = fs::read_to_string(custom_css_path) {
        if !extra.trim().is_empty() {
            css.push_str("\n/* User custom.css */\n");
            css.push_str(&extra);
        }
    }

    css
}

/// CSS `font-family` / `font-weight` / `font-style` for a Pango-style description such as
/// `"CaskaydiaCove Nerd Font SemiBold Italic"`.
fn font_css(description: &str) -> String {
    let desc = gtk4::pango::FontDescription::from_string(description);
    let family = desc
        .family()
        .map(|f| f.to_string())
        .unwrap_or_else(|| description.to_string());
    let weight = match desc.weight() {
        gtk4::pango::Weight::Thin => 100,
        gtk4::pango::Weight::Ultralight => 200,
        gtk4::pango::Weight::Light | gtk4::pango::Weight::Semilight => 300,
        gtk4::pango::Weight::Medium => 500,
        gtk4::pango::Weight::Semibold => 600,
        gtk4::pango::Weight::Bold => 700,
        gtk4::pango::Weight::Ultrabold => 800,
        gtk4::pango::Weight::Heavy | gtk4::pango::Weight::Ultraheavy => 900,
        _ => 400,
    };
    let style = match desc.style() {
        gtk4::pango::Style::Italic => "italic",
        gtk4::pango::Style::Oblique => "oblique",
        _ => "normal",
    };
    format!(
        "font-family: {}; font-weight: {weight}; font-style: {style};",
        font_stack(&family)
    )
}

/// Lockscreen rules the overlay can change at runtime (blur, dim). Also loaded on its own
/// at every lock, on top of the theme CSS, with the overlay's settings applied.
pub fn lock_override_css(lock: &crate::config::LockConfig, theme: &NamedTheme) -> String {
    // Blur and colour grading are rendered into the background texture (see `lock::`).
    format!(
        ".lock-dim {{ background: {}; }}\n",
        hex_to_rgba(&theme.palette.bg, lock.dim.clamp(0.0, 1.0))
    )
}

/// `background` for the password ring: one colour, or a gradient of several
/// (space-separated theme colour names or hex) at `angle` degrees.
fn ring_background(colors: &str, angle: f64, theme: &NamedTheme) -> String {
    let list: Vec<String> = colors
        .split_whitespace()
        .map(|c| crate::lock::resolve_color(c, theme))
        .collect();
    match list.as_slice() {
        [] => format!("background-color: {};", theme.palette.accent),
        [one] => format!("background-color: {one};"),
        many => format!(
            "background-image: linear-gradient({angle}deg, {});",
            many.join(", ")
        ),
    }
}

/// Styles for the lockscreen (`lock-*`) and the polkit pop-up (`polkit-*`).
fn lock_and_polkit_css(config: &Config, theme: &NamedTheme) -> String {
    let p = &theme.palette;
    let lock = &config.lock;
    let input = &lock.input;
    let color = |name: &str| crate::lock::resolve_color(name, theme);
    let input_font = if input.font_family.trim().is_empty() {
        config.font_family.clone()
    } else {
        input.font_family.trim().to_string()
    };
    let rounding = if input.rounding < 0 {
        "999px".to_string()
    } else {
        format!("{}px", input.rounding)
    };
    let fade = if lock.fade_in_ms > 0 {
        format!(
            "@keyframes lock-fade {{ from {{ opacity: 0; }} to {{ opacity: 1; }} }}\n\
             .lock-fade-in {{ animation: lock-fade {}ms ease-out; }}\n",
            lock.fade_in_ms
        )
    } else {
        String::new()
    };

    format!(
        r#"
/* ================= LOCKSCREEN ================= */
window.lock-window {{
    background: {bg};
}}

.lock-bg-color {{
    background: {bg};
}}

{lock_override}
.lock-label {{
    color: {fg};
}}

{fade}
.lock-input-ring {{
    {ring_bg}
    border-radius: {rounding};
    padding: {border_width}px;
    box-shadow: 0 6px 26px rgba(0, 0, 0, 0.4);
}}

.lock-input-ring.lock-ring-check {{ background-image: none; background-color: {check}; }}
.lock-input-ring.lock-ring-fail {{ background-image: none; background-color: {fail}; }}
.lock-input-ring.lock-ring-caps {{ background-image: none; background-color: {caps}; }}

.lock-input-shake {{
    animation: lock-shake 400ms ease-in-out;
}}

.lock-input-field {{
    background: {inner};
    border-radius: {rounding};
}}

/* The real entry only takes the keyboard input; dots are drawn on top of it. */
.lock-input-entry,
.lock-input-entry:focus,
.lock-input-entry:focus-within {{
    background: none;
    border: none;
    box-shadow: none;
    outline: none;
    min-height: 0;
    padding: 0;
    margin: 0;
    color: transparent;
    caret-color: transparent;
}}

.lock-input-entry text {{
    color: transparent;
    caret-color: transparent;
}}

.lock-input-entry text selection {{
    background: transparent;
    color: transparent;
}}

.lock-input-entry image {{
    opacity: 0;
    min-width: 0;
    min-height: 0;
    margin: 0;
    -gtk-icon-size: 0;
}}

.lock-placeholder {{
    {input_font_css}
    font-size: {input_font_size}px;
    color: {placeholder};
}}

.lock-placeholder-fail {{
    color: {font_color};
    font-style: italic;
}}

@keyframes lock-shake {{
    0%, 100% {{ margin-left: 0; margin-right: 0; }}
    20%, 60% {{ margin-left: 0; margin-right: 16px; }}
    40%, 80% {{ margin-left: 16px; margin-right: 0; }}
}}

.lock-status {{
    {input_font_css}
    font-size: 13px;
}}

.lock-status-info {{ color: {fg_muted}; }}
.lock-status-warn {{ color: {warning}; }}
.lock-status-fail {{ color: {danger}; }}

/* ================= POLKIT POP-UP ================= */
window.polkit-window {{
    background: transparent;
}}

.polkit-backdrop {{
    background: {backdrop};
}}

.polkit-card {{
    background: {bg};
    border: 1px solid {surface};
    border-radius: {radius_lg}px;
    padding: 0;
    box-shadow: 0 18px 48px alpha(black, 0.45);
}}

window.polkit-fail .polkit-card {{
    border-color: {danger};
    animation: lock-shake 400ms ease-in-out;
}}

.polkit-header {{
    padding: 18px 22px 14px 22px;
    border-bottom: 1px solid alpha({surface}, 0.85);
}}

.polkit-icon {{
    font-size: 22px;
    color: {accent};
    min-width: 44px;
    min-height: 44px;
    border-radius: 999px;
    background-color: alpha({accent}, 0.18);
}}

.polkit-title {{
    font-size: 16px;
    font-weight: 800;
    color: {fg};
}}

.polkit-message {{
    font-size: 13px;
    color: {fg_muted};
}}

.polkit-details {{
    font-size: 11px;
    color: {fg_muted};
    background: {bg_alt};
    border: 1px solid alpha({surface}, 0.85);
    border-radius: {radius}px;
    padding: 8px 12px;
    margin: 12px 22px 0 22px;
}}

.polkit-detail-row {{
    padding: 2px 0;
}}

.polkit-detail-key {{
    font-size: 11px;
    font-weight: 600;
    color: {fg_muted};
}}

.polkit-detail-value {{
    font-size: 12px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg};
}}

.polkit-who, .polkit-prompt {{
    font-size: 12px;
    font-weight: 700;
    color: {fg_muted};
    margin: 10px 22px 0 22px;
}}

.polkit-entry {{
    background: {bg_alt};
    color: {fg};
    border: 1px solid {surface};
    border-radius: {radius}px;
    min-height: 36px;
    padding: 0 12px;
    margin: 4px 22px 0 22px;
    box-shadow: none;
    outline: none;
    transition: border-color 120ms ease;
}}

.polkit-entry:focus-within {{
    border-color: {accent};
    box-shadow: 0 0 0 2px alpha({accent}, 0.22);
}}

.polkit-identity {{
    margin: 4px 22px 0 22px;
}}

.polkit-identity button {{
    background: {bg_alt};
    color: {fg};
    border: 1px solid {surface};
    border-radius: {radius}px;
    box-shadow: none;
}}

.polkit-status {{
    font-size: 12px;
    font-weight: 600;
    margin: 6px 22px 0 22px;
}}

.polkit-status-info {{ color: {fg_muted}; }}
.polkit-status-fail {{ color: {danger}; }}

.polkit-footer {{
    padding: 4px 22px 18px 22px;
    margin-top: 4px;
}}

.polkit-btn {{
    background: {surface};
    color: {fg};
    border: 1px solid {border};
    border-radius: {radius}px;
    padding: 6px 14px;
    font-weight: 700;
    box-shadow: none;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.polkit-btn:hover {{
    background: alpha({fg}, 0.10);
    border-color: {fg_muted};
}}

.polkit-btn-primary {{
    background: {accent};
    border-color: {accent};
    color: {bg};
}}

.polkit-btn-primary:hover {{
    background: {accent};
    opacity: 0.92;
}}

.polkit-btn:disabled {{
    opacity: 0.5;
}}
"#,
        bg = p.bg,
        bg_alt = p.bg_alt,
        surface = p.surface,
        border = p.border,
        fg = p.fg,
        fg_muted = p.fg_muted,
        accent = p.accent,
        warning = p.warning,
        danger = p.danger,
        lock_override = lock_override_css(lock, theme),
        input_font_css = font_css(&input_font),
        input_font_size = input.font_size.max(6),
        border_width = input.border_width,
        ring_bg = ring_background(&input.border_color, input.border_angle, theme),
        inner = color(&input.inner_color),
        font_color = color(&input.font_color),
        placeholder = color(&input.placeholder_color),
        check = color(&input.check_color),
        fail = color(&input.fail_color),
        caps = color(&input.capslock_color),
        rounding = rounding,
        backdrop = hex_to_rgba(&p.bg, 0.58),
        radius = (p.radius * 3 / 4).max(6),
        radius_lg = (p.radius + 4).max(14),
    )
}

/// Notification pop-ups (`notif-*`): framed-card anatomy with header band and theme colours only.
fn notification_css(theme: &NamedTheme) -> String {
    let p = &theme.palette;
    format!(
        r#"
/* ================= NOTIFICATIONS ================= */
window.notif-window {{
    background: transparent;
}}

.notif-card {{
    background: {card_bg};
    border: 1px solid {surface};
    border-radius: {radius}px;
    padding: 0;
    box-shadow: 0 12px 32px alpha(black, 0.35);
    transition: border-color 120ms ease;
}}

.notif-card:hover {{
    border-color: {border};
}}

.notif-card.notif-critical {{
    border-color: {danger};
}}

.notif-header {{
    padding: 8px 12px 7px 12px;
    border-bottom: 1px solid alpha({surface}, 0.85);
}}

.notif-app-chip {{
    min-width: 24px;
    min-height: 24px;
    border-radius: 999px;
    background-color: alpha({accent}, 0.22);
    color: {accent};
}}

.notif-card.notif-critical .notif-app-chip {{
    background-color: alpha({danger}, 0.22);
    color: {danger};
}}

.notif-app {{
    font-size: 11px;
    font-weight: 800;
    color: {fg_muted};
}}

.notif-time {{
    font-size: 11px;
    font-weight: 600;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

.notif-glyph {{
    color: {accent2};
    font-size: 13px;
}}

.notif-card.notif-critical .notif-glyph {{
    color: {danger};
}}

.notif-close {{
    background: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    color: {fg_muted};
    min-height: 20px;
    min-width: 20px;
    padding: 0 2px;
    transition: background-color 120ms ease, color 120ms ease;
}}

.notif-close:hover {{
    background-color: alpha({fg}, 0.08);
    color: {fg};
}}

.notif-body-wrap {{
    padding: 10px 12px 12px 12px;
}}

.notif-summary {{
    font-size: 13px;
    font-weight: 800;
    color: {fg};
}}

.notif-body {{
    font-size: 12px;
    color: {fg_muted};
}}

.notif-image {{
    border-radius: {radius_sm}px;
}}

.notif-actions {{
    margin-top: 2px;
}}

.notif-action {{
    background: {bg_alt};
    color: {fg};
    border: 1px solid {surface};
    border-radius: {radius_sm}px;
    box-shadow: none;
    min-height: 28px;
    padding: 0 12px;
    font-size: 12px;
    font-weight: 700;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.notif-action:hover {{
    background: alpha({accent}, 0.20);
    border-color: {accent};
}}

.bar-pill.notif-unread {{
    color: {accent};
}}
"#,
        card_bg = hex_to_rgba(&p.bg_alt, p.overlay_opacity.max(0.94)),
        border = p.border,
        bg_alt = p.bg_alt,
        surface = p.surface,
        fg = p.fg,
        fg_muted = p.fg_muted,
        accent = p.accent,
        accent2 = p.accent2,
        danger = p.danger,
        radius = (p.radius + 4).max(14),
        radius_sm = (p.radius * 3 / 4).max(6),
    )
}

/// Top-bar weather pill + live Weather Preview Popover (`weather-pop-*`).
fn weather_popover_css(theme: &NamedTheme) -> String {
    let p = &theme.palette;
    format!(
        r#"
/* ================= WEATHER BAR & POPOVER ================= */
.bar-weather {{
    font-weight: 600;
    font-feature-settings: "tnum";
}}

.bar-weather-preview {{
    background-color: alpha({accent}, 0.22);
    border: 1px solid alpha({accent}, 0.55);
    color: {accent};
    border-radius: 999px;
    padding: 0 7px;
    font-weight: 700;
    font-feature-settings: "tnum";
}}

window.weather-pop-backdrop,
window.weather-pop-window {{
    background: transparent;
}}

.weather-pop-card {{
    background: {card_bg};
    border: 1px solid {border};
    border-radius: {radius_lg}px;
    padding: 12px;
    box-shadow: 0 18px 44px alpha(black, 0.45);
}}

.weather-pop-stage {{
    border-radius: {radius_sm}px;
    border: 1px solid {surface};
    background-color: {bg};
}}

.weather-pop-hud-pill {{
    background-color: {hud_bg};
    border: 1px solid alpha({border}, 0.65);
    border-radius: {radius_sm}px;
    padding: 5px 9px;
}}

.weather-pop-loc {{
    font-size: 12px;
    font-weight: 800;
    color: {fg};
}}

.weather-pop-meta {{
    font-size: 10px;
    font-weight: 600;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

.weather-pop-temp {{
    font-size: 14px;
    font-weight: 800;
    font-feature-settings: "tnum";
    color: {fg};
}}

.weather-pop-cond {{
    font-size: 10px;
    font-weight: 700;
    color: {accent2};
}}

.weather-pop-pill {{
    background-color: {surface};
    background-image: none;
    border: 1px solid alpha({border}, 0.70);
    border-radius: {radius_sm}px;
    box-shadow: none;
    outline: none;
    color: {fg};
    padding: 5px 10px;
    min-height: 26px;
    font-size: 11px;
    font-weight: 700;
    transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}}

.weather-pop-pill:hover {{
    background-color: alpha({fg}, 0.08);
    border-color: {fg_muted};
}}

.weather-pop-pill.active {{
    background-color: alpha({accent}, 0.24);
    border-color: {accent};
    color: {fg};
}}

.weather-pop-primary {{
    background-color: {accent};
    background-image: none;
    border: 1px solid {accent};
    border-radius: {radius_sm}px;
    box-shadow: none;
    outline: none;
    color: {bg};
    padding: 5px 12px;
    min-height: 26px;
    font-size: 11px;
    font-weight: 800;
    transition: background-color 120ms ease, border-color 120ms ease, opacity 120ms ease;
}}

.weather-pop-primary:hover {{
    opacity: 0.92;
}}

.weather-pop-primary.is-active {{
    background-color: alpha({success}, 0.22);
    border-color: {success};
    color: {success};
}}

.weather-pop-chip {{
    background-color: {bg};
    background-image: none;
    border: 1px solid {surface};
    border-radius: 999px;
    box-shadow: none;
    outline: none;
    color: {fg_muted};
    padding: 3px 6px;
    min-height: 22px;
    font-size: 10px;
    font-weight: 700;
    transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}}

.weather-pop-chip:hover {{
    color: {fg};
    border-color: {border};
}}

.weather-pop-chip.active {{
    background-color: alpha({accent2}, 0.22);
    border-color: {accent2};
    color: {fg};
}}

.weather-pop-hourly-scroll {{
    background-color: {bg};
    border: 1px solid {surface};
    border-radius: {radius_sm}px;
    padding: 4px;
}}

.weather-pop-hr-btn {{
    background: transparent;
    background-image: none;
    border: 1px solid transparent;
    border-radius: {radius_xs}px;
    box-shadow: none;
    outline: none;
    padding: 5px 8px;
    min-width: 44px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.weather-pop-hr-btn:hover {{
    background-color: alpha({fg}, 0.06);
    border-color: {surface};
}}

.weather-pop-hr-btn.active {{
    background-color: alpha({accent}, 0.24);
    border-color: {accent};
}}

.weather-pop-hr-time {{
    font-size: 10px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

.weather-pop-hr-icon {{
    font-size: 14px;
    color: {accent2};
}}

.weather-pop-hr-temp {{
    font-size: 11px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg};
}}

.weather-pop-empty {{
    font-size: 11px;
    color: {fg_muted};
    padding: 10px 12px;
}}
"#,
        card_bg = hex_to_rgba(&p.bg_alt, p.overlay_opacity.max(0.94)),
        hud_bg = hex_to_rgba(&p.bg, 0.72),
        bg = p.bg,
        border = p.border,
        surface = p.surface,
        fg = p.fg,
        fg_muted = p.fg_muted,
        accent = p.accent,
        accent2 = p.accent2,
        success = p.success,
        radius_lg = (p.radius + 4).max(14),
        radius_sm = (p.radius * 3 / 4).max(6),
        radius_xs = (p.radius / 2).max(4),
    )
}

/// Runs the user's optional `on_theme_change` shell hook after a theme switch.
pub fn run_theme_hook(config: &Config, theme: &NamedTheme) {
    let Some(template) = &config.on_theme_change else {
        return;
    };
    let p = &theme.palette;
    let cmd = template
        .replace("{name}", &theme.name)
        .replace("{bg}", &p.bg)
        .replace("{bg_alt}", &p.bg_alt)
        .replace("{fg}", &p.fg)
        .replace("{accent}", &p.accent)
        .replace("{accent2}", &p.accent2);

    let _ = spawn_shell_detached(&cmd);
}

/// CSS `font-family` list for the configured font.
///
/// Plain "<X> Nerd Font" draws icons wider than their advance, so glyphs spill to the right and
/// look off-centre (and crowd the text after them). The "Propo" variant gives each icon its real
/// width, with identical letters, so it is preferred when installed; otherwise the configured
/// font is used as before.
fn font_stack(font: &str) -> String {
    let font = font.trim().trim_matches('"');
    if font.ends_with("Nerd Font") {
        format!("\"{font} Propo\", \"{font}\"")
    } else {
        format!("\"{font}\"")
    }
}

/// Unified design-system CSS for `ui::components` (`.ui-*`): framed hero cards, quick-action
/// chips, sectioned cards, interactive rows, toggle switches, segmented gauges, signal bars,
/// keycaps, and progressive-disclosure hints. Derived purely from the active `ThemePalette`.
fn components_css(theme: &NamedTheme) -> String {
    let p = &theme.palette;
    let r = p.radius;
    format!(
        r#"
/* ================= SHARED UI COMPONENTS (ui::components) ================= */

/* Tactile physical keycaps */
.ui-key {{
    font-size: 11px;
    font-weight: 800;
    font-feature-settings: "tnum";
    min-width: 22px;
    min-height: 22px;
    padding: 0 6px;
    background-color: alpha({surface}, 0.85);
    border: 1px solid alpha({fg}, 0.42);
    border-bottom-width: 2px;
    border-radius: 6px;
    color: {fg};
}}

.ui-key.ui-key-primary {{
    background-color: alpha({bg}, 0.22);
    border-color: alpha({bg}, 0.45);
    color: {bg};
}}

/* Progressive-disclosure per-row key hints */
.ui-hints {{
    opacity: 0;
    transition: opacity 120ms ease;
}}

.ui-row.selected .ui-hints,
.ui-hero.selected .ui-hints,
.ui-hints.shown {{
    opacity: 1;
}}

.ui-hint-text {{
    font-size: 11px;
    font-weight: 600;
    color: {fg_muted};
}}

/* Status badges & hardware spec pills */
.ui-badge,
.item-badge {{
    background-color: {surface};
    color: {fg};
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 11px;
    font-weight: 700;
    font-feature-settings: "tnum";
}}

.ui-badge.active,
.item-badge.active {{
    background-color: {success};
    color: {bg};
}}

.ui-badge.accent,
.item-badge.accent {{
    background-color: alpha({accent2}, 0.18);
    color: {accent2};
}}

.ui-badge.warning,
.item-badge.warning {{
    background-color: alpha({warning}, 0.22);
    color: {warning};
}}

.ui-badge.danger,
.item-badge.danger {{
    background-color: alpha({danger}, 0.22);
    color: {danger};
}}

.ui-pill {{
    background-color: {surface};
    color: {fg_muted};
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 11px;
    font-weight: 700;
    font-feature-settings: "tnum";
}}

.ui-pill.accent {{
    background-color: alpha({accent2}, 0.16);
    color: {accent2};
}}

.ui-pill.active {{
    background-color: alpha({success}, 0.20);
    color: {success};
}}

.ui-pill.warning {{
    background-color: alpha({warning}, 0.20);
    color: {warning};
}}

.ui-pill.danger {{
    background-color: alpha({danger}, 0.20);
    color: {danger};
}}

/* Live activity pulse & status dot */
@keyframes ui-pulse {{
    0%   {{ opacity: 1; }}
    50%  {{ opacity: 0.22; }}
    100% {{ opacity: 1; }}
}}

.ui-pulse {{
    min-width: 8px;
    min-height: 8px;
    border-radius: 999px;
    background-color: {accent};
    animation: ui-pulse 1.1s ease-in-out infinite;
}}

.ui-pulse.active {{ background-color: {success}; }}
.ui-pulse.warning {{ background-color: {warning}; }}
.ui-pulse.danger {{ background-color: {danger}; }}

.ui-dot {{
    min-width: 7px;
    min-height: 7px;
    border-radius: 999px;
    background-color: {fg_muted};
}}

.ui-dot.active {{ background-color: {success}; }}
.ui-dot.accent {{ background-color: {accent2}; }}
.ui-dot.warning {{ background-color: {warning}; }}
.ui-dot.danger {{ background-color: {danger}; }}

/* In-flight background operation pill */
.ui-pending {{
    padding: 3px 10px;
    border-radius: 999px;
    background-color: alpha({accent}, 0.18);
    border: 1px solid alpha({accent}, 0.45);
}}

.ui-pending-text {{
    font-size: 11px;
    font-weight: 700;
    color: {fg};
}}

/* Back-to-parent pill on sub-pages */
.ui-back {{
    margin: 0 4px;
    padding: 5px 10px 5px 8px;
    border: 1px solid transparent;
    border-radius: {r_sm}px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.ui-back:hover {{
    background-color: {bg_alt};
    border-color: {surface};
}}

.ui-back-arrow {{
    font-size: 16px;
    color: {fg_muted};
}}

.ui-back-text {{
    font-size: 13px;
    font-weight: 700;
    color: {fg_muted};
}}

.ui-back:hover .ui-back-text,
.ui-back:hover .ui-back-arrow {{
    color: {fg};
}}

.ui-back .ui-key {{
    font-size: 10px;
    min-height: 18px;
}}

/* Framed hero status card */
.ui-hero {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: {r_tile}px;
    margin: 0 4px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.ui-hero.selectable:hover {{
    border-color: {border};
}}

.ui-hero.selected {{
    background-color: alpha({accent}, 0.22);
    border-color: {accent};
}}

.ui-hero-top {{
    padding: 13px 16px;
}}

.ui-hero-mark {{
    min-width: 52px;
    min-height: 52px;
    border-radius: 999px;
    background-color: alpha({fg}, 0.08);
    color: {fg_muted};
}}

.ui-hero-glyph {{
    font-size: 24px;
    color: inherit;
}}

.ui-hero.on .ui-hero-mark {{
    background-color: alpha({accent}, 0.24);
    color: {fg};
}}

.ui-hero.connected .ui-hero-mark {{
    background-color: alpha({success}, 0.22);
    color: {success};
}}

.ui-hero.warning .ui-hero-mark {{
    background-color: alpha({warning}, 0.20);
    color: {warning};
}}

.ui-hero.blocked .ui-hero-mark {{
    background-color: alpha({danger}, 0.20);
    color: {danger};
}}

.ui-hero-context {{
    font-size: 11px;
    font-weight: 700;
    color: {fg_muted};
}}

.ui-hero-title {{
    font-size: 17px;
    font-weight: 800;
    color: {fg};
}}

.ui-hero-sub {{
    font-size: 12px;
    font-weight: 600;
    color: {fg_muted};
}}

.ui-hero-facts {{
    border-top: 1px solid alpha({surface}, 0.85);
    padding: 9px 16px 11px 16px;
}}

.ui-fact-key {{
    font-size: 11px;
    font-weight: 600;
    color: {fg_muted};
}}

.ui-fact-value {{
    font-size: 13px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg};
}}

/* Quick-action single-key shortcut chips */
.ui-chips {{
    margin: 0 4px;
}}

.ui-chip {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: {r_sm}px;
    padding: 9px 12px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.ui-chip:hover {{
    background-color: alpha({surface}, 0.65);
    border-color: {border};
}}

.ui-chip.scanning {{
    border-color: {accent};
}}

.ui-chip .ui-key {{
    min-width: 28px;
    min-height: 28px;
    font-size: 13px;
}}

.ui-chip-title {{
    font-size: 13px;
    font-weight: 700;
    color: {fg};
}}

.ui-chip-sub {{
    font-size: 11px;
    color: {fg_muted};
}}

.ui-chip-icon {{
    font-size: 17px;
    color: {fg_muted};
}}

.ui-chip.on .ui-chip-icon,
.ui-chip.accent .ui-chip-icon {{
    color: {accent};
}}

.ui-chip.active .ui-chip-icon {{
    color: {success};
}}

.ui-chip.warning .ui-chip-icon {{
    color: {warning};
}}

.ui-chip.danger .ui-chip-icon {{
    color: {danger};
}}

/* Framed empty / off-state panel */
.ui-panel {{
    background-color: {bg_alt};
    margin: 4px 4px 2px 4px;
    padding: 34px 24px;
    border: 1px dashed {border};
    border-radius: {r_tile}px;
}}

.ui-panel-glyph {{
    font-size: 32px;
    min-width: 56px;
    min-height: 56px;
    border-radius: 999px;
    background-color: alpha({fg}, 0.07);
    color: {fg_muted};
}}

.ui-panel-title {{
    font-size: 16px;
    font-weight: 800;
    color: {fg};
}}

.ui-panel-sub {{
    font-size: 13px;
    color: {fg_muted};
}}

/* Pill tab strip (category / monitor switcher) */
.ui-tabs {{
    padding: 4px 4px 2px 4px;
}}

.ui-tab {{
    background-color: transparent;
    border: 1px solid {surface};
    border-radius: 999px;
    padding: 5px 12px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.ui-tab:hover {{
    background-color: alpha({surface}, 0.60);
    border-color: {border};
}}

.ui-tab.selected {{
    background-color: alpha({accent}, 0.24);
    border-color: {accent};
}}

.ui-tab-icon {{
    font-size: 15px;
    color: {fg_muted};
}}

.ui-tab.selected .ui-tab-icon {{
    color: {accent};
}}

.ui-tab-name {{
    font-size: 12px;
    font-weight: 700;
    color: {fg};
}}

.ui-tab-meta {{
    font-size: 11px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

/* Sectioned framed cards */
.ui-card {{
    background-color: {bg_alt};
    border: 1px solid {surface};
    border-radius: {r_tile}px;
    margin: 0 4px;
}}

.ui-card-header {{
    padding: 9px 16px 7px 16px;
    border-bottom: 1px solid alpha({surface}, 0.85);
}}

.ui-card-icon {{
    font-size: 14px;
    color: {accent2};
}}

.ui-card.active .ui-card-icon,
.ui-card.connected .ui-card-icon {{
    color: {success};
}}

.ui-card.warning .ui-card-icon {{
    color: {warning};
}}

.ui-card.danger .ui-card-icon {{
    color: {danger};
}}

.ui-card-title {{
    font-size: 12px;
    font-weight: 800;
    color: {fg_muted};
}}

.ui-card-note {{
    font-size: 11px;
    font-weight: 600;
    font-feature-settings: "tnum";
    color: {accent};
}}

.ui-card-count {{
    font-size: 11px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

.ui-card-body {{
    padding: 5px;
}}

.ui-card.compact .ui-card-body {{
    padding: 5px;
}}

.ui-card-sep {{
    background-color: alpha({surface}, 0.65);
    min-height: 1px;
    margin: 1px 12px;
}}

/* Interactive list, control & detail rows */
.ui-row {{
    border: 1px solid transparent;
    border-radius: {r_sm}px;
    padding: 8px 12px;
    min-height: 36px;
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.ui-row.connected {{
    padding: 10px 12px;
}}

.ui-row:hover {{
    background-color: alpha({fg}, 0.04);
}}

/* Crisp full-perimeter accent selection without one-sided inset bars clipping rounded corners */
.ui-row.selected {{
    background-color: alpha({accent}, 0.24);
    border-color: {accent};
}}

.ui-row.log-row {{
    padding: 2px 10px;
    min-height: 0;
    border-radius: 4px;
}}

.ui-row.log-row .ui-row-title {{
    font-family: monospace;
    font-size: 12px;
    font-weight: 400;
}}

.ui-row-lead,
.ui-detail-icon {{
    min-width: 36px;
    min-height: 36px;
    border-radius: 999px;
    font-size: 18px;
    background-color: alpha({accent}, 0.22);
    color: {fg};
    transition: background-color 120ms ease, border-color 120ms ease;
}}

.ui-row-lead.active,
.ui-row-lead.connected {{
    background-color: alpha({success}, 0.22);
    color: {success};
}}

.ui-row-lead.connected {{
    min-width: 40px;
    min-height: 40px;
    font-size: 20px;
}}

.ui-row-lead.warning {{
    background-color: alpha({warning}, 0.22);
    color: {warning};
}}

.ui-row-lead.danger {{
    background-color: alpha({danger}, 0.22);
    color: {danger};
}}

.ui-row-lead.nearby {{
    background-color: transparent;
    border: 1px dashed {border};
    color: {fg_muted};
}}

.ui-row.selected .ui-row-lead.nearby {{
    border-style: solid;
    border-color: {accent};
    background-color: alpha({accent}, 0.22);
    color: {fg};
}}

.ui-row-title {{
    font-size: 14px;
    font-weight: 700;
    color: {fg};
}}

.ui-row.connected .ui-row-title {{
    font-size: 15px;
    font-weight: 800;
}}

.ui-row.away .ui-row-title {{
    color: {fg_muted};
}}

.ui-row.anonymous .ui-row-title {{
    color: {fg_muted};
    font-style: italic;
}}

.ui-row-lock {{
    font-size: 11px;
    color: {fg_muted};
}}

.ui-row-sub {{
    font-size: 12px;
    color: {fg_muted};
}}

/* Toggle switch & value pill on control rows */
.ui-switch-state {{
    font-size: 12px;
    font-weight: 700;
    color: {fg_muted};
}}

.ui-switch-state.on {{
    color: {fg};
}}

.ui-switch-state.danger {{
    color: {danger};
}}

.ui-switch-track {{
    min-width: 40px;
    min-height: 22px;
    padding: 0 3px;
    border-radius: 999px;
    background-color: alpha({fg}, 0.16);
    transition: background-color 160ms ease;
}}

.ui-switch-track.on {{
    background-color: {accent};
}}

.ui-switch-track.on.danger {{
    background-color: {danger};
}}

.ui-switch-knob {{
    min-width: 16px;
    min-height: 16px;
    border-radius: 999px;
    background-color: {fg_muted};
    transition: margin-left 160ms ease;
}}

.ui-switch-track.on .ui-switch-knob {{
    margin-left: 18px;
    background-color: {bg};
}}

.ui-value-pill {{
    font-size: 12px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg};
    background-color: alpha({fg}, 0.08);
    border: 1px solid alpha({surface}, 0.9);
    border-radius: {r_sm}px;
    padding: 3px 10px;
}}

/* Inline progress bar */
.ui-bar-track {{
    background-color: alpha({fg}, 0.10);
    border: 1px solid alpha({surface}, 0.9);
    border-radius: 999px;
    min-height: 6px;
}}

.ui-bar-fill {{
    background-color: {accent};
    border-radius: 999px;
    min-height: 6px;
}}

.ui-bar-fill.active {{ background-color: {success}; }}
.ui-bar-fill.accent {{ background-color: {accent2}; }}
.ui-bar-fill.warning {{ background-color: {warning}; }}
.ui-bar-fill.danger {{ background-color: {danger}; }}

/* Segmented 5-cell battery gauge */
.ui-gauge {{
    padding: 3px 8px;
    border-radius: {r_sm}px;
    background-color: alpha({fg}, 0.06);
}}

.ui-gauge-cell {{
    min-width: 6px;
    min-height: 13px;
    border-radius: 2px;
    background-color: alpha({fg}, 0.18);
}}

.ui-gauge-cell.lit {{
    background-color: {success};
}}

.ui-gauge.warn .ui-gauge-cell.lit {{
    background-color: {warning};
}}

.ui-gauge.low .ui-gauge-cell.lit {{
    background-color: {danger};
}}

.ui-gauge-pct {{
    font-size: 12px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg};
}}

.ui-gauge.warn .ui-gauge-pct {{
    color: {warning};
}}

.ui-gauge.low .ui-gauge-pct {{
    color: {danger};
}}

/* Compact cached battery pill */
.ui-bat-pill {{
    padding: 2px 8px;
    border-radius: 999px;
    background-color: alpha({fg}, 0.07);
}}

.ui-bat-pill-icon {{
    font-size: 13px;
    color: {fg_muted};
}}

.ui-bat-pill-text {{
    font-size: 11px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg_muted};
}}

.ui-bat-pill.warn .ui-bat-pill-icon,
.ui-bat-pill.warn .ui-bat-pill-text {{
    color: {warning};
}}

.ui-bat-pill.low .ui-bat-pill-icon,
.ui-bat-pill.low .ui-bat-pill-text {{
    color: {danger};
}}

/* Rising signal / RSSI bars */
.ui-bars {{
    padding: 0 2px;
}}

.ui-bar {{
    background-color: alpha({fg}, 0.22);
    border-radius: 2px;
}}

.ui-bar.lit {{
    background-color: {fg};
}}

.ui-bars.active .ui-bar.lit {{
    background-color: {success};
}}

.ui-bars.accent .ui-bar.lit {{
    background-color: {accent2};
}}

.ui-bars.warning .ui-bar.lit {{
    background-color: {warning};
}}

.ui-bars.danger .ui-bar.lit {{
    background-color: {danger};
}}

/* Key/value detail rows */
.ui-detail {{
    min-height: 36px;
    padding: 8px 12px;
}}

.ui-detail-icon {{
    font-size: 16px;
    color: {fg};
}}

.ui-detail-key {{
    font-size: 12px;
    font-weight: 600;
    color: {fg_muted};
}}

.ui-detail-value {{
    font-size: 13px;
    font-weight: 700;
    font-feature-settings: "tnum";
    color: {fg};
}}
"#,
        bg = p.bg,
        bg_alt = p.bg_alt,
        surface = p.surface,
        border = p.border,
        fg = p.fg,
        fg_muted = p.fg_muted,
        accent = p.accent,
        accent2 = p.accent2,
        success = p.success,
        warning = p.warning,
        danger = p.danger,
        r_sm = (r * 3 / 4).max(6),
        r_tile = (r + 4).max(14),
    )
}

#[cfg(test)]
mod font_tests {
    use super::font_stack;

    #[test]
    fn prefers_propo_variant_for_nerd_fonts() {
        assert_eq!(
            font_stack("JetBrainsMono Nerd Font"),
            "\"JetBrainsMono Nerd Font Propo\", \"JetBrainsMono Nerd Font\""
        );
        assert_eq!(
            font_stack("JetBrainsMono Nerd Font Mono"),
            "\"JetBrainsMono Nerd Font Mono\""
        );
        assert_eq!(font_stack("Inter"), "\"Inter\"");
    }
}

#[cfg(test)]
mod pywal_tests {
    use super::pywal_palette;

    #[test]
    fn maps_pywal_colors_json() {
        let raw = r##"{
            "wallpaper": "/tmp/w.png",
            "special": { "background": "#101010", "foreground": "#F0F0F0", "cursor": "#f0f0f0" },
            "colors": {
                "color0": "#101010", "color1": "#aa3333", "color2": "#33aa33",
                "color3": "#aaaa33", "color4": "#3333aa", "color5": "#aa33aa",
                "color6": "#33aaaa", "color7": "#cccccc", "color8": "#555555",
                "color15": "#f0f0f0"
            }
        }"##;
        let p = pywal_palette(raw).unwrap();
        assert_eq!(p.bg, "#101010");
        assert_eq!(p.fg, "#f0f0f0");
        assert_eq!(p.accent, "#3333aa");
        assert_eq!(p.accent2, "#33aaaa");
        assert_eq!(p.danger, "#aa3333");
        assert_eq!(p.success, "#33aa33");
        assert_eq!(p.warning, "#aaaa33");
        assert_eq!(p.bg_alt, "#0c0c0c");
    }

    #[test]
    fn rejects_unusable_input() {
        assert!(pywal_palette("not json").is_none());
        assert!(pywal_palette("{}").is_none());
    }
}

use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::theme;
use crate::ui::components::{chip_item, format_facts, hero_item};
use std::sync::Mutex;

const ICON_THEME: &str = "󰏘";
const ICON_RELOAD: &str = "󰑓";

/// Header items (hero card + reload chip) for the page `items` last built.
static HEADER: Mutex<Vec<ModuleItem>> = Mutex::new(Vec::new());

pub struct ThemeModule;

impl CommandModule for ThemeModule {
    fn id(&self) -> &str {
        "theme"
    }

    fn name(&self) -> &str {
        "Themes"
    }

    fn description(&self) -> &str {
        "Live switch built-in & custom color schemes"
    }

    fn icon(&self) -> &str {
        ICON_THEME
    }

    fn key(&self) -> char {
        't'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["themes", "color", "colors", "style"]
    }

    fn view_mode(&self) -> ModuleViewMode {
        ModuleViewMode::ThumbnailGrid
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("h/j/k/l", "move"),
            ("Enter", "apply live"),
            ("/", "filter"),
            ("r", "reload config"),
        ]
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let active_name = ctx
            .state
            .active_theme
            .as_deref()
            .unwrap_or(ctx.config.theme.as_str());

        let themes = theme::all_themes(ctx.config);
        let header = build_header(&themes, active_name);
        *HEADER.lock().unwrap_or_else(|e| e.into_inner()) = header;

        themes
            .into_iter()
            .map(|t| {
                let is_active = t.name.eq_ignore_ascii_case(active_name);
                let p = &t.palette;
                let sub = t.description.clone();
                let palette = [
                    &p.bg, &p.bg_alt, &p.surface, &p.fg, &p.accent, &p.accent2, &p.success,
                    &p.warning, &p.danger,
                ]
                .iter()
                .map(|c| c.as_str())
                .collect::<Vec<_>>()
                .join(",");
                let mut item = ModuleItem::new(format!("theme:{}", t.name), t.name.clone())
                    .with_subtitle(sub)
                    .with_icon(ICON_THEME)
                    .with_search(format!("{} {}", t.name, t.description))
                    .with_meta("theme_name", t.name.clone())
                    .with_meta("palette", palette);

                if is_active {
                    item = item.with_badge("Active", BadgeStyle::Active);
                } else if t.is_custom {
                    item = item.with_badge("Custom", BadgeStyle::Accent);
                }
                item
            })
            .collect()
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        HEADER.lock().map(|h| h.clone()).unwrap_or_default()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match action {
            ItemAction::Refresh => ModuleOutcome::ReloadConfig,
            ItemAction::Select => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                if item.id == "__reload" {
                    return ModuleOutcome::ReloadConfig;
                }
                let Some(name) = item.meta.get("theme_name") else {
                    return ModuleOutcome::Stay(None);
                };
                ModuleOutcome::ApplyTheme(name.clone())
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

/// Hero card for the active theme plus the `r` reload chip.
fn build_header(themes: &[theme::NamedTheme], active_name: &str) -> Vec<ModuleItem> {
    let custom = themes.iter().filter(|t| t.is_custom).count();
    let active = themes
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(active_name));

    let presets = if custom > 0 {
        format!("{} · {custom} custom", themes.len())
    } else {
        themes.len().to_string()
    };

    let reload = chip_item(
        "__reload",
        'r',
        "Reload",
        "Re-read config & custom themes",
        ICON_RELOAD,
        false,
    );

    let hero = match active {
        Some(t) => {
            let kind = if t.is_custom { "Custom" } else { "Built-in" };
            let radius = format!("{} px", t.palette.radius);
            hero_item(
                "__hero",
                t.name.clone(),
                if t.description.is_empty() {
                    "Active color scheme".to_string()
                } else {
                    t.description.clone()
                },
                ICON_THEME,
            )
            .with_meta("eyebrow", "Theme · Active")
            .with_meta("on", "1")
            .with_meta(
                "facts",
                format_facts(&[
                    ("Theme", &t.name),
                    ("Type", kind),
                    ("Radius", &radius),
                    ("Presets", &presets),
                ]),
            )
            .with_badge(
                kind,
                if t.is_custom {
                    BadgeStyle::Accent
                } else {
                    BadgeStyle::Active
                },
            )
        }
        None => hero_item(
            "__hero",
            active_name.to_string(),
            "This theme is not installed · pick one below",
            ICON_THEME,
        )
        .with_meta("eyebrow", "Theme")
        .with_meta("tone", "warning")
        .with_meta(
            "facts",
            format_facts(&[
                ("Theme", active_name),
                ("Type", "Missing"),
                ("Radius", "—"),
                ("Presets", &presets),
            ]),
        )
        .with_badge("Missing", BadgeStyle::Warning),
    };

    vec![hero, reload]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, RuntimeState};

    #[test]
    fn header_has_a_hero_and_a_reload_chip_on_a_free_key() {
        let cfg = Config::default();
        let mut state = RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let module = ThemeModule;
        let items = module.items(&ctx);
        assert!(!items.is_empty());
        assert!(items.iter().all(|i| i.meta.contains_key("palette")));

        let header = module.header_items();
        let hero = header.iter().find(|i| i.id == "__hero").expect("hero");
        let facts = hero.meta.get("facts").expect("facts");
        for key in ["Theme", "Type", "Radius", "Presets"] {
            assert!(facts.contains(key), "missing fact {key}");
        }

        let chip = header.iter().find(|i| i.id == "__reload").expect("chip");
        assert_eq!(chip.meta.get("key").map(String::as_str), Some("r"));
        assert!(matches!(
            module.activate(Some(chip), ItemAction::Select, &mut ctx),
            ModuleOutcome::ReloadConfig
        ));
    }
}

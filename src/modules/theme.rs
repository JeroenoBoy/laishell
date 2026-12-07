use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::theme;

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
        "󰏘"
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
            ("j/k", "move"),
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

        theme::all_themes(ctx.config)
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
                    .with_icon("󰏘")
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
                let Some(name) = item.meta.get("theme_name") else {
                    return ModuleOutcome::Stay(None);
                };
                ModuleOutcome::ApplyTheme(name.clone())
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

use crate::config::Config;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::system::apps::{discover_apps, launch_app};

pub struct AppsModule;

impl CommandModule for AppsModule {
    fn id(&self) -> &str {
        "apps"
    }

    fn name(&self) -> &str {
        "Applications"
    }

    fn description(&self) -> &str {
        "GNOME-style app grid, fuzzy launcher & calculator"
    }

    fn icon(&self) -> &str {
        "󰀻"
    }

    fn key(&self) -> char {
        'a'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["app", "run", "launcher", "drun"]
    }

    fn view_mode(&self) -> ModuleViewMode {
        ModuleViewMode::IconGrid
    }

    fn auto_filter(&self, config: &Config) -> bool {
        config.vim.auto_filter_apps
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("h/j/k/l", "move grid"),
            ("/", "search / calc"),
            (":", "command"),
            ("Enter", "launch / copy"),
            ("Esc", "back"),
        ]
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        discover_apps(&ctx.state.app_launches)
            .into_iter()
            .map(|app| {
                let subtitle = if !app.comment.is_empty() {
                    app.comment.clone()
                } else if !app.generic_name.is_empty() {
                    app.generic_name.clone()
                } else {
                    app.id.clone()
                };

                let mut item = ModuleItem::new(app.id.clone(), app.name.clone())
                    .with_subtitle(subtitle)
                    .with_icon("󰳆")
                    .with_icon_name(app.icon.clone())
                    .with_search(app.search_haystack())
                    .with_meta("exec", app.exec.clone())
                    .with_meta("terminal", if app.terminal { "true" } else { "false" });

                if app.terminal {
                    item = item.with_badge("TUI", BadgeStyle::Normal);
                } else if let Some(count) = ctx.state.app_launches.get(&app.id) {
                    if *count > 0 {
                        item = item.with_badge(format!("{count}x"), BadgeStyle::Accent);
                    }
                }
                item
            })
            .collect()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match action {
            ItemAction::Refresh => {
                ModuleOutcome::Refresh(Some("Reloaded applications".to_string()))
            }
            ItemAction::Select => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                if item.id == "__calc" {
                    if let Some(val) = item.meta.get("calc_result") {
                        return ModuleOutcome::CopyToClipboard {
                            text: val.clone(),
                            message: format!("Copied `{val}` to clipboard"),
                        };
                    }
                    return ModuleOutcome::Stay(None);
                }
                let app = crate::system::apps::DesktopApp {
                    id: item.id.clone(),
                    name: item.title.clone(),
                    generic_name: String::new(),
                    comment: item.subtitle.clone(),
                    exec: item.meta.get("exec").cloned().unwrap_or_default(),
                    icon: item.icon_name.clone(),
                    terminal: item
                        .meta
                        .get("terminal")
                        .map(|s| s == "true")
                        .unwrap_or(false),
                    keywords: Vec::new(),
                    categories: Vec::new(),
                    wm_class: None,
                };
                match launch_app(&app, &ctx.config.terminal) {
                    Ok(()) => {
                        *ctx.state.app_launches.entry(item.id.clone()).or_insert(0) += 1;
                        let _ = ctx.state.save();
                        if ctx.config.vim.close_on_launch {
                            ModuleOutcome::Close(Some(format!("Launched {}", item.title)))
                        } else {
                            ModuleOutcome::Stay(Some(format!("Launched {}", item.title)))
                        }
                    }
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

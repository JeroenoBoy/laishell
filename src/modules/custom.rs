use crate::config::{Config, CustomModuleConfig, CustomModuleItemConfig};
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::{run_cmd, spawn_shell_detached};

/// Declarative, zero-recompile extendable CommandModule loaded from `config.yaml`.
pub struct CustomCommandModule {
    cfg: CustomModuleConfig,
}

impl CustomCommandModule {
    pub fn new(cfg: CustomModuleConfig) -> Self {
        Self { cfg }
    }

    fn expand_template(template: &str, item: &ModuleItem) -> String {
        let value = item.meta.get("value").map(String::as_str).unwrap_or("");
        template
            .replace("{id}", &item.id)
            .replace("{title}", &item.title)
            .replace("{subtitle}", &item.subtitle)
            .replace("{value}", value)
    }

    fn parse_dynamic_items(&self, stdout: &str) -> Vec<ModuleItem> {
        let trimmed = stdout.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        // First try JSON array of CustomModuleItemConfig
        if trimmed.starts_with('[') {
            if let Ok(parsed) = serde_json::from_str::<Vec<CustomModuleItemConfig>>(trimmed) {
                return parsed
                    .into_iter()
                    .map(|it| self.to_module_item(it))
                    .collect();
            }
        }

        // Fallback: tab-separated (`id\ttitle\tsubtitle\tbadge`) or plain lines
        trimmed
            .lines()
            .filter(|l| !l.trim().is_empty())
            .enumerate()
            .map(|(idx, line)| {
                let parts: Vec<&str> = line.split('\t').collect();
                let (id, title, subtitle, badge) = match parts.as_slice() {
                    [only] => (
                        only.to_string(),
                        only.to_string(),
                        String::new(),
                        String::new(),
                    ),
                    [id, title] => (
                        id.to_string(),
                        title.to_string(),
                        String::new(),
                        String::new(),
                    ),
                    [id, title, sub] => (
                        id.to_string(),
                        title.to_string(),
                        sub.to_string(),
                        String::new(),
                    ),
                    [id, title, sub, badge, ..] => (
                        id.to_string(),
                        title.to_string(),
                        sub.to_string(),
                        badge.to_string(),
                    ),
                    _ => (
                        format!("item-{idx}"),
                        line.to_string(),
                        String::new(),
                        String::new(),
                    ),
                };
                self.to_module_item(CustomModuleItemConfig {
                    id: id.clone(),
                    title,
                    subtitle,
                    badge,
                    value: id,
                    exec: None,
                })
            })
            .collect()
    }

    fn to_module_item(&self, raw: CustomModuleItemConfig) -> ModuleItem {
        let id = if raw.id.is_empty() {
            raw.title.clone()
        } else {
            raw.id
        };
        let title = if raw.title.is_empty() {
            id.clone()
        } else {
            raw.title
        };

        let mut item = ModuleItem::new(id, title.clone())
            .with_subtitle(raw.subtitle.clone())
            .with_icon(self.cfg.icon.clone())
            .with_search(format!("{title} {} {}", raw.subtitle, raw.value))
            .with_meta("value", raw.value);

        if !raw.badge.is_empty() {
            item = item.with_badge(raw.badge, BadgeStyle::Accent);
        }
        let has_select = raw.exec.is_some() || self.cfg.on_select.is_some();
        if let Some(exec) = raw.exec {
            item = item.with_meta("exec", exec);
        }
        let mut hints: Vec<(&str, &str)> = Vec::new();
        if has_select {
            hints.push(("↵", "run"));
        }
        if self.cfg.on_toggle.is_some() {
            hints.push(("Space", "toggle"));
        }
        if self.cfg.on_decrement.is_some() || self.cfg.on_increment.is_some() {
            hints.push(("h/l", "adjust"));
        }
        if self.cfg.on_delete.is_some() {
            hints.push(("x", "remove"));
        }
        if !hints.is_empty() {
            item = item.with_meta("keys", crate::ui::components::format_keys(&hints));
        }
        item
    }
}

impl CommandModule for CustomCommandModule {
    fn id(&self) -> &str {
        &self.cfg.id
    }

    fn name(&self) -> &str {
        &self.cfg.name
    }

    fn description(&self) -> &str {
        &self.cfg.description
    }

    fn icon(&self) -> &str {
        &self.cfg.icon
    }

    fn key(&self) -> char {
        self.cfg.key
    }

    fn aliases(&self) -> Vec<&str> {
        self.cfg.aliases.iter().map(String::as_str).collect()
    }

    fn auto_filter(&self, _config: &Config) -> bool {
        self.cfg.auto_filter
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let mut out: Vec<ModuleItem> = self
            .cfg
            .items
            .iter()
            .cloned()
            .map(|it| self.to_module_item(it))
            .collect();

        if let Some(cmd) = &self.cfg.list_cmd {
            if let Ok(stdout) = run_cmd("sh", &["-c", cmd]) {
                out.extend(self.parse_dynamic_items(&stdout));
            }
        }
        out
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(Some(format!("Refreshed {}", self.cfg.name)));
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        let template: Option<&str> = match action {
            ItemAction::Select => item
                .meta
                .get("exec")
                .map(String::as_str)
                .or(self.cfg.on_select.as_deref()),
            ItemAction::Toggle => self.cfg.on_toggle.as_deref(),
            ItemAction::Delete => self.cfg.on_delete.as_deref(),
            ItemAction::Decrement => self.cfg.on_decrement.as_deref(),
            ItemAction::Increment => self.cfg.on_increment.as_deref(),
            ItemAction::Refresh
            | ItemAction::MoveUp
            | ItemAction::MoveDown
            | ItemAction::Copy
            | ItemAction::Shell => None,
        };

        let Some(tpl) = template else {
            return ModuleOutcome::Stay(None);
        };

        let cmd = Self::expand_template(tpl, item);
        match spawn_shell_detached(&cmd) {
            Ok(()) => {
                if action == ItemAction::Select && self.cfg.close_on_select {
                    ModuleOutcome::Close(Some(format!("Ran {}", item.title)))
                } else {
                    ModuleOutcome::Refresh(Some(format!("Ran {}", item.title)))
                }
            }
            Err(e) => ModuleOutcome::Error(e),
        }
    }
}

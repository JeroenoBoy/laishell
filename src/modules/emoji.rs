use crate::config::Config;
use crate::modules::{
    CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};

/// Emoji picker: searchable grid of every emoji; `Enter` copies the selection to the clipboard.
pub struct EmojiModule;

impl CommandModule for EmojiModule {
    fn id(&self) -> &str {
        "emoji"
    }

    fn name(&self) -> &str {
        "Emoji"
    }

    fn description(&self) -> &str {
        "Searchable emoji board, copy to clipboard"
    }

    fn icon(&self) -> &str {
        "󰞅"
    }

    fn key(&self) -> char {
        'e'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["emojis", "emoticon", "smiley"]
    }

    fn view_mode(&self) -> ModuleViewMode {
        ModuleViewMode::CompactGrid
    }

    fn auto_filter(&self, _config: &Config) -> bool {
        true
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("h/j/k/l", "move"),
            ("/", "search"),
            (":", "command"),
            ("Enter", "copy & close"),
            ("Esc", "back"),
        ]
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        emojis::iter()
            // Skip skin-tone variants to keep the board compact; base emoji only.
            .filter(|e| matches!(e.skin_tone(), None | Some(emojis::SkinTone::Default)))
            .map(|e| {
                let shortcodes: Vec<&str> = e.shortcodes().collect();
                let search = format!(
                    "{} {} {:?}",
                    e.name(),
                    shortcodes.join(" ").replace('_', " "),
                    e.group()
                );
                ModuleItem::new(e.as_str(), e.name())
                    .with_subtitle(
                        shortcodes
                            .first()
                            .map(|s| format!(":{s}:"))
                            .unwrap_or_default(),
                    )
                    .with_icon(e.as_str())
                    .with_search(search)
            })
            .collect()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match (action, item) {
            (ItemAction::Select, Some(item)) => ModuleOutcome::CopyAndClose {
                text: item.id.clone(),
                message: format!("Copied {} {}", item.id, item.title),
            },
            _ => ModuleOutcome::Stay(None),
        }
    }
}

use crate::config::Config;
use crate::modules::emoji_data::{KAOMOJI, SYMBOL_SECTIONS};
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
        "Emoji, Unicode symbols & text emoticons, copy to clipboard"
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
        let mut items: Vec<ModuleItem> = Vec::new();

        // 1. Emoji, one section per Unicode group (skin-tone variants omitted to stay compact)
        for group in emojis::Group::iter() {
            let title = group_title(group);
            for e in group
                .emojis()
                .filter(|e| matches!(e.skin_tone(), None | Some(emojis::SkinTone::Default)))
            {
                let shortcodes: Vec<&str> = e.shortcodes().collect();
                // Shortcodes first: an exact `:smile:` beats a loose mention in a long name
                let search = format!("{} {}", shortcodes.join(" ").replace('_', " "), e.name());
                items.push(
                    ModuleItem::new(e.as_str(), e.name())
                        .with_subtitle(
                            shortcodes
                                .first()
                                .map(|s| format!(":{s}:"))
                                .unwrap_or_default(),
                        )
                        .with_icon(e.as_str())
                        .with_search(search)
                        .with_meta("rank", "20")
                        .with_meta("tab", title)
                        .with_meta("tab_icon", group_icon(group))
                        .with_meta("cols", "12"),
                );
            }
        }

        // 2. Unicode symbols
        for (title, symbols) in SYMBOL_SECTIONS {
            for (ch, name) in *symbols {
                items.push(
                    ModuleItem::new(*ch, *name)
                        .with_subtitle(*title)
                        .with_icon(*ch)
                        .with_search(format!("{name} {title} symbol unicode"))
                        .with_meta("rank", "0")
                        .with_meta("tab", "Unicode symbols")
                        .with_meta("tab_icon", "Ω")
                        .with_meta("section", *title)
                        .with_meta("cols", "14"),
                );
            }
        }

        // 3. Text emoticons (kaomoji): wide, so they get fewer columns and smaller text
        for (text, name) in KAOMOJI {
            items.push(
                ModuleItem::new(*text, *name)
                    .with_subtitle("Text emoticon")
                    .with_icon(*text)
                    .with_search(format!("{name} kaomoji"))
                    .with_meta("rank", "-10")
                    .with_meta("tab", "Text emoticons")
                    .with_meta("tab_icon", "ツ")
                    .with_meta("cols", "3")
                    .with_meta("text", "1"),
            );
        }

        items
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

fn group_icon(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "😀",
        emojis::Group::PeopleAndBody => "👋",
        emojis::Group::AnimalsAndNature => "🐻",
        emojis::Group::FoodAndDrink => "🍔",
        emojis::Group::TravelAndPlaces => "✈",
        emojis::Group::Activities => "⚽",
        emojis::Group::Objects => "💡",
        emojis::Group::Symbols => "❤",
        emojis::Group::Flags => "🏳",
    }
}

fn group_title(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "Smileys & Emotion",
        emojis::Group::PeopleAndBody => "People & Body",
        emojis::Group::AnimalsAndNature => "Animals & Nature",
        emojis::Group::FoodAndDrink => "Food & Drink",
        emojis::Group::TravelAndPlaces => "Travel & Places",
        emojis::Group::Activities => "Activities",
        emojis::Group::Objects => "Objects",
        emojis::Group::Symbols => "Emoji symbols",
        emojis::Group::Flags => "Flags",
    }
}

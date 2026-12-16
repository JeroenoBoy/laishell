use crate::config::Config;
use crate::modules::emoji_data::{KAOMOJI_SECTIONS, SYMBOL_SECTIONS};
use crate::modules::{
    CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use std::sync::{Arc, OnceLock};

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

    /// A one-letter query matches ~2000 glyphs; building that many tiles per keystroke is what
    /// made typing laggy. Results are best-first, so the cap only drops the weakest matches.
    fn max_search_results(&self) -> Option<usize> {
        Some(240)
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

    /// The list never changes while the shell runs, so it is built once: about 2000 items,
    /// each checked against the installed fonts. The same `Arc` also keeps search caches warm.
    fn shared_items(&self, _ctx: &ModuleContext<'_>) -> Option<Arc<Vec<ModuleItem>>> {
        Some(shared())
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        shared().as_ref().clone()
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

/// Every item of the board, built on first use and kept.
pub fn shared() -> Arc<Vec<ModuleItem>> {
    static ITEMS: OnceLock<Arc<Vec<ModuleItem>>> = OnceLock::new();
    Arc::clone(ITEMS.get_or_init(|| Arc::new(build_items())))
}

fn build_items() -> Vec<ModuleItem> {
    let mut items: Vec<ModuleItem> = Vec::new();

    // 1. Emoji, one section per Unicode group (skin-tone variants omitted to stay compact)
    for group in emojis::Group::iter() {
        let title = group_title(group);
        for e in group
            .emojis()
            .filter(|e| matches!(e.skin_tone(), None | Some(emojis::SkinTone::Default)))
            // Emoji newer than the installed font would render as a hex "tofu" box
            .filter(|e| font_can_render(e.as_str()))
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
    for (section, list) in KAOMOJI_SECTIONS {
        for (text, name) in *list {
            items.push(
                ModuleItem::new(*text, *name)
                    .with_subtitle(*section)
                    .with_icon(*text)
                    .with_search(format!("{name} {section} kaomoji"))
                    .with_meta("rank", "-10")
                    .with_meta("tab", "Text emoticons")
                    .with_meta("tab_icon", "ツ")
                    .with_meta("section", *section)
                    .with_meta("cols", "3")
                    .with_meta("text", "1"),
            );
        }
    }

    items
}

/// Whether any installed font has a glyph for the emoji's base codepoint.
///
/// Checked through Pango's font fallback (the same path the grid uses to draw it). Results are
/// cached per codepoint. Without a running GTK (e.g. in tests) every emoji counts as renderable.
fn font_can_render(emoji: &str) -> bool {
    use gtk4::pango;
    use gtk4::prelude::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static FONTSET: RefCell<Option<Option<pango::Fontset>>> = const { RefCell::new(None) };
        static CACHE: RefCell<HashMap<char, bool>> = RefCell::new(HashMap::new());
    }

    let Some(ch) = emoji.chars().next() else {
        return false;
    };
    // Plain-text characters (digits, #, *) start keycap sequences and always render.
    if ch.is_ascii() || !gtk4::is_initialized_main_thread() {
        return true;
    }
    if let Some(known) = CACHE.with(|c| c.borrow().get(&ch).copied()) {
        return known;
    }

    let supported = FONTSET.with(|slot| {
        let mut slot = slot.borrow_mut();
        let fontset = slot.get_or_insert_with(|| {
            let ctx = gtk4::Label::new(None).pango_context();
            let desc = ctx.font_description().unwrap_or_default();
            ctx.load_fontset(&desc, &pango::Language::default())
        });
        match fontset {
            Some(fs) => fs.font(ch as u32).has_char(ch),
            None => true,
        }
    });
    CACHE.with(|c| c.borrow_mut().insert(ch, supported));
    supported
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

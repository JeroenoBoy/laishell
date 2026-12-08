use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::system::wallpaper;

pub struct WallpaperModule;

impl CommandModule for WallpaperModule {
    fn id(&self) -> &str {
        "wallpaper"
    }

    fn name(&self) -> &str {
        "Wallpapers"
    }

    fn description(&self) -> &str {
        "Static & animated wallpaper picker with previews"
    }

    fn icon(&self) -> &str {
        "󰸉"
    }

    fn key(&self) -> char {
        'p'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["wall", "wp", "bg", "background"]
    }

    fn view_mode(&self) -> ModuleViewMode {
        ModuleViewMode::ThumbnailGrid
    }

    /// Three wide cards per row: previews are big enough to actually judge a wallpaper.
    fn grid_columns(&self) -> Option<usize> {
        Some(3)
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("h/j/k/l", "navigate"),
            ("Enter", "apply"),
            ("t", "playback: auto / animated / static"),
            ("/", "filter"),
            ("r", "rescan"),
        ]
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let mode = wallpaper::effective_animation_mode(&ctx.config.wallpaper, ctx.state);
        let active_id = ctx.state.active_wallpaper.as_deref();

        let mut items = vec![
            ModuleItem::new("__random", "Random Wallpaper")
                .with_subtitle("Pick one from your collection")
                .with_icon("󰒝")
                .with_badge("Shuffle", BadgeStyle::Accent)
                .with_search("random shuffle wallpaper")
                .with_meta("bar", "1"),
            ModuleItem::new("__mode", format!("Playback: {}", mode.label()))
                .with_subtitle("Press t to change")
                .with_icon("󰕧")
                .with_badge(mode.label(), BadgeStyle::Normal)
                .with_search("animation animated static auto mode mpvpaper hyprpaper")
                .with_meta("bar", "1"),
        ];

        for wp in wallpaper::discover_wallpapers(&ctx.config.wallpaper) {
            let is_active = active_id == Some(wp.id.as_str());
            let kind = match (wp.static_path.is_some(), wp.video_path.is_some()) {
                (true, true) => "Static + Animated",
                (true, false) => "Static",
                (false, true) => "Animated only",
                (false, false) => "",
            };

            let mut item = ModuleItem::new(format!("wp:{}", wp.id), wp.name.clone())
                .with_subtitle(format!("{} · {kind}", wp.pack))
                .with_icon(if wp.has_animation() { "󰿎" } else { "󰋩" })
                .with_preview(wp.preview_path().or(wp.video_path.as_ref()).cloned())
                .with_search(format!("{} {} {} {kind}", wp.name, wp.pack, wp.id))
                .with_meta("wp_id", wp.id.clone());

            if is_active {
                item = item.with_badge("Active", BadgeStyle::Active);
            } else if wp.has_animation() {
                item = item.with_badge("Live", BadgeStyle::Accent);
            }

            items.push(item);
        }

        items
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match action {
            ItemAction::Refresh => {
                ModuleOutcome::Refresh(Some("Rescanned wallpaper directories".to_string()))
            }
            ItemAction::Toggle => cycle_mode_and_reapply(ctx),
            ItemAction::Select => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                if item.id == "__random" {
                    return match wallpaper::apply_random(&ctx.config.wallpaper, ctx.state) {
                        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                        Err(e) => ModuleOutcome::Error(e),
                    };
                }
                if item.id == "__mode" {
                    // Informational chip: Enter no longer cycles; `t` or `:wall toggle` does.
                    return ModuleOutcome::Stay(Some(
                        "Press t (or :wall toggle) to change static / animated playback"
                            .to_string(),
                    ));
                }
                let Some(wp_id) = item.meta.get("wp_id") else {
                    return ModuleOutcome::Stay(None);
                };
                let all = wallpaper::discover_wallpapers(&ctx.config.wallpaper);
                let Some(entry) = all.into_iter().find(|w| &w.id == wp_id) else {
                    return ModuleOutcome::Error("Wallpaper no longer exists on disk".to_string());
                };
                match wallpaper::apply_wallpaper(&entry, &ctx.config.wallpaper, ctx.state) {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

fn cycle_mode_and_reapply(ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
    let curr = wallpaper::effective_animation_mode(&ctx.config.wallpaper, ctx.state);
    let next = curr.next();
    ctx.state.animation_mode = Some(next);
    let _ = ctx.state.save();

    if let Some(active_id) = ctx.state.active_wallpaper.clone() {
        let all = wallpaper::discover_wallpapers(&ctx.config.wallpaper);
        if let Some(entry) = all.into_iter().find(|w| w.id == active_id) {
            if let Err(e) = wallpaper::apply_wallpaper(&entry, &ctx.config.wallpaper, ctx.state) {
                return ModuleOutcome::Error(e);
            }
        }
    }
    ModuleOutcome::Refresh(Some(format!("Wallpaper mode → {}", next.label())))
}

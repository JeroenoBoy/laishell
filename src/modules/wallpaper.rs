//! `W` — Wallpapers: your collection (including built-in live pixel-art weather scenes) as a grid
//! of previews (`Enter` applies, `t` switches static / animated playback, `e` opens live weather
//! controls & collection auto-switch), plus an online search on wallhaven.cc (`:wh <query>`).
//!
//! Searches, preview downloads, and weather fetches run on worker threads; the overlay polls
//! [`CommandModule::live_generation`].

use crate::config::{AnimationMode, WallpaperConfig};
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::system::wallhaven::{self, Wallpaper as WhWallpaper};
use crate::system::weather::{self, WeatherPreset, WeatherPreview};
use crate::system::weather_scene::WeatherSceneId;
use crate::system::{spawn_detached, wallpaper};
use crate::ui::components::{
    back_item, chip_item, detail_item, format_facts, format_keys, hero_item, switch_item,
};
use crate::ui::wallfade;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

const PAGE_LOCAL: u8 = 0;
const PAGE_ONLINE: u8 = 1;
const PAGE_WEATHER: u8 = 2;

#[derive(Default)]
struct Search {
    query: String,
    page: u32,
    last_page: u32,
    loading: bool,
    results: Vec<WhWallpaper>,
    error: Option<String>,
}

#[derive(Default)]
struct Shared {
    search: Mutex<Search>,
    generation: AtomicU64,
    notices: Mutex<Vec<(String, bool)>>,
}

impl Shared {
    fn bump(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
pub struct WallpaperModule {
    /// Active page: `PAGE_LOCAL`, `PAGE_ONLINE` (wallhaven.cc), or `PAGE_WEATHER`.
    page: AtomicU8,
    shared: Arc<Shared>,
    /// Header items (back pill, hero card, quick-action chips) for the page `items` last built.
    header: Mutex<Vec<ModuleItem>>,
}

const ICON_WALL: &str = "󰸉";
const ICON_SHUFFLE: &str = "󰒝";
const ICON_SEARCH: &str = "󰍉";
const ICON_MODE: &str = "󰕧";
const ICON_RAPID: &str = "󰉁";
const ICON_WEATHER: &str = "󰖕";
const ICON_REFRESH: &str = "󰑐";
const ICON_AUTO: &str = "󰁪";
const ICON_LIVE: &str = "󰖙";

/// `confirm` action id prefix for deleting a wallpaper (followed by its id).
const CTX_DELETE: &str = "delete:";

impl WallpaperModule {
    pub fn new() -> Self {
        Self::default()
    }

    fn current_page(&self) -> u8 {
        self.page.load(Ordering::SeqCst)
    }

    /// Starts a search (`page` 1) or fetches the next page, then the previews, in the background.
    fn search(&self, query: &str, page: u32, cfg: &WallpaperConfig) -> ModuleOutcome {
        let query = query.trim().to_string();
        if query.is_empty() && page <= 1 {
            return ModuleOutcome::Stay(None);
        }
        {
            let Ok(mut s) = self.shared.search.lock() else {
                return ModuleOutcome::Stay(None);
            };
            if page <= 1 {
                *s = Search {
                    query: query.clone(),
                    ..Search::default()
                };
            }
            s.loading = true;
            s.error = None;
        }
        self.page.store(PAGE_ONLINE, Ordering::SeqCst);
        self.shared.bump();

        let shared = Arc::clone(&self.shared);
        let cfg = cfg.wallhaven.clone();
        std::thread::spawn(move || {
            let res = wallhaven::search(&query, &cfg, page);
            let new = match res {
                Ok((list, last)) => {
                    if let Ok(mut s) = shared.search.lock() {
                        // Another search started meanwhile: drop these.
                        if s.query != query {
                            return;
                        }
                        s.page = page.max(1);
                        s.last_page = last;
                        s.results.extend(list.iter().cloned());
                        s.loading = false;
                    }
                    if let Ok(mut n) = shared.notices.lock() {
                        n.push((
                            if list.is_empty() {
                                "Nothing found on wallhaven.cc".to_string()
                            } else {
                                format!("{} wallpapers from wallhaven.cc", list.len())
                            },
                            false,
                        ));
                    }
                    list
                }
                Err(e) => {
                    if let Ok(mut s) = shared.search.lock() {
                        s.loading = false;
                        s.error = Some(e.clone());
                    }
                    if let Ok(mut n) = shared.notices.lock() {
                        n.push((e, true));
                    }
                    Vec::new()
                }
            };
            shared.bump();
            // Previews, a few at a time; each one redraws the grid.
            for chunk in new.chunks(4) {
                let handles: Vec<_> = chunk
                    .iter()
                    .filter(|w| !w.thumb_path().exists() && !w.thumbs.large.is_empty())
                    .map(|w| {
                        let w = w.clone();
                        let key = cfg.api_key.clone();
                        std::thread::spawn(move || {
                            let _ = wallhaven::download(
                                &w.thumbs.large,
                                &w.thumb_path(),
                                key.as_deref(),
                            );
                        })
                    })
                    .collect();
                for h in handles {
                    let _ = h.join();
                }
                shared.bump();
            }
        });
        ModuleOutcome::Refresh(Some(format!(
            "Searching wallhaven.cc{}…",
            if page > 1 { " (more)" } else { "" }
        )))
    }

    fn set_header(&self, header: Vec<ModuleItem>) {
        *self.header.lock().unwrap_or_else(|e| e.into_inner()) = header;
    }

    fn online_items(&self) -> Vec<ModuleItem> {
        let Ok(s) = self.shared.search.lock() else {
            return Vec::new();
        };
        self.set_header(online_header(&s));
        let mut items = vec![ModuleItem::new("__search", format!("Search: {}", s.query))
            .with_subtitle("Enter searches for something else")
            .with_icon("󰍉")
            .with_badge("wallhaven.cc", BadgeStyle::Accent)
            .with_search("search wallhaven")
            .with_meta("bar", "1")];
        if s.loading && s.results.is_empty() {
            items.push(
                ModuleItem::new("__loading", "Searching…")
                    .with_icon("󰔟")
                    .with_meta("bar", "1"),
            );
        }
        if let Some(e) = &s.error {
            items.push(
                ModuleItem::new("__error", e.clone())
                    .with_icon("󰅚")
                    .with_badge("Error", BadgeStyle::Danger)
                    .with_meta("bar", "1"),
            );
        }
        if !s.loading && s.error.is_none() && s.results.is_empty() {
            items.push(
                ModuleItem::new("__empty", "Nothing found")
                    .with_subtitle("Try other words, or loosen wallpaper.wallhaven.atleast")
                    .with_icon("󰋩")
                    .with_meta("bar", "1"),
            );
        }
        for w in &s.results {
            let thumb = w.thumb_path();
            let mut sub = vec![w.resolution.clone(), wallhaven::size_label(w.file_size)];
            if !w.category.is_empty() {
                sub.push(w.category.clone());
            }
            items.push(
                ModuleItem::new(format!("wh:{}", w.id), w.id.clone())
                    .with_subtitle(sub.join(" · "))
                    .with_icon("󰋩")
                    .with_preview(thumb.exists().then_some(thumb))
                    .with_badge(format!("♥ {}", w.favorites), BadgeStyle::Normal)
                    .with_search(format!("{} {} {}", w.id, w.resolution, w.category))
                    .with_meta("wh_id", w.id.clone())
                    .with_meta("url", w.url.clone()),
            );
        }
        if s.page < s.last_page && !s.results.is_empty() {
            items.push(
                ModuleItem::new("__more", "More results")
                    .with_subtitle(format!("Page {} of {}", s.page + 1, s.last_page))
                    .with_icon("󰁅")
                    .with_meta("bar", "1"),
            );
        }
        items
    }

    fn local_items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let mode = wallpaper::effective_animation_mode(&ctx.config.wallpaper, ctx.state);
        let active_id = ctx.state.active_wallpaper.as_deref();

        let library = wallpaper::discover_wallpapers(&ctx.config.wallpaper);
        self.set_header(local_header(&library, active_id, mode, ctx));

        let mut items = Vec::new();
        for wp in library {
            let is_active = active_id == Some(wp.id.as_str());
            let kind = if wp.is_weather_scene() {
                "Live Pixel Weather"
            } else {
                match (wp.static_path.is_some(), wp.video_path.is_some()) {
                    (true, true) => "Static + Animated",
                    (true, false) => "Static",
                    (false, true) => "Animated only",
                    (false, false) => "",
                }
            };

            let icon = if wp.is_weather_scene() {
                ICON_WEATHER
            } else if wp.has_animation() {
                "󰿎"
            } else {
                "󰋩"
            };

            let mut item = ModuleItem::new(format!("wp:{}", wp.id), wp.name.clone())
                .with_subtitle(format!("{} · {kind}", wp.pack))
                .with_icon(icon)
                .with_preview(wp.preview_path().or(wp.video_path.as_ref()).cloned())
                .with_search(format!("{} {} {} {kind}", wp.name, wp.pack, wp.id))
                .with_meta("wp_id", wp.id.clone());

            if is_active {
                item = item.with_badge("Active", BadgeStyle::Active);
            } else if wp.is_weather_scene() {
                item = item.with_badge("Weather", BadgeStyle::Accent);
            } else if wp.has_animation() {
                item = item.with_badge("Live", BadgeStyle::Accent);
            }

            items.push(item);
        }

        items
    }

    fn weather_items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let wcfg = &ctx.config.wallpaper.weather;
        let eff = weather::effective_weather(wcfg);
        let snap = weather::current_snapshot();
        let preview = weather::current_preview();
        let auto_on = weather::effective_auto_switch(wcfg, ctx.state);
        let active_id = ctx.state.active_wallpaper.as_deref();
        let library = wallpaper::discover_wallpapers(&ctx.config.wallpaper);

        self.set_header(weather_header(&eff, snap.as_ref(), auto_on, wcfg));

        let mut items = Vec::new();

        // 1. Live Weather Scenes (rendered directly on WallCanvas)
        for &scene in WeatherSceneId::ALL {
            let is_active = active_id == Some(scene.id());
            let mut row = ModuleItem::new(format!("wscene:{}", scene.slug()), scene.name())
                .with_subtitle(scene.subtitle())
                .with_icon(scene_icon(scene))
                .with_section("Live Weather Scenes")
                .with_search(format!("{} {} weather scene live pixel", scene.name(), scene.slug()))
                .with_meta("keys", format_keys(&[("↵", "apply")]));
            if is_active {
                row = row.with_badge("Active", BadgeStyle::Active);
            } else {
                row = row.with_badge("Live", BadgeStyle::Accent);
            }
            items.push(row);
        }

        // 2. Weather Auto-Switch for the user's own wallpaper collection
        items.push(switch_item(
            "__weather_auto_row",
            "Auto-switch collection",
            "Crossfade wallpapers automatically when weather or day/night changes",
            ICON_AUTO,
            auto_on,
            "Collection Auto-Switch",
        ));

        let matched_text = match weather::resolve_auto_switch_target(wcfg, &eff, &library, active_id) {
            Some((id, why)) => {
                let name = library
                    .iter()
                    .find(|w| w.id == id)
                    .map(|w| w.name.as_str())
                    .unwrap_or(&id);
                format!("{name} ({why})")
            }
            None => "No matching rule or condition folder".to_string(),
        };
        items.push(detail_item(
            "__weather_match",
            "Matched wallpaper",
            matched_text,
            ICON_WALL,
            "Collection Auto-Switch",
        ));

        let keys_hint = weather::candidate_rule_keys(&eff)
            .into_iter()
            .take(4)
            .collect::<Vec<_>>()
            .join(" · ");
        items.push(detail_item(
            "__weather_keys",
            "Rule keys for now",
            keys_hint,
            ICON_WEATHER,
            "Collection Auto-Switch",
        ));

        // 3. Weather Preview presets (instant live preview on desktop wallpaper & popover)
        let mut live_row = ModuleItem::new("__preview_live", "Live Weather")
            .with_subtitle(format!(
                "Follow real forecast & sun position for {}",
                eff.location_name
            ))
            .with_icon(ICON_LIVE)
            .with_section("Weather Preview")
            .with_search("live weather real forecast reset")
            .with_meta("keys", format_keys(&[("↵", "live")]));
        if preview.is_none() {
            live_row = live_row.with_badge("Active", BadgeStyle::Active);
        }
        items.push(live_row);

        for &preset in WeatherPreset::ALL {
            let is_sel = preview == Some(WeatherPreview::Preset(preset));
            let cond = preset.condition();
            let solar = preset.solar();
            let temp_str = wcfg.temp_unit.format(preset.temp_c());
            let mut row = ModuleItem::new(format!("wpreset:{}", preset.id()), preset.label())
                .with_subtitle(format!(
                    "{} · {} · {}",
                    cond.label(),
                    temp_str,
                    solar.phase.label()
                ))
                .with_icon(cond.icon(solar.is_day))
                .with_section("Weather Preview")
                .with_search(format!("preview {} {} {}", preset.label(), preset.id(), cond.label()))
                .with_meta("keys", format_keys(&[("↵", "preview")]));
            if is_sel {
                row = row.with_badge("Previewing", BadgeStyle::Warning);
            }
            items.push(row);
        }

        // 4. Upcoming Hourly Forecast (click/Enter any hour to preview its exact sky & weather)
        if let Some(snap) = snap {
            for (idx, pt) in snap.hourly.iter().enumerate().step_by(2).take(12) {
                let is_sel = preview == Some(WeatherPreview::Hour(idx));
                let temp_str = wcfg.temp_unit.format(pt.temp_c);
                let mut sub = format!("{} · Wind {} km/h", pt.condition.label(), pt.wind_kmh.round() as i32);
                if pt.precip_mm >= 0.1 {
                    sub.push_str(&format!(" · {:.1} mm", pt.precip_mm));
                }
                let mut row = ModuleItem::new(
                    format!("whour:{idx}"),
                    format!("{}  {}", pt.hour_label, temp_str),
                )
                .with_subtitle(sub)
                .with_icon(pt.condition.icon(pt.is_day))
                .with_section("Hourly Forecast")
                .with_search(format!("forecast hour {} {}", pt.hour_label, pt.condition.label()))
                .with_meta("keys", format_keys(&[("↵", "preview")]));
                if is_sel {
                    row = row.with_badge("Previewing", BadgeStyle::Warning);
                }
                items.push(row);
            }
        }

        items
    }

    fn apply_preview(&self, preview: Option<WeatherPreview>, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        weather::set_preview(preview);
        wallfade::refresh_live_weather_now(Some(&ctx.config.wallpaper.weather));
        let _ = wallpaper::apply_weather_auto_switch(&ctx.config.wallpaper, ctx.state);
        self.shared.bump();
        let msg = match preview {
            None => "Returned to live weather".to_string(),
            Some(WeatherPreview::Preset(p)) => format!("Previewing {}", p.label()),
            Some(WeatherPreview::Hour(idx)) => weather::current_snapshot()
                .and_then(|s| s.hourly.get(idx).map(|h| format!("Previewing {} forecast", h.hour_label)))
                .unwrap_or_else(|| "Previewing forecast hour".to_string()),
        };
        ModuleOutcome::Refresh(Some(msg))
    }

    /// Downloads a wallhaven result into the wallpaper folder and applies it.
    fn download_and_apply(&self, id: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let found = self
            .shared
            .search
            .lock()
            .ok()
            .and_then(|s| s.results.iter().find(|w| w.id == id).cloned());
        let Some(w) = found else {
            return ModuleOutcome::Stay(None);
        };
        let cfg = &ctx.config.wallpaper;
        let dest =
            wallhaven::download_dir(cfg).join(format!("wallhaven-{}.{}", w.id, w.extension()));
        if !dest.exists() {
            if let Err(e) = wallhaven::download(&w.path, &dest, cfg.wallhaven.api_key.as_deref()) {
                return ModuleOutcome::Error(format!("Download failed: {e}"));
            }
        }
        // Found by the picker when the folder is inside a wallpaper directory (the default).
        let entry = wallpaper::discover_wallpapers(cfg)
            .into_iter()
            .find(|e| e.static_path.as_ref() == Some(&dest))
            .unwrap_or_else(|| wallpaper::WallpaperEntry {
                id: format!("wallhaven-{}", w.id),
                name: format!("wallhaven-{}", w.id),
                pack: "wallhaven".to_string(),
                static_path: Some(dest.clone()),
                video_path: None,
                weather_scene: None,
            });
        match wallpaper::apply_wallpaper(&entry, cfg, ctx.state) {
            Ok(_) => ModuleOutcome::Refresh(Some(format!(
                "Downloaded and applied · saved to {}",
                dest.display()
            ))),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    fn search_prompt() -> ModuleOutcome {
        ModuleOutcome::Prompt {
            prompt: "Search wallhaven.cc:".to_string(),
            secret: false,
            context_id: "wallhaven".to_string(),
        }
    }
}

impl CommandModule for WallpaperModule {
    fn id(&self) -> &str {
        "wallpaper"
    }

    fn name(&self) -> &str {
        "Wallpapers"
    }

    fn description(&self) -> &str {
        "Wallpaper picker, live weather scenes, auto-switch, and wallhaven.cc search"
    }

    fn icon(&self) -> &str {
        "󰸉"
    }

    fn key(&self) -> char {
        'W'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["wall", "wp", "bg", "background", "wallhaven", "wh", "weather"]
    }

    fn view_mode(&self) -> ModuleViewMode {
        if self.current_page() == PAGE_WEATHER {
            ModuleViewMode::List
        } else {
            ModuleViewMode::ThumbnailGrid
        }
    }

    /// Three wide cards per row: previews are big enough to actually judge a wallpaper.
    fn grid_columns(&self) -> Option<usize> {
        if self.current_page() == PAGE_WEATHER {
            None
        } else {
            Some(3)
        }
    }

    fn on_open(&self) {
        self.page.store(PAGE_LOCAL, Ordering::SeqCst);
    }

    fn go_back(&self) -> bool {
        self.page.swap(PAGE_LOCAL, Ordering::SeqCst) != PAGE_LOCAL
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.current_page() {
            PAGE_ONLINE => Some("wallhaven.cc".to_string()),
            PAGE_WEATHER => Some("Weather".to_string()),
            _ => None,
        }
    }

    fn live_generation(&self) -> Option<u64> {
        Some(
            self.shared
                .generation
                .load(Ordering::SeqCst)
                .wrapping_add(weather::generation()),
        )
    }

    fn take_notice(&self) -> Option<(String, bool)> {
        let mut n = self.shared.notices.lock().ok()?;
        (!n.is_empty()).then(|| n.remove(0))
    }

    fn busy_message(&self, item: Option<&ModuleItem>, action: ItemAction) -> Option<String> {
        (action == ItemAction::Select && item.is_some_and(|i| i.meta.contains_key("wh_id")))
            .then(|| "Downloading from wallhaven.cc…".to_string())
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.current_page() {
            PAGE_ONLINE => vec![
                ("h/j/k/l", "navigate"),
                ("Enter", "download & apply"),
                ("Space", "open page"),
                ("/", "filter"),
                ("Esc", "back"),
            ],
            PAGE_WEATHER => vec![
                ("j/k", "navigate"),
                ("Enter", "apply / preview"),
                ("o", "auto-switch"),
                ("u", "refresh"),
                ("p", "live reset"),
                ("Esc", "back"),
            ],
            _ => vec![
                ("h/j/k/l", "navigate"),
                ("Enter", "apply"),
                ("R", "random"),
                ("f", "rapid fire"),
                ("a/t", "playback mode"),
                ("e", "weather"),
                ("w", "wallhaven"),
                ("d", "delete"),
                ("/", "filter"),
            ],
        }
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        match self.current_page() {
            PAGE_ONLINE => self.online_items(),
            PAGE_WEATHER => self.weather_items(ctx),
            _ => self.local_items(ctx),
        }
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header.lock().map(|h| h.clone()).unwrap_or_default()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match self.current_page() {
            PAGE_ONLINE => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                return match (action, item.id.as_str()) {
                    (ItemAction::Select, "__search") => Self::search_prompt(),
                    (ItemAction::Select, "__more") => {
                        let (query, next) = self
                            .shared
                            .search
                            .lock()
                            .map(|s| (s.query.clone(), s.page + 1))
                            .unwrap_or_default();
                        self.search(&query, next, &ctx.config.wallpaper)
                    }
                    (ItemAction::Select, _) => match item.meta.get("wh_id") {
                        Some(id) => self.download_and_apply(id, ctx),
                        None => ModuleOutcome::Stay(None),
                    },
                    (ItemAction::Toggle, _) => match item.meta.get("url").filter(|u| !u.is_empty()) {
                        Some(url) => match spawn_detached("xdg-open", [url]) {
                            Ok(()) => ModuleOutcome::Close(None),
                            Err(e) => ModuleOutcome::Error(e),
                        },
                        None => ModuleOutcome::Stay(None),
                    },
                    (ItemAction::Refresh, _) => {
                        let query = self
                            .shared
                            .search
                            .lock()
                            .map(|s| s.query.clone())
                            .unwrap_or_default();
                        self.search(&query, 1, &ctx.config.wallpaper)
                    }
                    _ => ModuleOutcome::Stay(None),
                };
            }
            PAGE_WEATHER => {
                if action == ItemAction::Refresh {
                    weather::refresh_async(ctx.config.wallpaper.weather.clone());
                    return ModuleOutcome::Refresh(Some("Refreshing weather forecast…".to_string()));
                }
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                if !matches!(action, ItemAction::Select | ItemAction::Toggle) {
                    return ModuleOutcome::Stay(None);
                }
                match item.id.as_str() {
                    "__weather_refresh" => {
                        weather::refresh_async(ctx.config.wallpaper.weather.clone());
                        return ModuleOutcome::Refresh(Some(
                            "Refreshing weather forecast…".to_string(),
                        ));
                    }
                    "__weather_auto" | "__weather_auto_row" => {
                        let next = !weather::effective_auto_switch(
                            &ctx.config.wallpaper.weather,
                            ctx.state,
                        );
                        return match wallpaper::set_weather_auto_switch(
                            next,
                            &ctx.config.wallpaper,
                            ctx.state,
                        ) {
                            Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                            Err(e) => ModuleOutcome::Error(e),
                        };
                    }
                    "__weather_live" | "__preview_live" => {
                        return self.apply_preview(None, ctx);
                    }
                    id if id.starts_with("wscene:") => {
                        let slug = id.trim_start_matches("wscene:");
                        if let Some(scene) = WeatherSceneId::parse(slug) {
                            return match wallpaper::apply_weather_scene(
                                scene,
                                &ctx.config.wallpaper,
                                ctx.state,
                            ) {
                                Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                                Err(e) => ModuleOutcome::Error(e),
                            };
                        }
                    }
                    id if id.starts_with("wpreset:") => {
                        let slug = id.trim_start_matches("wpreset:");
                        if let Some(preset) = WeatherPreset::parse(slug) {
                            return self.apply_preview(Some(WeatherPreview::Preset(preset)), ctx);
                        }
                    }
                    id if id.starts_with("whour:") => {
                        if let Ok(idx) = id.trim_start_matches("whour:").parse::<usize>() {
                            return self.apply_preview(Some(WeatherPreview::Hour(idx)), ctx);
                        }
                    }
                    _ => {}
                }
                return ModuleOutcome::Stay(None);
            }
            _ => {}
        }

        match action {
            ItemAction::Refresh => {
                ModuleOutcome::Refresh(Some("Rescanned wallpaper directories".to_string()))
            }
            ItemAction::Toggle => cycle_mode_and_reapply(ctx),
            ItemAction::Delete => {
                let Some((item, wp_id)) = item.and_then(|i| i.meta.get("wp_id").map(|id| (i, id)))
                else {
                    return ModuleOutcome::Stay(None);
                };
                if WeatherSceneId::parse(wp_id).is_some() {
                    return ModuleOutcome::Stay(Some(
                        "Built-in live weather scenes cannot be deleted".to_string(),
                    ));
                }
                ModuleOutcome::Confirm {
                    prompt: format!("Delete \"{}\" from disk?", item.title),
                    action_id: format!("{CTX_DELETE}{wp_id}"),
                }
            }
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
                if item.id == "__rapid" {
                    return match wallpaper::rapid_fire(&ctx.config.wallpaper) {
                        Ok(msg) => ModuleOutcome::Stay(Some(msg)),
                        Err(e) => ModuleOutcome::Error(e),
                    };
                }
                if item.id == "__weather" {
                    self.page.store(PAGE_WEATHER, Ordering::SeqCst);
                    if weather::current_snapshot().is_none() {
                        weather::refresh_async(ctx.config.wallpaper.weather.clone());
                    }
                    return ModuleOutcome::Refresh(None);
                }
                if item.id == "__wallhaven" {
                    return Self::search_prompt();
                }
                if item.id == "__mode" {
                    return cycle_mode_and_reapply(ctx);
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

    fn confirm(&self, action_id: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let Some(wp_id) = action_id.strip_prefix(CTX_DELETE) else {
            return ModuleOutcome::Stay(None);
        };
        let all = wallpaper::discover_wallpapers(&ctx.config.wallpaper);
        let Some(entry) = all.into_iter().find(|w| w.id == wp_id) else {
            return ModuleOutcome::Error("Wallpaper no longer exists on disk".to_string());
        };
        match wallpaper::delete_wallpaper(&entry, ctx.state) {
            Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if context_id != "wallhaven" {
            return ModuleOutcome::Stay(None);
        }
        self.search(input, 1, &ctx.config.wallpaper)
    }

    /// `:wh <query>`, `:wall search <query>`, or `:wall weather [fjord|harbor|tarn|auto|refresh|preview <mood>]`.
    fn run_command(&self, args: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let trimmed = args.trim();
        let lower = trimmed.to_ascii_lowercase();

        if lower == "weather" || lower.starts_with("weather ") {
            let sub = trimmed[7..].trim();
            if sub.is_empty() {
                self.page.store(PAGE_WEATHER, Ordering::SeqCst);
                if weather::current_snapshot().is_none() {
                    weather::refresh_async(ctx.config.wallpaper.weather.clone());
                }
                return ModuleOutcome::Refresh(None);
            }
            let mut parts = sub.split_whitespace();
            let head = parts.next().unwrap_or("").to_ascii_lowercase();
            let rest = parts.collect::<Vec<_>>().join(" ");

            if let Some(scene) = WeatherSceneId::parse(sub) {
                return match wallpaper::apply_weather_scene(scene, &ctx.config.wallpaper, ctx.state)
                {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(e) => ModuleOutcome::Error(e),
                };
            }

            return match head.as_str() {
                "auto" => {
                    let current =
                        weather::effective_auto_switch(&ctx.config.wallpaper.weather, ctx.state);
                    let next = match rest.to_ascii_lowercase().as_str() {
                        "on" | "true" | "enable" | "1" => true,
                        "off" | "false" | "disable" | "0" => false,
                        _ => !current,
                    };
                    match wallpaper::set_weather_auto_switch(next, &ctx.config.wallpaper, ctx.state)
                    {
                        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                        Err(e) => ModuleOutcome::Error(e),
                    }
                }
                "refresh" | "sync" | "update" => {
                    weather::refresh_async(ctx.config.wallpaper.weather.clone());
                    ModuleOutcome::Refresh(Some("Refreshing weather forecast…".to_string()))
                }
                "live" | "reset" => self.apply_preview(None, ctx),
                "preview" => {
                    let target = rest.trim().to_ascii_lowercase();
                    if target.is_empty() || target == "live" || target == "off" || target == "reset"
                    {
                        self.apply_preview(None, ctx)
                    } else if let Some(preset) = WeatherPreset::parse(&target) {
                        self.apply_preview(Some(WeatherPreview::Preset(preset)), ctx)
                    } else {
                        ModuleOutcome::Error(format!(
                            "Unknown preview `{rest}` (try: live, clear, sunset, night, cloudy, fog, rain, storm, snow, freeze)"
                        ))
                    }
                }
                _ => {
                    if let Some(preset) = WeatherPreset::parse(&head) {
                        self.apply_preview(Some(WeatherPreview::Preset(preset)), ctx)
                    } else {
                        ModuleOutcome::Error(format!(
                            "Unknown weather command `{sub}` (try: train, window, bridge, fjord, harbor, tarn, auto, refresh, preview <mood>)"
                        ))
                    }
                }
            };
        }

        let query = trimmed.strip_prefix("search").unwrap_or(trimmed).trim();
        if query.is_empty() {
            return Self::search_prompt();
        }
        self.search(query, 1, &ctx.config.wallpaper)
    }
}

fn scene_icon(scene: WeatherSceneId) -> &'static str {
    match scene {
        WeatherSceneId::Train => "󰔬",
        WeatherSceneId::TrainWindow => "󱂬",
        WeatherSceneId::TrainBridge => "󰔫",
        WeatherSceneId::Citadel => "󰛄",
        WeatherSceneId::Shogun => "󱉐",
        WeatherSceneId::Deadlands => "󰯈",
        WeatherSceneId::Norse => "󰖘",
        WeatherSceneId::Olympus => "󰠳",
        WeatherSceneId::Camp => "󰈸",
        WeatherSceneId::Windmill => "󱗽",
        WeatherSceneId::Lighthouse => "󰓠",
        WeatherSceneId::Portal => "󰚀",
        WeatherSceneId::Dockyard => "󰀱",
        WeatherSceneId::Fjord => "󰖕",
        WeatherSceneId::Harbor => "󰴀",
        WeatherSceneId::Tarn => "󰌪",
    }
}

/// Hero card (active wallpaper, mode, library, power) + quick-action chips for the collection.
fn local_header(
    library: &[wallpaper::WallpaperEntry],
    active_id: Option<&str>,
    mode: AnimationMode,
    ctx: &ModuleContext<'_>,
) -> Vec<ModuleItem> {
    let active = active_id.and_then(|id| library.iter().find(|w| w.id == id));
    let auto_weather = weather::effective_auto_switch(&ctx.config.wallpaper.weather, ctx.state);
    let weather_active = active.is_some_and(|w| w.is_weather_scene()) || auto_weather;

    let animated = library.iter().filter(|w| w.has_animation()).count();
    let packs = {
        let mut p: Vec<&str> = library.iter().map(|w| w.pack.as_str()).collect();
        p.sort_unstable();
        p.dedup();
        p.len()
    };
    let mut library_fact = match (library.len(), animated) {
        (0, _) => "Empty".to_string(),
        (n, 0) => format!("{n} wallpapers"),
        (n, a) => format!("{n} · {a} live"),
    };
    if packs > 1 {
        library_fact.push_str(&format!(" · {packs} packs"));
    }
    let power = match mode {
        AnimationMode::Auto => {
            if crate::system::power::is_power_saving() {
                "Power saver · static"
            } else if wallpaper::should_use_animation(&ctx.config.wallpaper, ctx.state) {
                "On AC · animated"
            } else {
                "On battery · static"
            }
        }
        AnimationMode::Always => "Always animated",
        AnimationMode::Never => "Always static",
    };

    let (title, subtitle, eyebrow) = match active {
        Some(w) if w.is_weather_scene() => {
            let eff = weather::effective_weather(&ctx.config.wallpaper.weather);
            let temp = ctx.config.wallpaper.weather.temp_unit.format(eff.temp_c);
            (
                w.name.clone(),
                format!(
                    "{} · {} · {}",
                    eff.location_name,
                    eff.condition.label(),
                    temp
                ),
                if eff.is_preview {
                    "Live Weather · Preview"
                } else {
                    "Live Weather · Active"
                },
            )
        }
        Some(w) => (
            w.name.clone(),
            format!(
                "{} · {}",
                w.pack,
                match (w.static_path.is_some(), w.video_path.is_some()) {
                    (true, true) => "Static + Animated",
                    (false, true) => "Animated only",
                    _ => "Static",
                }
            ),
            if auto_weather {
                "Wallpaper · Auto Weather"
            } else {
                "Wallpaper · Active"
            },
        ),
        None if library.is_empty() => (
            "No wallpapers found".to_string(),
            "Add images or videos to a wallpaper directory, or press w to search wallhaven.cc"
                .to_string(),
            "Wallpaper",
        ),
        None => (
            "No wallpaper selected".to_string(),
            "h/j/k/l to browse, Enter to apply, e for live weather".to_string(),
            "Wallpaper",
        ),
    };

    let eff = weather::effective_weather(&ctx.config.wallpaper.weather);
    let weather_sub = if auto_weather {
        format!(
            "Auto · {}",
            ctx.config.wallpaper.weather.temp_unit.format(eff.temp_c)
        )
    } else if eff.has_live_data {
        format!(
            "{} · {}",
            eff.condition.label(),
            ctx.config.wallpaper.weather.temp_unit.format(eff.temp_c)
        )
    } else {
        "Scenes & auto-switch".to_string()
    };

    let hero = hero_item("__hero", title, subtitle, ICON_WALL)
        .with_meta("eyebrow", eyebrow)
        .with_meta("on", if active.is_some() { "1" } else { "0" })
        .with_meta(
            "facts",
            format_facts(&[
                ("Active", active.map_or("None", |w| w.name.as_str())),
                ("Mode", mode.label()),
                ("Library", &library_fact),
                ("Power", power),
            ]),
        )
        .with_badge(mode.label(), BadgeStyle::Accent);

    vec![
        hero,
        chip_item(
            "__random",
            'R',
            "Random",
            "From your collection",
            ICON_SHUFFLE,
            false,
        ),
        chip_item(
            "__rapid",
            'f',
            "Rapid fire",
            "5 seconds of wallpapers",
            ICON_RAPID,
            false,
        ),
        chip_item(
            "__mode",
            'a',
            "Playback",
            mode.label(),
            ICON_MODE,
            mode == AnimationMode::Always,
        ),
        chip_item(
            "__weather",
            'e',
            "Weather",
            weather_sub,
            eff.icon(),
            weather_active,
        ),
        chip_item(
            "__wallhaven",
            'w',
            "Wallhaven",
            "Search online",
            ICON_SEARCH,
            false,
        ),
    ]
}

/// Back pill + hero card + quick-action chips for the Weather Wallpapers sub-page.
fn weather_header(
    eff: &weather::EffectiveWeather,
    snap: Option<&weather::WeatherSnapshot>,
    auto_on: bool,
    wcfg: &crate::config::WeatherWallpaperConfig,
) -> Vec<ModuleItem> {
    let temp = wcfg.temp_unit.format(eff.temp_c);
    let feels = wcfg.temp_unit.format(eff.apparent_temp_c);
    let (eyebrow, badge, style) = if eff.is_preview {
        (
            "Weather · Preview",
            eff.preview_label.as_deref().unwrap_or("Preview"),
            BadgeStyle::Warning,
        )
    } else if weather::is_fetching() {
        ("Live Weather", "Updating…", BadgeStyle::Accent)
    } else if eff.has_live_data {
        ("Live Weather", "Live", BadgeStyle::Active)
    } else {
        ("Live Weather", "Astronomy only", BadgeStyle::Normal)
    };

    let sun_fact = match (
        snap.and_then(|s| s.sunrise_label.as_deref()),
        snap.and_then(|s| s.sunset_label.as_deref()),
    ) {
        (Some(sr), Some(ss)) => format!("{sr}–{ss}"),
        _ => eff.solar.phase.label().to_string(),
    };
    let wind_fact = format!("{} km/h", eff.wind_kmh.round() as i32);
    let auto_fact = if auto_on { "On" } else { "Off" };

    let hero = hero_item(
        "__hero",
        format!("{temp} · {}", eff.condition.label()),
        format!(
            "{} · Feels like {feels} · Humidity {}%",
            eff.location_name, eff.humidity
        ),
        eff.icon(),
    )
    .with_meta("eyebrow", eyebrow)
    .with_meta("on", "1")
    .with_meta("scanning", if weather::is_fetching() { "1" } else { "0" })
    .with_meta(
        "facts",
        format_facts(&[
            ("Location", &eff.location_name),
            ("Sun", &sun_fact),
            ("Wind", &wind_fact),
            ("Auto-Switch", auto_fact),
        ]),
    )
    .with_badge(badge, style);

    let mut header = vec![
        back_item("Wallpapers"),
        hero,
        chip_item(
            "__weather_refresh",
            'u',
            "Refresh",
            "Fetch latest forecast",
            ICON_REFRESH,
            false,
        ),
        chip_item(
            "__weather_auto",
            'o',
            "Auto-switch",
            if auto_on {
                "Matching your rules"
            } else {
                "Manual selection"
            },
            ICON_AUTO,
            auto_on,
        ),
        chip_item(
            "__weather_live",
            'p',
            "Live sky",
            if eff.is_preview {
                "Exit preview"
            } else {
                "Following real sky"
            },
            ICON_LIVE,
            eff.is_preview,
        ),
    ];
    if let Some(err) = weather::last_error() {
        header[1] = header[1]
            .clone()
            .with_subtitle(format!("{} · Forecast note: {err}", eff.location_name));
    }
    header
}

/// Back pill + hero card for the wallhaven.cc page.
fn online_header(s: &Search) -> Vec<ModuleItem> {
    let (eyebrow, badge, style) = if s.loading {
        ("wallhaven.cc · Searching", "Searching…", BadgeStyle::Accent)
    } else if s.error.is_some() {
        ("wallhaven.cc", "Error", BadgeStyle::Danger)
    } else {
        ("wallhaven.cc", "Online", BadgeStyle::Active)
    };
    let query = if s.query.is_empty() {
        "—"
    } else {
        s.query.as_str()
    };
    let results = s.results.len().to_string();
    let page = if s.last_page > 0 {
        format!("{} of {}", s.page.max(1), s.last_page)
    } else {
        "—".to_string()
    };
    let status = if s.loading {
        "Loading"
    } else if s.error.is_some() {
        "Failed"
    } else if s.results.is_empty() {
        "No results"
    } else {
        "Ready"
    };
    vec![
        back_item("Wallpapers"),
        hero_item(
            "__hero",
            format!("“{query}”"),
            "Enter downloads & applies · Space opens the page in your browser",
            ICON_SEARCH,
        )
        .with_meta("eyebrow", eyebrow)
        .with_meta("on", "1")
        .with_meta("scanning", if s.loading { "1" } else { "0" })
        .with_meta(
            "facts",
            format_facts(&[
                ("Query", query),
                ("Results", &results),
                ("Page", &page),
                ("Status", status),
            ]),
        )
        .with_badge(badge, style),
    ]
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, RuntimeState};

    #[test]
    fn local_header_has_a_hero_and_chips_on_free_keys() {
        let cfg = Config::default();
        let mut state = RuntimeState::default();
        let ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let header = local_header(&[], None, AnimationMode::Auto, &ctx);
        assert_eq!(header[0].meta.get("role").map(String::as_str), Some("hero"));
        let facts = header[0].meta.get("facts").expect("facts");
        for key in ["Active", "Mode", "Library", "Power"] {
            assert!(facts.contains(key), "missing fact {key}");
        }
        let keys: Vec<char> = header
            .iter()
            .filter_map(|i| i.meta.get("key")?.chars().next())
            .collect();
        assert_eq!(keys, vec!['R', 'f', 'a', 'e', 'w']);
        for reserved in ['?', 'j', 'k', 'h', 'l', 'g', 'G', 'm', 'q', '/', ':'] {
            assert!(!keys.contains(&reserved));
        }
    }

    #[test]
    fn weather_header_starts_with_back_pill_and_non_conflicting_chips() {
        let cfg = Config::default();
        let eff = weather::effective_weather(&cfg.wallpaper.weather);
        let header = weather_header(&eff, None, false, &cfg.wallpaper.weather);
        assert_eq!(header[0].meta.get("role").map(String::as_str), Some("back"));
        assert_eq!(header[0].title, "Wallpapers");
        assert_eq!(header[1].meta.get("role").map(String::as_str), Some("hero"));
        let keys: Vec<char> = header
            .iter()
            .filter_map(|i| i.meta.get("key")?.chars().next())
            .collect();
        assert_eq!(keys, vec!['u', 'o', 'p']);
        for reserved in ['?', 'j', 'k', 'h', 'l', 'g', 'G', 'm', 'q', '/', ':', 'd', 'r'] {
            assert!(!keys.contains(&reserved));
        }
    }

    #[test]
    fn online_header_starts_with_a_back_pill() {
        let header = online_header(&Search::default());
        assert_eq!(header[0].meta.get("role").map(String::as_str), Some("back"));
        assert_eq!(header[0].title, "Wallpapers");
        assert_eq!(header[1].meta.get("role").map(String::as_str), Some("hero"));
    }
}

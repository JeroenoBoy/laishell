//! `v` — Audio & devices: a status hero (default output, volume, microphone, streams), mute and
//! refresh chips, and drill-down pages for output devices, input devices and hardware profiles.
//! `h/l` change a device's volume (or skip tracks on a media player), `t` / `Space` mutes.

use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::audio::{self, AudioKind, AudioNode};
use crate::system::media;
use crate::ui::components::{
    back_item, bit, chip_item, format_facts, format_keys, hero_item, panel_item,
};
use std::sync::Mutex;

const DEFAULT_SINK: &str = "@DEFAULT_AUDIO_SINK@";
const DEFAULT_SOURCE: &str = "@DEFAULT_AUDIO_SOURCE@";
const PARENT: &str = "Audio & Devices";

const ICON_REFRESH: &str = "󰑐";

/// Ids of the quick-action chips (answered through `activate`, like a click on them).
const CHIP_MUTE_OUT: &str = "__mute_out";
const CHIP_MUTE_IN: &str = "__mute_in";
const CHIP_REFRESH: &str = "__refresh";

#[derive(Debug, Clone, PartialEq, Eq)]
enum AudioView {
    Overview,
    Outputs,
    Inputs,
    Cards,
    CardProfiles(u32),
}

pub struct AudioModule {
    view: Mutex<AudioView>,
    /// Hero, chips and back pill of the page built by the last [`items`](CommandModule::items).
    header: Mutex<Vec<ModuleItem>>,
}

impl AudioModule {
    pub fn new() -> Self {
        Self {
            view: Mutex::new(AudioView::Overview),
            header: Mutex::new(Vec::new()),
        }
    }

    fn current_view(&self) -> AudioView {
        self.view
            .lock()
            .map(|v| v.clone())
            .unwrap_or(AudioView::Overview)
    }

    fn set_view(&self, next: AudioView) {
        if let Ok(mut guard) = self.view.lock() {
            *guard = next;
        }
    }
}

impl Default for AudioModule {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandModule for AudioModule {
    fn id(&self) -> &str {
        "audio"
    }

    fn name(&self) -> &str {
        PARENT
    }

    fn description(&self) -> &str {
        "Output/input devices, ports, hardware profiles, volume & media"
    }

    fn icon(&self) -> &str {
        "󰕾"
    }

    fn key(&self) -> char {
        'v'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["v", "sound", "vol", "volume", "mic", "pipewire"]
    }

    fn on_open(&self) {
        self.set_view(AudioView::Overview);
    }

    fn go_back(&self) -> bool {
        let next = match self.current_view() {
            AudioView::Overview => return false,
            AudioView::Outputs | AudioView::Inputs | AudioView::Cards => AudioView::Overview,
            AudioView::CardProfiles(_) => AudioView::Cards,
        };
        self.set_view(next);
        true
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.current_view() {
            AudioView::Overview => None,
            AudioView::Outputs => Some("Output devices".to_string()),
            AudioView::Inputs => Some("Input devices".to_string()),
            AudioView::Cards => Some("Hardware profiles".to_string()),
            AudioView::CardProfiles(dev_id) => {
                let name = audio::list_audio_cards()
                    .into_iter()
                    .find(|c| c.device_id == dev_id)
                    .map(|c| c.description)
                    .unwrap_or_else(|| format!("Device #{dev_id}"));
                Some(format!("{name} › Profiles"))
            }
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.current_view() {
            AudioView::Overview => vec![
                ("j/k", "move"),
                ("Enter", "open / play-pause"),
                ("h/l", "volume / track"),
                ("t", "mute"),
                ("o/M", "mute out / mic"),
                ("Esc", "menu"),
            ],
            AudioView::Outputs | AudioView::Inputs => vec![
                ("j/k", "move"),
                ("Enter", "use this device"),
                ("h/l", "volume -/+"),
                ("t", "mute"),
                ("Esc", "back"),
            ],
            AudioView::Cards | AudioView::CardProfiles(_) => {
                vec![("j/k", "move"), ("Enter", "apply profile"), ("Esc", "back")]
            }
        }
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let (header, items) = match self.current_view() {
            AudioView::Overview => build_overview(),
            AudioView::Outputs => build_device_list(AudioKind::Sink),
            AudioView::Inputs => build_device_list(AudioKind::Source),
            AudioView::Cards => build_cards_list(),
            AudioView::CardProfiles(dev_id) => build_card_profiles_items(dev_id),
        };
        if let Ok(mut h) = self.header.lock() {
            *h = header;
        }
        items
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header.lock().map(|h| h.clone()).unwrap_or_default()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(Some("Refreshed audio devices".to_string()));
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        if item.id == "__back" {
            self.go_back();
            return ModuleOutcome::Refresh(None);
        }

        // Quick-action chips (`o`, `M`, `r`)
        match item.id.as_str() {
            CHIP_MUTE_OUT => return outcome(audio::toggle_mute(DEFAULT_SINK)),
            CHIP_MUTE_IN => return outcome(audio::toggle_mute(DEFAULT_SOURCE)),
            CHIP_REFRESH => {
                return ModuleOutcome::Refresh(Some("Refreshed audio devices".to_string()))
            }
            _ => {}
        }

        // Group entries on the overview: Enter opens the sub-list, h/l/t drive the default device
        if let Some(view) = item.meta.get("audio_view") {
            let target = item.meta.get("default_target").map(String::as_str);
            return match (action, target) {
                (ItemAction::Select, _) => {
                    self.set_view(match view.as_str() {
                        "outputs" => AudioView::Outputs,
                        "inputs" => AudioView::Inputs,
                        _ => AudioView::Cards,
                    });
                    ModuleOutcome::Refresh(None)
                }
                (ItemAction::Increment, Some(t)) => outcome(audio::adjust_volume(t, 5)),
                (ItemAction::Decrement, Some(t)) => outcome(audio::adjust_volume(t, -5)),
                (ItemAction::Toggle, Some(t)) => outcome(audio::toggle_mute(t)),
                _ => ModuleOutcome::Stay(None),
            };
        }

        // Media player entries (play/pause, previous, next)
        if let Some(player_id) = item.meta.get("player_id") {
            let action = match action {
                ItemAction::Select | ItemAction::Toggle => "play-pause",
                ItemAction::Decrement => "previous",
                ItemAction::Increment => "next",
                _ => return ModuleOutcome::Stay(None),
            };
            return match media::control(player_id, action) {
                Ok(()) => ModuleOutcome::Refresh(Some(format!("{player_id}: {action}"))),
                Err(e) => ModuleOutcome::Error(e),
            };
        }

        // Media controls
        if item.id == "__media" {
            let res = match action {
                ItemAction::Select | ItemAction::Toggle => audio::media_action("play-pause"),
                ItemAction::Decrement => audio::media_action("previous"),
                ItemAction::Increment => audio::media_action("next"),
                _ => return ModuleOutcome::Stay(None),
            };
            return outcome(res);
        }

        // Switch audio output/input port (route)
        if let (Some(dev_str), Some(route_str)) =
            (item.meta.get("route_device"), item.meta.get("route_index"))
        {
            if matches!(action, ItemAction::Select | ItemAction::Toggle) {
                if let (Ok(dev_id), Ok(route_idx)) =
                    (dev_str.parse::<u32>(), route_str.parse::<u32>())
                {
                    let label = item
                        .meta
                        .get("route_label")
                        .map(String::as_str)
                        .unwrap_or(&item.title);
                    return outcome(audio::set_route(dev_id, route_idx, label));
                }
            }
            return ModuleOutcome::Stay(None);
        }

        // Open card profile picker (or h/l cycle available profile)
        if let Some(dev_str) = item.meta.get("card_profiles_device") {
            let Ok(dev_id) = dev_str.parse::<u32>() else {
                return ModuleOutcome::Stay(None);
            };
            match action {
                ItemAction::Select => {
                    self.set_view(AudioView::CardProfiles(dev_id));
                    return ModuleOutcome::Refresh(None);
                }
                ItemAction::Increment | ItemAction::Decrement => {
                    let cards = audio::list_audio_cards();
                    let Some(card) = cards.iter().find(|c| c.device_id == dev_id) else {
                        return ModuleOutcome::Error("Audio card not found".to_string());
                    };
                    let usable: Vec<_> = card
                        .profiles
                        .iter()
                        .filter(|p| p.available != "no")
                        .collect();
                    if usable.is_empty() {
                        return ModuleOutcome::Stay(None);
                    }
                    let cur_pos = usable
                        .iter()
                        .position(|p| Some(p.index) == card.active_profile_index)
                        .unwrap_or(0);
                    let next_pos = if action == ItemAction::Increment {
                        (cur_pos + 1) % usable.len()
                    } else if cur_pos == 0 {
                        usable.len() - 1
                    } else {
                        cur_pos - 1
                    };
                    let next_prof = usable[next_pos];
                    return outcome(audio::set_profile(
                        dev_id,
                        next_prof.index,
                        &next_prof.description,
                    ));
                }
                _ => return ModuleOutcome::Stay(None),
            }
        }

        // Apply selected hardware profile inside CardProfiles subview
        if let (Some(dev_str), Some(prof_str)) = (
            item.meta.get("apply_profile_device"),
            item.meta.get("apply_profile_index"),
        ) {
            if action == ItemAction::Select {
                if let (Ok(dev_id), Ok(prof_idx)) =
                    (dev_str.parse::<u32>(), prof_str.parse::<u32>())
                {
                    let res = audio::set_profile(dev_id, prof_idx, &item.title);
                    self.set_view(AudioView::Cards);
                    return outcome(res);
                }
            }
            return ModuleOutcome::Stay(None);
        }

        // Sink / Source node actions (set default / mute / volume)
        let Some(node_id_str) = item.meta.get("node_id") else {
            return ModuleOutcome::Stay(None);
        };

        let res = match action {
            ItemAction::Select => {
                if let Ok(id) = node_id_str.parse::<u32>() {
                    audio::set_default(id)
                } else {
                    Err("Invalid audio node ID".to_string())
                }
            }
            ItemAction::Toggle => audio::toggle_mute(node_id_str),
            ItemAction::Increment => audio::adjust_volume(node_id_str, 5),
            ItemAction::Decrement => audio::adjust_volume(node_id_str, -5),
            _ => return ModuleOutcome::Stay(None),
        };

        outcome(res)
    }
}

fn outcome(res: Result<String, String>) -> ModuleOutcome {
    match res {
        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
        Err(e) => ModuleOutcome::Error(e),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Speaker glyph that follows the level (or is crossed out while muted).
fn volume_icon(pct: u32, muted: bool) -> &'static str {
    if muted || pct == 0 {
        "󰖁"
    } else if pct < 40 {
        "󰕿"
    } else if pct < 75 {
        "󰖀"
    } else {
        "󰕾"
    }
}

fn mic_icon(muted: bool) -> &'static str {
    if muted {
        "󰍭"
    } else {
        "󰍬"
    }
}

fn default_node(nodes: &[AudioNode], kind: AudioKind) -> Option<&AudioNode> {
    nodes.iter().find(|n| n.kind == kind && n.is_default)
}

fn default_summary(nodes: &[AudioNode], kind: AudioKind) -> String {
    default_node(nodes, kind)
        .map(|n| {
            if n.muted {
                format!("{} · muted", n.name)
            } else {
                format!("{} · {}% volume", n.name, n.volume_pct)
            }
        })
        .unwrap_or_else(|| "No device selected".to_string())
}

/// How many media players are playing / loaded, as the hero's "Streams" fact.
fn streams_label(playing: usize, total: usize) -> String {
    match (playing, total) {
        (0, 0) => "None".to_string(),
        (0, t) => format!("{t} paused"),
        (p, _) => format!("{p} playing"),
    }
}

/// The hero card: default output with its level, plus microphone and stream facts.
fn audio_hero(nodes: &[AudioNode], playing: usize, total_players: usize) -> ModuleItem {
    let sink = default_node(nodes, AudioKind::Sink);
    let source = default_node(nodes, AudioKind::Source);
    let streams = streams_label(playing, total_players);

    let mic_state = match source {
        Some(s) if s.muted => "Mic muted".to_string(),
        Some(s) => format!("Mic {}%", s.volume_pct),
        None => "No microphone".to_string(),
    };
    let input_name = source.map_or("None", |s| s.name.as_str());

    let Some(sink) = sink else {
        return hero_item(
            "__hero",
            "No output device",
            "Plug in speakers or headphones, or check that PipeWire is running",
            volume_icon(0, true),
        )
        .with_meta("eyebrow", "Audio")
        .with_meta("on", "0")
        .with_meta(
            "facts",
            format_facts(&[
                ("Output", "None"),
                ("Volume", "—"),
                ("Input", input_name),
                ("Streams", &streams),
            ]),
        )
        .with_badge("Offline", BadgeStyle::Warning);
    };

    let (title, badge, style) = if sink.muted {
        (
            "Output muted".to_string(),
            "Muted".to_string(),
            BadgeStyle::Danger,
        )
    } else {
        (
            format!("Volume {}%", sink.volume_pct),
            format!("{}%", sink.volume_pct),
            BadgeStyle::Active,
        )
    };
    let volume_fact = if sink.muted {
        "Muted".to_string()
    } else {
        format!("{}%", sink.volume_pct)
    };

    let mut hero = hero_item(
        "__hero",
        title,
        format!("{} · {mic_state}", sink.name),
        volume_icon(sink.volume_pct, sink.muted),
    )
    .with_meta(
        "eyebrow",
        if playing > 0 {
            "Audio · Playing"
        } else {
            "Audio"
        },
    )
    .with_meta("scanning", bit(playing > 0))
    .with_meta("on", bit(!sink.muted))
    .with_meta(
        "facts",
        format_facts(&[
            ("Output", &sink.name),
            ("Volume", &volume_fact),
            ("Input", input_name),
            ("Streams", &streams),
        ]),
    )
    .with_badge(badge, style);
    if sink.muted {
        hero = hero.with_meta("tone", "warning");
    }
    hero
}

/// `o` mute output, `M` mute microphone, `r` refresh. Mute chips show only for devices that exist.
fn audio_chips(nodes: &[AudioNode]) -> Vec<ModuleItem> {
    let mut chips = Vec::new();
    if let Some(sink) = default_node(nodes, AudioKind::Sink) {
        let mut chip = chip_item(
            CHIP_MUTE_OUT,
            'o',
            "Mute output",
            if sink.muted { "Muted" } else { "Sound on" },
            volume_icon(sink.volume_pct, sink.muted),
            sink.muted,
        );
        if sink.muted {
            chip = chip.with_meta("tone", "danger");
        }
        chips.push(chip);
    }
    if let Some(src) = default_node(nodes, AudioKind::Source) {
        let mut chip = chip_item(
            CHIP_MUTE_IN,
            'M',
            "Mute mic",
            if src.muted { "Muted" } else { "Listening" },
            mic_icon(src.muted),
            src.muted,
        );
        if src.muted {
            chip = chip.with_meta("tone", "danger");
        }
        chips.push(chip);
    }
    chips.push(chip_item(
        CHIP_REFRESH,
        'r',
        "Refresh",
        "Rescan devices",
        ICON_REFRESH,
        false,
    ));
    chips
}

/// A group entry on the overview. `default_target` (a wpctl alias) lets `h/l/t` drive the
/// default device's volume and mute without opening the list.
fn group_item(
    id: &str,
    title: &str,
    icon: &str,
    subtitle: String,
    badge: String,
    section: &str,
) -> ModuleItem {
    ModuleItem::new(format!("group:{id}"), title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_badge(format!("{badge} ›"), BadgeStyle::Normal)
        .with_section(section)
        .with_search(format!("{title} audio {id}"))
        .with_meta("audio_view", id)
        .with_meta("keys", format_keys(&[("↵", "open")]))
}

/// Overview group for the default sink / source: shows its level and takes `h/l/t`.
fn device_group(
    id: &str,
    title: &str,
    nodes: &[AudioNode],
    kind: AudioKind,
    target: &str,
) -> ModuleItem {
    let count = nodes.iter().filter(|n| n.kind == kind).count();
    let node = default_node(nodes, kind);
    let muted = node.is_some_and(|n| n.muted);
    let icon = match kind {
        AudioKind::Sink => volume_icon(node.map_or(0, |n| n.volume_pct), muted),
        AudioKind::Source => mic_icon(muted),
    };
    let mut item = group_item(
        id,
        title,
        icon,
        default_summary(nodes, kind),
        plural(count, "device", "devices"),
        "Sound",
    );
    if let Some(n) = node {
        item = item
            .with_progress((f64::from(n.volume_pct) / 100.0).min(1.0))
            .with_meta("default_target", target)
            .with_meta(
                "keys",
                format_keys(&[("↵", "open"), ("h/l", "volume"), ("t", "mute")]),
            );
        if n.muted {
            item = item.with_meta("tone", "danger");
        } else {
            item = item.with_meta("on", "1");
        }
    }
    item
}

type Page = (Vec<ModuleItem>, Vec<ModuleItem>);

fn build_overview() -> Page {
    let mut items = Vec::new();

    // Active media players first: Enter play/pause, h/l previous/next track
    let players = media::list_players_basic();
    let playing = players.iter().filter(|p| p.is_playing()).count();
    for player in &players {
        let label = if player.artist.is_empty() {
            player.title.clone()
        } else {
            format!("{} — {}", player.artist, player.title)
        };
        let is_playing = player.is_playing();
        let mut item = ModuleItem::new(format!("player:{}", player.id), label)
            .with_section("Now playing")
            .with_subtitle(format!(
                "{} · {}",
                player.id,
                if player.length_us > 0 {
                    format!(
                        "{} / {}",
                        media::format_time(player.position_us),
                        media::format_time(player.length_us)
                    )
                } else {
                    media::format_time(player.position_us)
                }
            ))
            .with_icon(if is_playing { "󰏤" } else { "󰐊" })
            .with_badge(
                player.status.clone(),
                if is_playing {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            )
            .with_search(format!(
                "media player {} {} {}",
                player.id, player.title, player.artist
            ))
            .with_meta("on", bit(is_playing))
            .with_meta("live_dot", bit(is_playing))
            .with_meta(
                "keys",
                format_keys(&[("↵", "play/pause"), ("h/l", "prev/next")]),
            )
            .with_meta("player_id", player.id.clone());
        if player.length_us > 0 {
            item = item.with_progress(player.progress());
        }
        items.push(item);
    }

    let nodes = audio::list_audio_nodes();
    let cards = audio::list_audio_cards();

    items.push(device_group(
        "outputs",
        "Output",
        &nodes,
        AudioKind::Sink,
        DEFAULT_SINK,
    ));
    items.push(device_group(
        "inputs",
        "Input (microphone)",
        &nodes,
        AudioKind::Source,
        DEFAULT_SOURCE,
    ));

    let profile_cards = cards.iter().filter(|c| c.profiles.len() > 1).count();
    if profile_cards > 0 {
        items.push(group_item(
            "cards",
            "Sound card modes",
            "󰓃",
            "Switch between HDMI, stereo, headset and other modes".to_string(),
            plural(profile_cards, "card", "cards"),
            "Hardware",
        ));
    }

    let mut header = vec![audio_hero(&nodes, playing, players.len())];
    header.extend(audio_chips(&nodes));
    (header, items)
}

/// Devices (sinks or sources) plus the hardware ports (routes) that belong to that direction.
fn build_device_list(kind: AudioKind) -> Page {
    let mut header = vec![back_item(PARENT)];
    let mut items = Vec::new();
    let nodes = audio::list_audio_nodes();
    let mut kind_nodes: Vec<&AudioNode> = nodes.iter().filter(|n| n.kind == kind).collect();
    // The device in use first, so the current choice is always at the top.
    kind_nodes.sort_by_key(|n| !n.is_default);
    if kind_nodes.is_empty() {
        let (icon, title, sub) = match kind {
            AudioKind::Sink => (
                volume_icon(0, true),
                "No output devices",
                "Plug in speakers or headphones, or check that PipeWire is running",
            ),
            AudioKind::Source => (
                mic_icon(true),
                "No input devices",
                "Plug in a microphone, or check that PipeWire is running",
            ),
        };
        header.push(chip_item(
            CHIP_REFRESH,
            'r',
            "Refresh",
            "Rescan devices",
            ICON_REFRESH,
            false,
        ));
        header.push(
            panel_item("__panel", title, sub, icon)
                .with_meta("keys", format_keys(&[("r", "refresh")])),
        );
    }
    for node in kind_nodes {
        items.push(build_node_item(node));
    }
    let ports_section = match kind {
        AudioKind::Sink => "Output ports",
        AudioKind::Source => "Input ports",
    };

    for card in audio::list_audio_cards() {
        for route in card.routes.iter().filter(|r| r.direction == kind) {
            // Skip clearly unplugged routes when the card is off unless active
            if route.available == "no" && !route.active && card.active_profile_index == Some(0) {
                continue;
            }
            let dir_label = match kind {
                AudioKind::Sink => "Output Port",
                AudioKind::Source => "Input Port",
            };
            let icon = match kind {
                AudioKind::Sink => "\u{f02cb}",
                AudioKind::Source => "\u{f036c}",
            };
            let (badge, style) = if route.active {
                ("In use".to_string(), BadgeStyle::Active)
            } else if route.available == "no" {
                ("Unplugged".to_string(), BadgeStyle::Normal)
            } else {
                ("Switch".to_string(), BadgeStyle::Accent)
            };
            items.push(
                ModuleItem::new(
                    format!("route:{}:{}", route.device_id, route.index),
                    route.description.clone(),
                )
                .with_subtitle(route.device_desc.clone())
                .with_icon(icon)
                .with_badge(badge, style)
                .with_section(ports_section)
                .with_search(format!(
                    "port route {} {} {} {}",
                    dir_label, route.description, route.name, route.device_desc
                ))
                .with_meta("on", bit(route.active))
                .with_meta("keys", format_keys(&[("↵", "switch port")]))
                .with_meta("route_device", route.device_id.to_string())
                .with_meta("route_index", route.index.to_string())
                .with_meta("route_label", route.description.clone()),
            );
        }
    }
    (header, items)
}

/// One entry per audio card that offers more than one hardware profile.
fn build_cards_list() -> Page {
    let mut header = vec![back_item(PARENT)];
    let mut items = Vec::new();
    for card in audio::list_audio_cards() {
        if card.profiles.len() <= 1 {
            continue;
        }
        let active_prof = if card.active_profile_desc.is_empty() {
            "Default".to_string()
        } else {
            card.active_profile_desc.clone()
        };
        let is_off = active_prof.eq_ignore_ascii_case("Off");
        items.push(
            ModuleItem::new(format!("card:{}", card.device_id), card.description.clone())
                .with_subtitle(format!(
                    "Mode: {active_prof} · {} available",
                    card.profiles.len()
                ))
                .with_icon("󰓃")
                .with_badge(
                    "Change ›",
                    if is_off {
                        BadgeStyle::Normal
                    } else {
                        BadgeStyle::Accent
                    },
                )
                .with_section("Sound cards")
                .with_search(format!(
                    "profile card device {} {}",
                    card.description, active_prof
                ))
                .with_meta("on", bit(!is_off))
                .with_meta(
                    "keys",
                    format_keys(&[("↵", "all modes"), ("h/l", "next mode")]),
                )
                .with_meta("card_profiles_device", card.device_id.to_string()),
        );
    }
    if items.is_empty() {
        header.push(chip_item(
            CHIP_REFRESH,
            'r',
            "Refresh",
            "Rescan devices",
            ICON_REFRESH,
            false,
        ));
        header.push(
            panel_item(
                "__panel",
                "No switchable sound cards",
                "No card offers more than one mode right now",
                "󰓃",
            )
            .with_meta("keys", format_keys(&[("r", "refresh")])),
        );
    }
    (header, items)
}

fn build_node_item(node: &AudioNode) -> ModuleItem {
    let kind_label = match node.kind {
        AudioKind::Sink => "Output Device",
        AudioKind::Source => "Input Device",
    };
    let icon = match node.kind {
        AudioKind::Sink => volume_icon(node.volume_pct, node.muted),
        AudioKind::Source => mic_icon(node.muted),
    };

    let (badge, style) = if node.muted {
        ("Muted".to_string(), BadgeStyle::Danger)
    } else if node.is_default {
        (format!("{}%", node.volume_pct), BadgeStyle::Active)
    } else {
        (format!("{}%", node.volume_pct), BadgeStyle::Normal)
    };

    let sub = match (node.is_default, node.muted) {
        (true, true) => "In use · muted (t to unmute)".to_string(),
        (true, false) => "In use".to_string(),
        (false, _) => "Available".to_string(),
    };

    let keys = if node.is_default {
        format_keys(&[("h/l", "volume"), ("t", "mute")])
    } else {
        format_keys(&[("↵", "use"), ("h/l", "volume"), ("t", "mute")])
    };

    let mut item = ModuleItem::new(format!("node:{}", node.id), node.name.clone())
        .with_subtitle(sub)
        .with_icon(icon)
        .with_badge(badge, style)
        .with_section("Devices")
        .with_progress((f64::from(node.volume_pct) / 100.0).min(1.0))
        .with_search(format!(
            "{} {} {} output input sink source",
            node.name, kind_label, node.id
        ))
        .with_meta("on", bit(node.is_default && !node.muted))
        .with_meta("keys", keys)
        .with_meta("node_id", node.id.to_string());
    if node.muted {
        item = item.with_meta("tone", "danger");
    }
    item
}

fn build_card_profiles_items(dev_id: u32) -> Page {
    let header = vec![back_item("Hardware profiles")];
    let mut items = Vec::new();

    let cards = audio::list_audio_cards();
    let Some(card) = cards.iter().find(|c| c.device_id == dev_id) else {
        return (header, items);
    };

    for prof in &card.profiles {
        let active = card.active_profile_index == Some(prof.index);
        let (badge, style) = if active {
            ("In use".to_string(), BadgeStyle::Active)
        } else if prof.available == "no" {
            ("Unavailable".to_string(), BadgeStyle::Normal)
        } else {
            ("Use".to_string(), BadgeStyle::Accent)
        };
        items.push(
            ModuleItem::new(
                format!("prof:{}:{}", dev_id, prof.index),
                prof.description.clone(),
            )
            .with_subtitle(prof.name.clone())
            .with_icon("󰓃")
            .with_badge(badge, style)
            .with_section(card.description.clone())
            .with_search(format!("{} {}", prof.description, prof.name))
            .with_meta("on", bit(active))
            .with_meta("keys", format_keys(&[("↵", "apply")]))
            .with_meta("apply_profile_device", dev_id.to_string())
            .with_meta("apply_profile_index", prof.index.to_string()),
        );
    }

    (header, items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::item_role;

    /// Keys the overlay never hands to a module (movement, modes, counts).
    const RESERVED: &str = "jklhgGmq/:- 0123456789";

    fn node(
        id: u32,
        kind: AudioKind,
        name: &str,
        pct: u32,
        muted: bool,
        default: bool,
    ) -> AudioNode {
        AudioNode {
            id,
            name: name.to_string(),
            kind,
            volume_pct: pct,
            muted,
            is_default: default,
        }
    }

    fn sample() -> Vec<AudioNode> {
        vec![
            node(40, AudioKind::Sink, "Speakers", 63, false, true),
            node(41, AudioKind::Sink, "HDMI", 100, false, false),
            node(50, AudioKind::Source, "Headset Mic", 80, true, true),
        ]
    }

    #[test]
    fn hero_shows_output_volume_and_four_facts() {
        let hero = audio_hero(&sample(), 1, 2);
        assert_eq!(item_role(&hero), "hero");
        assert_eq!(hero.title, "Volume 63%");
        assert!(hero.subtitle.contains("Speakers") && hero.subtitle.contains("Mic muted"));
        let facts = &hero.meta["facts"];
        assert_eq!(facts.lines().count(), 4);
        for key in [
            "Output\tSpeakers",
            "Volume\t63%",
            "Input\tHeadset Mic",
            "Streams\t1 playing",
        ] {
            assert!(facts.contains(key), "missing fact {key}");
        }
    }

    #[test]
    fn hero_reflects_muted_and_missing_output() {
        let mut nodes = sample();
        nodes[0].muted = true;
        let hero = audio_hero(&nodes, 0, 0);
        assert_eq!(hero.title, "Output muted");
        assert!(hero.meta["facts"].contains("Volume\tMuted"));
        assert!(hero.meta["facts"].contains("Streams\tNone"));

        let none = audio_hero(&[], 0, 0);
        assert_eq!(none.title, "No output device");
        assert_eq!(none.meta["on"], "0");
    }

    #[test]
    fn chips_use_free_keys_and_are_handled() {
        let module = AudioModule::new();
        let cfg = crate::config::Config::default();
        let mut state = crate::config::RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let chips = audio_chips(&sample());
        assert_eq!(chips.len(), 3);
        for chip in &chips {
            assert_eq!(item_role(chip), "chip");
            let key = chip.meta["key"].chars().next().unwrap();
            assert!(
                !RESERVED.contains(key),
                "chip key `{key}` shadows navigation"
            );
        }
        // `r` needs no audio stack: it is handled and refreshes.
        let refresh = chips.iter().find(|c| c.id == CHIP_REFRESH).unwrap();
        assert!(matches!(
            module.activate(Some(refresh), ItemAction::Select, &mut ctx),
            ModuleOutcome::Refresh(_)
        ));
        // The muted microphone chip shows its state.
        let mic = chips.iter().find(|c| c.id == CHIP_MUTE_IN).unwrap();
        assert_eq!(mic.meta["on"], "1");
        assert_eq!(mic.meta["tone"], "danger");
        // Without devices only the refresh chip remains.
        assert_eq!(audio_chips(&[]).len(), 1);
    }

    #[test]
    fn device_rows_advertise_their_keys_and_volume() {
        let item = build_node_item(&sample()[1]);
        assert_eq!(item.meta["keys"], "↵ use|h/l volume|t mute");
        assert_eq!(item.meta["node_id"], "41");
        assert_eq!(item.progress, Some(1.0));
        let current = build_node_item(&sample()[0]);
        assert_eq!(current.meta["on"], "1");
        assert!(!current.meta["keys"].contains('↵'));
        let mut muted = sample()[0].clone();
        muted.muted = true;
        assert_eq!(build_node_item(&muted).meta["tone"], "danger");
    }

    #[test]
    fn overview_groups_drive_the_default_device() {
        let nodes = sample();
        let out = device_group("outputs", "Output", &nodes, AudioKind::Sink, DEFAULT_SINK);
        assert_eq!(out.meta["default_target"], DEFAULT_SINK);
        assert_eq!(out.meta["keys"], "↵ open|h/l volume|t mute");
        assert_eq!(out.badge.as_deref(), Some("2 devices ›"));
        let none = device_group("outputs", "Output", &[], AudioKind::Sink, DEFAULT_SINK);
        assert!(!none.meta.contains_key("default_target"));
    }

    #[test]
    fn subpages_step_back() {
        let m = AudioModule::new();
        assert!(!m.go_back());
        m.set_view(AudioView::CardProfiles(3));
        assert!(m.go_back());
        assert_eq!(m.current_view(), AudioView::Cards);
        assert!(m.go_back());
        assert_eq!(m.current_view(), AudioView::Overview);
    }
}

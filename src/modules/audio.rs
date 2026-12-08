use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::audio::{self, AudioKind};
use crate::system::media;
use std::sync::Mutex;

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
}

impl AudioModule {
    pub fn new() -> Self {
        Self {
            view: Mutex::new(AudioView::Overview),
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
        "Audio & Devices"
    }

    fn description(&self) -> &str {
        "Output/input devices, ports, hardware profiles, volume & media"
    }

    fn icon(&self) -> &str {
        "󰕾"
    }

    fn key(&self) -> char {
        's'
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
                ("h/l", "prev/next track"),
                ("r", "refresh"),
                ("Esc", "menu"),
            ],
            AudioView::Outputs | AudioView::Inputs => vec![
                ("j/k", "move"),
                ("Enter", "use this device"),
                ("h/l", "volume -/+"),
                ("m/Space", "mute"),
                ("Esc", "back"),
            ],
            AudioView::Cards | AudioView::CardProfiles(_) => {
                vec![("j/k", "move"), ("Enter", "apply profile"), ("Esc", "back")]
            }
        }
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        match self.current_view() {
            AudioView::Overview => build_overview_items(),
            AudioView::Outputs => build_device_list(AudioKind::Sink),
            AudioView::Inputs => build_device_list(AudioKind::Source),
            AudioView::Cards => build_cards_list(),
            AudioView::CardProfiles(dev_id) => build_card_profiles_items(dev_id),
        }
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

        // Group entries on the overview open their sub-list
        if let Some(view) = item.meta.get("audio_view") {
            if action == ItemAction::Select {
                self.set_view(match view.as_str() {
                    "outputs" => AudioView::Outputs,
                    "inputs" => AudioView::Inputs,
                    _ => AudioView::Cards,
                });
                return ModuleOutcome::Refresh(None);
            }
            return ModuleOutcome::Stay(None);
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

fn back_item(label: &str) -> ModuleItem {
    ModuleItem::new("__back", label)
        .with_subtitle("Return to the previous list")
        .with_icon("󰁍")
}

fn group_item(id: &str, title: &str, icon: &str, subtitle: String, badge: String) -> ModuleItem {
    ModuleItem::new(format!("group:{id}"), title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_badge(format!("{badge} ›"), BadgeStyle::Normal)
        .with_section("Sound")
        .with_search(format!("{title} audio {id}"))
        .with_meta("audio_view", id)
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn default_summary(nodes: &[audio::AudioNode], kind: AudioKind) -> String {
    nodes
        .iter()
        .find(|n| n.kind == kind && n.is_default)
        .map(|n| {
            if n.muted {
                format!("{} · muted", n.name)
            } else {
                format!("{} · {}% volume", n.name, n.volume_pct)
            }
        })
        .unwrap_or_else(|| "No device selected".to_string())
}

fn build_overview_items() -> Vec<ModuleItem> {
    let mut items = Vec::new();

    // Active media players first: Enter play/pause, h/l previous/next track
    for player in media::list_players_basic() {
        let label = if player.artist.is_empty() {
            player.title.clone()
        } else {
            format!("{} — {}", player.artist, player.title)
        };
        let playing = player.is_playing();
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
            .with_icon(if playing { "󰏤" } else { "󰐊" })
            .with_badge(
                player.status.clone(),
                if playing {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            )
            .with_search(format!(
                "media player {} {} {}",
                player.id, player.title, player.artist
            ))
            .with_meta("player_id", player.id.clone());
        if player.length_us > 0 {
            item = item.with_progress(player.progress());
        }
        items.push(item);
    }
    let nodes = audio::list_audio_nodes();
    let cards = audio::list_audio_cards();

    let sinks = nodes.iter().filter(|n| n.kind == AudioKind::Sink).count();
    let sources = nodes.iter().filter(|n| n.kind == AudioKind::Source).count();
    items.push(group_item(
        "outputs",
        "Output",
        "󰕾",
        default_summary(&nodes, AudioKind::Sink),
        plural(sinks, "device", "devices"),
    ));
    items.push(group_item(
        "inputs",
        "Input (microphone)",
        "󰍬",
        default_summary(&nodes, AudioKind::Source),
        plural(sources, "device", "devices"),
    ));

    let profile_cards = cards.iter().filter(|c| c.profiles.len() > 1).count();
    if profile_cards > 0 {
        items.push(group_item(
            "cards",
            "Sound card modes",
            "󰓃",
            "Switch between HDMI, stereo, headset and other modes".to_string(),
            plural(profile_cards, "card", "cards"),
        ));
    }

    items
}

/// Devices (sinks or sources) plus the hardware ports (routes) that belong to that direction.
fn build_device_list(kind: AudioKind) -> Vec<ModuleItem> {
    let mut items = vec![back_item("← Back to Audio & Devices")];
    let nodes = audio::list_audio_nodes();
    let mut kind_nodes: Vec<&audio::AudioNode> = nodes.iter().filter(|n| n.kind == kind).collect();
    // The device in use first, so the current choice is always at the top.
    kind_nodes.sort_by_key(|n| !n.is_default);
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
                AudioKind::Sink => "󰋋",
                AudioKind::Source => "󰍬",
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
                .with_meta("route_device", route.device_id.to_string())
                .with_meta("route_index", route.index.to_string())
                .with_meta("route_label", route.description.clone()),
            );
        }
    }
    items
}

/// One entry per audio card that offers more than one hardware profile.
fn build_cards_list() -> Vec<ModuleItem> {
    let mut items = vec![back_item("← Back to Audio & Devices")];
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
                .with_search(format!(
                    "profile card device {} {}",
                    card.description, active_prof
                ))
                .with_meta("card_profiles_device", card.device_id.to_string()),
        );
    }
    items
}

fn build_node_item(node: &audio::AudioNode) -> ModuleItem {
    let kind_label = match node.kind {
        AudioKind::Sink => "Output Device",
        AudioKind::Source => "Input Device",
    };
    let icon = match (node.kind, node.muted) {
        (AudioKind::Sink, true) => "󰖁",
        (AudioKind::Sink, false) => "󰕾",
        (AudioKind::Source, true) => "󰍭",
        (AudioKind::Source, false) => "󰍬",
    };

    let (badge, style) = if node.muted {
        ("Muted".to_string(), BadgeStyle::Danger)
    } else if node.is_default {
        (format!("{}%", node.volume_pct), BadgeStyle::Active)
    } else {
        (format!("{}%", node.volume_pct), BadgeStyle::Normal)
    };

    let sub = match (node.is_default, node.muted) {
        (true, true) => "In use · muted (press m to unmute)".to_string(),
        (true, false) => "In use".to_string(),
        (false, _) => "Press Enter to use this device".to_string(),
    };

    ModuleItem::new(format!("node:{}", node.id), node.name.clone())
        .with_subtitle(sub)
        .with_icon(icon)
        .with_badge(badge, style)
        .with_section("Devices")
        .with_progress((node.volume_pct as f64 / 100.0).min(1.0))
        .with_search(format!(
            "{} {} {} output input sink source",
            node.name, kind_label, node.id
        ))
        .with_meta("node_id", node.id.to_string())
}

fn build_card_profiles_items(dev_id: u32) -> Vec<ModuleItem> {
    let mut items = vec![back_item("← Back to hardware profiles")];

    let cards = audio::list_audio_cards();
    let Some(card) = cards.iter().find(|c| c.device_id == dev_id) else {
        return items;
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
            .with_search(format!("{} {}", prof.description, prof.name))
            .with_meta("apply_profile_device", dev_id.to_string())
            .with_meta("apply_profile_index", prof.index.to_string()),
        );
    }

    items
}

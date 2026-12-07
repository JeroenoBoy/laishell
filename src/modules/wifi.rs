use crate::modules::{BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome};
use crate::system::wifi;

pub struct WifiModule;

impl CommandModule for WifiModule {
    fn id(&self) -> &str {
        "wifi"
    }

    fn name(&self) -> &str {
        "Wi-Fi"
    }

    fn description(&self) -> &str {
        "Scan, connect, disconnect & manage networks"
    }

    fn icon(&self) -> &str {
        "󰤨"
    }

    fn key(&self) -> char {
        'w'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["net", "network", "nm"]
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("j/k", "move"),
            ("Enter", "connect"),
            ("t", "toggle radio"),
            ("r", "rescan"),
            ("d", "disconnect/forget"),
            ("/", "filter"),
        ]
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let enabled = wifi::radio_enabled();
        let mut items = vec![
            ModuleItem::new("__toggle_radio", "Wi-Fi Radio")
                .with_subtitle("Toggle wireless networking on/off")
                .with_icon(if enabled { "󰤨" } else { "󰤭" })
                .with_badge(
                    if enabled { "ON" } else { "OFF" },
                    if enabled {
                        BadgeStyle::Active
                    } else {
                        BadgeStyle::Danger
                    },
                )
                .with_search("wifi radio toggle power on off"),
            ModuleItem::new("__rescan", "Rescan Networks")
                .with_subtitle("Trigger a fresh NetworkManager scan")
                .with_icon("󰑐")
                .with_search("rescan scan refresh wifi"),
        ];

        if enabled {
            for net in wifi::list_networks() {
                let lock = if net.is_secured() { " 󰌾" } else { "" };
                let sub = format!(
                    "Signal {}% · {}{}",
                    net.signal,
                    if net.is_secured() {
                        &net.security
                    } else {
                        "Open"
                    },
                    if net.saved { " · Saved" } else { "" }
                );
                let mut item = ModuleItem::new(format!("ssid:{}", net.ssid), format!("{}{lock}", net.ssid))
                    .with_subtitle(sub)
                    .with_icon(net.signal_icon())
                    .with_progress(net.signal as f64 / 100.0)
                    .with_search(format!("{} {}", net.ssid, net.security))
                    .with_meta("ssid", net.ssid.clone())
                    .with_meta("active", if net.active { "1" } else { "0" })
                    .with_meta("saved", if net.saved { "1" } else { "0" })
                    .with_meta("secured", if net.is_secured() { "1" } else { "0" });

                if net.active {
                    item = item.with_badge("Connected", BadgeStyle::Active);
                } else if net.saved {
                    item = item.with_badge("Saved", BadgeStyle::Accent);
                } else {
                    item = item.with_badge(format!("{}%", net.signal), BadgeStyle::Normal);
                }
                items.push(item);
            }
        }

        items
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match action {
            ItemAction::Toggle => {
                let now = wifi::radio_enabled();
                match wifi::set_radio(!now) {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            ItemAction::Refresh => match wifi::rescan() {
                Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                Err(e) => ModuleOutcome::Error(e),
            },
            ItemAction::Delete => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                let Some(ssid) = item.meta.get("ssid") else {
                    return ModuleOutcome::Stay(None);
                };
                let active = item.meta.get("active").map(|v| v == "1").unwrap_or(false);
                let res = if active {
                    wifi::disconnect(ssid)
                } else {
                    wifi::forget(ssid)
                };
                match res {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            ItemAction::Select => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                if item.id == "__toggle_radio" {
                    let now = wifi::radio_enabled();
                    return match wifi::set_radio(!now) {
                        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                        Err(e) => ModuleOutcome::Error(e),
                    };
                }
                if item.id == "__rescan" {
                    return match wifi::rescan() {
                        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                        Err(e) => ModuleOutcome::Error(e),
                    };
                }
                let Some(ssid) = item.meta.get("ssid") else {
                    return ModuleOutcome::Stay(None);
                };
                let active = item.meta.get("active").map(|v| v == "1").unwrap_or(false);
                let saved = item.meta.get("saved").map(|v| v == "1").unwrap_or(false);
                let secured = item.meta.get("secured").map(|v| v == "1").unwrap_or(false);

                if active {
                    return match wifi::disconnect(ssid) {
                        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                        Err(e) => ModuleOutcome::Error(e),
                    };
                }
                if secured && !saved {
                    return ModuleOutcome::Prompt {
                        prompt: format!("Password for \"{ssid}\":"),
                        secret: true,
                        context_id: ssid.clone(),
                    };
                }
                match wifi::connect(ssid, None) {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(_) if secured => ModuleOutcome::Prompt {
                        prompt: format!("Password for \"{ssid}\":"),
                        secret: true,
                        context_id: ssid.clone(),
                    },
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if input.is_empty() {
            return ModuleOutcome::Stay(Some("Cancelled".to_string()));
        }
        match wifi::connect(context_id, Some(input)) {
            Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
            Err(e) => ModuleOutcome::Error(e),
        }
    }
}

use crate::modules::{BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome};
use crate::system::wifi;

pub struct WifiModule;

/// Human wording for a 0–100 signal percentage.
fn signal_label(signal: u8) -> &'static str {
    match signal {
        80..=100 => "Excellent",
        60..=79 => "Good",
        40..=59 => "Fair",
        _ => "Weak",
    }
}

/// `"WPA1 WPA2 802.1X"` → `"WPA1/WPA2 Enterprise"`.
fn friendly_security(raw: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut enterprise = false;
    for tok in raw.split_whitespace() {
        if tok.eq_ignore_ascii_case("802.1X") {
            enterprise = true;
        } else if !parts.contains(&tok) {
            parts.push(tok);
        }
    }
    let mut out = parts.join("/");
    if enterprise {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str("Enterprise");
    }
    if out.is_empty() {
        "password".to_string()
    } else {
        out
    }
}

fn password_prompt(ssid: &str) -> ModuleOutcome {
    ModuleOutcome::Prompt {
        prompt: format!("Password for \"{ssid}\":"),
        secret: true,
        context_id: ssid.to_string(),
    }
}

fn outcome(res: Result<String, String>) -> ModuleOutcome {
    match res {
        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
        Err(e) => ModuleOutcome::Error(e),
    }
}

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
            ("Enter", "connect / disconnect"),
            ("t", "Wi-Fi on/off"),
            ("r", "search"),
            ("d", "disconnect / forget"),
            ("/", "filter"),
        ]
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let enabled = wifi::radio_enabled();
        let networks = if enabled {
            wifi::list_networks()
        } else {
            Vec::new()
        };
        let current = networks.iter().find(|n| n.active);

        let status = match (enabled, current) {
            (false, _) => "Off · press Enter to turn on".to_string(),
            (true, Some(net)) => format!("On · connected to {}", net.ssid),
            (true, None) => "On · not connected".to_string(),
        };

        let mut items = vec![ModuleItem::new("__toggle_radio", "Wi-Fi")
            .with_subtitle(status)
            .with_icon(if enabled { "󰤨" } else { "󰤭" })
            .with_badge(
                if enabled { "On" } else { "Off" },
                if enabled {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Danger
                },
            )
            .with_section("Wi-Fi")
            .with_search("wifi radio toggle power on off")];

        if !enabled {
            return items;
        }

        items.push(
            ModuleItem::new("__rescan", "Search for networks")
                .with_subtitle("Refresh the list of nearby networks")
                .with_icon("󰑐")
                .with_section("Wi-Fi")
                .with_search("rescan scan refresh search wifi"),
        );

        if networks.is_empty() {
            items.push(
                ModuleItem::new("__empty", "No networks found")
                    .with_subtitle("Move closer to a router, or press r to search again")
                    .with_icon("󰤮")
                    .with_section("Available networks"),
            );
            return items;
        }

        for net in &networks {
            let section = if net.active {
                "Connected"
            } else if net.saved {
                "Saved networks"
            } else {
                "Available networks"
            };

            let security = if net.is_secured() {
                format!("Secured ({})", friendly_security(&net.security))
            } else {
                "Open · not encrypted".to_string()
            };
            let sub = format!("{} signal · {security}", signal_label(net.signal));

            let item = ModuleItem::new(format!("ssid:{}", net.ssid), net.ssid.clone())
                .with_subtitle(sub)
                .with_icon(net.signal_icon())
                .with_progress(net.signal as f64 / 100.0)
                .with_section(section)
                .with_search(format!("{} {}", net.ssid, net.security))
                .with_meta("ssid", net.ssid.clone())
                .with_meta("active", if net.active { "1" } else { "0" })
                .with_meta("saved", if net.saved { "1" } else { "0" })
                .with_meta("secured", if net.is_secured() { "1" } else { "0" });

            // The badge says what Enter will do (or the current state for the active network).
            items.push(if net.active {
                item.with_badge("Connected", BadgeStyle::Active)
            } else if net.is_secured() && !net.saved {
                item.with_badge("󰌾 Needs password", BadgeStyle::Normal)
            } else {
                item.with_badge("Connect", BadgeStyle::Accent)
            });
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
            ItemAction::Toggle => outcome(wifi::set_radio(!wifi::radio_enabled())),
            ItemAction::Refresh => outcome(wifi::rescan()),
            ItemAction::Delete => {
                let Some((item, ssid)) =
                    item.and_then(|it| it.meta.get("ssid").map(|s| (it, s)))
                else {
                    return ModuleOutcome::Stay(None);
                };
                let active = item.meta.get("active").is_some_and(|v| v == "1");
                let saved = item.meta.get("saved").is_some_and(|v| v == "1");
                if active {
                    outcome(wifi::disconnect(ssid))
                } else if saved {
                    outcome(wifi::forget(ssid))
                } else {
                    ModuleOutcome::Stay(Some(format!("\"{ssid}\" is not saved")))
                }
            }
            ItemAction::Select => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                match item.id.as_str() {
                    "__toggle_radio" => return outcome(wifi::set_radio(!wifi::radio_enabled())),
                    "__rescan" => return outcome(wifi::rescan()),
                    _ => {}
                }
                let Some(ssid) = item.meta.get("ssid") else {
                    return ModuleOutcome::Stay(None);
                };
                let active = item.meta.get("active").is_some_and(|v| v == "1");
                let saved = item.meta.get("saved").is_some_and(|v| v == "1");
                let secured = item.meta.get("secured").is_some_and(|v| v == "1");

                if active {
                    return outcome(wifi::disconnect(ssid));
                }
                if secured && !saved {
                    return password_prompt(ssid);
                }
                match wifi::connect(ssid, None) {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(_) if secured => password_prompt(ssid),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn busy_message(&self, item: Option<&ModuleItem>, action: ItemAction) -> Option<String> {
        let item = item?;
        let flag = |k: &str| item.meta.get(k).is_some_and(|v| v == "1");
        match (action, item.id.as_str()) {
            (ItemAction::Toggle, _) | (ItemAction::Select, "__toggle_radio") => Some(
                if wifi::radio_enabled() {
                    "Turning Wi-Fi off…"
                } else {
                    "Turning Wi-Fi on…"
                }
                .to_string(),
            ),
            (ItemAction::Refresh, _) | (ItemAction::Select, "__rescan") => {
                Some("Searching for networks…".to_string())
            }
            (ItemAction::Select, _) => {
                let ssid = item.meta.get("ssid")?;
                if flag("active") {
                    Some(format!("Disconnecting from {ssid}…"))
                } else if flag("secured") && !flag("saved") {
                    None // asks for a password first
                } else {
                    Some(format!("Connecting to {ssid}…"))
                }
            }
            (ItemAction::Delete, _) => {
                let ssid = item.meta.get("ssid")?;
                Some(if flag("active") {
                    format!("Disconnecting from {ssid}…")
                } else {
                    format!("Forgetting {ssid}…")
                })
            }
            _ => None,
        }
    }

    fn busy_prompt_message(&self, context_id: &str) -> Option<String> {
        Some(format!("Connecting to {context_id}…"))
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
        outcome(wifi::connect(context_id, Some(input)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_is_humanised() {
        assert_eq!(friendly_security("WPA1 WPA2"), "WPA1/WPA2");
        assert_eq!(friendly_security("WPA2 802.1X"), "WPA2 Enterprise");
        assert_eq!(friendly_security("WPA3 WPA3"), "WPA3");
    }

    #[test]
    fn signal_words() {
        assert_eq!(signal_label(95), "Excellent");
        assert_eq!(signal_label(65), "Good");
        assert_eq!(signal_label(45), "Fair");
        assert_eq!(signal_label(10), "Weak");
    }
}

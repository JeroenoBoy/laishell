use crate::config::expand_tilde;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::wifi;
use std::sync::atomic::{AtomicBool, Ordering};

/// Wi-Fi networks on the main page; VPN profiles live in a "VPN" submenu.
#[derive(Default)]
pub struct WifiModule {
    in_vpn_view: AtomicBool,
}

/// Prompt / confirm context prefixes, so one `submit_prompt` can tell the flows apart.
const CTX_WIFI: &str = "wifi:";
const CTX_VPN_PASS: &str = "vpn-pass:";
const CTX_VPN_IMPORT: &str = "vpn-import";
const CTX_VPN_FORGET: &str = "vpn-forget:";

/// `"<uuid>:<name>"` — UUIDs never contain `:`, names may.
fn split_vpn_ctx(rest: &str) -> Option<(&str, &str)> {
    rest.split_once(':')
}

fn vpn_password_prompt(uuid: &str, name: &str) -> ModuleOutcome {
    ModuleOutcome::Prompt {
        prompt: format!("Password for VPN \"{name}\":"),
        secret: true,
        context_id: format!("{CTX_VPN_PASS}{uuid}:{name}"),
    }
}

fn vpn_connect(uuid: &str, name: &str) -> ModuleOutcome {
    match wifi::vpn_up(uuid, name, None) {
        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
        Err(e) if wifi::needs_secret(&e) => vpn_password_prompt(uuid, name),
        Err(e) => ModuleOutcome::Error(e),
    }
}

fn vpn_menu_entry() -> ModuleItem {
    let vpns = wifi::list_vpns();
    let up: Vec<&str> = vpns
        .iter()
        .filter(|v| v.active)
        .map(|v| v.name.as_str())
        .collect();
    let status = match (up.as_slice(), vpns.len()) {
        ([one], _) => format!("Connected to {one}"),
        ([_, ..], _) => format!("{} VPNs connected", up.len()),
        ([], 0) => "No VPNs set up · import a configuration".to_string(),
        ([], 1) => "1 VPN · not connected".to_string(),
        ([], n) => format!("{n} VPNs · not connected"),
    };
    let item = ModuleItem::new("__vpn_menu", "VPN")
        .with_subtitle(status)
        .with_icon(if up.is_empty() { "󰦞" } else { "󰦝" })
        .with_section("Wi-Fi")
        .with_search("vpn wireguard openvpn tunnel");
    if up.is_empty() {
        item.with_badge("Open", BadgeStyle::Normal)
    } else {
        item.with_badge("Connected", BadgeStyle::Active)
    }
}

fn vpn_items() -> Vec<ModuleItem> {
    const SECTION: &str = "VPN connections";
    let mut items = Vec::new();
    for vpn in wifi::list_vpns() {
        let state = if vpn.active {
            "Connected"
        } else if vpn.connecting {
            "Connecting…"
        } else {
            "Not connected"
        };
        let auto = if vpn.autoconnect {
            "connects automatically"
        } else {
            "manual"
        };
        let item = ModuleItem::new(format!("vpn:{}", vpn.uuid), vpn.name.clone())
            .with_subtitle(format!("{} · {state} · {auto}", vpn.kind_label()))
            .with_icon(if vpn.active { "󰦝" } else { "󰦞" })
            .with_section(SECTION)
            .with_search(format!("vpn {} {}", vpn.name, vpn.kind_label()))
            .with_meta("vpn_uuid", vpn.uuid.clone())
            .with_meta("vpn_name", vpn.name.clone())
            .with_meta(
                "active",
                if vpn.active || vpn.connecting {
                    "1"
                } else {
                    "0"
                },
            )
            .with_meta("autoconnect", if vpn.autoconnect { "1" } else { "0" });
        items.push(if vpn.active {
            item.with_badge("Connected", BadgeStyle::Active)
        } else if vpn.connecting {
            item.with_badge("Connecting", BadgeStyle::Warning)
        } else {
            item.with_badge("Connect", BadgeStyle::Accent)
        });
    }

    items.push(
        ModuleItem::new("__vpn_import", "Import VPN configuration")
            .with_subtitle("Add an OpenVPN .ovpn or WireGuard .conf file")
            .with_icon("󰁅")
            .with_section(SECTION)
            .with_search("vpn import add openvpn wireguard ovpn conf"),
    );
    items
}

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
        context_id: format!("{CTX_WIFI}{ssid}"),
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
        "Scan, connect & manage networks and VPNs"
    }

    fn icon(&self) -> &str {
        "󰤨"
    }

    fn key(&self) -> char {
        'w'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["net", "network", "nm", "vpn"]
    }

    fn on_open(&self) {
        self.in_vpn_view.store(false, Ordering::Relaxed);
    }

    fn go_back(&self) -> bool {
        self.in_vpn_view.swap(false, Ordering::Relaxed)
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        self.vpn_view().then(|| "VPN".to_string())
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.vpn_view() {
            return vec![
                ("j/k", "move"),
                ("Enter", "connect / disconnect"),
                ("t", "autoconnect on/off"),
                ("d", "disconnect / remove"),
                ("/", "filter"),
                ("Esc", "back"),
            ];
        }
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
        if self.vpn_view() {
            return vpn_items();
        }
        // VPNs work over any uplink (ethernet too), so the entry shows even with Wi-Fi off.
        let mut items = wifi_items();
        items.insert(1, vpn_menu_entry());
        items
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if self.vpn_view() {
            return self.activate_vpn(item, action);
        }
        if item.is_some_and(|it| it.id == "__vpn_menu") && action == ItemAction::Select {
            self.in_vpn_view.store(true, Ordering::Relaxed);
            return ModuleOutcome::Refresh(None);
        }
        self.activate_wifi(item, action, ctx)
    }

    fn confirm(&self, action_id: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match action_id
            .strip_prefix(CTX_VPN_FORGET)
            .and_then(split_vpn_ctx)
        {
            Some((uuid, name)) => outcome(wifi::vpn_forget(uuid, name)),
            None => ModuleOutcome::Stay(None),
        }
    }

    fn busy_message(&self, item: Option<&ModuleItem>, action: ItemAction) -> Option<String> {
        let item = item?;
        let flag = |k: &str| item.meta.get(k).is_some_and(|v| v == "1");
        if let Some(name) = item.meta.get("vpn_name") {
            return match action {
                ItemAction::Select | ItemAction::Delete if flag("active") => {
                    Some(format!("Disconnecting from VPN {name}…"))
                }
                ItemAction::Select => Some(format!("Connecting to VPN {name}…")),
                _ => None,
            };
        }
        if self.vpn_view() {
            return None;
        }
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
        if let Some(ssid) = context_id.strip_prefix(CTX_WIFI) {
            Some(format!("Connecting to {ssid}…"))
        } else if let Some((_, name)) = context_id
            .strip_prefix(CTX_VPN_PASS)
            .and_then(split_vpn_ctx)
        {
            Some(format!("Connecting to VPN {name}…"))
        } else if context_id == CTX_VPN_IMPORT {
            Some("Importing VPN configuration…".to_string())
        } else {
            None
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let input_trimmed = input.trim();
        if input_trimmed.is_empty() {
            return ModuleOutcome::Stay(Some("Cancelled".to_string()));
        }
        if let Some(ssid) = context_id.strip_prefix(CTX_WIFI) {
            return outcome(wifi::connect(ssid, Some(input)));
        }
        if let Some((uuid, name)) = context_id
            .strip_prefix(CTX_VPN_PASS)
            .and_then(split_vpn_ctx)
        {
            return outcome(wifi::vpn_up(uuid, name, Some(input)));
        }
        if context_id == CTX_VPN_IMPORT {
            return outcome(wifi::vpn_import(&expand_tilde(input_trimmed)));
        }
        ModuleOutcome::Stay(None)
    }
}

/// Wi-Fi radio, rescan and nearby networks.
fn wifi_items() -> Vec<ModuleItem> {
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

impl WifiModule {
    fn vpn_view(&self) -> bool {
        self.in_vpn_view.load(Ordering::Relaxed)
    }

    fn activate_vpn(&self, item: Option<&ModuleItem>, action: ItemAction) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        if item.id == "__vpn_import" {
            return if action == ItemAction::Select {
                ModuleOutcome::Prompt {
                    prompt: "Path to .ovpn or .conf file:".to_string(),
                    secret: false,
                    context_id: CTX_VPN_IMPORT.to_string(),
                }
            } else {
                ModuleOutcome::Stay(None)
            };
        }
        let (Some(uuid), Some(name)) = (item.meta.get("vpn_uuid"), item.meta.get("vpn_name"))
        else {
            return ModuleOutcome::Stay(None);
        };
        let flag = |k: &str| item.meta.get(k).is_some_and(|v| v == "1");
        match action {
            ItemAction::Select | ItemAction::Delete if flag("active") => {
                outcome(wifi::vpn_down(uuid, name))
            }
            ItemAction::Select => vpn_connect(uuid, name),
            ItemAction::Toggle => {
                outcome(wifi::vpn_set_autoconnect(uuid, name, !flag("autoconnect")))
            }
            ItemAction::Delete => ModuleOutcome::Confirm {
                prompt: format!("Remove VPN \"{name}\" and its settings?"),
                action_id: format!("{CTX_VPN_FORGET}{uuid}:{name}"),
            },
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn activate_wifi(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match action {
            ItemAction::Toggle => outcome(wifi::set_radio(!wifi::radio_enabled())),
            ItemAction::Refresh => outcome(wifi::rescan()),
            ItemAction::Delete => {
                let Some((item, ssid)) = item.and_then(|it| it.meta.get("ssid").map(|s| (it, s)))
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
    fn vpn_context_splits_on_uuid() {
        assert_eq!(
            split_vpn_ctx("abc-1:Work: Office"),
            Some(("abc-1", "Work: Office"))
        );
    }

    #[test]
    fn signal_words() {
        assert_eq!(signal_label(95), "Excellent");
        assert_eq!(signal_label(65), "Good");
        assert_eq!(signal_label(45), "Fair");
        assert_eq!(signal_label(10), "Weak");
    }
}

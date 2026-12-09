//! Wi-Fi: the radio, nearby networks, a page per network (addresses, autoconnect, password,
//! forget), every saved network, and VPN profiles.
//!
//! Opening the module (or `r`) scans in the background; the list reloads when the scan is done,
//! so the overlay never waits on the radio.

use crate::config::expand_tilde;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::wifi::{self, SavedNetwork, WifiNetwork};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum View {
    #[default]
    Main,
    Vpn,
    Saved,
    /// One network's page. `uuid` pins a saved profile (opened from Saved networks).
    Network {
        ssid: String,
        uuid: Option<String>,
        from_saved: bool,
    },
}

#[derive(Default)]
pub struct WifiModule {
    view: Mutex<View>,
    scan: Arc<Scan>,
}

/// A background `nmcli dev wifi rescan`.
#[derive(Default)]
struct Scan {
    running: AtomicBool,
    /// Bumped when a scan finishes, so the overlay reloads the list.
    generation: AtomicU64,
}

impl Scan {
    fn start(self: &Arc<Self>) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let scan = Arc::clone(self);
        std::thread::spawn(move || {
            // NetworkManager refuses a rescan right after another one; the list is fresh then.
            let _ = wifi::rescan();
            // Results trickle in for a moment after the request returns.
            std::thread::sleep(Duration::from_millis(2500));
            scan.running.store(false, Ordering::SeqCst);
            scan.generation.fetch_add(1, Ordering::SeqCst);
        });
    }

    fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

/// Prompt / confirm context prefixes, so one `submit_prompt` / `confirm` can tell flows apart.
const CTX_WIFI: &str = "wifi:";
/// `"<ssid>"`: every saved profile of that network.
const CTX_FORGET_SSID: &str = "wifi-forget-ssid:";
/// `"<uuid>:<name>"`: one saved profile.
const CTX_FORGET_PROFILE: &str = "wifi-forget:";
const CTX_VPN_PASS: &str = "vpn-pass:";
const CTX_VPN_IMPORT: &str = "vpn-import";
const CTX_VPN_FORGET: &str = "vpn-forget:";

const ICON_SAVED: &str = "\u{f00c0}"; // md-bookmark
const ICON_LOCK: &str = "󰌾";
const ICON_INFO: &str = "󰋼";

/// `"<uuid>:<name>"`: UUIDs never contain `:`, names may.
fn split_uuid_ctx(rest: &str) -> Option<(&str, &str)> {
    rest.split_once(':')
}

fn flag(item: &ModuleItem, key: &str) -> bool {
    item.meta.get(key).is_some_and(|v| v == "1")
}

fn bit(b: bool) -> &'static str {
    if b {
        "1"
    } else {
        "0"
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

fn security_text(net: &WifiNetwork) -> String {
    if net.is_secured() {
        friendly_security(&net.security)
    } else {
        "Open · not encrypted".to_string()
    }
}

/// `"2 hours ago"`-style wording for a Unix timestamp (0 = never).
fn last_used_label(ts: u64, now: u64) -> String {
    if ts == 0 {
        return "Never connected".to_string();
    }
    let ago = now.saturating_sub(ts);
    const HOUR: u64 = 3600;
    const DAY: u64 = 24 * HOUR;
    let when = match ago {
        0..HOUR => "just now".to_string(),
        HOUR..DAY => format!("{} ago", plural((ago / HOUR) as usize, "hour", "hours")),
        _ if ago < 2 * DAY => "yesterday".to_string(),
        _ if ago < 14 * DAY => format!("{} days ago", ago / DAY),
        _ if ago < 60 * DAY => format!("{} weeks ago", ago / (7 * DAY)),
        _ if ago < 365 * DAY => format!("{} months ago", ago / (30 * DAY)),
        _ => "over a year ago".to_string(),
    };
    format!("Last connected {when}")
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn password_prompt(ssid: &str) -> ModuleOutcome {
    ModuleOutcome::Prompt {
        prompt: format!("Password for \"{ssid}\":"),
        secret: true,
        context_id: format!("{CTX_WIFI}{ssid}"),
    }
}

fn forget_ssid_confirm(ssid: &str, profiles: usize) -> ModuleOutcome {
    let extra = if profiles > 1 {
        format!(" ({profiles} saved profiles)")
    } else {
        String::new()
    };
    ModuleOutcome::Confirm {
        prompt: format!("Forget \"{ssid}\"{extra}? Its password is removed too."),
        action_id: format!("{CTX_FORGET_SSID}{ssid}"),
    }
}

fn forget_profile_confirm(uuid: &str, name: &str) -> ModuleOutcome {
    ModuleOutcome::Confirm {
        prompt: format!("Forget \"{name}\"? Its password is removed too."),
        action_id: format!("{CTX_FORGET_PROFILE}{uuid}:{name}"),
    }
}

/// Connects to a network from the list: its saved profile, or asking for a password first.
fn connect(ssid: &str, uuid: Option<&str>, secured: bool) -> ModuleOutcome {
    if let Some(uuid) = uuid {
        return match wifi::connect_saved(uuid, ssid) {
            Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
            // A saved profile without a stored password (or a changed one).
            Err(e) if secured && crate::system::wifi::needs_secret(&e) => password_prompt(ssid),
            Err(e) => ModuleOutcome::Error(e),
        };
    }
    if secured {
        return password_prompt(ssid);
    }
    outcome(wifi::connect_new(ssid, None))
}

// ---------------------------------------------------------------- main page

fn network_row(net: &WifiNetwork, profile: Option<&SavedNetwork>, ip: Option<&str>) -> ModuleItem {
    let section = if net.active {
        "Connected"
    } else if net.saved {
        "Known networks"
    } else {
        "Other networks"
    };

    let mut sub = vec![format!("{} signal", signal_label(net.signal))];
    if !net.band().is_empty() {
        sub.push(net.band().to_string());
    }
    sub.push(security_text(net));
    if let Some(ip) = ip {
        sub.push(ip.to_string());
    }
    if net.saved && !net.active && profile.is_some_and(|p| !p.autoconnect) {
        sub.push("manual".to_string());
    }

    let item = ModuleItem::new(format!("ssid:{}", net.ssid), net.ssid.clone())
        .with_subtitle(sub.join(" · "))
        .with_icon(net.signal_icon())
        .with_progress(net.signal as f64 / 100.0)
        .with_section(section)
        .with_search(format!("{} {} {}", net.ssid, net.security, net.band()))
        .with_meta("ssid", net.ssid.clone())
        .with_meta("active", bit(net.active))
        .with_meta("saved", bit(net.saved))
        .with_meta("secured", bit(net.is_secured()));
    let item = match profile {
        Some(p) => item.with_meta("uuid", p.uuid.clone()),
        None => item,
    };

    // The badge says what Enter does, or the state of the network in use.
    if net.active {
        item.with_badge("Connected", BadgeStyle::Active)
    } else if net.saved || !net.is_secured() {
        item.with_badge("Connect", BadgeStyle::Accent)
    } else {
        item.with_badge(format!("{ICON_LOCK} Password"), BadgeStyle::Normal)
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
        ([], 0) => "None set up · import a configuration".to_string(),
        ([], n) => format!("{} · not connected", plural(n, "VPN", "VPNs")),
    };
    let item = ModuleItem::new("__vpn_menu", "VPN")
        .with_subtitle(status)
        .with_icon(if up.is_empty() { "󰦞" } else { "󰦝" })
        .with_section("Wi-Fi")
        .with_search("vpn wireguard openvpn tunnel");
    if up.is_empty() {
        item
    } else {
        item.with_badge("Connected", BadgeStyle::Active)
    }
}

fn saved_menu_entry(saved: &[SavedNetwork]) -> ModuleItem {
    let auto = saved.iter().filter(|s| s.autoconnect).count();
    let sub = if saved.is_empty() {
        "Networks you join are remembered here".to_string()
    } else {
        format!(
            "{} · {auto} connect automatically",
            plural(saved.len(), "network", "networks")
        )
    };
    ModuleItem::new("__saved", "Saved networks")
        .with_subtitle(sub)
        .with_icon(ICON_SAVED)
        .with_section("Wi-Fi")
        .with_search("saved known networks profiles forget password autoconnect")
}

impl WifiModule {
    fn main_items(&self) -> Vec<ModuleItem> {
        let enabled = wifi::radio_enabled();
        let saved = wifi::saved_networks();
        let networks = if enabled {
            wifi::list_networks(&saved)
        } else {
            Vec::new()
        };
        let current = networks.iter().find(|n| n.active);
        let scanning = enabled && self.scan.running();

        let status = if !enabled {
            "Off · Enter turns it on".to_string()
        } else if scanning {
            "On · searching for networks…".to_string()
        } else {
            match (current, networks.len()) {
                (_, 0) => "On · no networks nearby".to_string(),
                (Some(_), n) => format!("On · {} nearby", plural(n, "network", "networks")),
                (None, n) => format!(
                    "On · not connected · {} nearby",
                    plural(n, "network", "networks")
                ),
            }
        };

        let mut items = vec![
            ModuleItem::new("__toggle_radio", "Wi-Fi")
                .with_subtitle(status)
                .with_icon(if enabled { "󰤨" } else { "󰤭" })
                .with_badge(
                    if enabled { "On" } else { "Off" },
                    if enabled {
                        BadgeStyle::Active
                    } else {
                        BadgeStyle::Normal
                    },
                )
                .with_section("Wi-Fi")
                .with_search("wifi radio toggle power on off"),
            // VPNs work over any uplink (ethernet too), and saved networks can be managed with
            // the radio off, so both rows stay.
            vpn_menu_entry(),
            saved_menu_entry(&saved),
        ];

        if !enabled {
            return items;
        }

        if networks.is_empty() {
            let (title, sub) = if scanning {
                ("Searching…", "Nearby networks show up here in a moment")
            } else {
                (
                    "No networks found",
                    "Move closer to a router, or press r to search again",
                )
            };
            items.push(
                ModuleItem::new("__empty", title)
                    .with_subtitle(sub)
                    .with_icon("󰤮")
                    .with_section("Networks"),
            );
            return items;
        }

        let ip = current
            .and_then(|_| wifi::link_info())
            .and_then(|l| l.ip4);
        for net in &networks {
            let profile = wifi::profile_for(&saved, &net.ssid);
            let ip = if net.active { ip.as_deref() } else { None };
            items.push(network_row(net, profile, ip));
        }
        items
    }

    fn activate_main(&self, item: Option<&ModuleItem>, action: ItemAction) -> ModuleOutcome {
        match action {
            ItemAction::Toggle => return outcome(wifi::set_radio(!wifi::radio_enabled())),
            ItemAction::Refresh => return self.rescan(),
            _ => {}
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        match (action, item.id.as_str()) {
            (ItemAction::Select, "__toggle_radio") => {
                return outcome(wifi::set_radio(!wifi::radio_enabled()))
            }
            (ItemAction::Select, "__vpn_menu") => return self.enter(View::Vpn),
            (ItemAction::Select, "__saved") => return self.enter(View::Saved),
            (ItemAction::Select, "__empty") => return self.rescan(),
            _ => {}
        }
        let Some(ssid) = item.meta.get("ssid") else {
            return ModuleOutcome::Stay(None);
        };
        let uuid = item.meta.get("uuid").map(String::as_str);
        let page = || {
            self.enter(View::Network {
                ssid: ssid.clone(),
                uuid: None,
                from_saved: false,
            })
        };
        match action {
            // Enter on the network in use opens its page: a stray Enter never drops the link.
            ItemAction::Select if flag(item, "active") => page(),
            ItemAction::Select => connect(ssid, uuid, flag(item, "secured")),
            ItemAction::Increment => page(),
            ItemAction::Delete => match uuid {
                Some(uuid) if flag(item, "active") => outcome(wifi::disconnect(uuid, ssid)),
                Some(_) => {
                    let n = wifi::saved_networks()
                        .iter()
                        .filter(|s| &s.ssid == ssid)
                        .count();
                    forget_ssid_confirm(ssid, n)
                }
                None => ModuleOutcome::Stay(Some(format!("\"{ssid}\" is not saved"))),
            },
            _ => ModuleOutcome::Stay(None),
        }
    }
}

// ---------------------------------------------------------------- network page

fn detail(key: &str, value: &str, icon: &str) -> ModuleItem {
    ModuleItem::new(format!("detail:{key}"), value)
        .with_subtitle(key)
        .with_icon(icon)
        .with_section("Details")
        .with_search(format!("{key} {value}"))
        .with_meta("copy", value)
}

fn action_row(id: &str, title: &str, sub: &str, icon: &str) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_section("Actions")
}

fn network_page(ssid: &str, uuid: Option<&str>) -> Vec<ModuleItem> {
    let saved = wifi::saved_networks();
    let profile = match uuid {
        Some(u) => saved.iter().find(|s| s.uuid == u),
        None => wifi::profile_for(&saved, ssid),
    };
    let net = if wifi::radio_enabled() {
        wifi::list_networks(&saved)
            .into_iter()
            .find(|n| n.ssid == ssid)
    } else {
        None
    };
    // Active means *this* profile is up (another profile of the same SSID may be).
    let active = match (profile, &net) {
        (Some(p), _) => p.active,
        (None, Some(n)) => n.active,
        (None, None) => false,
    };

    let mut items = Vec::new();

    // Status: signal and link, or why the network can't be used right now.
    let status = match &net {
        Some(n) => {
            let state = if active { "Connected" } else { "In range" };
            let mut sub = vec![format!("{}% signal", n.signal)];
            if !n.band().is_empty() {
                sub.push(format!("{} · channel {}", n.band(), n.channel));
            }
            if !n.rate.is_empty() {
                sub.push(format!("up to {}", n.rate));
            }
            ModuleItem::new("__status", state)
                .with_subtitle(sub.join(" · "))
                .with_icon(n.signal_icon())
                .with_progress(n.signal as f64 / 100.0)
        }
        None => ModuleItem::new("__status", "Not in range")
            .with_subtitle(
                profile
                    .map(|p| last_used_label(p.last_used, now_unix()))
                    .unwrap_or_else(|| "This network is no longer nearby".to_string()),
            )
            .with_icon("󰤮"),
    };
    let status = if active {
        status.with_badge("Connected", BadgeStyle::Active)
    } else {
        status
    };
    items.push(status.with_section("Status"));

    // Addresses (only while connected), then what the access point offers.
    if active {
        if let Some(link) = wifi::link_info() {
            if let Some(ip) = &link.ip4 {
                items.push(detail("IP address", ip, "󰩟"));
            }
            if let Some(gw) = &link.gateway {
                items.push(detail("Router", gw, "󰑩"));
            }
            if !link.dns.is_empty() {
                items.push(detail("DNS servers", &link.dns.join(", "), "󰇖"));
            }
            if let Some(ip6) = &link.ip6 {
                items.push(detail("IPv6 address", ip6, "󰩟"));
            }
            if let Some(mac) = &link.mac {
                items.push(detail(
                    &format!("This device's MAC address ({})", link.device),
                    mac,
                    "󰌘",
                ));
            }
        }
    }
    if let Some(n) = &net {
        items.push(detail("Security", &security_text(n), ICON_LOCK));
        if !n.bssid.is_empty() {
            items.push(detail("Access point (BSSID)", &n.bssid, ICON_INFO));
        }
    }
    if let Some(p) = profile.filter(|p| p.name != ssid) {
        items.push(detail("Saved as", &p.name, ICON_SAVED));
    }

    // Actions.
    let secured = net.as_ref().map(|n| n.is_secured()).unwrap_or(true);
    let meta = |it: ModuleItem| {
        let it = it
            .with_meta("ssid", ssid.to_string())
            .with_meta("active", bit(active))
            .with_meta("secured", bit(secured));
        match profile {
            Some(p) => it
                .with_meta("uuid", p.uuid.clone())
                .with_meta("name", p.name.clone())
                .with_meta("autoconnect", bit(p.autoconnect)),
            None => it,
        }
    };
    if active {
        items.push(meta(action_row(
            "__disconnect",
            "Disconnect",
            "Stay off this network until you connect again",
            "󰖪",
        )));
    } else if net.is_some() {
        items.push(meta(action_row(
            "__connect",
            "Connect",
            if profile.is_some() || !secured {
                "Join this network now"
            } else {
                "Asks for the password first"
            },
            "󰖩",
        )));
    }
    if let Some(p) = profile {
        items.push(
            meta(action_row(
                "__autoconnect",
                "Connect automatically",
                "Join whenever this network is in range",
                "󰁪",
            ))
            .with_badge(
                if p.autoconnect { "On" } else { "Off" },
                if p.autoconnect {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            ),
        );
        if secured {
            items.push(meta(action_row(
                "__password",
                "Copy password",
                "Copies the saved password to the clipboard",
                "󰌆",
            )));
        }
        items.push(meta(action_row(
            "__forget",
            "Forget network",
            "Removes the saved password and settings",
            "󰆴",
        )));
    }
    items
}

impl WifiModule {
    fn activate_network(&self, item: Option<&ModuleItem>, action: ItemAction) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return self.rescan();
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        if let Some(value) = item.meta.get("copy") {
            return if action == ItemAction::Select {
                ModuleOutcome::CopyToClipboard {
                    text: value.clone(),
                    message: format!("Copied {}", item.subtitle.to_lowercase()),
                }
            } else {
                ModuleOutcome::Stay(None)
            };
        }
        let Some(ssid) = item.meta.get("ssid") else {
            return ModuleOutcome::Stay(None);
        };
        let uuid = item.meta.get("uuid").map(String::as_str);
        let name = item.meta.get("name").unwrap_or(ssid);
        match (action, item.id.as_str(), uuid) {
            (ItemAction::Select, "__connect", _) => connect(ssid, uuid, flag(item, "secured")),
            (ItemAction::Select, "__disconnect", Some(u)) => outcome(wifi::disconnect(u, ssid)),
            (ItemAction::Select | ItemAction::Toggle, "__autoconnect", Some(u))
            | (ItemAction::Toggle, _, Some(u)) => {
                outcome(wifi::set_autoconnect(u, ssid, !flag(item, "autoconnect")))
            }
            (ItemAction::Select, "__password", Some(u)) => match wifi::saved_password(u) {
                Ok(Some(pw)) => ModuleOutcome::CopyToClipboard {
                    text: pw,
                    message: format!("Copied the password for {ssid}"),
                },
                Ok(None) => ModuleOutcome::Stay(Some(format!("No password saved for {ssid}"))),
                Err(e) => ModuleOutcome::Error(e),
            },
            (ItemAction::Select, "__forget", Some(u)) | (ItemAction::Delete, _, Some(u)) => {
                forget_profile_confirm(u, name)
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

// ---------------------------------------------------------------- saved networks page

fn saved_items() -> Vec<ModuleItem> {
    let saved = wifi::saved_networks();
    if saved.is_empty() {
        return vec![ModuleItem::new("__none", "No saved networks")
            .with_subtitle("Networks you connect to are remembered here")
            .with_icon(ICON_SAVED)];
    }
    let nearby: Vec<WifiNetwork> = if wifi::radio_enabled() {
        wifi::list_networks(&saved)
    } else {
        Vec::new()
    };
    let now = now_unix();
    let mut rows: Vec<(u8, ModuleItem)> = saved
        .iter()
        .map(|s| {
            let net = nearby.iter().find(|n| n.ssid == s.ssid);
            let (rank, section, state) = match net {
                _ if s.active => (0, "Connected", "Connected".to_string()),
                Some(n) => (
                    1,
                    "In range",
                    format!("{} signal", signal_label(n.signal)),
                ),
                None => (2, "Not in range", last_used_label(s.last_used, now)),
            };
            let mut sub = Vec::new();
            if s.name != s.ssid {
                sub.push(format!("Joins {}", s.ssid));
            }
            sub.push(state);
            sub.push(
                if s.autoconnect {
                    "connects automatically"
                } else {
                    "manual"
                }
                .to_string(),
            );
            let item = ModuleItem::new(format!("profile:{}", s.uuid), s.name.clone())
                .with_subtitle(sub.join(" · "))
                .with_icon(net.map(|n| n.signal_icon()).unwrap_or("󰤮"))
                .with_section(section)
                .with_search(format!("{} {}", s.name, s.ssid))
                .with_meta("uuid", s.uuid.clone())
                .with_meta("name", s.name.clone())
                .with_meta("ssid", s.ssid.clone())
                .with_meta("active", bit(s.active))
                .with_meta("autoconnect", bit(s.autoconnect));
            let item = if s.active {
                item.with_badge("Connected", BadgeStyle::Active)
            } else {
                item
            };
            (rank, item)
        })
        .collect();
    // Stable: keeps most recently used first within each group.
    rows.sort_by_key(|(rank, _)| *rank);
    rows.into_iter().map(|(_, it)| it).collect()
}

impl WifiModule {
    fn activate_saved(&self, item: Option<&ModuleItem>, action: ItemAction) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        let (Some(uuid), Some(name), Some(ssid)) = (
            item.meta.get("uuid"),
            item.meta.get("name"),
            item.meta.get("ssid"),
        ) else {
            return ModuleOutcome::Stay(None);
        };
        match action {
            ItemAction::Select | ItemAction::Increment => self.enter(View::Network {
                ssid: ssid.clone(),
                uuid: Some(uuid.clone()),
                from_saved: true,
            }),
            ItemAction::Toggle => {
                outcome(wifi::set_autoconnect(uuid, name, !flag(item, "autoconnect")))
            }
            ItemAction::Delete => forget_profile_confirm(uuid, name),
            _ => ModuleOutcome::Stay(None),
        }
    }
}

// ---------------------------------------------------------------- VPN page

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
            .with_meta("active", bit(vpn.active || vpn.connecting))
            .with_meta("autoconnect", bit(vpn.autoconnect));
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

impl WifiModule {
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
        match action {
            ItemAction::Select | ItemAction::Delete if flag(item, "active") => {
                outcome(wifi::vpn_down(uuid, name))
            }
            ItemAction::Select => vpn_connect(uuid, name),
            ItemAction::Toggle => outcome(wifi::vpn_set_autoconnect(
                uuid,
                name,
                !flag(item, "autoconnect"),
            )),
            ItemAction::Delete => ModuleOutcome::Confirm {
                prompt: format!("Remove VPN \"{name}\" and its settings?"),
                action_id: format!("{CTX_VPN_FORGET}{uuid}:{name}"),
            },
            _ => ModuleOutcome::Stay(None),
        }
    }
}

// ---------------------------------------------------------------- module

impl WifiModule {
    fn current(&self) -> View {
        self.view.lock().map(|v| v.clone()).unwrap_or_default()
    }

    fn set_view(&self, view: View) {
        if let Ok(mut v) = self.view.lock() {
            *v = view;
        }
    }

    fn enter(&self, view: View) -> ModuleOutcome {
        self.set_view(view);
        ModuleOutcome::Refresh(None)
    }

    fn rescan(&self) -> ModuleOutcome {
        if !wifi::radio_enabled() {
            return ModuleOutcome::Stay(Some("Wi-Fi is off · press t to turn it on".to_string()));
        }
        self.scan.start();
        ModuleOutcome::Refresh(None)
    }

    /// The page a network page returns to.
    fn parent_of(view: &View) -> View {
        match view {
            View::Network {
                from_saved: true, ..
            } => View::Saved,
            _ => View::Main,
        }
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
        self.set_view(View::Main);
        if wifi::radio_enabled() {
            self.scan.start();
        }
    }

    fn opened_as(&self, name: &str) {
        if name.eq_ignore_ascii_case("vpn") {
            self.set_view(View::Vpn);
        }
    }

    fn initial_selection(&self) -> Option<String> {
        // Land on the network in use, where its page is one Enter away.
        (self.current() == View::Main)
            .then(|| wifi::saved_networks().into_iter().find(|s| s.active))
            .flatten()
            .map(|s| format!("ssid:{}", s.ssid))
    }

    fn go_back(&self) -> bool {
        let view = self.current();
        if view == View::Main {
            return false;
        }
        self.set_view(Self::parent_of(&view));
        true
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.current() {
            View::Main => None,
            View::Vpn => Some("VPN".to_string()),
            View::Saved => Some("Saved networks".to_string()),
            View::Network {
                ssid,
                from_saved: true,
                ..
            } => Some(format!("Saved networks › {ssid}")),
            View::Network { ssid, .. } => Some(ssid),
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.current() {
            View::Main => vec![
                ("j/k", "move"),
                ("Enter", "connect"),
                ("l", "details"),
                ("t", "Wi-Fi on/off"),
                ("r", "search"),
                ("d", "disconnect / forget"),
                ("/", "filter"),
            ],
            View::Network { .. } => vec![
                ("j/k", "move"),
                ("Enter", "run / copy"),
                ("t", "autoconnect on/off"),
                ("d", "forget"),
                ("Esc", "back"),
            ],
            View::Saved => vec![
                ("j/k", "move"),
                ("Enter", "details"),
                ("t", "autoconnect on/off"),
                ("d", "forget"),
                ("/", "filter"),
                ("Esc", "back"),
            ],
            View::Vpn => vec![
                ("j/k", "move"),
                ("Enter", "connect / disconnect"),
                ("t", "autoconnect on/off"),
                ("d", "disconnect / remove"),
                ("/", "filter"),
                ("Esc", "back"),
            ],
        }
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        match self.current() {
            View::Main => self.main_items(),
            View::Vpn => vpn_items(),
            View::Saved => saved_items(),
            View::Network { ssid, uuid, .. } => network_page(&ssid, uuid.as_deref()),
        }
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match self.current() {
            View::Main => self.activate_main(item, action),
            View::Vpn => self.activate_vpn(item, action),
            View::Saved => self.activate_saved(item, action),
            View::Network { .. } => self.activate_network(item, action),
        }
    }

    fn confirm(&self, action_id: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        if let Some((uuid, name)) = action_id
            .strip_prefix(CTX_VPN_FORGET)
            .and_then(split_uuid_ctx)
        {
            return outcome(wifi::vpn_forget(uuid, name));
        }
        let res = if let Some(ssid) = action_id.strip_prefix(CTX_FORGET_SSID) {
            let saved = wifi::saved_networks();
            let uuids: Vec<&str> = saved
                .iter()
                .filter(|s| s.ssid == ssid)
                .map(|s| s.uuid.as_str())
                .collect();
            wifi::forget(&uuids, ssid)
        } else if let Some((uuid, name)) = action_id
            .strip_prefix(CTX_FORGET_PROFILE)
            .and_then(split_uuid_ctx)
        {
            wifi::forget(&[uuid], name)
        } else {
            return ModuleOutcome::Stay(None);
        };
        // The network's page is gone with it.
        let view = self.current();
        if res.is_ok() && matches!(view, View::Network { .. }) {
            self.set_view(Self::parent_of(&view));
        }
        outcome(res)
    }

    fn live_generation(&self) -> Option<u64> {
        Some(self.scan.generation.load(Ordering::SeqCst))
    }

    fn busy_message(&self, item: Option<&ModuleItem>, action: ItemAction) -> Option<String> {
        let item = item?;
        if let Some(name) = item.meta.get("vpn_name") {
            return match action {
                ItemAction::Select | ItemAction::Delete if flag(item, "active") => {
                    Some(format!("Disconnecting from VPN {name}…"))
                }
                ItemAction::Select => Some(format!("Connecting to VPN {name}…")),
                _ => None,
            };
        }
        let toggling_radio = match self.current() {
            View::Main => {
                action == ItemAction::Toggle
                    || (action == ItemAction::Select && item.id == "__toggle_radio")
            }
            _ => false,
        };
        if toggling_radio {
            return Some(
                if wifi::radio_enabled() {
                    "Turning Wi-Fi off…"
                } else {
                    "Turning Wi-Fi on…"
                }
                .to_string(),
            );
        }
        let ssid = item.meta.get("ssid")?;
        let saved = item.meta.contains_key("uuid");
        let connecting = || {
            (saved || !flag(item, "secured")).then(|| format!("Connecting to {ssid}…"))
        };
        match (self.current(), action, item.id.as_str()) {
            (View::Main, ItemAction::Select, _) if !flag(item, "active") => connecting(),
            (View::Main, ItemAction::Delete, _) if flag(item, "active") => {
                Some(format!("Disconnecting from {ssid}…"))
            }
            (View::Network { .. }, ItemAction::Select, "__connect") => connecting(),
            (View::Network { .. }, ItemAction::Select, "__disconnect") => {
                Some(format!("Disconnecting from {ssid}…"))
            }
            _ => None,
        }
    }

    fn busy_prompt_message(&self, context_id: &str) -> Option<String> {
        if let Some(ssid) = context_id.strip_prefix(CTX_WIFI) {
            Some(format!("Connecting to {ssid}…"))
        } else if let Some((_, name)) = context_id
            .strip_prefix(CTX_VPN_PASS)
            .and_then(split_uuid_ctx)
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
            return outcome(wifi::connect_new(ssid, Some(input)));
        }
        if let Some((uuid, name)) = context_id
            .strip_prefix(CTX_VPN_PASS)
            .and_then(split_uuid_ctx)
        {
            return outcome(wifi::vpn_up(uuid, name, Some(input)));
        }
        if context_id == CTX_VPN_IMPORT {
            return outcome(wifi::vpn_import(&expand_tilde(input_trimmed)));
        }
        ModuleOutcome::Stay(None)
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
    fn uuid_context_splits_on_uuid() {
        assert_eq!(
            split_uuid_ctx("abc-1:Work: Office"),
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

    #[test]
    fn last_used_wording() {
        let now = 1_000_000_000;
        assert_eq!(last_used_label(0, now), "Never connected");
        assert_eq!(last_used_label(now - 60, now), "Last connected just now");
        assert_eq!(last_used_label(now - 7200, now), "Last connected 2 hours ago");
        assert_eq!(last_used_label(now - 86_400 - 5, now), "Last connected yesterday");
        assert_eq!(last_used_label(now - 3 * 86_400, now), "Last connected 3 days ago");
        assert_eq!(last_used_label(now - 21 * 86_400, now), "Last connected 3 weeks ago");
        assert_eq!(last_used_label(now - 400 * 86_400, now), "Last connected over a year ago");
    }

    #[test]
    fn network_pages_return_where_they_came_from() {
        let from_saved = View::Network {
            ssid: "Home".into(),
            uuid: Some("u".into()),
            from_saved: true,
        };
        let from_main = View::Network {
            ssid: "Home".into(),
            uuid: None,
            from_saved: false,
        };
        assert_eq!(WifiModule::parent_of(&from_saved), View::Saved);
        assert_eq!(WifiModule::parent_of(&from_main), View::Main);

        let m = WifiModule::default();
        m.set_view(from_saved);
        assert_eq!(
            m.breadcrumb_suffix().as_deref(),
            Some("Saved networks › Home")
        );
        assert!(m.go_back());
        assert_eq!(m.current(), View::Saved);
        assert!(m.go_back());
        assert!(!m.go_back());
    }
}

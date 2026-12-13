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
    /// A saved profile's settings, opened from its network page (`page_uuid` is that page's).
    Edit {
        ssid: String,
        uuid: String,
        from_saved: bool,
        page_uuid: Option<String>,
    },
}

#[derive(Default)]
pub struct WifiModule {
    view: Mutex<View>,
    scan: Arc<Scan>,
    /// The current page's header (status card, shortcut buttons), built alongside `items`.
    header: Mutex<Vec<ModuleItem>>,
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
/// `"<uuid>:<setting>"`: a new value for one setting of a saved profile.
const CTX_SET: &str = "wifi-set:";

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

/// NetworkManager reports `"0 Mbit/s"` when the access point advertises no rate.
fn has_rate(rate: &str) -> bool {
    !rate.is_empty() && !rate.starts_with("0 ")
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

// ---------------------------------------------------------------- shared builders

/// `meta` key naming how the overlay draws an item (see `ui::wifi_view`).
const ROLE: &str = "wifi";
/// Separators of the hero's `facts` and of `keys` (mirror `ui::wifi_view`).
const FACT_SEP: char = '\n';
const FACT_KV: char = '\t';
const KEY_SEP: &str = "|";

/// A page: the header drawn above the list (status card, shortcut buttons), and the list.
type Page = (Vec<ModuleItem>, Vec<ModuleItem>);

fn fact(key: &str, value: &str) -> String {
    format!("{key}{FACT_KV}{value}")
}

/// The keys acting on an item, shown while it is highlighted: `[("↵", "connect"), …]`.
fn keys(list: &[(&str, &str)]) -> String {
    list.iter()
        .map(|(k, what)| format!("{k} {what}"))
        .collect::<Vec<_>>()
        .join(KEY_SEP)
}

/// A header button run by a single key.
fn shortcut(id: &str, key: char, title: &str, sub: &str, icon: &str, on: bool) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_meta(ROLE, "chip")
        .with_meta("key", key.to_string())
        .with_meta("on", bit(on))
}

/// A clickable "back" button above the page (Esc does the same); `to` names the page it
/// returns to.
fn back_button(to: &str) -> ModuleItem {
    ModuleItem::new("__back", to).with_meta(ROLE, "back")
}

/// A status card in the header (not selectable).
fn status_card(icon: &str, eyebrow: &str, title: &str, sub: &str) -> ModuleItem {
    ModuleItem::new("__status", title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_meta(ROLE, "hero")
        .with_meta("eyebrow", eyebrow)
}

// ---------------------------------------------------------------- main page

fn network_row(net: &WifiNetwork, profile: Option<&SavedNetwork>) -> ModuleItem {
    let section = if net.saved {
        "Known networks"
    } else {
        "Other networks"
    };

    let mut sub = vec![signal_label(net.signal).to_string()];
    if !net.band().is_empty() {
        sub.push(net.band().to_string());
    }
    sub.push(if net.is_secured() {
        friendly_security(&net.security)
    } else {
        "Open".to_string()
    });
    if net.saved && profile.is_some_and(|p| !p.autoconnect) {
        sub.push("manual".to_string());
    }

    let enter = if net.saved || !net.is_secured() {
        "connect"
    } else {
        "password"
    };
    let hints = if net.saved {
        keys(&[("↵", enter), ("l", "details"), ("d", "forget")])
    } else {
        keys(&[("↵", enter), ("l", "details")])
    };
    let item = ModuleItem::new(format!("ssid:{}", net.ssid), net.ssid.clone())
        .with_subtitle(sub.join(" · "))
        .with_icon(net.signal_icon())
        .with_section(section)
        .with_search(format!("{} {} {}", net.ssid, net.security, net.band()))
        .with_meta(ROLE, "row")
        .with_meta("signal", net.signal.to_string())
        .with_meta("keys", hints)
        .with_meta("ssid", net.ssid.clone())
        .with_meta("active", bit(net.active))
        .with_meta("saved", bit(net.saved))
        .with_meta("secured", bit(net.is_secured()));
    match profile {
        Some(p) => item.with_meta("uuid", p.uuid.clone()),
        None => item,
    }
}

/// The network in use: a status card that is also the first list item (Enter opens it).
fn connected_hero(
    net: &WifiNetwork,
    profile: Option<&SavedNetwork>,
    ip: Option<&str>,
) -> ModuleItem {
    let mut facts = vec![fact("Signal", &format!("{}%", net.signal))];
    if !net.band().is_empty() {
        facts.push(fact(
            "Band",
            &format!("{} · ch {}", net.band(), net.channel),
        ));
    }
    if has_rate(&net.rate) {
        facts.push(fact("Speed", &net.rate));
    }
    if let Some(ip) = ip {
        facts.push(fact("IP address", ip));
    }
    network_row(net, profile)
        .with_subtitle(format!(
            "{} signal · {}",
            signal_label(net.signal),
            security_text(net)
        ))
        .with_meta(ROLE, "hero")
        .with_meta("on", "1")
        .with_meta("eyebrow", "Current network")
        .with_meta("facts", facts.join(&FACT_SEP.to_string()))
        .with_meta("keys", keys(&[("↵", "details"), ("d", "disconnect")]))
        .with_badge("Connected", BadgeStyle::Active)
}

fn idle_card(enabled: bool, scanning: bool, nearby: usize) -> ModuleItem {
    if !enabled {
        return status_card("󰤭", "Wi-Fi", "Wi-Fi is off", "Press t to turn it on");
    }
    match (scanning, nearby) {
        (true, 0) => status_card("󰤯", "Wi-Fi", "Not connected", "Searching for networks…"),
        (false, 0) => status_card(
            "󰤮",
            "Wi-Fi",
            "Not connected",
            "No networks nearby · r searches again",
        ),
        (_, n) => status_card(
            "󰤯",
            "Wi-Fi",
            "Not connected",
            &format!(
                "{} nearby · j/k to pick one, Enter to join",
                plural(n, "network", "networks")
            ),
        ),
    }
}

fn vpn_shortcut() -> ModuleItem {
    let vpns = wifi::list_vpns();
    let up: Vec<&str> = vpns
        .iter()
        .filter(|v| v.active)
        .map(|v| v.name.as_str())
        .collect();
    let status = match (up.as_slice(), vpns.len()) {
        ([one], _) => one.to_string(),
        ([_, ..], _) => format!("{} connected", up.len()),
        ([], 0) => "None set up".to_string(),
        ([], _) => "Off".to_string(),
    };
    shortcut(
        "__vpn_menu",
        'v',
        "VPN",
        &status,
        if up.is_empty() { "󰦞" } else { "󰦝" },
        !up.is_empty(),
    )
}

fn saved_shortcut(saved: &[SavedNetwork]) -> ModuleItem {
    let sub = if saved.is_empty() {
        "None yet".to_string()
    } else {
        plural(saved.len(), "network", "networks")
    };
    shortcut("__saved", 's', "Saved", &sub, ICON_SAVED, false)
}

impl WifiModule {
    fn main_page(&self) -> Page {
        let enabled = wifi::radio_enabled();
        let saved = wifi::saved_networks();
        let networks = if enabled {
            wifi::list_networks(&saved)
        } else {
            Vec::new()
        };
        let current = networks.iter().find(|n| n.active);
        let scanning = enabled && self.scan.running();

        let mut header = Vec::new();
        let mut items = Vec::new();
        match current {
            Some(net) => {
                let ip = wifi::link_info().and_then(|l| l.ip4);
                items.push(connected_hero(
                    net,
                    wifi::profile_for(&saved, &net.ssid),
                    ip.as_deref(),
                ));
            }
            None => header.push(idle_card(enabled, scanning, networks.len())),
        }

        // VPNs work over any uplink (ethernet too), and saved networks can be managed with the
        // radio off, so every button stays.
        header.push(shortcut(
            "__toggle_radio",
            't',
            "Wi-Fi",
            if enabled { "On" } else { "Off" },
            if enabled { "󰤨" } else { "󰤭" },
            enabled,
        ));
        header.push(shortcut(
            "__rescan",
            'r',
            "Search",
            if scanning {
                "Searching…"
            } else {
                "Scan again"
            },
            "󰑓",
            false,
        ));
        header.push(vpn_shortcut());
        header.push(saved_shortcut(&saved));

        let note = scanning.then(|| "searching…".to_string());
        for net in networks.iter().filter(|n| !n.active) {
            let row = network_row(net, wifi::profile_for(&saved, &net.ssid));
            items.push(match &note {
                Some(n) => row.with_meta("section_note", n.clone()),
                None => row,
            });
        }
        (header, items)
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
            (ItemAction::Select, "__rescan") => return self.rescan(),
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

/// A copyable `key  value` line (`title` = the value, `subtitle` = what it is).
fn detail(section: &str, key: &str, value: &str, icon: &str) -> ModuleItem {
    ModuleItem::new(format!("detail:{key}"), value)
        .with_subtitle(key)
        .with_icon(icon)
        .with_section(section)
        .with_search(format!("{key} {value}"))
        .with_meta(ROLE, "detail")
        .with_meta("keys", keys(&[("↵", "copy")]))
        .with_meta("copy", value)
}

fn network_page(ssid: &str, uuid: Option<&str>, back_to: &str) -> Page {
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

    let mut header = vec![back_button(back_to)];
    let mut items = Vec::new();

    // Status card: signal and link, or why the network can't be used right now.
    let mut facts = Vec::new();
    let card = match &net {
        Some(n) => {
            facts.push(fact("Signal", &format!("{}%", n.signal)));
            if !n.band().is_empty() {
                facts.push(fact("Band", &format!("{} · ch {}", n.band(), n.channel)));
            }
            if has_rate(&n.rate) {
                facts.push(fact("Speed", &n.rate));
            }
            status_card(
                n.signal_icon(),
                if active { "Connected" } else { "In range" },
                ssid,
                &format!("{} signal · {}", signal_label(n.signal), security_text(n)),
            )
            .with_meta("signal", n.signal.to_string())
        }
        None => status_card(
            "󰤮",
            "Not in range",
            ssid,
            &profile
                .map(|p| last_used_label(p.last_used, now_unix()))
                .unwrap_or_else(|| "This network is no longer nearby".to_string()),
        ),
    };
    if let Some(p) = profile {
        facts.push(fact("Auto-join", if p.autoconnect { "On" } else { "Off" }));
    }
    let card = card
        .with_meta("on", bit(active))
        .with_meta("facts", facts.join(&FACT_SEP.to_string()));
    header.push(if active {
        card.with_badge("Connected", BadgeStyle::Active)
    } else {
        card
    });

    // Shortcut buttons for everything you can do with the network.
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
        header.push(meta(shortcut(
            "__disconnect",
            'c',
            "Disconnect",
            "Leave network",
            "󰖪",
            false,
        )));
    } else if net.is_some() {
        header.push(meta(shortcut(
            "__connect",
            'c',
            "Connect",
            if profile.is_some() || !secured {
                "Join now"
            } else {
                "Asks for the password"
            },
            "󰖩",
            false,
        )));
    }
    if let Some(p) = profile {
        header.push(meta(shortcut(
            "__autoconnect",
            'a',
            "Auto-join",
            if p.autoconnect { "On" } else { "Off" },
            "󰁪",
            p.autoconnect,
        )));
        header.push(meta(shortcut(
            "__edit",
            'e',
            "Settings",
            "IP, DNS, name…",
            "󰏫",
            false,
        )));
        if secured {
            header.push(meta(shortcut(
                "__password",
                'p',
                "Password",
                "Copy",
                "󰌆",
                false,
            )));
        }
        header.push(
            meta(shortcut(
                "__forget",
                'd',
                "Forget",
                "Remove password",
                "󰆴",
                false,
            ))
            .with_meta("tone", "danger"),
        );
    }

    // The list: addresses (only while connected), then what the access point offers.
    const CONN: &str = "Connection";
    const AP: &str = "Network";
    if active {
        if let Some(link) = wifi::link_info() {
            if let Some(ip) = &link.ip4 {
                items.push(detail(CONN, "IP address", ip, "󰩟"));
            }
            if let Some(gw) = &link.gateway {
                items.push(detail(CONN, "Router", gw, "󰑩"));
            }
            if !link.dns.is_empty() {
                items.push(detail(CONN, "DNS servers", &link.dns.join(", "), "󰇖"));
            }
            if let Some(ip6) = &link.ip6 {
                items.push(detail(CONN, "IPv6 address", ip6, "󰩟"));
            }
            if let Some(mac) = &link.mac {
                items.push(detail(CONN, &format!("MAC ({})", link.device), mac, "󰌘"));
            }
        }
    }
    if let Some(n) = &net {
        items.push(detail(AP, "Security", &security_text(n), ICON_LOCK));
        if !n.bssid.is_empty() {
            items.push(detail(AP, "Access point", &n.bssid, ICON_INFO));
        }
    }
    if let Some(p) = profile.filter(|p| p.name != ssid) {
        items.push(detail(AP, "Saved as", &p.name, ICON_SAVED));
    }
    (header, items)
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
            return if matches!(action, ItemAction::Select | ItemAction::Copy) {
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
            (ItemAction::Select, "__edit", Some(u)) => {
                let View::Network {
                    uuid: page_uuid,
                    from_saved,
                    ..
                } = self.current()
                else {
                    return ModuleOutcome::Stay(None);
                };
                self.enter(View::Edit {
                    ssid: ssid.clone(),
                    uuid: u.to_string(),
                    from_saved,
                    page_uuid,
                })
            }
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

// ---------------------------------------------------------------- settings page

/// Choices of a multiple-choice setting: (NetworkManager value, label).
const METERED: &[(&str, &str)] = &[
    ("unknown", "Automatic"),
    ("yes", "Metered"),
    ("no", "Not metered"),
];
const IPV4_METHODS: &[(&str, &str)] = &[("auto", "Automatic (DHCP)"), ("manual", "Manual")];
const IPV6_METHODS: &[(&str, &str)] = &[("auto", "Automatic"), ("disabled", "Off")];
const MAC_MODES: &[(&str, &str)] = &[
    ("", "Default"),
    ("permanent", "Device address"),
    ("stable", "Random per network"),
    ("random", "Random every time"),
];

/// One setting on the settings page; its value and kind travel in `meta`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Setting {
    Name,
    AutoJoin,
    Priority,
    Metered,
    Hidden,
    Password,
    Ipv4Method,
    Ipv4Address,
    Ipv4Gateway,
    Dns,
    Ipv6Method,
    Mac,
}

impl Setting {
    const ALL: [Setting; 12] = [
        Setting::Name,
        Setting::AutoJoin,
        Setting::Priority,
        Setting::Metered,
        Setting::Hidden,
        Setting::Password,
        Setting::Ipv4Method,
        Setting::Ipv4Address,
        Setting::Ipv4Gateway,
        Setting::Dns,
        Setting::Ipv6Method,
        Setting::Mac,
    ];

    fn id(self) -> &'static str {
        match self {
            Setting::Name => "name",
            Setting::AutoJoin => "autojoin",
            Setting::Priority => "priority",
            Setting::Metered => "metered",
            Setting::Hidden => "hidden",
            Setting::Password => "password",
            Setting::Ipv4Method => "ipv4-method",
            Setting::Ipv4Address => "ipv4-address",
            Setting::Ipv4Gateway => "ipv4-gateway",
            Setting::Dns => "dns",
            Setting::Ipv6Method => "ipv6-method",
            Setting::Mac => "mac",
        }
    }

    fn from_id(id: &str) -> Option<Setting> {
        Setting::ALL.into_iter().find(|s| s.id() == id)
    }

    fn label(self) -> &'static str {
        match self {
            Setting::Name => "Name",
            Setting::AutoJoin => "Auto-join",
            Setting::Priority => "Priority",
            Setting::Metered => "Metered",
            Setting::Hidden => "Hidden network",
            Setting::Password => "Password",
            Setting::Ipv4Method => "IP address",
            Setting::Ipv4Address => "Address",
            Setting::Ipv4Gateway => "Router",
            Setting::Dns => "DNS servers",
            Setting::Ipv6Method => "IPv6",
            Setting::Mac => "MAC address",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Setting::Name => "󰑕",
            Setting::AutoJoin => "󰁪",
            Setting::Priority => "󰒿",
            Setting::Metered => "󰾆",
            Setting::Hidden => "󰈉",
            Setting::Password => "󰌆",
            Setting::Ipv4Method | Setting::Ipv4Address | Setting::Ipv6Method => "󰩟",
            Setting::Ipv4Gateway => "󰑩",
            Setting::Dns => "󰇖",
            Setting::Mac => "󰌘",
        }
    }

    fn section(self) -> &'static str {
        match self {
            Setting::Name | Setting::AutoJoin | Setting::Priority | Setting::Metered => "General",
            Setting::Hidden | Setting::Password => "Security",
            Setting::Ipv4Method | Setting::Ipv4Address | Setting::Ipv4Gateway | Setting::Dns => {
                "IPv4"
            }
            Setting::Ipv6Method | Setting::Mac => "IPv6 & privacy",
        }
    }

    fn choices(self) -> Option<&'static [(&'static str, &'static str)]> {
        match self {
            Setting::Metered => Some(METERED),
            Setting::Ipv4Method => Some(IPV4_METHODS),
            Setting::Ipv6Method => Some(IPV6_METHODS),
            Setting::Mac => Some(MAC_MODES),
            _ => None,
        }
    }

    fn is_switch(self) -> bool {
        matches!(self, Setting::AutoJoin | Setting::Hidden)
    }

    /// The stored value (NetworkManager's form) of this setting in `s`.
    fn raw(self, s: &wifi::ProfileSettings) -> String {
        let yes_no = |b: bool| if b { "yes" } else { "no" }.to_string();
        match self {
            Setting::Name => s.name.clone(),
            Setting::AutoJoin => yes_no(s.autoconnect),
            Setting::Priority => s.priority.to_string(),
            Setting::Metered => s.metered.clone(),
            Setting::Hidden => yes_no(s.hidden),
            Setting::Password => String::new(),
            Setting::Ipv4Method => s.ipv4_method.clone(),
            Setting::Ipv4Address => s.ipv4_addresses.clone(),
            Setting::Ipv4Gateway => s.ipv4_gateway.clone(),
            Setting::Dns => s.ipv4_dns.clone(),
            Setting::Ipv6Method => s.ipv6_method.clone(),
            Setting::Mac => s.mac.clone(),
        }
    }

    /// How the value reads on the page.
    fn shown(self, s: &wifi::ProfileSettings) -> String {
        let raw = self.raw(s);
        if let Some(choices) = self.choices() {
            return choices
                .iter()
                .find(|(v, _)| *v == raw)
                .map(|(_, label)| label.to_string())
                .unwrap_or(raw);
        }
        match self {
            Setting::AutoJoin | Setting::Hidden => {
                if raw == "yes" { "On" } else { "Off" }.to_string()
            }
            Setting::Password => "••••••••".to_string(),
            Setting::Dns if raw.is_empty() => "Automatic".to_string(),
            Setting::Ipv4Gateway if raw.is_empty() => "None".to_string(),
            _ => raw,
        }
    }

    /// The prompt for a typed value.
    fn prompt(self) -> &'static str {
        match self {
            Setting::Name => "Name for this network:",
            Setting::Priority => "Priority (higher joins first when several are in range):",
            Setting::Password => "New password:",
            Setting::Ipv4Address => "IP address with prefix, e.g. 192.168.1.50/24:",
            Setting::Ipv4Gateway => "Router address (empty = none):",
            Setting::Dns => "DNS servers, comma separated (empty = automatic):",
            _ => "",
        }
    }

    /// The `nmcli` changes that store `value` (a choice's value, or typed text).
    fn changes(self, value: &str) -> Result<Vec<(&'static str, String)>, String> {
        let v = value.trim().to_string();
        Ok(match self {
            Setting::Name if v.is_empty() => return Err("A name can't be empty".to_string()),
            Setting::Name => vec![("connection.id", v)],
            Setting::AutoJoin => vec![("connection.autoconnect", v)],
            Setting::Priority => {
                let n: i32 = v
                    .parse()
                    .map_err(|_| format!("\"{v}\" is not a whole number"))?;
                vec![("connection.autoconnect-priority", n.to_string())]
            }
            Setting::Metered => vec![("connection.metered", v)],
            Setting::Hidden => vec![("802-11-wireless.hidden", v)],
            // Not trimmed: spaces can be part of a password.
            Setting::Password if value.chars().count() < 8 => {
                return Err("A Wi-Fi password has at least 8 characters".to_string())
            }
            Setting::Password => vec![("802-11-wireless-security.psk", value.to_string())],
            // Back to DHCP: fixed addresses would otherwise stay as extra addresses.
            Setting::Ipv4Method if v == "auto" => vec![
                ("ipv4.method", v),
                ("ipv4.addresses", String::new()),
                ("ipv4.gateway", String::new()),
            ],
            Setting::Ipv4Method => vec![("ipv4.method", v)],
            Setting::Ipv4Address if v.is_empty() => {
                return Err("Manual IP needs an address".to_string())
            }
            Setting::Ipv4Address => vec![
                ("ipv4.method", "manual".to_string()),
                ("ipv4.addresses", with_prefix(&v)),
            ],
            Setting::Ipv4Gateway => vec![("ipv4.gateway", v)],
            // Own servers replace the network's; none brings those back.
            Setting::Dns => {
                let list = v
                    .split([',', ' '])
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(",");
                let ignore = if list.is_empty() { "no" } else { "yes" };
                vec![
                    ("ipv4.dns", list),
                    ("ipv4.ignore-auto-dns", ignore.to_string()),
                ]
            }
            Setting::Ipv6Method => vec![("ipv6.method", v)],
            Setting::Mac => vec![("802-11-wireless.cloned-mac-address", v)],
        })
    }
}

/// `192.168.1.50` → `192.168.1.50/24` (each address of a comma-separated list).
fn with_prefix(addresses: &str) -> String {
    addresses
        .split(',')
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(|a| {
            if a.contains('/') {
                a.to_string()
            } else {
                format!("{a}/24")
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The choice after (or before) `current`, wrapping around.
fn cycle(choices: &[(&str, &str)], current: &str, forward: bool) -> String {
    let n = choices.len();
    let next = match choices.iter().position(|(v, _)| *v == current) {
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None => 0,
    };
    choices[next].0.to_string()
}

fn settings_page(ssid: &str, uuid: &str) -> Page {
    let mut header = vec![back_button(ssid)];
    let settings = match wifi::profile_settings(uuid) {
        Ok(s) => s,
        Err(e) => {
            header.push(status_card(
                "󰀦",
                "Settings",
                "Couldn't read the settings",
                &e,
            ));
            return (header, Vec::new());
        }
    };
    header.push(
        status_card(
            "󰒓",
            "Network settings",
            ssid,
            "Changes are saved right away and applied to the connection when it's in use",
        )
        .with_meta("on", "0"),
    );

    let manual = settings.ipv4_method == "manual";
    let items = Setting::ALL
        .into_iter()
        .filter(|s| match s {
            Setting::Password => settings.has_password(),
            Setting::Ipv4Address | Setting::Ipv4Gateway => manual,
            _ => true,
        })
        .map(|s| {
            let keys_for = if s.is_switch() {
                keys(&[("↵", "on/off")])
            } else if s.choices().is_some() {
                keys(&[("↵", "next"), ("h/l", "change")])
            } else {
                keys(&[("↵", "edit")])
            };
            ModuleItem::new(format!("set:{}", s.id()), s.shown(&settings))
                .with_subtitle(s.label())
                .with_icon(s.icon())
                .with_section(s.section())
                .with_search(format!("{} {}", s.label(), s.shown(&settings)))
                .with_meta(ROLE, "detail")
                .with_meta("keys", keys_for)
                .with_meta("setting", s.id())
                .with_meta("raw", s.raw(&settings))
                .with_meta("uuid", uuid)
        })
        .collect();
    (header, items)
}

/// What a saved change says, including whether the live connection has it yet.
fn saved_message(label: &str, applied: wifi::Applied) -> String {
    match applied {
        wifi::Applied::Saved | wifi::Applied::Live => format!("{label} saved"),
        wifi::Applied::NeedsReconnect => format!("{label} saved · reconnect to use it"),
    }
}

fn apply_setting(uuid: &str, setting: Setting, value: &str) -> ModuleOutcome {
    let changes = match setting.changes(value) {
        Ok(c) => c,
        Err(e) => return ModuleOutcome::Error(e),
    };
    let pairs: Vec<(&str, &str)> = changes.iter().map(|(k, v)| (*k, v.as_str())).collect();
    match wifi::modify_profile(uuid, &pairs) {
        Ok(applied) => ModuleOutcome::Refresh(Some(saved_message(setting.label(), applied))),
        Err(e) => ModuleOutcome::Error(e),
    }
}

impl WifiModule {
    fn activate_edit(&self, item: Option<&ModuleItem>, action: ItemAction) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        let (Some(setting), Some(uuid)) = (
            item.meta.get("setting").and_then(|s| Setting::from_id(s)),
            item.meta.get("uuid"),
        ) else {
            return ModuleOutcome::Stay(None);
        };
        let raw = item.meta.get("raw").cloned().unwrap_or_default();

        if setting.is_switch() {
            return match action {
                ItemAction::Select
                | ItemAction::Toggle
                | ItemAction::Increment
                | ItemAction::Decrement => {
                    apply_setting(uuid, setting, if raw == "yes" { "no" } else { "yes" })
                }
                _ => ModuleOutcome::Stay(None),
            };
        }
        if let Some(choices) = setting.choices() {
            let forward = match action {
                ItemAction::Select | ItemAction::Increment | ItemAction::Toggle => true,
                ItemAction::Decrement => false,
                _ => return ModuleOutcome::Stay(None),
            };
            let next = cycle(choices, &raw, forward);
            // Manual IP needs an address first: ask for it, and switch together.
            if setting == Setting::Ipv4Method && next == "manual" {
                return ModuleOutcome::EditText {
                    prompt: Setting::Ipv4Address.prompt().to_string(),
                    context_id: format!("{CTX_SET}{uuid}:{}", Setting::Ipv4Address.id()),
                    initial: String::new(),
                };
            }
            return apply_setting(uuid, setting, &next);
        }
        if !matches!(action, ItemAction::Select | ItemAction::Increment) {
            return ModuleOutcome::Stay(None);
        }
        let context_id = format!("{CTX_SET}{uuid}:{}", setting.id());
        if setting == Setting::Password {
            return ModuleOutcome::Prompt {
                prompt: setting.prompt().to_string(),
                secret: true,
                context_id,
            };
        }
        ModuleOutcome::EditText {
            prompt: setting.prompt().to_string(),
            context_id,
            initial: raw,
        }
    }
}

// ---------------------------------------------------------------- saved networks page

fn saved_page() -> Page {
    let saved = wifi::saved_networks();
    if saved.is_empty() {
        let card = status_card(
            ICON_SAVED,
            "Saved networks",
            "Nothing saved yet",
            "Networks you join are remembered here",
        );
        return (vec![back_button("Wi-Fi"), card], Vec::new());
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
                Some(n) => (1, "In range", format!("{} signal", signal_label(n.signal))),
                None => (2, "Not in range", last_used_label(s.last_used, now)),
            };
            let mut sub = Vec::new();
            if s.name != s.ssid {
                sub.push(format!("Joins {}", s.ssid));
            }
            sub.push(state);
            sub.push(
                if s.autoconnect {
                    "joins automatically"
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
                .with_meta(ROLE, "row")
                .with_meta("signal", net.map_or(0, |n| n.signal).to_string())
                .with_meta("away", bit(net.is_none() && !s.active))
                .with_meta(
                    "keys",
                    keys(&[("↵", "details"), ("t", "auto-join"), ("d", "forget")]),
                )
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

    let in_range = rows.iter().filter(|(rank, _)| *rank < 2).count();
    let auto = saved.iter().filter(|s| s.autoconnect).count();
    let card = status_card(
        ICON_SAVED,
        "Saved networks",
        &plural(saved.len(), "network", "networks"),
        &format!("{in_range} in range · {auto} join automatically"),
    );
    (
        vec![back_button("Wi-Fi"), card],
        rows.into_iter().map(|(_, it)| it).collect(),
    )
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
            ItemAction::Toggle => outcome(wifi::set_autoconnect(
                uuid,
                name,
                !flag(item, "autoconnect"),
            )),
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

fn vpn_page() -> Page {
    let vpns = wifi::list_vpns();
    let up: Vec<&str> = vpns
        .iter()
        .filter(|v| v.active)
        .map(|v| v.name.as_str())
        .collect();
    let connecting = vpns.iter().any(|v| v.connecting);
    let summary = plural(vpns.len(), "profile", "profiles");
    let card = match up.as_slice() {
        [] if vpns.is_empty() => status_card(
            "󰦞",
            "VPN",
            "No VPNs set up",
            "Press i to import an OpenVPN or WireGuard file",
        ),
        [] if connecting => status_card("󰦞", "VPN", "Connecting…", &summary),
        [] => status_card(
            "󰦞",
            "VPN",
            "Not connected",
            &format!("{summary} · j/k to pick one, Enter to connect"),
        ),
        [one] => status_card("󰦝", "VPN", &format!("Connected to {one}"), &summary)
            .with_meta("on", "1")
            .with_badge("Connected", BadgeStyle::Active),
        many => status_card(
            "󰦝",
            "VPN",
            &format!("{} VPNs connected", many.len()),
            &many.join(", "),
        )
        .with_meta("on", "1")
        .with_badge("Connected", BadgeStyle::Active),
    };
    let header = vec![
        back_button("Wi-Fi"),
        card,
        shortcut(
            "__vpn_import",
            'i',
            "Import",
            ".ovpn or WireGuard .conf",
            "󰁅",
            false,
        ),
    ];

    let items = vpns
        .iter()
        .map(|vpn| {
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
            let live = vpn.active || vpn.connecting;
            let item = ModuleItem::new(format!("vpn:{}", vpn.uuid), vpn.name.clone())
                .with_subtitle(format!("{} · {state} · {auto}", vpn.kind_label()))
                .with_icon(if vpn.active { "󰦝" } else { "󰦞" })
                .with_section("Profiles")
                .with_search(format!("vpn {} {}", vpn.name, vpn.kind_label()))
                .with_meta(ROLE, "row")
                .with_meta("on", bit(vpn.active))
                .with_meta(
                    "keys",
                    keys(&[
                        ("↵", if live { "disconnect" } else { "connect" }),
                        ("t", "auto-connect"),
                        ("d", if live { "disconnect" } else { "remove" }),
                    ]),
                )
                .with_meta("vpn_uuid", vpn.uuid.clone())
                .with_meta("vpn_name", vpn.name.clone())
                .with_meta("active", bit(live))
                .with_meta("autoconnect", bit(vpn.autoconnect));
            if vpn.active {
                item.with_badge("Connected", BadgeStyle::Active)
            } else if vpn.connecting {
                item.with_badge("Connecting", BadgeStyle::Warning)
            } else {
                item
            }
        })
        .collect();
    (header, items)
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
            View::Edit {
                ssid,
                from_saved,
                page_uuid,
                ..
            } => View::Network {
                ssid: ssid.clone(),
                uuid: page_uuid.clone(),
                from_saved: *from_saved,
            },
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
            View::Edit {
                ssid,
                from_saved: true,
                ..
            } => Some(format!("Saved networks › {ssid} › Settings")),
            View::Edit { ssid, .. } => Some(format!("{ssid} › Settings")),
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        // The page's own keys are on its buttons and on the highlighted row.
        match self.current() {
            View::Main => vec![("j/k", "move"), ("/", "filter"), ("Esc", "back")],
            View::Network { .. } => vec![("j/k", "move"), ("y", "copy"), ("Esc", "back")],
            View::Edit { .. } => vec![("j/k", "move"), ("h/l", "change"), ("Esc", "back")],
            View::Saved | View::Vpn => {
                vec![("j/k", "move"), ("/", "filter"), ("Esc", "back")]
            }
        }
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let (header, items) = match self.current() {
            View::Main => self.main_page(),
            View::Vpn => vpn_page(),
            View::Saved => saved_page(),
            View::Network {
                ssid,
                uuid,
                from_saved,
            } => network_page(
                &ssid,
                uuid.as_deref(),
                if from_saved {
                    "Saved networks"
                } else {
                    "Wi-Fi"
                },
            ),
            View::Edit { ssid, uuid, .. } => settings_page(&ssid, &uuid),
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
        match self.current() {
            View::Main => self.activate_main(item, action),
            View::Vpn => self.activate_vpn(item, action),
            View::Saved => self.activate_saved(item, action),
            View::Network { .. } => self.activate_network(item, action),
            View::Edit { .. } => self.activate_edit(item, action),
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
        let connecting =
            || (saved || !flag(item, "secured")).then(|| format!("Connecting to {ssid}…"));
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
        // A settings value may be cleared on purpose (DNS, router); the setting decides.
        if let Some((uuid, id)) = context_id.strip_prefix(CTX_SET).and_then(split_uuid_ctx) {
            return match Setting::from_id(id) {
                Some(setting) => apply_setting(uuid, setting, input),
                None => ModuleOutcome::Stay(None),
            };
        }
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
        assert_eq!(
            last_used_label(now - 7200, now),
            "Last connected 2 hours ago"
        );
        assert_eq!(
            last_used_label(now - 86_400 - 5, now),
            "Last connected yesterday"
        );
        assert_eq!(
            last_used_label(now - 3 * 86_400, now),
            "Last connected 3 days ago"
        );
        assert_eq!(
            last_used_label(now - 21 * 86_400, now),
            "Last connected 3 weeks ago"
        );
        assert_eq!(
            last_used_label(now - 400 * 86_400, now),
            "Last connected over a year ago"
        );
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

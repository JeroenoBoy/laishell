//! Bluetooth: adapter status hero, quick-action shortcuts, sectioned device cards (Connected,
//! Paired, Nearby), plus dedicated Device Details and Adapter Settings sub-pages.
//! Drawn by `ui::bluetooth_view` with linear Vim navigation (`j/k`, relative line numbers, `l`
//! for details, `Esc` to step back).
//!
//! All potentially slow BlueZ calls (connect, pair, disconnect, forget, power toggle, controller
//! switch) run on background threads so the GTK overlay never freezes while waiting on a device.

use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::bluetooth::{self, AdapterInfo, BluetoothDevice};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// `meta` key naming how `ui::bluetooth_view` draws an item.
const ROLE: &str = "bt";
/// Separates hero `facts` lines (`"Label\tValue\nLabel\tValue"`).
const FACT_SEP: char = '\n';
const FACT_KV: char = '\t';
/// Separates entries in `meta["keys"]` (mirrors `ui::bluetooth_view::KEY_SEP`).
const KEY_SEP: &str = "|";

/// Prompt & confirm action prefixes.
const CTX_FORGET: &str = "bt-forget:";
const CTX_RENAME_DEVICE: &str = "bt-rename-dev:";
const CTX_RENAME_ADAPTER: &str = "bt-rename-adapter";

const ICON_BT_ON: &str = "󰂯";
const ICON_BT_OFF: &str = "󰂲";
const ICON_BT_CONN: &str = "󰂱";
const ICON_BT_SEARCH: &str = "󰂰";
const ICON_SCAN: &str = "󰑐";
const ICON_EYE_ON: &str = "󰈈";
const ICON_EYE_OFF: &str = "󰈉";
const ICON_SETTINGS: &str = "󰒓";
const ICON_TRUST: &str = "󰦝";
const ICON_BLOCK: &str = "󰂭";
const ICON_RENAME: &str = "󰑕";
const ICON_TRASH: &str = "󰆴";
const ICON_INFO: &str = "󰋼";
const ICON_CHIP: &str = "󰍛";
const ICON_SIGNAL: &str = "󰤨";
const ICON_BATTERY: &str = "󰁹";
const ICON_LINK: &str = "󰌷";
const ICON_PROFILE: &str = "󰓃";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum View {
    #[default]
    Main,
    Device {
        mac: String,
        fallback_name: String,
    },
    Adapter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeviceOp {
    Connecting,
    Pairing,
    Disconnecting,
    Forgetting,
}

impl DeviceOp {
    fn badge(self) -> &'static str {
        match self {
            DeviceOp::Connecting => "Connecting…",
            DeviceOp::Pairing => "Pairing…",
            DeviceOp::Disconnecting => "Disconnecting…",
            DeviceOp::Forgetting => "Forgetting…",
        }
    }

    fn status_for(self, name: &str) -> String {
        match self {
            DeviceOp::Connecting => format!("Connecting to {name}…"),
            DeviceOp::Pairing => format!("Pairing with {name}…"),
            DeviceOp::Disconnecting => format!("Disconnecting {name}…"),
            DeviceOp::Forgetting => format!("Forgetting {name}…"),
        }
    }

    fn already_for(self, name: &str) -> String {
        match self {
            DeviceOp::Connecting => format!("Already connecting to {name}…"),
            DeviceOp::Pairing => format!("Already pairing with {name}…"),
            DeviceOp::Disconnecting => format!("Already disconnecting {name}…"),
            DeviceOp::Forgetting => format!("Already forgetting {name}…"),
        }
    }
}

#[derive(Default)]
struct Jobs {
    pending_devices: Mutex<HashMap<String, DeviceOp>>,
    pending_adapter: Mutex<Option<&'static str>>,
    generation: AtomicU64,
    notices: Mutex<Vec<(String, bool)>>,
}

impl Jobs {
    fn device_op(&self, mac: &str) -> Option<DeviceOp> {
        self.pending_devices
            .lock()
            .ok()
            .and_then(|map| map.get(mac).copied())
    }

    fn adapter_op(&self) -> Option<&'static str> {
        self.pending_adapter.lock().ok().and_then(|s| *s)
    }

    fn finish_notice(&self, msg: String, is_err: bool) {
        if let Ok(mut n) = self.notices.lock() {
            n.push((msg, is_err));
        }
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

type Page = (Vec<ModuleItem>, Vec<ModuleItem>);

#[derive(Default)]
pub struct BluetoothModule {
    view: Arc<Mutex<View>>,
    jobs: Arc<Jobs>,
    /// Header items for the active page (back button, hero card, shortcut chips, empty panel).
    header: Mutex<Vec<ModuleItem>>,
}

fn bit(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        "0"
    }
}

fn flag(item: &ModuleItem, key: &str) -> bool {
    item.meta.get(key).is_some_and(|v| v == "1")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn fact(key: &str, value: &str) -> String {
    format!("{key}{FACT_KV}{value}")
}

fn join_facts(facts: &[String]) -> String {
    facts.join(&FACT_SEP.to_string())
}

/// The keys acting on an item, shown while it is highlighted: `[("↵", "connect"), …]`.
fn keys(list: &[(&str, &str)]) -> String {
    list.iter()
        .map(|(k, what)| format!("{k} {what}"))
        .collect::<Vec<_>>()
        .join(KEY_SEP)
}

fn outcome(res: Result<String, String>) -> ModuleOutcome {
    match res {
        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
        Err(e) => ModuleOutcome::Error(e),
    }
}

fn format_timeout(secs: u32) -> String {
    if secs == 0 {
        "No timeout".to_string()
    } else if secs.is_multiple_of(60) {
        let mins = secs / 60;
        format!("{} ({secs}s)", plural(mins as usize, "min", "mins"))
    } else {
        format!("{secs}s")
    }
}

fn format_address_type(raw: &str) -> String {
    match raw {
        "public" => "Public".to_string(),
        "random" => "Random".to_string(),
        "" => String::new(),
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------- shared builders

fn back_button(to: &str) -> ModuleItem {
    ModuleItem::new("__back", to).with_meta(ROLE, "back")
}

fn shortcut(id: &str, key: char, title: &str, sub: &str, icon: &str, on: bool) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_meta(ROLE, "chip")
        .with_meta("key", key.to_string())
        .with_meta("on", bit(on))
}

fn panel(icon: &str, title: &str, sub: &str, key: Option<(&str, &str)>) -> ModuleItem {
    let item = ModuleItem::new("__panel", title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_meta(ROLE, "panel");
    match key {
        Some(k) => item.with_meta("keys", keys(&[k])),
        None => item,
    }
}

fn detail_row(
    section: &str,
    id_suffix: &str,
    key_lbl: &str,
    value: &str,
    icon: &str,
) -> ModuleItem {
    ModuleItem::new(format!("detail:{id_suffix}"), value)
        .with_subtitle(key_lbl)
        .with_icon(icon)
        .with_section(section)
        .with_search(format!("{key_lbl} {value}"))
        .with_meta(ROLE, "detail")
        .with_meta("copy", value)
        .with_meta("keys", keys(&[("↵", "copy")]))
}

fn switch_row(
    id: &str,
    section: &str,
    title: &str,
    sub: &str,
    icon: &str,
    on: bool,
    danger_when_on: bool,
) -> ModuleItem {
    let mut item = ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_section(section)
        .with_search(format!("{title} {sub}"))
        .with_meta(ROLE, "control")
        .with_meta("control_kind", "switch")
        .with_meta("on", bit(on))
        .with_meta("keys", keys(&[("↵", "toggle")]));
    if danger_when_on {
        item = item.with_meta("tone", "danger");
    }
    item
}

fn value_row(
    id: &str,
    section: &str,
    title: &str,
    sub: &str,
    icon: &str,
    value: &str,
    action_label: &str,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(sub)
        .with_icon(icon)
        .with_section(section)
        .with_search(format!("{title} {sub} {value}"))
        .with_meta(ROLE, "control")
        .with_meta("control_kind", "value")
        .with_meta("value", value)
        .with_meta("keys", keys(&[("↵", action_label)]))
}

// ---------------------------------------------------------------- main page

fn adapter_hero(
    info: &AdapterInfo,
    connected: usize,
    paired: usize,
    nearby: usize,
    scanning: bool,
    adapter_op: Option<&str>,
) -> ModuleItem {
    if !info.present {
        return ModuleItem::new("__hero", "No Bluetooth adapter")
            .with_subtitle("Check that your adapter is connected and bluetoothd is running")
            .with_icon(ICON_BT_OFF)
            .with_meta(ROLE, "hero")
            .with_meta("eyebrow", "Bluetooth")
            .with_meta("on", "0")
            .with_badge("Unavailable", BadgeStyle::Warning);
    }

    if !info.powered {
        let mut hero = ModuleItem::new("__hero", "Bluetooth is off")
            .with_subtitle(format!(
                "{} · Press t to turn the radio on",
                info.display_name()
            ))
            .with_icon(ICON_BT_OFF)
            .with_meta(ROLE, "hero")
            .with_meta("eyebrow", adapter_op.unwrap_or("Bluetooth"))
            .with_meta("on", "0")
            .with_meta("scanning", bit(adapter_op.is_some()));
        hero = match adapter_op {
            Some(op) => hero.with_badge(op, BadgeStyle::Accent),
            None => hero.with_badge("Off", BadgeStyle::Normal),
        };
        return hero;
    }

    let eyebrow = if let Some(op) = adapter_op {
        op
    } else if scanning {
        "Bluetooth · Searching"
    } else if info.discoverable {
        "Bluetooth · Discoverable"
    } else if connected > 0 {
        "Bluetooth · Active"
    } else {
        "Bluetooth · Ready"
    };

    let sub = if connected > 0 {
        let mut parts = vec![format!(
            "{} connected",
            plural(connected, "device", "devices")
        )];
        if paired > connected {
            parts.push(format!("{} more paired", paired - connected));
        }
        parts.push(if info.discoverable {
            "visible to nearby devices".to_string()
        } else {
            "hidden from others".to_string()
        });
        parts.join(" · ")
    } else if scanning {
        "Looking for nearby devices… put yours in pairing mode".to_string()
    } else if paired > 0 {
        format!(
            "{} ready · j/k to choose, Enter to connect, l for details",
            plural(paired, "paired device", "paired devices")
        )
    } else {
        "No devices paired yet · press r to search nearby".to_string()
    };

    let facts = vec![
        fact(
            "Connected",
            &if connected == 0 {
                "None".to_string()
            } else {
                plural(connected, "device", "devices")
            },
        ),
        fact("Paired", &plural(paired, "device", "devices")),
        fact(
            "Visibility",
            if info.discoverable {
                "Discoverable"
            } else {
                "Hidden"
            },
        ),
        fact(
            "Discovery",
            &if scanning {
                if nearby > 0 {
                    format!("Searching ({nearby})")
                } else {
                    "Searching…".to_string()
                }
            } else if nearby > 0 {
                format!("{nearby} nearby")
            } else {
                "Idle".to_string()
            },
        ),
    ];

    let (badge_text, badge_style) = if let Some(op) = adapter_op {
        (op.to_string(), BadgeStyle::Accent)
    } else if scanning {
        ("Scanning…".to_string(), BadgeStyle::Accent)
    } else if info.discoverable {
        ("Discoverable".to_string(), BadgeStyle::Accent)
    } else if connected > 0 {
        (format!("{connected} connected"), BadgeStyle::Active)
    } else {
        ("On".to_string(), BadgeStyle::Normal)
    };

    ModuleItem::new("__hero", info.display_name())
        .with_subtitle(sub)
        .with_icon(if connected > 0 {
            ICON_BT_CONN
        } else {
            ICON_BT_ON
        })
        .with_meta(ROLE, "hero")
        .with_meta("eyebrow", eyebrow)
        .with_meta("on", "1")
        .with_meta("connected", bit(connected > 0))
        .with_meta("scanning", bit(scanning || adapter_op.is_some()))
        .with_meta("facts", join_facts(&facts))
        .with_badge(badge_text, badge_style)
}

fn device_row(dev: &BluetoothDevice, scanning: bool, pending: Option<DeviceOp>) -> ModuleItem {
    let name = dev.display_name();
    let section = if dev.connected {
        "Connected"
    } else if dev.paired {
        "Paired devices"
    } else {
        "Nearby devices"
    };

    let mut sub = vec![dev.kind_label().to_string()];
    if let Some(profiles) = dev.profile_summary() {
        sub.push(profiles);
    }
    if dev.connected {
        if dev.trusted {
            sub.push("Auto-connect".to_string());
        }
    } else if dev.paired {
        if dev.blocked {
            sub.push("Blocked".to_string());
        } else if dev.trusted {
            sub.push("Auto-connect".to_string());
        } else {
            sub.push("Paired".to_string());
        }
    } else {
        if let Some(sig) = dev.rssi_label() {
            sub.push(sig.to_string());
        }
        sub.push(dev.mac.clone());
    }

    let hints = if pending.is_some() {
        keys(&[("l", "details")])
    } else if dev.connected {
        keys(&[("↵", "disconnect"), ("l", "details")])
    } else if dev.paired {
        keys(&[("↵", "connect"), ("l", "details"), ("d", "forget")])
    } else {
        keys(&[("↵", "pair"), ("l", "details")])
    };

    let search = format!(
        "{} {} {} {} {} {} {}",
        name,
        dev.name,
        dev.kind_label(),
        dev.mac,
        dev.profile_summary().unwrap_or_default(),
        if dev.connected {
            "connected"
        } else if dev.paired {
            "paired"
        } else {
            "nearby"
        },
        if dev.trusted { "trusted auto" } else { "" }
    );

    let mut item = ModuleItem::new(format!("bt:{}", dev.mac), name)
        .with_subtitle(sub.join(" · "))
        .with_icon(dev.icon())
        .with_section(section)
        .with_search(search)
        .with_meta(ROLE, "device")
        .with_meta("keys", hints)
        .with_meta("mac", dev.mac.clone())
        .with_meta("connected", bit(dev.connected))
        .with_meta("paired", bit(dev.paired))
        .with_meta("trusted", bit(dev.trusted))
        .with_meta("blocked", bit(dev.blocked))
        .with_meta("named", bit(dev.has_name()));

    if let Some(op) = pending {
        item = item.with_meta("pending", op.badge());
    }
    if let Some(bat) = dev.battery {
        item = item.with_meta("battery", bat.to_string());
    }
    if let Some(bars) = dev.rssi_bars() {
        item = item.with_meta("rssi_bars", bars.to_string());
    }
    if !dev.connected && !dev.paired && scanning {
        item = item
            .with_meta("section_note", "searching…")
            .with_meta("section_scanning", "1");
    }
    if pending.is_none() {
        if dev.blocked {
            item = item.with_badge("Blocked", BadgeStyle::Danger);
        } else if dev.connected && dev.battery.is_none() {
            item = item.with_badge("Connected", BadgeStyle::Active);
        }
    }
    item
}

fn main_page(jobs: &Jobs) -> Page {
    let info = bluetooth::adapter_info();
    let scanning = info.powered && bluetooth::is_scanning();
    let adapter_op = jobs.adapter_op();
    let devices = if info.powered {
        bluetooth::list_devices()
    } else {
        Vec::new()
    };
    let connected = devices.iter().filter(|d| d.connected).count();
    let paired = devices.iter().filter(|d| d.paired).count();
    let nearby = devices.iter().filter(|d| !d.paired && !d.connected).count();

    let mut header = vec![adapter_hero(
        &info, connected, paired, nearby, scanning, adapter_op,
    )];

    if info.present {
        let power_busy = adapter_op.is_some_and(|op| op.starts_with("Turning"));
        header.push(
            shortcut(
                "__toggle_power",
                't',
                "Bluetooth",
                adapter_op
                    .filter(|_| power_busy)
                    .unwrap_or(if info.powered { "On" } else { "Off" }),
                if info.powered {
                    ICON_BT_ON
                } else {
                    ICON_BT_OFF
                },
                info.powered || power_busy,
            )
            .with_meta("scanning", bit(power_busy)),
        );
        if info.powered {
            header.push(
                shortcut(
                    "__scan",
                    'r',
                    if scanning { "Searching" } else { "Search" },
                    if scanning { "Stop scan" } else { "Scan nearby" },
                    ICON_SCAN,
                    scanning,
                )
                .with_meta("scanning", bit(scanning)),
            );
            header.push(shortcut(
                "__toggle_discoverable",
                'v',
                "Visibility",
                if info.discoverable {
                    "Discoverable"
                } else {
                    "Hidden"
                },
                if info.discoverable {
                    ICON_EYE_ON
                } else {
                    ICON_EYE_OFF
                },
                info.discoverable,
            ));
        }
        header.push(shortcut(
            "__adapter",
            'a',
            "Adapter",
            info.display_name(),
            ICON_SETTINGS,
            false,
        ));
    }

    if !info.present {
        header.push(panel(
            ICON_BT_OFF,
            "No Bluetooth adapter found",
            "Make sure a Bluetooth controller is attached and the bluetoothd service is running",
            None,
        ));
    } else if !info.powered {
        header.push(panel(
            ICON_BT_OFF,
            "Bluetooth is turned off",
            "Your paired devices remain saved and will reconnect when you turn Bluetooth back on",
            Some(("t", "turn on")),
        ));
    } else if devices.is_empty() {
        header.push(if scanning {
            panel(
                ICON_BT_SEARCH,
                "Looking for nearby devices…",
                "Put your device in pairing mode — it will appear here automatically",
                Some(("r", "stop")),
            )
        } else {
            panel(
                ICON_BT_ON,
                "No devices yet",
                "Put your device in pairing mode, then start a search",
                Some(("r", "search")),
            )
        });
    }

    let items = devices
        .iter()
        .map(|d| device_row(d, scanning, jobs.device_op(&d.mac)))
        .collect::<Vec<_>>();
    (header, items)
}

// ---------------------------------------------------------------- device detail page

fn device_page(mac: &str, fallback_name: &str, jobs: &Jobs) -> Page {
    let mut header = vec![back_button("Bluetooth")];
    let Some(dev) = bluetooth::device_info(mac) else {
        header.push(panel(
            ICON_BT_OFF,
            fallback_name,
            "This device is no longer cached by BlueZ",
            None,
        ));
        return (header, Vec::new());
    };

    let pending = jobs.device_op(mac);
    let name = dev.display_name();
    let state_eyebrow = if let Some(op) = pending {
        format!("{} · {}", op.badge(), dev.kind_label())
    } else if dev.blocked {
        format!("Blocked · {}", dev.kind_label())
    } else if dev.connected {
        format!("Connected · {}", dev.kind_label())
    } else if dev.paired {
        format!("Paired · {}", dev.kind_label())
    } else {
        format!("Nearby · {}", dev.kind_label())
    };

    let mut sub_parts = vec![dev.mac.clone()];
    let addr_kind = format_address_type(&dev.address_type);
    if !addr_kind.is_empty() {
        sub_parts.push(format!("{addr_kind} address"));
    }
    if dev.has_custom_alias() {
        sub_parts.push(format!("Hardware: {}", dev.name));
    }

    let mut facts = vec![
        fact(
            "Status",
            if let Some(op) = pending {
                op.badge()
            } else if dev.connected {
                "Connected"
            } else if dev.paired {
                "Disconnected"
            } else {
                "Not paired"
            },
        ),
        fact(
            "Auto-connect",
            if dev.blocked {
                "Blocked"
            } else if dev.trusted {
                "Trusted"
            } else {
                "Manual"
            },
        ),
    ];
    if let Some(bat) = dev.battery {
        facts.push(fact("Battery", &format!("{bat}%")));
    } else if let Some(rssi) = dev.rssi {
        facts.push(fact("Signal", &format!("{rssi} dBm")));
    } else {
        facts.push(fact("Bonded", if dev.bonded { "Yes" } else { "No" }));
    }
    facts.push(fact(
        "Profiles",
        &dev.profile_summary()
            .unwrap_or_else(|| "None reported".to_string()),
    ));

    let (badge_text, badge_style) = if let Some(op) = pending {
        (op.badge(), BadgeStyle::Accent)
    } else if dev.blocked {
        ("Blocked", BadgeStyle::Danger)
    } else if dev.connected {
        ("Connected", BadgeStyle::Active)
    } else if dev.paired {
        ("Paired", BadgeStyle::Accent)
    } else {
        ("Nearby", BadgeStyle::Normal)
    };

    let mut hero = ModuleItem::new("__hero", name.clone())
        .with_subtitle(sub_parts.join(" · "))
        .with_icon(dev.icon())
        .with_meta(ROLE, "hero")
        .with_meta("eyebrow", state_eyebrow)
        .with_meta("on", bit(dev.paired || dev.connected || pending.is_some()))
        .with_meta("connected", bit(dev.connected))
        .with_meta("blocked", bit(dev.blocked))
        .with_meta("scanning", bit(pending.is_some()))
        .with_meta("facts", join_facts(&facts))
        .with_badge(badge_text, badge_style);
    if let Some(bat) = dev.battery {
        hero = hero.with_meta("battery", bat.to_string());
    }
    header.push(hero);

    // Quick action chips for this device
    let conn_busy = matches!(
        pending,
        Some(DeviceOp::Connecting | DeviceOp::Pairing | DeviceOp::Disconnecting)
    );
    let (conn_title, conn_sub) = if let Some(op) = pending.filter(|_| conn_busy) {
        (op.badge(), "Working…")
    } else if dev.connected {
        ("Disconnect", "Drop link")
    } else if dev.paired {
        ("Connect", "Link now")
    } else {
        ("Pair", "Pair & link")
    };
    header.push(
        shortcut(
            "__dev_connect",
            'c',
            conn_title,
            conn_sub,
            if dev.connected {
                ICON_BT_CONN
            } else {
                ICON_BT_ON
            },
            dev.connected || conn_busy,
        )
        .with_meta("scanning", bit(conn_busy))
        .with_meta("mac", dev.mac.clone())
        .with_meta("connected", bit(dev.connected))
        .with_meta("paired", bit(dev.paired))
        .with_meta("device_name", name.clone()),
    );
    header.push(
        shortcut(
            "__dev_trust",
            'u',
            "Auto-connect",
            if dev.trusted { "Trusted" } else { "Manual" },
            ICON_TRUST,
            dev.trusted,
        )
        .with_meta("mac", dev.mac.clone())
        .with_meta("trusted", bit(dev.trusted)),
    );
    header.push(
        shortcut(
            "__dev_rename",
            'n',
            "Rename",
            "Set alias",
            ICON_RENAME,
            false,
        )
        .with_meta("mac", dev.mac.clone())
        .with_meta("alias", dev.alias.clone()),
    );
    let mut block_chip = shortcut(
        "__dev_block",
        'b',
        if dev.blocked { "Unblock" } else { "Block" },
        if dev.blocked { "Blocked" } else { "Allowed" },
        ICON_BLOCK,
        false,
    )
    .with_meta("mac", dev.mac.clone())
    .with_meta("blocked", bit(dev.blocked));
    if dev.blocked {
        block_chip = block_chip.with_meta("tone", "danger");
    }
    header.push(block_chip);

    if dev.paired {
        let forgetting = pending == Some(DeviceOp::Forgetting);
        header.push(
            shortcut(
                "__dev_forget",
                'd',
                if forgetting {
                    "Forgetting…"
                } else {
                    "Forget"
                },
                if forgetting { "Working…" } else { "Unpair" },
                ICON_TRASH,
                false,
            )
            .with_meta("tone", "danger")
            .with_meta("scanning", bit(forgetting))
            .with_meta("mac", dev.mac.clone())
            .with_meta("device_name", name.clone()),
        );
    }

    // Body items: Controls, Device info, Profiles & services
    let mut items = Vec::new();

    let mut conn_ctrl = value_row(
        "__ctrl_connect",
        "Controls",
        "Connection",
        if let Some(op) = pending {
            op.badge()
        } else if dev.connected {
            "Currently linked to this computer"
        } else if dev.paired {
            "Saved device, currently disconnected"
        } else {
            "Not paired yet — Enter pairs and connects"
        },
        if dev.connected {
            ICON_BT_CONN
        } else {
            ICON_BT_ON
        },
        if dev.connected {
            "Connected"
        } else if dev.paired {
            "Disconnected"
        } else {
            "Not paired"
        },
        if dev.connected {
            "disconnect"
        } else if dev.paired {
            "connect"
        } else {
            "pair"
        },
    )
    .with_meta("mac", dev.mac.clone())
    .with_meta("connected", bit(dev.connected))
    .with_meta("paired", bit(dev.paired))
    .with_meta("device_name", name.clone());
    if let Some(op) = pending {
        conn_ctrl = conn_ctrl.with_meta("pending", op.badge());
    }
    items.push(conn_ctrl);

    items.push(
        switch_row(
            "__ctrl_trust",
            "Controls",
            "Auto-connect (Trust)",
            "Allow this device to reconnect automatically without prompting",
            ICON_TRUST,
            dev.trusted,
            false,
        )
        .with_meta("mac", dev.mac.clone())
        .with_meta("trusted", bit(dev.trusted)),
    );

    items.push(
        value_row(
            "__ctrl_rename",
            "Controls",
            "Device alias",
            "Custom label shown in Bluetooth menus (clear to reset)",
            ICON_RENAME,
            &name,
            "rename",
        )
        .with_meta("mac", dev.mac.clone())
        .with_meta("alias", dev.alias.clone()),
    );

    items.push(
        switch_row(
            "__ctrl_block",
            "Controls",
            "Block device",
            "Reject all connection requests from this device",
            ICON_BLOCK,
            dev.blocked,
            true,
        )
        .with_meta("mac", dev.mac.clone())
        .with_meta("blocked", bit(dev.blocked)),
    );

    // Device info card
    items.push(detail_row(
        "Device info",
        "mac",
        "MAC address",
        &dev.mac,
        ICON_INFO,
    ));
    if !addr_kind.is_empty() {
        items.push(detail_row(
            "Device info",
            "addr_type",
            "Address type",
            &addr_kind,
            ICON_INFO,
        ));
    }
    if !dev.name.is_empty() {
        items.push(detail_row(
            "Device info",
            "hw_name",
            "Hardware name",
            &dev.name,
            dev.icon(),
        ));
    }
    let kind_val = match &dev.class {
        Some(cls) => format!("{} ({cls})", dev.kind_label()),
        None => dev.kind_label().to_string(),
    };
    items.push(detail_row(
        "Device info",
        "kind",
        "Device type",
        &kind_val,
        dev.icon(),
    ));
    if let Some(bat) = dev.battery {
        items.push(detail_row(
            "Device info",
            "battery",
            "Battery",
            &format!("{bat}%"),
            ICON_BATTERY,
        ));
    }
    if let Some(rssi) = dev.rssi {
        let label = dev
            .rssi_label()
            .map(|l| format!("{rssi} dBm · {l}"))
            .unwrap_or_else(|| format!("{rssi} dBm"));
        items.push(detail_row(
            "Device info",
            "rssi",
            "Signal (RSSI)",
            &label,
            ICON_SIGNAL,
        ));
    }
    if dev.paired {
        items.push(detail_row(
            "Device info",
            "bonded",
            "Bonded",
            if dev.bonded { "Yes" } else { "No" },
            ICON_LINK,
        ));
    }
    if let Some(modalias) = &dev.modalias {
        items.push(detail_row(
            "Device info",
            "modalias",
            "Hardware ID",
            modalias,
            ICON_CHIP,
        ));
    }

    // Profiles & services card
    for (idx, profile) in dev.profiles.iter().enumerate() {
        items.push(detail_row(
            "Profiles & services",
            &format!("uuid_{idx}"),
            &profile.friendly_name(),
            &profile.uuid,
            ICON_PROFILE,
        ));
    }

    (header, items)
}

// ---------------------------------------------------------------- adapter settings page

fn adapter_page(jobs: &Jobs) -> Page {
    let info = bluetooth::adapter_info();
    let adapter_op = jobs.adapter_op();
    let controllers = bluetooth::list_controllers();
    let devices = if info.powered {
        bluetooth::list_devices()
    } else {
        Vec::new()
    };
    let connected = devices.iter().filter(|d| d.connected).count();
    let paired = devices.iter().filter(|d| d.paired).count();

    let mut header = vec![back_button("Bluetooth")];
    if !info.present {
        header.push(panel(
            ICON_BT_OFF,
            "No Bluetooth adapter",
            "No local controller was reported by BlueZ",
            None,
        ));
        return (header, Vec::new());
    }

    let addr_kind = format_address_type(&info.address_type);
    let sub = if addr_kind.is_empty() {
        info.address.clone()
    } else {
        format!("{} · {addr_kind} address", info.address)
    };
    let facts = vec![
        fact(
            "Power",
            adapter_op.unwrap_or(if info.powered { "On" } else { "Off" }),
        ),
        fact(
            "Visibility",
            if info.discoverable {
                "Discoverable"
            } else {
                "Hidden"
            },
        ),
        fact(
            "Pairable",
            if info.pairable { "Accepting" } else { "Closed" },
        ),
        fact("Devices", &format!("{connected} active · {paired} paired")),
    ];
    let (badge_text, badge_style) = if let Some(op) = adapter_op {
        (op, BadgeStyle::Accent)
    } else if !info.powered {
        ("Off", BadgeStyle::Normal)
    } else if info.discoverable {
        ("Discoverable", BadgeStyle::Accent)
    } else {
        ("On", BadgeStyle::Active)
    };

    header.push(
        ModuleItem::new("__hero", info.display_name())
            .with_subtitle(sub)
            .with_icon(if info.powered {
                ICON_BT_ON
            } else {
                ICON_BT_OFF
            })
            .with_meta(ROLE, "hero")
            .with_meta("eyebrow", adapter_op.unwrap_or("Bluetooth adapter"))
            .with_meta("on", bit(info.powered))
            .with_meta("connected", bit(info.powered && connected > 0))
            .with_meta("scanning", bit(adapter_op.is_some()))
            .with_meta("facts", join_facts(&facts))
            .with_badge(badge_text, badge_style),
    );

    let power_busy = adapter_op.is_some_and(|op| op.starts_with("Turning"));
    header.push(
        shortcut(
            "__adapter_power",
            't',
            "Power",
            adapter_op
                .filter(|_| power_busy)
                .unwrap_or(if info.powered { "On" } else { "Off" }),
            if info.powered {
                ICON_BT_ON
            } else {
                ICON_BT_OFF
            },
            info.powered || power_busy,
        )
        .with_meta("scanning", bit(power_busy)),
    );
    if info.powered {
        header.push(shortcut(
            "__adapter_discoverable",
            'v',
            "Visibility",
            if info.discoverable {
                "Discoverable"
            } else {
                "Hidden"
            },
            if info.discoverable {
                ICON_EYE_ON
            } else {
                ICON_EYE_OFF
            },
            info.discoverable,
        ));
        header.push(shortcut(
            "__adapter_pairable",
            'p',
            "Pairable",
            if info.pairable { "Open" } else { "Closed" },
            ICON_LINK,
            info.pairable,
        ));
    }
    header.push(
        shortcut(
            "__adapter_rename",
            'n',
            "Rename",
            "Set alias",
            ICON_RENAME,
            false,
        )
        .with_meta("alias", info.alias.clone()),
    );

    let mut items = Vec::new();
    items.push(
        switch_row(
            "__set_power",
            "Adapter settings",
            "Bluetooth radio",
            "Turn the local Bluetooth controller on or off",
            if info.powered {
                ICON_BT_ON
            } else {
                ICON_BT_OFF
            },
            info.powered,
            false,
        )
        .with_meta("powered", bit(info.powered)),
    );

    let disc_sub = match info.discoverable_timeout {
        Some(t) if t > 0 => format!(
            "Let nearby devices see this computer ({} timeout)",
            format_timeout(t)
        ),
        _ => "Let nearby devices see this computer when searching".to_string(),
    };
    items.push(
        switch_row(
            "__set_discoverable",
            "Adapter settings",
            "Discoverable",
            &disc_sub,
            if info.discoverable {
                ICON_EYE_ON
            } else {
                ICON_EYE_OFF
            },
            info.discoverable,
            false,
        )
        .with_meta("discoverable", bit(info.discoverable)),
    );

    items.push(
        switch_row(
            "__set_pairable",
            "Adapter settings",
            "Pairable",
            "Accept incoming pairing requests from other devices",
            ICON_LINK,
            info.pairable,
            false,
        )
        .with_meta("pairable", bit(info.pairable)),
    );

    items.push(
        value_row(
            "__set_alias",
            "Adapter settings",
            "Adapter name",
            "Name broadcast to nearby devices (clear to reset)",
            ICON_RENAME,
            info.display_name(),
            "rename",
        )
        .with_meta("alias", info.alias.clone()),
    );

    if controllers.len() > 1 {
        for ctrl in &controllers {
            let mut row = value_row(
                &format!("__ctrl_select:{}", ctrl.address),
                "Controllers",
                if ctrl.name.is_empty() {
                    &ctrl.address
                } else {
                    &ctrl.name
                },
                &ctrl.address,
                ICON_CHIP,
                if ctrl.default { "Active" } else { "Standby" },
                "select",
            )
            .with_meta("mac", ctrl.address.clone());
            if ctrl.default {
                row = row.with_badge("Active", BadgeStyle::Active);
            }
            items.push(row);
        }
    }

    items.push(detail_row(
        "Controller info",
        "ctrl_mac",
        "Controller MAC",
        &info.address,
        ICON_INFO,
    ));
    if !info.name.is_empty() && info.name != info.alias {
        items.push(detail_row(
            "Controller info",
            "ctrl_name",
            "Hardware name",
            &info.name,
            ICON_CHIP,
        ));
    }
    if let Some(cls) = &info.class {
        items.push(detail_row(
            "Controller info",
            "ctrl_class",
            "Device class",
            cls,
            ICON_CHIP,
        ));
    }
    if !info.roles.is_empty() {
        items.push(detail_row(
            "Controller info",
            "ctrl_roles",
            "Supported roles",
            &info.roles.join(" · "),
            ICON_SETTINGS,
        ));
    }
    if let Some(timeout) = info.discoverable_timeout {
        items.push(detail_row(
            "Controller info",
            "ctrl_timeout",
            "Discoverable timeout",
            &format_timeout(timeout),
            ICON_EYE_ON,
        ));
    }
    if let Some(modalias) = &info.modalias {
        items.push(detail_row(
            "Controller info",
            "ctrl_modalias",
            "Hardware ID",
            modalias,
            ICON_CHIP,
        ));
    }

    (header, items)
}

// ---------------------------------------------------------------- actions & async jobs

impl BluetoothModule {
    fn current_view(&self) -> View {
        self.view.lock().map(|v| v.clone()).unwrap_or(View::Main)
    }

    fn set_view(&self, next: View) -> ModuleOutcome {
        *self.view.lock().unwrap_or_else(|e| e.into_inner()) = next;
        ModuleOutcome::Refresh(None)
    }

    /// Runs a device operation in a background thread so connecting/pairing/disconnecting never
    /// freezes the GTK main loop.
    fn spawn_device_op(
        &self,
        mac: String,
        name: String,
        op: DeviceOp,
        ok_msg: String,
        work: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> ModuleOutcome {
        {
            let mut map = self
                .jobs
                .pending_devices
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(&existing) = map.get(&mac) {
                return ModuleOutcome::Stay(Some(existing.already_for(&name)));
            }
            map.insert(mac.clone(), op);
        }
        self.jobs.generation.fetch_add(1, Ordering::SeqCst);

        let jobs = Arc::clone(&self.jobs);
        let view = Arc::clone(&self.view);
        let status = op.status_for(&name);
        let mac_bg = mac;
        let name_bg = name;

        std::thread::spawn(move || {
            let res = work();
            if let Ok(mut map) = jobs.pending_devices.lock() {
                map.remove(&mac_bg);
            }
            match res {
                Ok(_) => {
                    if op == DeviceOp::Forgetting {
                        if let Ok(mut v) = view.lock() {
                            if matches!(&*v, View::Device { mac: cur, .. } if cur == &mac_bg) {
                                *v = View::Main;
                            }
                        }
                    }
                    jobs.finish_notice(ok_msg, false);
                }
                Err(e) => {
                    jobs.finish_notice(format!("{name_bg}: {e}"), true);
                }
            }
        });

        ModuleOutcome::Refresh(Some(status))
    }

    /// Runs an adapter power or controller-switch operation on a background thread.
    fn spawn_adapter_op(
        &self,
        label: &'static str,
        work: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> ModuleOutcome {
        {
            let mut slot = self
                .jobs
                .pending_adapter
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(cur) = *slot {
                return ModuleOutcome::Stay(Some(cur.to_string()));
            }
            *slot = Some(label);
        }
        self.jobs.generation.fetch_add(1, Ordering::SeqCst);

        let jobs = Arc::clone(&self.jobs);
        std::thread::spawn(move || {
            let res = work();
            if let Ok(mut slot) = jobs.pending_adapter.lock() {
                *slot = None;
            }
            match res {
                Ok(msg) => jobs.finish_notice(msg, false),
                Err(e) => jobs.finish_notice(e, true),
            }
        });

        ModuleOutcome::Refresh(Some(label.to_string()))
    }

    fn connect_toggle_async(
        &self,
        mac: &str,
        name: &str,
        connected: bool,
        paired: bool,
    ) -> ModuleOutcome {
        let mac_owned = mac.to_string();
        let name_owned = name.to_string();
        if connected {
            let m = mac_owned.clone();
            self.spawn_device_op(
                mac_owned,
                name_owned,
                DeviceOp::Disconnecting,
                format!("Disconnected {name}"),
                move || bluetooth::disconnect(&m),
            )
        } else {
            let op = if paired {
                DeviceOp::Connecting
            } else {
                DeviceOp::Pairing
            };
            let m = mac_owned.clone();
            self.spawn_device_op(
                mac_owned,
                name_owned,
                op,
                format!("Connected to {name}"),
                move || bluetooth::connect(&m, paired),
            )
        }
    }

    fn toggle_power_async(&self) -> ModuleOutcome {
        let target_on = !bluetooth::adapter_powered();
        let label = if target_on {
            "Turning Bluetooth on…"
        } else {
            "Turning Bluetooth off…"
        };
        self.spawn_adapter_op(label, move || bluetooth::set_powered(target_on))
    }

    fn forget_confirm(mac: &str, name: &str) -> ModuleOutcome {
        ModuleOutcome::Confirm {
            prompt: format!("Forget {name}? You will need to pair it again to use it."),
            action_id: format!("{CTX_FORGET}{mac}|{name}"),
        }
    }

    fn rename_device_prompt(mac: &str, current_alias: &str) -> ModuleOutcome {
        ModuleOutcome::EditText {
            prompt: "Device alias (empty to reset):".to_string(),
            context_id: format!("{CTX_RENAME_DEVICE}{mac}"),
            initial: current_alias.to_string(),
        }
    }

    fn rename_adapter_prompt(current_alias: &str) -> ModuleOutcome {
        ModuleOutcome::EditText {
            prompt: "Adapter name (empty to reset):".to_string(),
            context_id: CTX_RENAME_ADAPTER.to_string(),
            initial: current_alias.to_string(),
        }
    }

    fn activate_main(&self, item: Option<&ModuleItem>, action: ItemAction) -> ModuleOutcome {
        match action {
            ItemAction::Refresh => return outcome(bluetooth::toggle_scan()),
            ItemAction::Toggle => {
                if let Some(dev) = item.filter(|it| it.meta.contains_key("mac")) {
                    let mac = &dev.meta["mac"];
                    return self.connect_toggle_async(
                        mac,
                        &dev.title,
                        flag(dev, "connected"),
                        flag(dev, "paired"),
                    );
                }
                return self.toggle_power_async();
            }
            _ => {}
        }

        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        if action == ItemAction::Select {
            match item.id.as_str() {
                "__toggle_power" => return self.toggle_power_async(),
                "__scan" => return outcome(bluetooth::toggle_scan()),
                "__toggle_discoverable" => {
                    let info = bluetooth::adapter_info();
                    return outcome(bluetooth::set_discoverable(!info.discoverable));
                }
                "__adapter" => return self.set_view(View::Adapter),
                _ => {}
            }
        }

        let Some(mac) = item.meta.get("mac") else {
            return ModuleOutcome::Stay(None);
        };

        match action {
            ItemAction::Select => {
                if flag(item, "blocked") {
                    return ModuleOutcome::Stay(Some(format!(
                        "{} is blocked — press l for details to unblock",
                        item.title
                    )));
                }
                self.connect_toggle_async(
                    mac,
                    &item.title,
                    flag(item, "connected"),
                    flag(item, "paired"),
                )
            }
            ItemAction::Increment => self.set_view(View::Device {
                mac: mac.clone(),
                fallback_name: item.title.clone(),
            }),
            ItemAction::Delete => {
                if !flag(item, "paired") {
                    return ModuleOutcome::Stay(Some(format!("{} is not paired", item.title)));
                }
                Self::forget_confirm(mac, &item.title)
            }
            ItemAction::Copy => ModuleOutcome::CopyToClipboard {
                text: mac.clone(),
                message: format!("Copied MAC address of {}", item.title),
            },
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn activate_device(
        &self,
        mac: &str,
        fallback_name: &str,
        item: Option<&ModuleItem>,
        action: ItemAction,
    ) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        // Copyable detail / profile row
        if let Some(copy_text) = item.meta.get("copy") {
            if matches!(action, ItemAction::Select | ItemAction::Copy) {
                return ModuleOutcome::CopyToClipboard {
                    text: copy_text.clone(),
                    message: format!("Copied {}", item.subtitle),
                };
            }
            return ModuleOutcome::Stay(None);
        }

        let dev_name = item
            .meta
            .get("device_name")
            .map(String::as_str)
            .unwrap_or(fallback_name);

        let is_toggle = matches!(
            action,
            ItemAction::Select | ItemAction::Toggle | ItemAction::Increment | ItemAction::Decrement
        );

        match item.id.as_str() {
            "__dev_connect" | "__ctrl_connect"
                if matches!(action, ItemAction::Select | ItemAction::Toggle) =>
            {
                self.connect_toggle_async(
                    mac,
                    dev_name,
                    flag(item, "connected"),
                    flag(item, "paired"),
                )
            }
            "__dev_trust" | "__ctrl_trust" if is_toggle => {
                outcome(bluetooth::set_trusted(mac, !flag(item, "trusted")))
            }
            "__dev_block" | "__ctrl_block" if is_toggle => {
                outcome(bluetooth::set_blocked(mac, !flag(item, "blocked")))
            }
            "__dev_rename" | "__ctrl_rename"
                if matches!(action, ItemAction::Select | ItemAction::Increment) =>
            {
                let current = item
                    .meta
                    .get("alias")
                    .map(String::as_str)
                    .unwrap_or(fallback_name);
                Self::rename_device_prompt(mac, current)
            }
            "__dev_forget" if action == ItemAction::Select => Self::forget_confirm(mac, dev_name),
            _ if action == ItemAction::Copy => ModuleOutcome::CopyToClipboard {
                text: mac.to_string(),
                message: format!("Copied MAC address of {dev_name}"),
            },
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn activate_adapter(&self, item: Option<&ModuleItem>, action: ItemAction) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        if let Some(copy_text) = item.meta.get("copy") {
            if matches!(action, ItemAction::Select | ItemAction::Copy) {
                return ModuleOutcome::CopyToClipboard {
                    text: copy_text.clone(),
                    message: format!("Copied {}", item.subtitle),
                };
            }
            return ModuleOutcome::Stay(None);
        }

        let is_toggle = matches!(
            action,
            ItemAction::Select | ItemAction::Toggle | ItemAction::Increment | ItemAction::Decrement
        );

        if let Some(ctrl_mac) = item.id.strip_prefix("__ctrl_select:") {
            if matches!(action, ItemAction::Select) {
                let mac = ctrl_mac.to_string();
                return self.spawn_adapter_op("Switching controller…", move || {
                    bluetooth::select_controller(&mac)
                });
            }
            return ModuleOutcome::Stay(None);
        }

        match item.id.as_str() {
            "__adapter_power" | "__set_power" if is_toggle => self.toggle_power_async(),
            "__adapter_discoverable" | "__set_discoverable" if is_toggle => {
                let info = bluetooth::adapter_info();
                outcome(bluetooth::set_discoverable(!info.discoverable))
            }
            "__adapter_pairable" | "__set_pairable" if is_toggle => {
                let info = bluetooth::adapter_info();
                outcome(bluetooth::set_pairable(!info.pairable))
            }
            "__adapter_rename" | "__set_alias"
                if matches!(action, ItemAction::Select | ItemAction::Increment) =>
            {
                let current = item.meta.get("alias").map(String::as_str).unwrap_or("");
                Self::rename_adapter_prompt(current)
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

impl CommandModule for BluetoothModule {
    fn id(&self) -> &str {
        "bluetooth"
    }

    fn name(&self) -> &str {
        "Bluetooth"
    }

    fn description(&self) -> &str {
        "Pair, connect & manage Bluetooth devices and adapter settings"
    }

    fn icon(&self) -> &str {
        ICON_BT_ON
    }

    fn key(&self) -> char {
        'b'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["bt", "bluez"]
    }

    fn on_open(&self) {
        *self.view.lock().unwrap_or_else(|e| e.into_inner()) = View::Main;
    }

    fn on_hidden(&self) {
        bluetooth::stop_scan();
    }

    fn go_back(&self) -> bool {
        let mut view = self.view.lock().unwrap_or_else(|e| e.into_inner());
        if *view == View::Main {
            return false;
        }
        *view = View::Main;
        true
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.current_view() {
            View::Main => None,
            View::Adapter => Some("Adapter".to_string()),
            View::Device { mac, fallback_name } => Some(
                bluetooth::device_info(&mac)
                    .map(|d| d.display_name())
                    .unwrap_or(fallback_name),
            ),
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.current_view() {
            View::Main => vec![
                ("j/k", "move"),
                ("Enter", "connect / pair"),
                ("l", "details"),
                ("t", "on / off"),
                ("r", "search"),
                ("v", "visibility"),
                ("a", "adapter"),
                ("d", "forget"),
                ("y", "copy MAC"),
            ],
            View::Device { .. } => vec![
                ("j/k", "move"),
                ("Enter", "toggle / copy"),
                ("c", "connect"),
                ("u", "auto-connect"),
                ("n", "rename"),
                ("b", "block"),
                ("d", "forget"),
                ("Esc", "back"),
            ],
            View::Adapter => vec![
                ("j/k", "move"),
                ("Enter", "toggle / edit"),
                ("t", "power"),
                ("v", "visibility"),
                ("p", "pairable"),
                ("n", "rename"),
                ("Esc", "back"),
            ],
        }
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let (header, items) = match self.current_view() {
            View::Main => main_page(&self.jobs),
            View::Device { mac, fallback_name } => device_page(&mac, &fallback_name, &self.jobs),
            View::Adapter => adapter_page(&self.jobs),
        };
        *self.header.lock().unwrap_or_else(|e| e.into_inner()) = header;
        items
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header.lock().map(|h| h.clone()).unwrap_or_default()
    }

    fn live_generation(&self) -> Option<u64> {
        let jobs = self.jobs.generation.load(Ordering::SeqCst);
        let scan = bluetooth::scan_generation();
        Some(jobs.wrapping_mul(1 << 32).wrapping_add(scan))
    }

    fn take_notice(&self) -> Option<(String, bool)> {
        let mut n = self.jobs.notices.lock().ok()?;
        if n.is_empty() {
            None
        } else {
            Some(n.remove(0))
        }
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match self.current_view() {
            View::Main => self.activate_main(item, action),
            View::Device { mac, fallback_name } => {
                self.activate_device(&mac, &fallback_name, item, action)
            }
            View::Adapter => self.activate_adapter(item, action),
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if let Some(mac) = context_id.strip_prefix(CTX_RENAME_DEVICE) {
            return outcome(bluetooth::set_device_alias(mac, input));
        }
        if context_id == CTX_RENAME_ADAPTER {
            return outcome(bluetooth::set_adapter_alias(input));
        }
        ModuleOutcome::Stay(None)
    }

    fn confirm(&self, action_id: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let Some((mac, name)) = action_id
            .strip_prefix(CTX_FORGET)
            .and_then(|rest| rest.split_once('|'))
        else {
            return ModuleOutcome::Stay(None);
        };
        let mac_owned = mac.to_string();
        let m = mac_owned.clone();
        self.spawn_device_op(
            mac_owned,
            name.to_string(),
            DeviceOp::Forgetting,
            format!("Forgot {name}"),
            move || bluetooth::remove(&m),
        )
    }

    fn run_command(&self, args: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let mut parts = args.split_whitespace();
        let verb = parts.next().unwrap_or("").to_ascii_lowercase();
        let rest: String = parts.collect::<Vec<_>>().join(" ");
        match verb.as_str() {
            "scan" | "search" => outcome(bluetooth::scan_brief()),
            "stop" => {
                if bluetooth::stop_scan() {
                    ModuleOutcome::Refresh(Some("Stopped searching".to_string()))
                } else {
                    ModuleOutcome::Stay(Some("Not currently searching".to_string()))
                }
            }
            "adapter" | "settings" => self.set_view(View::Adapter),
            "discoverable" | "visible" => {
                let on = match rest.to_ascii_lowercase().as_str() {
                    "" => !bluetooth::adapter_info().discoverable,
                    "on" | "1" | "true" | "yes" => true,
                    "off" | "0" | "false" | "no" => false,
                    _ => return ModuleOutcome::Error(format!("Expected on/off, got `{rest}`")),
                };
                outcome(bluetooth::set_discoverable(on))
            }
            "connect" | "disconnect" if !rest.is_empty() => {
                let q = rest.to_ascii_lowercase();
                let devices = bluetooth::list_devices();
                let Some(dev) = devices.iter().find(|d| {
                    d.display_name().to_ascii_lowercase().contains(&q)
                        || d.mac.to_ascii_lowercase().contains(&q)
                }) else {
                    return ModuleOutcome::Error(format!("No Bluetooth device matching `{rest}`"));
                };
                self.connect_toggle_async(
                    &dev.mac,
                    &dev.display_name(),
                    verb == "disconnect",
                    dev.paired,
                )
            }
            _ => ModuleOutcome::Error(format!("Unknown Bluetooth command: {args}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, RuntimeState};
    use crate::system::bluetooth::BluetoothProfile;

    fn sample_device() -> BluetoothDevice {
        BluetoothDevice {
            mac: "FC:E8:06:1B:87:91".to_string(),
            name: "EDIFIER R1855DB".to_string(),
            alias: "Studio Speakers".to_string(),
            paired: true,
            bonded: true,
            connected: true,
            trusted: true,
            blocked: false,
            battery: Some(78),
            rssi: Some(-58),
            icon_kind: "audio-headset".to_string(),
            class: Some("0x00240404".to_string()),
            address_type: "public".to_string(),
            modalias: None,
            profiles: vec![BluetoothProfile {
                name: "Audio Sink".to_string(),
                uuid: "0000110b-0000-1000-8000-00805f9b34fb".to_string(),
            }],
        }
    }

    #[test]
    fn subpages_step_back_to_main() {
        let module = BluetoothModule::default();
        let cfg = Config::default();
        let mut state = RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };

        assert!(!module.go_back());

        // Enter Adapter settings via shortcut item
        let adapter_item = ModuleItem::new("__adapter", "Adapter");
        module.activate(Some(&adapter_item), ItemAction::Select, &mut ctx);
        assert_eq!(module.current_view(), View::Adapter);
        assert_eq!(module.breadcrumb_suffix().as_deref(), Some("Adapter"));
        assert!(module.go_back());
        assert_eq!(module.current_view(), View::Main);

        // Enter Device details via `l` (Increment)
        let dev_item = device_row(&sample_device(), false, None);
        module.activate(Some(&dev_item), ItemAction::Increment, &mut ctx);
        assert!(
            matches!(module.current_view(), View::Device { ref mac, .. } if mac == "FC:E8:06:1B:87:91")
        );
        assert!(module.go_back());
        assert_eq!(module.current_view(), View::Main);
    }

    #[test]
    fn device_row_assigns_section_battery_signal_and_pending_meta() {
        let mut dev = sample_device();
        let row = device_row(&dev, false, None);
        assert_eq!(
            row.meta.get("section").map(String::as_str),
            Some("Connected")
        );
        assert_eq!(row.meta.get("battery").map(String::as_str), Some("78"));
        assert_eq!(row.meta.get("rssi_bars").map(String::as_str), Some("3"));
        assert!(row.subtitle.contains("A2DP"));
        assert!(row.subtitle.contains("Auto-connect"));

        dev.connected = false;
        let connecting = device_row(&dev, false, Some(DeviceOp::Connecting));
        assert_eq!(
            connecting.meta.get("pending").map(String::as_str),
            Some("Connecting…")
        );

        dev.paired = false;
        let nearby = device_row(&dev, true, None);
        assert_eq!(
            nearby.meta.get("section").map(String::as_str),
            Some("Nearby devices")
        );
        assert_eq!(
            nearby.meta.get("section_scanning").map(String::as_str),
            Some("1")
        );
    }

    #[test]
    fn async_device_op_returns_immediately_and_posts_notice() {
        let module = BluetoothModule::default();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let before = module.live_generation();

        let out = module.spawn_device_op(
            "AA:BB:CC:DD:EE:FF".to_string(),
            "Test Headphones".to_string(),
            DeviceOp::Connecting,
            "Connected to Test Headphones".to_string(),
            move || {
                let _ = rx.recv();
                Ok("ok".to_string())
            },
        );
        assert!(matches!(out, ModuleOutcome::Refresh(Some(ref m)) if m.contains("Connecting")));
        assert_eq!(
            module.jobs.device_op("AA:BB:CC:DD:EE:FF"),
            Some(DeviceOp::Connecting)
        );
        assert_ne!(module.live_generation(), before);

        // Second request while still pending is rejected immediately without spawning another job.
        let dup = module.spawn_device_op(
            "AA:BB:CC:DD:EE:FF".to_string(),
            "Test Headphones".to_string(),
            DeviceOp::Connecting,
            "Connected to Test Headphones".to_string(),
            || Ok("ok".to_string()),
        );
        assert!(
            matches!(dup, ModuleOutcome::Stay(Some(ref m)) if m.contains("Already connecting"))
        );

        // Release worker and confirm notice arrives and pending clears.
        tx.send(()).unwrap();
        for _ in 0..50 {
            if let Some((msg, is_err)) = module.take_notice() {
                assert_eq!(msg, "Connected to Test Headphones");
                assert!(!is_err);
                assert_eq!(module.jobs.device_op("AA:BB:CC:DD:EE:FF"), None);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("expected background job notice");
    }

    #[test]
    fn timeout_formatting_is_readable() {
        assert_eq!(format_timeout(0), "No timeout");
        assert_eq!(format_timeout(60), "1 min (60s)");
        assert_eq!(format_timeout(180), "3 mins (180s)");
        assert_eq!(format_timeout(45), "45s");
    }
}

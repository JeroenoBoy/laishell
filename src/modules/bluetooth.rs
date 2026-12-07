use crate::modules::{BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome};
use crate::system::bluetooth;

pub struct BluetoothModule;

impl CommandModule for BluetoothModule {
    fn id(&self) -> &str {
        "bluetooth"
    }

    fn name(&self) -> &str {
        "Bluetooth"
    }

    fn description(&self) -> &str {
        "Pair, connect & manage Bluetooth devices"
    }

    fn icon(&self) -> &str {
        "󰂯"
    }

    fn key(&self) -> char {
        'b'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["bt", "bluez"]
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("j/k", "move"),
            ("Enter", "connect/disconnect"),
            ("t", "toggle power"),
            ("r", "scan"),
            ("d", "remove"),
        ]
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let powered = bluetooth::adapter_powered();
        let mut items = vec![
            ModuleItem::new("__toggle_power", "Bluetooth Adapter")
                .with_subtitle("Toggle Bluetooth controller power")
                .with_icon(if powered { "󰂯" } else { "󰂲" })
                .with_badge(
                    if powered { "ON" } else { "OFF" },
                    if powered {
                        BadgeStyle::Active
                    } else {
                        BadgeStyle::Danger
                    },
                )
                .with_search("bluetooth adapter power toggle on off"),
            ModuleItem::new("__scan", "Scan for Devices (5s)")
                .with_subtitle("Discover nearby Bluetooth devices")
                .with_icon("󰑐")
                .with_search("scan discover search bluetooth"),
        ];

        if powered {
            for dev in bluetooth::list_devices() {
                let mut sub_parts = vec![dev.mac.clone()];
                if dev.paired {
                    sub_parts.push("Paired".to_string());
                }
                if dev.trusted {
                    sub_parts.push("Trusted".to_string());
                }
                if let Some(bat) = dev.battery {
                    sub_parts.push(format!("Battery {bat}%"));
                }

                let mut item = ModuleItem::new(format!("bt:{}", dev.mac), dev.name.clone())
                    .with_subtitle(sub_parts.join(" · "))
                    .with_icon(dev.icon())
                    .with_search(format!("{} {}", dev.name, dev.mac))
                    .with_meta("mac", dev.mac.clone())
                    .with_meta("connected", if dev.connected { "1" } else { "0" })
                    .with_meta("paired", if dev.paired { "1" } else { "0" });

                if dev.connected {
                    let label = dev
                        .battery
                        .map(|b| format!("Connected {b}%"))
                        .unwrap_or_else(|| "Connected".to_string());
                    item = item.with_badge(label, BadgeStyle::Active);
                } else if dev.paired {
                    item = item.with_badge("Paired", BadgeStyle::Accent);
                } else {
                    item = item.with_badge("Available", BadgeStyle::Normal);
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
                let now = bluetooth::adapter_powered();
                match bluetooth::set_powered(!now) {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            ItemAction::Refresh => match bluetooth::scan_brief() {
                Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                Err(e) => ModuleOutcome::Error(e),
            },
            ItemAction::Delete => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                let Some(mac) = item.meta.get("mac") else {
                    return ModuleOutcome::Stay(None);
                };
                match bluetooth::remove(mac) {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            ItemAction::Select => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                if item.id == "__toggle_power" {
                    let now = bluetooth::adapter_powered();
                    return match bluetooth::set_powered(!now) {
                        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                        Err(e) => ModuleOutcome::Error(e),
                    };
                }
                if item.id == "__scan" {
                    return match bluetooth::scan_brief() {
                        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                        Err(e) => ModuleOutcome::Error(e),
                    };
                }
                let Some(mac) = item.meta.get("mac") else {
                    return ModuleOutcome::Stay(None);
                };
                let connected = item.meta.get("connected").map(|v| v == "1").unwrap_or(false);
                let paired = item.meta.get("paired").map(|v| v == "1").unwrap_or(false);

                let res = if connected {
                    bluetooth::disconnect(mac)
                } else {
                    bluetooth::connect(mac, paired)
                };
                match res {
                    Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

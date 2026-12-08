use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::bluetooth;

pub struct BluetoothModule;

fn toggle_power() -> ModuleOutcome {
    match bluetooth::set_powered(!bluetooth::adapter_powered()) {
        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
        Err(e) => ModuleOutcome::Error(e),
    }
}

fn scan() -> ModuleOutcome {
    match bluetooth::scan_brief() {
        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
        Err(e) => ModuleOutcome::Error(e),
    }
}

/// Runs a device command and reports it with the device's name rather than its address.
fn device_outcome(res: Result<String, String>, ok_msg: String) -> ModuleOutcome {
    match res {
        Ok(_) => ModuleOutcome::Refresh(Some(ok_msg)),
        Err(e) => ModuleOutcome::Error(e),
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
            ("Enter", "connect / disconnect"),
            ("t", "Bluetooth on/off"),
            ("r", "search"),
            ("d", "forget device"),
        ]
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let powered = bluetooth::adapter_powered();
        let devices = if powered {
            bluetooth::list_devices()
        } else {
            Vec::new()
        };
        let connected: Vec<String> = devices
            .iter()
            .filter(|d| d.connected)
            .map(|d| d.display_name())
            .collect();

        let status = if !powered {
            "Off · press Enter to turn on".to_string()
        } else {
            match connected.as_slice() {
                [] => "On · no devices connected".to_string(),
                [one] => format!("On · connected to {one}"),
                many => format!("On · {} devices connected", many.len()),
            }
        };

        let mut items = vec![ModuleItem::new("__toggle_power", "Bluetooth")
            .with_subtitle(status)
            .with_icon(if powered { "󰂯" } else { "󰂲" })
            .with_badge(
                if powered { "On" } else { "Off" },
                if powered {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Danger
                },
            )
            .with_section("Bluetooth")
            .with_search("bluetooth adapter power toggle on off")];

        if !powered {
            return items;
        }

        items.push(
            ModuleItem::new("__scan", "Search for devices")
                .with_subtitle("Make your device discoverable, then search for 5 seconds")
                .with_icon("󰑐")
                .with_section("Bluetooth")
                .with_search("scan discover search pair new bluetooth"),
        );

        if devices.is_empty() {
            items.push(
                ModuleItem::new("__empty", "No devices yet")
                    .with_subtitle(
                        "Put your device in pairing mode, then choose Search for devices",
                    )
                    .with_icon("󰂲")
                    .with_section("Devices"),
            );
            return items;
        }

        for dev in devices {
            let name = dev.display_name();
            let section = if dev.connected {
                "Connected"
            } else if dev.paired {
                "My devices"
            } else {
                "Nearby devices"
            };

            let mut sub_parts = vec![dev.kind_label().to_string()];
            if let Some(bat) = dev.battery {
                sub_parts.push(format!("󰁹 {bat}% battery"));
            }
            if !dev.connected && !dev.paired {
                sub_parts.push("Not paired yet".to_string());
            }

            let mut item = ModuleItem::new(format!("bt:{}", dev.mac), name.clone())
                .with_subtitle(sub_parts.join(" · "))
                .with_icon(dev.icon())
                .with_section(section)
                .with_search(format!("{} {} {}", name, dev.kind_label(), dev.mac))
                .with_meta("mac", dev.mac.clone())
                .with_meta("connected", if dev.connected { "1" } else { "0" })
                .with_meta("paired", if dev.paired { "1" } else { "0" });

            if let Some(bat) = dev.battery {
                item = item.with_progress(bat as f64 / 100.0);
            }

            // The badge says what Enter will do (or the current state when connected).
            item = if dev.connected {
                item.with_badge("Connected", BadgeStyle::Active)
            } else if dev.paired {
                item.with_badge("Connect", BadgeStyle::Accent)
            } else {
                item.with_badge("Pair", BadgeStyle::Normal)
            };
            items.push(item);
        }

        items
    }

    fn busy_message(&self, item: Option<&ModuleItem>, action: ItemAction) -> Option<String> {
        let item = item?;
        let flag = |k: &str| item.meta.get(k).is_some_and(|v| v == "1");
        match (action, item.id.as_str()) {
            (ItemAction::Toggle, _) | (ItemAction::Select, "__toggle_power") => Some(
                if bluetooth::adapter_powered() {
                    "Turning Bluetooth off…"
                } else {
                    "Turning Bluetooth on…"
                }
                .to_string(),
            ),
            (ItemAction::Select, _) if item.meta.contains_key("mac") => {
                Some(if flag("connected") {
                    format!("Disconnecting {}…", item.title)
                } else if flag("paired") {
                    format!("Connecting to {}…", item.title)
                } else {
                    format!("Pairing with {}…", item.title)
                })
            }
            (ItemAction::Delete, _) if item.meta.contains_key("mac") => {
                Some(format!("Forgetting {}…", item.title))
            }
            _ => None,
        }
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match action {
            ItemAction::Toggle => toggle_power(),
            ItemAction::Refresh => scan(),
            ItemAction::Delete => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                let Some(mac) = item.meta.get("mac") else {
                    return ModuleOutcome::Stay(None);
                };
                device_outcome(bluetooth::remove(mac), format!("Forgot {}", item.title))
            }
            ItemAction::Select => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                match item.id.as_str() {
                    "__toggle_power" => return toggle_power(),
                    "__scan" => return scan(),
                    _ => {}
                }
                let Some(mac) = item.meta.get("mac") else {
                    return ModuleOutcome::Stay(None);
                };
                let connected = item.meta.get("connected").is_some_and(|v| v == "1");
                let paired = item.meta.get("paired").is_some_and(|v| v == "1");

                if connected {
                    device_outcome(
                        bluetooth::disconnect(mac),
                        format!("Disconnected {}", item.title),
                    )
                } else {
                    device_outcome(
                        bluetooth::connect(mac, paired),
                        format!("Connected to {}", item.title),
                    )
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

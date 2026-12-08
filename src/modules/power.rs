use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::power::{execute_power_action, PowerAction};

pub struct PowerModule;

/// One plain sentence on what the action does (shown as tooltip and in confirmations).
fn explain(action: PowerAction) -> &'static str {
    match action {
        PowerAction::Lock => "Locks the screen; your apps keep running.",
        PowerAction::Suspend => "Sleeps with low power use; wakes up quickly.",
        PowerAction::Hibernate => "Saves your session to disk and powers off.",
        PowerAction::Logout => "Closes all apps and ends your session.",
        PowerAction::Reboot => "Closes all apps and restarts the computer.",
        PowerAction::Shutdown => "Closes all apps and turns the computer off.",
    }
}

impl CommandModule for PowerModule {
    fn id(&self) -> &str {
        "power"
    }

    fn name(&self) -> &str {
        "Power & Lock"
    }

    fn description(&self) -> &str {
        "Lock, sleep, hibernate, logout, reboot & shutdown"
    }

    fn icon(&self) -> &str {
        "󰐥"
    }

    fn key(&self) -> char {
        'x'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["session", "sys", "exit"]
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![("j/k", "move"), ("Enter", "execute"), ("Esc", "back")]
    }

    /// A short vertical menu (icon, action, one-line explanation), kept narrow and centred.
    fn view_mode(&self) -> crate::modules::ModuleViewMode {
        crate::modules::ModuleViewMode::List
    }

    fn max_content_width(&self) -> Option<i32> {
        Some(560)
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        PowerAction::all()
            .iter()
            .map(|&action| {
                let item = ModuleItem::new(action.id(), action.label())
                    .with_subtitle(explain(action))
                    .with_icon(action.icon())
                    .with_search(format!(
                        "{} {} {}",
                        action.id(),
                        action.label(),
                        action.command(&ctx.config.power)
                    ));

                if action.is_destructive() && ctx.config.vim.confirm_destructive {
                    item.with_badge("Asks first", BadgeStyle::Warning)
                } else {
                    item
                }
            })
            .collect()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action != ItemAction::Select {
            return ModuleOutcome::Stay(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        let Some(power_action) = PowerAction::from_id(&item.id) else {
            return ModuleOutcome::Error(format!("Unknown power action `{}`", item.id));
        };

        if power_action.is_destructive() && ctx.config.vim.confirm_destructive {
            return ModuleOutcome::Confirm {
                prompt: format!(
                    "{}? {} (y / Enter to confirm, Esc to cancel)",
                    power_action.label(),
                    explain(power_action)
                ),
                action_id: power_action.id().to_string(),
            };
        }

        match execute_power_action(power_action, &ctx.config.power) {
            Ok(()) => ModuleOutcome::Close(Some(format!("Running {}", power_action.label()))),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    fn confirm(&self, action_id: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let Some(power_action) = PowerAction::from_id(action_id) else {
            return ModuleOutcome::Error(format!("Unknown power action `{action_id}`"));
        };
        match execute_power_action(power_action, &ctx.config.power) {
            Ok(()) => ModuleOutcome::Close(Some(format!("Running {}", power_action.label()))),
            Err(e) => ModuleOutcome::Error(e),
        }
    }
}

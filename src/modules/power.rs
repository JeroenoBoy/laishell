use crate::modules::{BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome};
use crate::system::power::{execute_power_action, PowerAction};

pub struct PowerModule;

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

    fn view_mode(&self) -> crate::modules::ModuleViewMode {
        crate::modules::ModuleViewMode::IconGrid
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        PowerAction::all()
            .iter()
            .map(|&action| {
                let mut item = ModuleItem::new(action.id(), action.label())
                    .with_subtitle(action.command(&ctx.config.power))
                    .with_icon(action.icon())
                    .with_search(format!("{} {}", action.id(), action.label()));

                if action.is_destructive() {
                    item = item.with_badge("Confirm", BadgeStyle::Danger);
                } else {
                    item = item.with_badge("Instant", BadgeStyle::Accent);
                }
                item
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
                prompt: format!("Confirm {}? (y / Enter to confirm, Esc to cancel)", power_action.label()),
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

//! Example demonstrating how to extend `vim-shell` with a compiled Rust `CommandModule`.
//!
//! Run with:
//! ```bash
//! cargo run --example custom_module
//! ```

use vim_shell::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};

struct PomodoroModule;

impl CommandModule for PomodoroModule {
    fn id(&self) -> &str {
        "pomodoro"
    }

    fn name(&self) -> &str {
        "Pomodoro Timer"
    }

    fn description(&self) -> &str {
        "Example compiled Rust CommandModule"
    }

    fn icon(&self) -> &str {
        "󱎫"
    }

    fn key(&self) -> char {
        'o'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["pomo", "timer"]
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        vec![
            ModuleItem::new("focus-25", "Focus Session (25m)")
                .with_subtitle("Start a 25-minute deep work timer with desktop notification")
                .with_icon("󱎫")
                .with_badge("25m", BadgeStyle::Accent),
            ModuleItem::new("break-5", "Short Break (5m)")
                .with_subtitle("Start a 5-minute break timer")
                .with_icon("󰅶")
                .with_badge("5m", BadgeStyle::Active),
        ]
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action != ItemAction::Select {
            return ModuleOutcome::Stay(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        let seconds = match item.id.as_str() {
            "focus-25" => 25 * 60,
            "break-5" => 5 * 60,
            _ => return ModuleOutcome::Stay(None),
        };
        let cmd = format!(
            "sh -c 'sleep {seconds} && notify-send \"vim-shell\" \"{} finished!\"'",
            item.title
        );
        match vim_shell::system::spawn_shell_detached(&cmd) {
            Ok(()) => ModuleOutcome::Close(Some(format!("Started {}", item.title))),
            Err(e) => ModuleOutcome::Error(e),
        }
    }
}

fn main() {
    if let Err(err) = vim_shell::run_daemon(
        None,
        Some(Box::new(|registry| {
            registry.register(Box::new(PomodoroModule));
        })),
    ) {
        eprintln!("vim-shell custom example error: {err}");
    }
}

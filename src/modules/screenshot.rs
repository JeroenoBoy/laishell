//! `s` — Screenshot: freezes every screen, then you drag a region or click a window or a
//! screen (`r` / `w` / `s` switch, `a` takes all screens, `Esc` cancels). The pick is copied
//! to the clipboard and saved as a PNG. This module is an action: it has no page of its own.

use crate::modules::{CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome};
use crate::system::screenshot::ShotRequest;

pub struct ScreenshotModule;

impl CommandModule for ScreenshotModule {
    fn id(&self) -> &str {
        "screenshot"
    }

    fn name(&self) -> &str {
        "Screenshot"
    }

    fn description(&self) -> &str {
        "Capture a region, a window or a screen"
    }

    fn icon(&self) -> &str {
        "󰹑"
    }

    fn key(&self) -> char {
        's'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["shot", "snip", "ss", "print"]
    }

    fn launch(&self) -> Option<ModuleOutcome> {
        Some(ModuleOutcome::Screenshot(ShotRequest::Pick(None)))
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        Vec::new()
    }

    fn run_command(&self, args: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match ShotRequest::parse(args) {
            Ok(req) => ModuleOutcome::Screenshot(req),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    fn activate(
        &self,
        _item: Option<&ModuleItem>,
        _action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        ModuleOutcome::Stay(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, RuntimeState};
    use crate::system::screenshot::ShotMode;

    #[test]
    fn opening_starts_the_picker() {
        assert!(matches!(
            ScreenshotModule.launch(),
            Some(ModuleOutcome::Screenshot(ShotRequest::Pick(None)))
        ));
    }

    #[test]
    fn commands_pick_a_mode() {
        let config = Config::default();
        let mut state = RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &config,
            state: &mut state,
        };
        let m = ScreenshotModule;
        assert!(matches!(
            m.run_command("window", &mut ctx),
            ModuleOutcome::Screenshot(ShotRequest::Pick(Some(ShotMode::Window)))
        ));
        assert!(matches!(
            m.run_command("all", &mut ctx),
            ModuleOutcome::Screenshot(ShotRequest::AllScreens)
        ));
        assert!(matches!(
            m.run_command("nope", &mut ctx),
            ModuleOutcome::Error(_)
        ));
    }
}

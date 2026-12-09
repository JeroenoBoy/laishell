pub mod bar;
pub mod calc;
pub mod config;
pub mod ipc;
pub mod lock;
pub mod modules;
pub mod notify;
pub mod polkit;
pub mod system;
pub mod theme;
pub mod ui;
pub mod vim;

pub use bar::widgets::BarWidget;
pub use config::Config;
pub use modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
    ModuleRegistry, ModuleViewMode,
};
pub use ui::run_daemon;

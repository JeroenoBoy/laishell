use crate::config::PowerConfig;
use crate::system::spawn_shell_detached;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Suspend,
    Hibernate,
    Logout,
    Reboot,
    Shutdown,
}

impl PowerAction {
    pub fn id(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "suspend",
            Self::Hibernate => "hibernate",
            Self::Logout => "logout",
            Self::Reboot => "reboot",
            Self::Shutdown => "shutdown",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock Screen",
            Self::Suspend => "Sleep / Suspend",
            Self::Hibernate => "Hibernate",
            Self::Logout => "Logout Session",
            Self::Reboot => "Reboot System",
            Self::Shutdown => "Shutdown System",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Lock => "󰌾",
            Self::Suspend => "󰤄",
            Self::Hibernate => "󰋊",
            Self::Logout => "󰍃",
            Self::Reboot => "󰜉",
            Self::Shutdown => "󰐥",
        }
    }

    pub fn is_destructive(self) -> bool {
        matches!(self, Self::Logout | Self::Reboot | Self::Shutdown)
    }

    pub fn command(self, cfg: &PowerConfig) -> &str {
        match self {
            Self::Lock => &cfg.lock_cmd,
            Self::Suspend => &cfg.suspend_cmd,
            Self::Hibernate => &cfg.hibernate_cmd,
            Self::Logout => &cfg.logout_cmd,
            Self::Reboot => &cfg.reboot_cmd,
            Self::Shutdown => &cfg.shutdown_cmd,
        }
    }

    pub fn all() -> &'static [PowerAction] {
        &[
            Self::Lock,
            Self::Suspend,
            Self::Hibernate,
            Self::Logout,
            Self::Reboot,
            Self::Shutdown,
        ]
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "lock" => Some(Self::Lock),
            "suspend" | "sleep" => Some(Self::Suspend),
            "hibernate" => Some(Self::Hibernate),
            "logout" => Some(Self::Logout),
            "reboot" | "restart" => Some(Self::Reboot),
            "shutdown" | "poweroff" => Some(Self::Shutdown),
            _ => None,
        }
    }
}

pub fn execute_power_action(action: PowerAction, cfg: &PowerConfig) -> Result<(), String> {
    spawn_shell_detached(action.command(cfg))
}

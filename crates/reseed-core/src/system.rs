//! Which distribution is running and which package manager it uses.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Manager {
    Dnf,
    Apt,
    Pacman,
    Zypper,
}

impl Manager {
    /// A command that every system with this package manager has.
    fn tool(self) -> &'static str {
        match self {
            Self::Apt => "apt-get",
            other => other.label(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dnf => "dnf",
            Self::Apt => "apt",
            Self::Pacman => "pacman",
            Self::Zypper => "zypper",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct System {
    /// E.g. "Fedora Linux 45 (KDE Plasma)".
    pub name: String,
    pub manager: Option<Manager>,
}

impl System {
    pub fn detect() -> Self {
        let os_release = std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .unwrap_or_default();
        Self::from_os_release(&os_release, |tool| find_tool(tool).is_some())
    }

    fn from_os_release(text: &str, has: impl Fn(&str) -> bool) -> Self {
        let get = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .map(|v| v.trim().trim_matches(['"', '\'']).to_string())
        };
        let ids = format!(
            "{} {}",
            get("ID").unwrap_or_default(),
            get("ID_LIKE").unwrap_or_default()
        );
        // The distribution decides, because e.g. apt can be installed on Fedora too.
        let manager = ids
            .split_whitespace()
            .find_map(|id| match id {
                "fedora" | "rhel" | "centos" => Some(Manager::Dnf),
                "debian" | "ubuntu" => Some(Manager::Apt),
                "arch" => Some(Manager::Pacman),
                "suse" | "opensuse" => Some(Manager::Zypper),
                id if id.starts_with("opensuse-") => Some(Manager::Zypper),
                _ => None,
            })
            .filter(|m| has(m.tool()));
        Self {
            name: get("PRETTY_NAME").unwrap_or_else(|| "Linux".into()),
            manager,
        }
    }
}

/// Looks a command up in `PATH`.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// `$XDG_DATA_HOME`, usually `~/.local/share`.
pub fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(home()?.join(".local/share")))
}

/// `$XDG_CONFIG_HOME`, usually `~/.config`.
pub fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(home()?.join(".config")))
}

/// `$XDG_CACHE_HOME`, usually `~/.cache`.
pub fn cache_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(home()?.join(".cache")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager(text: &str) -> Option<Manager> {
        System::from_os_release(text, |_| true).manager
    }

    #[test]
    fn detects_distributions() {
        assert_eq!(manager("ID=fedora"), Some(Manager::Dnf));
        assert_eq!(
            manager("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\""),
            Some(Manager::Dnf)
        );
        assert_eq!(
            manager("ID=linuxmint\nID_LIKE=\"ubuntu debian\""),
            Some(Manager::Apt)
        );
        assert_eq!(manager("ID=manjaro\nID_LIKE=arch"), Some(Manager::Pacman));
        assert_eq!(manager("ID=\"opensuse-tumbleweed\""), Some(Manager::Zypper));
        assert_eq!(manager("ID=nixos"), None);
    }

    #[test]
    fn needs_the_tool_too() {
        let s = System::from_os_release("ID=fedora\nPRETTY_NAME=\"Fedora Linux 45\"", |_| false);
        assert_eq!(s.manager, None);
        assert_eq!(s.name, "Fedora Linux 45");
    }
}

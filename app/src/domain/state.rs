use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliMode {
    Gui { auto_uninstall: bool },
    Background,
}

pub fn parse_cli_mode(args: &[String]) -> Result<CliMode, String> {
    match args {
        [] | [_] => Ok(CliMode::Gui {
            auto_uninstall: false,
        }),
        [_, flag] if flag == "--background" => Ok(CliMode::Background),
        [_, flag] if flag == "--uninstall" => Ok(CliMode::Gui {
            auto_uninstall: true,
        }),
        _ => Err("Usage: wgc-borderless-win10.exe [--uninstall | --background]".to_string()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemSnapshot {
    pub windows_major: u32,
    pub windows_build: u32,
    pub compatible: bool,
    pub task_registered: bool,
    pub exe_exists: bool,
    pub dll_exists: bool,
    pub dll_pending_delete: bool,
    pub elevated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrimaryAction {
    Install,
    Uninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    Success,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActionNotice {
    pub kind: NoticeKind,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppState {
    pub heading: &'static str,
    pub subtitle: &'static str,
    pub windows_label: String,
    pub windows_compatible: bool,
    pub installed: bool,
    pub installed_label: &'static str,
    pub pending_reboot_cleanup: bool,
    pub busy: bool,
    pub primary_action: PrimaryAction,
    pub action_label: &'static str,
    pub busy_label: &'static str,
    pub action_enabled: bool,
    pub auto_uninstall: bool,
    pub notice: Option<ActionNotice>,
}

fn format_windows_label(major: u32, build: u32) -> String {
    if major == 10 && build >= 22000 {
        format!("Windows 11 · Build {build}")
    } else if major > 0 && build > 0 {
        format!("Windows {major} · Build {build}")
    } else {
        "Unknown Windows build".to_string()
    }
}

pub fn derive_app_state(
    snap: SystemSnapshot,
    busy_action: Option<PrimaryAction>,
    notice: Option<ActionNotice>,
    auto_uninstall: bool,
) -> AppState {
    let installed = snap.task_registered
        || (snap.exe_exists && snap.dll_exists && !snap.dll_pending_delete);
    let pending_reboot_cleanup = !installed && snap.dll_exists && snap.dll_pending_delete;
    let busy = busy_action.is_some();

    let primary_action = if installed {
        PrimaryAction::Uninstall
    } else {
        PrimaryAction::Install
    };

    let action_enabled = snap.elevated && !busy && (installed || snap.compatible);

    let (heading, subtitle) = if installed {
        let sub = if !snap.elevated {
            "Run as administrator to uninstall."
        } else {
            "Reapplies automatically at sign-in."
        };
        ("Installed on this PC", sub)
    } else if !snap.compatible {
        (
            "Unsupported Windows build",
            "Requires Windows 10 x64 build 19044 or 19045.",
        )
    } else if pending_reboot_cleanup {
        let sub = if !snap.elevated {
            "Restart Windows and run as administrator to install."
        } else {
            "Restart Windows to finish cleanup before reinstalling."
        };
        ("Ready to install", sub)
    } else if !snap.elevated {
        ("Ready to install", "Run as administrator to install.")
    } else {
        ("Ready to install", "Compatible Windows 10 build detected.")
    };

    let (label, busy_label) = match busy_action.unwrap_or(primary_action) {
        PrimaryAction::Install => ("Install patch", "Installing…"),
        PrimaryAction::Uninstall => ("Uninstall patch", "Uninstalling…"),
    };

    AppState {
        heading,
        subtitle,
        windows_label: format_windows_label(snap.windows_major, snap.windows_build),
        windows_compatible: snap.compatible,
        installed,
        installed_label: if installed { "Yes" } else { "No" },
        pending_reboot_cleanup,
        busy,
        primary_action,
        action_label: if busy { busy_label } else { label },
        busy_label,
        action_enabled,
        auto_uninstall,
        notice,
    }
}

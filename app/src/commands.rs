use std::sync::Mutex;

use tauri::State;

use crate::domain::state::{
    derive_app_state, ActionNotice, AppState, NoticeKind, PrimaryAction,
};
use crate::infra::{env, patcher};

struct ControllerInner {
    busy: Option<PrimaryAction>,
    notice: Option<ActionNotice>,
    auto_uninstall: bool,
}

pub struct AppController(Mutex<ControllerInner>);

impl AppController {
    pub fn new(auto_uninstall: bool) -> Self {
        Self(Mutex::new(ControllerInner {
            busy: None,
            notice: env::preview_initial_notice(),
            auto_uninstall,
        }))
    }

    fn snapshot_state(&self) -> AppState {
        let guard = self.0.lock().expect("controller mutex poisoned");
        let snap = env::query_snapshot();
        derive_app_state(snap, guard.busy, guard.notice.clone(), guard.auto_uninstall)
    }

    fn take_auto_uninstall(&self) -> bool {
        let mut guard = self.0.lock().expect("controller mutex poisoned");
        let value = guard.auto_uninstall;
        guard.auto_uninstall = false;
        value
    }
}

#[tauri::command]
pub fn get_app_state(controller: State<'_, AppController>) -> AppState {
    let state = controller.snapshot_state();
    if state.auto_uninstall {
        let _ = controller.take_auto_uninstall();
    }
    state
}

#[tauri::command]
pub async fn install_patch(controller: State<'_, AppController>) -> Result<AppState, String> {
    {
        let mut guard = controller.0.lock().expect("controller mutex poisoned");
        let current = derive_app_state(env::query_snapshot(), guard.busy, None, false);
        if current.busy {
            return Err("Another operation is already running.".to_string());
        }
        if current.primary_action != PrimaryAction::Install || !current.action_enabled {
            return Err(current.subtitle.to_string());
        }
        guard.busy = Some(PrimaryAction::Install);
        guard.notice = None;
    }

    let (ok, message) = tauri::async_runtime::spawn_blocking(patcher::install)
        .await
        .map_err(|e| format!("Operation task failed: {e}"))?;

    let mut guard = controller.0.lock().expect("controller mutex poisoned");
    guard.busy = None;
    guard.notice = (!message.is_empty()).then_some(ActionNotice {
        kind: if ok {
            NoticeKind::Success
        } else {
            NoticeKind::Error
        },
        message,
    });
    Ok(derive_app_state(
        env::query_snapshot(),
        None,
        guard.notice.clone(),
        false,
    ))
}

#[tauri::command]
pub async fn uninstall_patch(controller: State<'_, AppController>) -> Result<AppState, String> {
    {
        let mut guard = controller.0.lock().expect("controller mutex poisoned");
        let current = derive_app_state(env::query_snapshot(), guard.busy, None, false);
        if current.busy {
            return Err("Another operation is already running.".to_string());
        }
        if current.primary_action != PrimaryAction::Uninstall || !current.action_enabled {
            return Err(current.subtitle.to_string());
        }
        guard.busy = Some(PrimaryAction::Uninstall);
        guard.notice = None;
    }

    let (ok, message) = tauri::async_runtime::spawn_blocking(patcher::uninstall)
        .await
        .map_err(|e| format!("Operation task failed: {e}"))?;

    let mut guard = controller.0.lock().expect("controller mutex poisoned");
    guard.busy = None;
    guard.notice = (!message.is_empty()).then_some(ActionNotice {
        kind: if ok {
            NoticeKind::Success
        } else {
            NoticeKind::Error
        },
        message,
    });
    Ok(derive_app_state(
        env::query_snapshot(),
        None,
        guard.notice.clone(),
        false,
    ))
}

#[tauri::command]
pub fn open_author_profile() -> Result<(), String> {
    if env::open_author_url() {
        Ok(())
    } else {
        Err("Could not open the default browser.".to_string())
    }
}

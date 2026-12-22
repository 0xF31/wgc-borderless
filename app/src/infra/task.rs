use std::mem::ManuallyDrop;
use std::path::Path;

use windows::core::{BSTR, Interface};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE, LocalFree, VARIANT_FALSE, VARIANT_TRUE,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ITaskFolder, ITaskService, TaskScheduler, TASK_ACTION_EXEC,
    TASK_CREATE_OR_UPDATE, TASK_INSTANCES_IGNORE_NEW, TASK_LOGON_INTERACTIVE_TOKEN,
    TASK_RUNLEVEL_HIGHEST, TASK_TRIGGER_LOGON,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::{
    VariantClear, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BSTR,
};

// Keep the task ID stable so existing startup tasks can be updated or removed.
const TASK_NAME: &str = "WgcBorderlessWin10";

struct OwnedVariant(VARIANT);

impl OwnedVariant {
    fn from_bstr(value: &str) -> Self {
        Self(VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_BSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 {
                        bstrVal: ManuallyDrop::new(BSTR::from(value)),
                    },
                }),
            },
        })
    }
}

impl Drop for OwnedVariant {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}

struct ComGuard(bool);

impl ComGuard {
    fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self(true))
        } else {
            Err(format!("COM initialization failed ({hr})."))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn current_user_sid() -> Result<String, String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .map_err(|_| "Could not open process token.".to_string())?;

        let mut size = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut size);
        if size == 0 {
            let _ = CloseHandle(token);
            return Err("Could not query current user SID.".to_string());
        }

        let mut buf = vec![0u8; size as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut _),
            size,
            &mut size,
        );
        let _ = CloseHandle(token);
        ok.map_err(|_| "Could not read current user SID.".to_string())?;

        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_pwstr = windows::core::PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut sid_pwstr)
            .map_err(|_| "Could not format user SID.".to_string())?;
        let sid = sid_pwstr
            .to_string()
            .map_err(|_| "Invalid SID string.".to_string());
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            sid_pwstr.0 as *mut _,
        )));
        sid
    }
}

fn open_task_folder() -> Result<(ITaskService, ITaskFolder), String> {
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
            .map_err(|_| "Could not open Task Scheduler.".to_string())?;
        service
            .Connect(
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
            )
            .map_err(|_| "Could not connect to Task Scheduler.".to_string())?;
        let folder = service
            .GetFolder(&BSTR::from("\\"))
            .map_err(|_| "Could not open Task Scheduler root folder.".to_string())?;
        Ok((service, folder))
    }
}

pub fn is_startup_task_registered() -> bool {
    let Ok(_com) = ComGuard::init() else {
        return false;
    };
    let Ok((_service, folder)) = open_task_folder() else {
        return false;
    };
    unsafe { folder.GetTask(&BSTR::from(TASK_NAME)).is_ok() }
}

pub fn register_startup_task(executable: &Path) -> Result<(), String> {
    let _com = ComGuard::init()?;
    let sid = current_user_sid()?;
    let (service, folder) = open_task_folder()?;
    let exe_str = executable
        .to_str()
        .ok_or_else(|| "Invalid executable path.".to_string())?;

    unsafe {
        let task = service
            .NewTask(0)
            .map_err(|_| "Could not create startup task definition.".to_string())?;

        let principal = task
            .Principal()
            .map_err(|_| "Could not configure task principal.".to_string())?;
        principal
            .SetUserId(&BSTR::from(&sid))
            .map_err(|_| "Could not set task user ID.".to_string())?;
        principal
            .SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)
            .map_err(|_| "Could not set task logon type.".to_string())?;
        principal
            .SetRunLevel(TASK_RUNLEVEL_HIGHEST)
            .map_err(|_| "Could not set task run level.".to_string())?;

        let settings = task
            .Settings()
            .map_err(|_| "Could not access task settings.".to_string())?;
        settings
            .SetStartWhenAvailable(VARIANT_TRUE)
            .map_err(|_| "Could not set task start-when-available.".to_string())?;
        settings
            .SetDisallowStartIfOnBatteries(VARIANT_FALSE)
            .map_err(|_| "Could not set task battery policy.".to_string())?;
        settings
            .SetStopIfGoingOnBatteries(VARIANT_FALSE)
            .map_err(|_| "Could not set task battery stop policy.".to_string())?;
        settings
            .SetExecutionTimeLimit(&BSTR::from("PT5M"))
            .map_err(|_| "Could not set task time limit.".to_string())?;
        settings
            .SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)
            .map_err(|_| "Could not set task instance policy.".to_string())?;

        let triggers = task
            .Triggers()
            .map_err(|_| "Could not access task triggers.".to_string())?;
        let trigger = triggers
            .Create(TASK_TRIGGER_LOGON)
            .map_err(|_| "Could not create logon trigger.".to_string())?;
        trigger
            .SetEnabled(VARIANT_TRUE)
            .map_err(|_| "Could not enable logon trigger.".to_string())?;

        let actions = task
            .Actions()
            .map_err(|_| "Could not access task actions.".to_string())?;
        let action = actions
            .Create(TASK_ACTION_EXEC)
            .map_err(|_| "Could not create exec action.".to_string())?;
        let exec: IExecAction = action
            .cast()
            .map_err(|_| "Could not cast exec action.".to_string())?;
        exec.SetPath(&BSTR::from(exe_str))
            .map_err(|_| "Could not set task executable path.".to_string())?;
        exec.SetArguments(&BSTR::from("--background"))
            .map_err(|_| "Could not set task arguments.".to_string())?;

        let user_variant = OwnedVariant::from_bstr(&sid);
        let empty = VARIANT::default();
        folder
            .RegisterTaskDefinition(
                &BSTR::from(TASK_NAME),
                &task,
                TASK_CREATE_OR_UPDATE.0,
                &user_variant.0,
                &empty,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &empty,
            )
            .map_err(|_| "Applied, but startup setup failed.".to_string())?;
    }
    Ok(())
}

pub fn remove_startup_task() -> Result<(), String> {
    let _com = ComGuard::init()?;
    let (_service, folder) = open_task_folder()?;
    let result = unsafe { folder.DeleteTask(&BSTR::from(TASK_NAME), 0) };
    match result {
        Ok(()) => Ok(()),
        Err(err) if err.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
        Err(_) => Err("Could not remove the startup task.".to_string()),
    }
}

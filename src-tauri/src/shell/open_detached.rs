//! Launch files / URLs so they outlive this process.
//!
//! `tauri dev` / `cargo run` put 一点 in a Windows Job with
//! `KILL_ON_JOB_CLOSE`. A normal `Command::spawn` child joins that job and is
//! killed when the dev process exits. Re-parenting onto the desktop shell
//! (`explorer.exe`) makes launched apps independent.

/// Open a path, URL, URI (`ms-settings:`), or bare app name (`notepad`).
pub fn open_detached(target: &str) -> Result<(), String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("目标不能为空".into());
    }
    #[cfg(windows)]
    {
        windows_open(target)
    }
    #[cfg(not(windows))]
    {
        open::that(target).map_err(|e| format!("无法打开: {e}"))
    }
}

/// Spawn `program args...` outside the current process job.
pub fn spawn_detached(program: &str, args: &[&str]) -> Result<(), String> {
    let program = program.trim();
    if program.is_empty() {
        return Err("程序为空".into());
    }
    #[cfg(windows)]
    {
        windows_spawn(program, args)
    }
    #[cfg(not(windows))]
    {
        let mut cmd = std::process::Command::new(program);
        cmd.args(args);
        cmd.spawn().map(|_| ()).map_err(|e| format!("无法启动: {e}"))
    }
}

#[cfg(windows)]
fn windows_open(target: &str) -> Result<(), String> {
    let comspec = std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());
    let cmdline = format!(
        "cmd.exe /C start \"\" {}",
        quote_for_cmd(target)
    );
    if create_under_shell(Some(comspec.as_str()), &cmdline).is_ok() {
        return Ok(());
    }
    cmd_start_fallback(target)
}

#[cfg(windows)]
fn windows_spawn(program: &str, args: &[&str]) -> Result<(), String> {
    let mut cmdline = quote_for_cmd(program);
    for arg in args {
        cmdline.push(' ');
        cmdline.push_str(&quote_for_cmd(arg));
    }
    if create_under_shell(Some(program), &cmdline).is_ok() {
        return Ok(());
    }
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
    };
    std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_BREAKAWAY_FROM_JOB | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法启动: {e}"))
}

#[cfg(windows)]
fn cmd_start_fallback(target: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
    };
    match std::process::Command::new("cmd")
        .args(["/C", "start", "", target])
        .creation_flags(CREATE_BREAKAWAY_FROM_JOB | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(_) => return Ok(()),
        Err(_) => {}
    }
    open::that(target).map_err(|e| format!("无法打开: {e}"))
}

fn quote_for_cmd(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
    out
}

#[cfg(windows)]
fn create_under_shell(application: Option<&str>, command_line: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::io::FromRawHandle;
    use std::os::windows::io::OwnedHandle;
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList,
        OpenProcess, UpdateProcThreadAttribute, CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP,
        CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT, PROCESS_CREATE_PROCESS, PROCESS_INFORMATION,
        PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, STARTUPINFOEXW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

    unsafe {
        let hwnd = GetShellWindow();
        if hwnd.is_null() {
            return Err("未找到桌面进程".into());
        }
        let mut explorer_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut explorer_pid);
        if explorer_pid == 0 {
            return Err("未找到桌面进程".into());
        }
        let parent = OpenProcess(PROCESS_CREATE_PROCESS, 0, explorer_pid);
        let invalid = -1isize as HANDLE;
        if parent.is_null() || parent == invalid {
            return Err(format!("无法打开桌面进程: {}", GetLastError()));
        }
        let parent = OwnedHandle::from_raw_handle(parent as _);

        let mut attr_size: usize = 0;
        let _ = InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut attr_size);
        if attr_size == 0 {
            return Err("初始化进程属性失败".into());
        }
        let mut attr_buf = vec![0u8; attr_size];
        let attr_list = attr_buf.as_mut_ptr().cast();
        if InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) == 0 {
            return Err(format!("初始化进程属性失败: {}", GetLastError()));
        }

        let mut parent_handle: HANDLE = parent.as_raw_handle() as HANDLE;
        let updated = UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
            &mut parent_handle as *mut HANDLE as *mut _,
            std::mem::size_of::<HANDLE>(),
            ptr::null_mut(),
            ptr::null_mut(),
        );
        if updated == 0 {
            DeleteProcThreadAttributeList(attr_list);
            return Err(format!("设置父进程失败: {}", GetLastError()));
        }

        let mut si: STARTUPINFOEXW = std::mem::zeroed();
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.lpAttributeList = attr_list;

        let app_wide = application.map(|p| {
            std::ffi::OsStr::new(p)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        });
        let mut cmd_wide: Vec<u16> = std::ffi::OsStr::new(command_line)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let flags = EXTENDED_STARTUPINFO_PRESENT
            | CREATE_NEW_PROCESS_GROUP
            | CREATE_NO_WINDOW
            | CREATE_BREAKAWAY_FROM_JOB;
        let ok = CreateProcessW(
            app_wide
                .as_ref()
                .map(|v| v.as_ptr())
                .unwrap_or(ptr::null()),
            cmd_wide.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            flags,
            ptr::null(),
            ptr::null(),
            &si.StartupInfo,
            &mut pi,
        );
        DeleteProcThreadAttributeList(attr_list);
        if ok == 0 {
            return Err(format!("无法启动: {}", GetLastError()));
        }
        if !pi.hThread.is_null() && pi.hThread != invalid {
            let _ = CloseHandle(pi.hThread);
        }
        if !pi.hProcess.is_null() && pi.hProcess != invalid {
            let _ = CloseHandle(pi.hProcess);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::quote_for_cmd;

    #[test]
    fn quotes_paths_and_doubles_inner_quotes() {
        assert_eq!(quote_for_cmd(r"C:\Program Files\a.exe"), r#""C:\Program Files\a.exe""#);
        assert_eq!(quote_for_cmd(r#"say "hi""#), r#""say ""hi""""#);
        assert_eq!(quote_for_cmd("https://linux.do/?a=1&b=2"), r#""https://linux.do/?a=1&b=2""#);
    }
}

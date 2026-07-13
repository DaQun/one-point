//! Windows HKCU Run registry helpers for launch-on-startup.

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "FuGuang";

/// Whether the `FuGuang` Run value is present under HKCU.
pub fn is_launch_on_startup() -> Result<bool, String> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = match hkcu.open_subkey(RUN_SUBKEY) {
            Ok(k) => k,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(format!("打开 Run 注册表失败: {e}")),
        };
        match key.get_value::<String, _>(VALUE_NAME) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(format!("读取开机启动项失败: {e}")),
        }
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}

/// Enable or disable launch on login via HKCU Run value `FuGuang` = current exe path.
pub fn set_launch_on_startup(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(RUN_SUBKEY)
            .map_err(|e| format!("创建/打开 Run 注册表失败: {e}"))?;

        if enabled {
            let exe = std::env::current_exe().map_err(|e| format!("获取程序路径失败: {e}"))?;
            // Quote path so spaces in Program Files etc. work under Run.
            let path = format!("\"{}\"", exe.to_string_lossy());
            key.set_value(VALUE_NAME, &path)
                .map_err(|e| format!("写入开机启动项失败: {e}"))?;
        } else {
            match key.delete_value(VALUE_NAME) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("删除开机启动项失败: {e}")),
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("开机启动仅支持 Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_launch_on_startup_does_not_panic() {
        // Registry may or may not have the value; only check the call succeeds.
        let _ = is_launch_on_startup();
    }
}

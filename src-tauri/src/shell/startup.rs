//! Windows HKCU Run registry helpers for launch-on-startup.

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "OnePoint";
const LEGACY_VALUE_NAME: &str = "FuGuang";

/// Whether the `OnePoint` Run value is present under HKCU.
///
/// The old `FuGuang` value is still treated as enabled so existing installs do
/// not silently lose their startup setting after the display-name change.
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

        for name in [VALUE_NAME, LEGACY_VALUE_NAME] {
            match key.get_value::<String, _>(name) {
                Ok(_) => return Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("读取开机启动项失败: {e}")),
            }
        }
        Ok(false)
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}

/// Enable or disable launch on login via HKCU Run value `OnePoint`.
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
            let path = format!("\"{}\"", exe.to_string_lossy());
            key.set_value(VALUE_NAME, &path)
                .map_err(|e| format!("写入开机启动项失败: {e}"))?;
            delete_run_value_if_present(&key, LEGACY_VALUE_NAME)?;
        } else {
            delete_run_value_if_present(&key, VALUE_NAME)?;
            delete_run_value_if_present(&key, LEGACY_VALUE_NAME)?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("开机启动仅支持 Windows".into())
    }
}

#[cfg(windows)]
fn delete_run_value_if_present(key: &winreg::RegKey, name: &str) -> Result<(), String> {
    match key.delete_value(name) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("删除开机启动项失败: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_launch_on_startup_does_not_panic() {
        let _ = is_launch_on_startup();
    }
}

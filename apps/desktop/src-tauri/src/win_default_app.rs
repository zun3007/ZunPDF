//! Windows per-user Default Apps registration (`HKCU\Software\RegisteredApplications` + Capabilities).

use std::path::Path;

/// Format the shell `open` command string for associating `.pdf` files with this executable.
#[must_use]
pub fn build_open_command(exe_path: &Path) -> String {
    format!("\"{}\" \"%1\"", exe_path.display())
}

/// Format the `DefaultIcon` / `ApplicationIcon` string pointing to resource index 0 of the executable.
#[must_use]
pub fn build_icon_value(exe_path: &Path) -> String {
    format!("{},0", exe_path.display())
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win32_reg {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    use windows::core::{HSTRING, PCWSTR};

    use super::{build_icon_value, build_open_command};

    const APP_DESC: &str = "ZunPDF - Fast, private PDF viewer, editor & signer";

    struct RegKeyGuard(HKEY);

    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` was opened via `RegCreateKeyExW` and is owned uniquely by `RegKeyGuard`.
                unsafe {
                    let _ = RegCloseKey(self.0);
                }
            }
        }
    }

    fn to_utf16z_bytes(value: &str) -> Vec<u8> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn set_hkcu_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
        let mut hkey = HKEY::default();
        let subkey_h = HSTRING::from(subkey);
        // SAFETY: `subkey_h` is valid NUL-terminated UTF-16 and `hkey` points to writable stack storage.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &subkey_h,
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &raw mut hkey,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW({subkey}) failed: {status:?}"));
        }
        let _guard = RegKeyGuard(hkey);
        let name_h = value_name.map(HSTRING::from);
        let name_pcw = name_h
            .as_ref()
            .map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
        let bytes = to_utf16z_bytes(data);
        // SAFETY: `hkey` is open with `KEY_SET_VALUE`, `name_pcw` is null or NUL-terminated UTF-16, and `bytes` is NUL-terminated UTF-16.
        let set_status = unsafe { RegSetValueExW(hkey, name_pcw, None, REG_SZ, Some(&bytes)) };
        if set_status != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW({subkey}) failed: {set_status:?}"));
        }
        Ok(())
    }

    pub fn register_exe_path(exe: &Path) -> Result<(), String> {
        let exe_name = exe
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "Cannot resolve executable file name".to_string())?;
        let open_cmd = build_open_command(exe);
        let icon = build_icon_value(exe);
        let app_key = format!("Software\\Classes\\Applications\\{exe_name}");
        let app_types_key = format!("{app_key}\\SupportedTypes");
        let app_cmd_key = format!("{app_key}\\shell\\open\\command");

        let entries: [(&str, Option<&str>, &str); 14] = [
            (
                "Software\\Classes\\ZunPDF.Document",
                None,
                "ZunPDF Document",
            ),
            (
                "Software\\Classes\\ZunPDF.Document",
                Some("FriendlyTypeName"),
                "ZunPDF Document",
            ),
            (
                "Software\\Classes\\ZunPDF.Document\\DefaultIcon",
                None,
                &icon,
            ),
            (
                "Software\\Classes\\ZunPDF.Document\\Application",
                Some("ApplicationName"),
                "ZunPDF",
            ),
            (
                "Software\\Classes\\ZunPDF.Document\\Application",
                Some("ApplicationDescription"),
                APP_DESC,
            ),
            (
                "Software\\Classes\\ZunPDF.Document\\Application",
                Some("ApplicationIcon"),
                &icon,
            ),
            (
                "Software\\Classes\\ZunPDF.Document\\shell\\open",
                Some("FriendlyAppName"),
                "ZunPDF",
            ),
            (
                "Software\\Classes\\ZunPDF.Document\\shell\\open\\command",
                None,
                &open_cmd,
            ),
            (
                "Software\\Classes\\.pdf\\OpenWithProgids",
                Some("ZunPDF.Document"),
                "",
            ),
            (&app_key, Some("FriendlyAppName"), "ZunPDF"),
            (&app_types_key, Some(".pdf"), ""),
            (&app_cmd_key, None, &open_cmd),
            (
                "Software\\ZunPDF\\Capabilities",
                Some("ApplicationName"),
                "ZunPDF",
            ),
            (
                "Software\\ZunPDF\\Capabilities",
                Some("ApplicationDescription"),
                APP_DESC,
            ),
        ];
        for (subkey, name, val) in entries {
            set_hkcu_sz(subkey, name, val)?;
        }
        set_hkcu_sz(
            "Software\\ZunPDF\\Capabilities",
            Some("ApplicationIcon"),
            &icon,
        )?;
        set_hkcu_sz(
            "Software\\ZunPDF\\Capabilities\\FileAssociations",
            Some(".pdf"),
            "ZunPDF.Document",
        )?;
        set_hkcu_sz(
            "Software\\RegisteredApplications",
            Some("ZunPDF"),
            "Software\\ZunPDF\\Capabilities",
        )?;
        // SAFETY: `SHCNE_ASSOCCHANGED` with `SHCNF_IDLIST` takes null item pointers by Win32 contract.
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
        Ok(())
    }
}

/// Register the running executable under `HKCU\Software\RegisteredApplications` for Windows Default Apps.
pub fn register_current_exe() -> Result<(), String> {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        if !exe.is_file() {
            return Err("Current executable path does not exist".to_string());
        }
        win32_reg::register_exe_path(&exe)
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_windows_command_and_icon_strings_cleanly() {
        let sample = Path::new(r"C:\Program Files\ZunPDF\ZunPDF.exe");
        assert_eq!(
            build_open_command(sample),
            r#""C:\Program Files\ZunPDF\ZunPDF.exe" "%1""#
        );
        assert_eq!(
            build_icon_value(sample),
            r"C:\Program Files\ZunPDF\ZunPDF.exe,0"
        );
    }
}

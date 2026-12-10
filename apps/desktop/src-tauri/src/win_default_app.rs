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

/// Format the per-user `App Paths` subkey for an executable name.
#[must_use]
pub fn build_app_paths_key(exe_name: &str) -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe_name}")
}

/// Detect whether a legacy `PDF Document` `shell\open\command` string points to `ZunPDF`.
#[must_use]
pub fn is_legacy_zunpdf_command(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    lower.contains("zunpdf-desktop.exe") || lower.contains("\\zunpdf\\")
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win32_reg {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    };
    use windows::Win32::UI::Shell::{
        SHCNE_ASSOCCHANGED, SHCNF_FLUSH, SHCNF_IDLIST, SHChangeNotify,
    };
    use windows::core::{HSTRING, PCWSTR};

    use super::{
        build_app_paths_key, build_icon_value, build_open_command, is_legacy_zunpdf_command,
    };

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

    fn query_hkcu_sz(subkey: &str, value_name: Option<&str>) -> Option<String> {
        let mut hkey = HKEY::default();
        let subkey_h = HSTRING::from(subkey);
        // SAFETY: `subkey_h` is valid NUL-terminated UTF-16 and `hkey` receives the read-only handle.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                &subkey_h,
                None,
                KEY_QUERY_VALUE,
                &raw mut hkey,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let _guard = RegKeyGuard(hkey);
        let name_h = value_name.map(HSTRING::from);
        let name_pcw = name_h
            .as_ref()
            .map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
        let mut kind = REG_VALUE_TYPE::default();
        let mut byte_len: u32 = 0;
        // SAFETY: Initial size query for UTF-16 registry string value.
        let q1 = unsafe {
            RegQueryValueExW(
                hkey,
                name_pcw,
                None,
                Some(&raw mut kind),
                None,
                Some(&raw mut byte_len),
            )
        };
        if q1 != ERROR_SUCCESS || byte_len == 0 || kind != REG_SZ {
            return None;
        }
        let mut buf = vec![0u8; byte_len as usize];
        // SAFETY: `buf` is sized to `byte_len` bytes for `RegQueryValueExW`.
        let q2 = unsafe {
            RegQueryValueExW(
                hkey,
                name_pcw,
                None,
                Some(&raw mut kind),
                Some(buf.as_mut_ptr()),
                Some(&raw mut byte_len),
            )
        };
        if q2 != ERROR_SUCCESS {
            return None;
        }
        let (chunks, _) = buf.as_chunks::<2>();
        let u16s: Vec<u16> = chunks
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&w| w != 0)
            .collect();
        Some(String::from_utf16_lossy(&u16s))
    }

    fn is_registration_complete(open_cmd: &str, exe_str: &str, exe_name: &str) -> bool {
        let app_paths_key = build_app_paths_key(exe_name);
        let cmd_ok = query_hkcu_sz(
            "Software\\Classes\\ZunPDF.Document\\shell\\open\\command",
            None,
        )
        .as_deref()
            == Some(open_cmd);
        let reg_ok = query_hkcu_sz("Software\\RegisteredApplications", Some("ZunPDF")).as_deref()
            == Some("Software\\ZunPDF\\Capabilities");
        let cap_name_ok = query_hkcu_sz("Software\\ZunPDF\\Capabilities", Some("ApplicationName"))
            .as_deref()
            == Some("ZunPDF");
        let cap_pdf_ok = query_hkcu_sz(
            "Software\\ZunPDF\\Capabilities\\FileAssociations",
            Some(".pdf"),
        )
        .as_deref()
            == Some("ZunPDF.Document");
        let app_paths_ok = query_hkcu_sz(&app_paths_key, None).as_deref() == Some(exe_str);
        let legacy_clean = query_hkcu_sz(
            "Software\\Classes\\PDF Document\\shell\\open\\command",
            None,
        )
        .is_none_or(|cmd| !is_legacy_zunpdf_command(&cmd));
        cmd_ok && reg_ok && cap_name_ok && cap_pdf_ok && app_paths_ok && legacy_clean
    }

    fn cleanup_legacy_pdf_document_progid() {
        let Some(cmd) = query_hkcu_sz(
            "Software\\Classes\\PDF Document\\shell\\open\\command",
            None,
        ) else {
            return;
        };
        if !is_legacy_zunpdf_command(&cmd) {
            return;
        }
        let legacy_h = HSTRING::from("Software\\Classes\\PDF Document");
        // SAFETY: `legacy_h` is a valid NUL-terminated UTF-16 subkey under `HKEY_CURRENT_USER`.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &legacy_h);
        }
        if query_hkcu_sz("Software\\Classes\\.pdf", None).as_deref() == Some("PDF Document") {
            let _ = set_hkcu_sz("Software\\Classes\\.pdf", None, "ZunPDF.Document");
        }
    }

    fn write_progid_entries(exe_name: &str, open_cmd: &str, icon: &str) -> Result<(), String> {
        let app_key = format!("Software\\Classes\\Applications\\{exe_name}");
        let app_types_key = format!("{app_key}\\SupportedTypes");
        let app_cmd_key = format!("{app_key}\\shell\\open\\command");
        let entries: [(&str, Option<&str>, &str); 12] = [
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
                icon,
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
                icon,
            ),
            (
                "Software\\Classes\\ZunPDF.Document\\shell\\open",
                Some("FriendlyAppName"),
                "ZunPDF",
            ),
            (
                "Software\\Classes\\ZunPDF.Document\\shell\\open\\command",
                None,
                open_cmd,
            ),
            (
                "Software\\Classes\\.pdf\\OpenWithProgids",
                Some("ZunPDF.Document"),
                "",
            ),
            (&app_key, Some("FriendlyAppName"), "ZunPDF"),
            (&app_types_key, Some(".pdf"), ""),
            (&app_cmd_key, None, open_cmd),
        ];
        for (subkey, name, val) in entries {
            set_hkcu_sz(subkey, name, val)?;
        }
        Ok(())
    }

    pub fn register_exe_path(exe: &Path) -> Result<(), String> {
        let exe_name = exe
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "Cannot resolve executable file name".to_string())?;
        let exe_str = exe.to_string_lossy();
        let open_cmd = build_open_command(exe);
        if is_registration_complete(&open_cmd, &exe_str, exe_name) {
            return Ok(());
        }
        let icon = build_icon_value(exe);
        write_progid_entries(exe_name, &open_cmd, &icon)?;
        for (subkey, name, val) in [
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
            (
                "Software\\ZunPDF\\Capabilities",
                Some("ApplicationIcon"),
                icon.as_str(),
            ),
            (
                "Software\\ZunPDF\\Capabilities\\FileAssociations",
                Some(".pdf"),
                "ZunPDF.Document",
            ),
            (
                "Software\\RegisteredApplications",
                Some("ZunPDF"),
                "Software\\ZunPDF\\Capabilities",
            ),
        ] {
            set_hkcu_sz(subkey, name, val)?;
        }
        let app_paths_key = build_app_paths_key(exe_name);
        set_hkcu_sz(&app_paths_key, None, &exe_str)?;
        if let Some(parent_dir) = exe.parent() {
            let parent_str = parent_dir.to_string_lossy();
            set_hkcu_sz(&app_paths_key, Some("Path"), &parent_str)?;
        }
        cleanup_legacy_pdf_document_progid();
        // SAFETY: `SHCNE_ASSOCCHANGED` with `SHCNF_IDLIST | SHCNF_FLUSH` takes null item pointers by Win32 contract.
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST | SHCNF_FLUSH, None, None);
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
        assert_eq!(
            build_app_paths_key("zunpdf-desktop.exe"),
            r"Software\Microsoft\Windows\CurrentVersion\App Paths\zunpdf-desktop.exe"
        );
        assert!(is_legacy_zunpdf_command(
            r#""C:\Users\Admin\AppData\Local\ZunPDF\zunpdf-desktop.exe" "%1""#
        ));
        assert!(!is_legacy_zunpdf_command(
            r#""C:\Program Files\Foxit Reader\FoxitReader.exe" "%1""#
        ));
    }
}

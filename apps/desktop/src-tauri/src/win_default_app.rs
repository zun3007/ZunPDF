//! Windows per-user Default Apps registration (`HKCU\Software\RegisteredApplications` + Capabilities).

use std::path::{Path, PathBuf};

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

fn norm_win_prefix(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

/// Pure helper checking if `exe_path` resides inside a standard installed folder
/// (`ProgramFiles`, `%LOCALAPPDATA%\Programs`, or NSIS `currentUser` `%LOCALAPPDATA%\ZunPDF`).
#[must_use]
pub fn is_installed_location(
    exe_path: &Path,
    program_files: Option<&Path>,
    program_files_x86: Option<&Path>,
    local_programs: Option<&Path>,
) -> bool {
    let exe_norm = norm_win_prefix(exe_path);
    let local_nsis = local_programs
        .and_then(|p| p.parent())
        .map(|local_app| local_app.join("ZunPDF"));
    [
        program_files,
        program_files_x86,
        local_programs,
        local_nsis.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|root| {
        let r = norm_win_prefix(root);
        !r.is_empty() && (exe_norm == r || exe_norm.starts_with(&format!("{r}\\")))
    })
}

/// Detect whether the running executable is a portable build (never overwrite HKCU `ProgId` paths).
#[must_use]
pub fn is_portable_exe(exe_path: &Path) -> bool {
    if exe_path
        .parent()
        .is_some_and(|dir| dir.join("zunpdf-portable.flag").is_file())
    {
        return true;
    }
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let pf86 = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from);
    let local_progs = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs"));
    !is_installed_location(
        exe_path,
        pf.as_deref(),
        pf86.as_deref(),
        local_progs.as_deref(),
    )
}

/// Check whether a `UserChoice\ProgId` string identifies `ZunPDF` as the default `.pdf` handler.
#[must_use]
pub fn is_zunpdf_prog_id(prog_id: Option<&str>) -> bool {
    let Some(raw) = prog_id.map(str::trim) else {
        return false;
    };
    let lower = raw.to_ascii_lowercase();
    lower == "zunpdf.document"
        || lower == "applications\\zunpdf-desktop.exe"
        || lower.starts_with("zunpdf.")
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win32_reg {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_SUCCESS, HWND};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    };
    use windows::Win32::UI::Shell::{
        OAIF_ALLOW_REGISTRATION, OAIF_REGISTER_EXT, OPENASINFO, SHCNE_ASSOCCHANGED, SHCNF_FLUSH,
        SHCNF_IDLIST, SHChangeNotify, SHOpenWithDialog,
    };
    use windows::core::{HSTRING, PCWSTR};

    use super::{
        build_app_paths_key, build_icon_value, build_open_command, is_legacy_zunpdf_command,
        is_zunpdf_prog_id,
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
        let valid_len = (byte_len as usize).min(buf.len());
        let (chunks, _) = buf[..valid_len].as_chunks::<2>();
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

    pub fn is_default_pdf_handler() -> bool {
        let prog_id = query_hkcu_sz(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.pdf\\UserChoice",
            Some("ProgId"),
        );
        is_zunpdf_prog_id(prog_id.as_deref())
    }

    struct ComApartmentGuard(bool);

    impl Drop for ComApartmentGuard {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: Paired with `CoInitializeEx` returning `S_OK` / `S_FALSE` on the same thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    pub fn open_with_pdf_dialog(parent_hwnd: Option<isize>) -> Result<(), String> {
        // SAFETY: Initializes STA COM for the shell modal dialog on this thread if not already initialized.
        let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let _com_guard = ComApartmentGuard(com_hr.is_ok());

        let sample_name = HSTRING::from("document.pdf");
        let info = OPENASINFO {
            pcszFile: PCWSTR(sample_name.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT,
        };
        let hwnd = parent_hwnd.map(|raw| HWND(raw as *mut std::ffi::c_void));
        // SAFETY: `info` points to a stack `OPENASINFO` whose `sample_name` `HSTRING` outlives the modal call.
        let res = unsafe { SHOpenWithDialog(hwnd, &raw const info) };
        match res {
            Ok(()) => Ok(()),
            Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => Ok(()),
            Err(err) => Err(format!("SHOpenWithDialog failed: {err}")),
        }
    }
}

/// Register the running executable under `HKCU\Software\RegisteredApplications` for Windows Default Apps,
/// skipping portable launches (`zunpdf-portable.flag` or outside installed directories).
pub fn register_current_exe() -> Result<(), String> {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        if !exe.is_file() {
            return Err("Current executable path does not exist".to_string());
        }
        if is_portable_exe(&exe) {
            return Ok(());
        }
        win32_reg::register_exe_path(&exe)
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// Check if `ZunPDF` is currently selected in Windows `UserChoice` for `.pdf` files.
#[must_use]
pub fn is_default_pdf_handler() -> bool {
    #[cfg(windows)]
    {
        win32_reg::is_default_pdf_handler()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Open the native Win32 `SHOpenWithDialog` for `.pdf` registration, falling back to Windows Settings
/// (`ms-settings:defaultapps`) only on a non-canceled OS error.
pub fn open_default_pdf_picker(app: Option<&tauri::AppHandle>) -> Result<(), String> {
    #[cfg(windows)]
    {
        use tauri::Manager as _;
        let _ = register_current_exe();
        let parent_hwnd = app
            .and_then(|h| h.get_webview_window("main"))
            .and_then(|w| w.hwnd().ok())
            .map(|h| h.0 as isize);
        match win32_reg::open_with_pdf_dialog(parent_hwnd) {
            Ok(()) => Ok(()),
            Err(dialog_err) => {
                if let Some(handle) = app {
                    use tauri_plugin_opener::OpenerExt as _;
                    handle
                        .opener()
                        .open_url(
                            "ms-settings:defaultapps?registeredAppUser=ZunPDF",
                            None::<&str>,
                        )
                        .or_else(|_| {
                            handle
                                .opener()
                                .open_url("ms-settings:defaultapps", None::<&str>)
                        })
                        .map_err(|e| format!("{dialog_err}; fallback failed: {e}"))
                } else {
                    Err(dialog_err)
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = app;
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

//! Opt-in, per-user "Open with" registration. Windows owns the default choice.
use std::{io, path::Path};
use windows_sys::Win32::System::Registry::*;

fn entries(exe: &Path) -> Vec<(String, String, String)> {
    let prog_id = "TianMark.Markdown";
    let class = format!(r"Software\Classes\{prog_id}");
    let path = exe.to_string_lossy();
    let mut values = vec![
        (class.clone(), "".into(), "Markdown · TianMark".into()),
        (
            format!(r"{class}\DefaultIcon"),
            "".into(),
            format!("\"{path}\",0"),
        ),
        (
            format!(r"{class}\shell\open\command"),
            "".into(),
            format!("\"{path}\" \"%1\""),
        ),
    ];
    for ext in [".md", ".markdown", ".mdown"] {
        values.push((
            format!(r"Software\Classes\{ext}\OpenWithProgids"),
            prog_id.into(),
            String::new(),
        ));
    }
    values
}
pub fn register() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    for (key, name, value) in entries(&exe) {
        let path = wide(&key);
        let name = wide(&name);
        let value = wide(&value);
        let mut handle = std::ptr::null_mut();
        // All strings are NUL-terminated UTF-16 and live until the handle is closed.
        unsafe {
            // A portable copy may already be registered by the user.
            // In that case leave the registry untouched.
            let mut current = vec![0u16; value.len()];
            let mut bytes = (current.len() * 2) as u32;
            if RegGetValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                current.as_mut_ptr().cast(),
                &mut bytes,
            ) == 0
                && bytes as usize == value.len() * 2
                && current == value
            {
                continue;
            }
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut handle,
                std::ptr::null_mut(),
            );
            if status != 0 {
                let err = io::Error::from_raw_os_error(status as i32);
                return Err(io::Error::new(err.kind(), format!("{key} — {err}")));
            }
            let status = RegSetValueExW(
                handle,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            );
            RegCloseKey(handle);
            if status != 0 {
                let err = io::Error::from_raw_os_error(status as i32);
                return Err(io::Error::new(err.kind(), format!("{key} — {err}")));
            }
        }
    }
    Ok(())
}
pub fn choose_default() -> io::Result<()> {
    register()?;
    let system = std::env::var_os("WINDIR").ok_or(io::ErrorKind::NotFound)?;
    std::process::Command::new(Path::new(&system).join("explorer.exe"))
        .arg("ms-settings:defaultapps")
        .spawn()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_paths_and_leaves_defaults_untouched() {
        let list = entries(Path::new(r"D:\文 档\TianMark.exe"));
        assert!(list
            .iter()
            .all(|(path, _, _)| path.starts_with(r"Software\Classes\")));
        assert!(list
            .iter()
            .any(|(_, _, data)| data == "\"D:\\文 档\\TianMark.exe\" \"%1\""));
        assert_eq!(
            list.iter()
                .filter(|(k, _, _)| k.ends_with("OpenWithProgids"))
                .count(),
            3
        );
        assert!(!list
            .iter()
            .any(|(k, _, _)| k.contains("UserChoice") || k.ends_with(".md") || k.contains(".txt")));
    }
}

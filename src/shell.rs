use std::path::Path;
use std::process::Command;

pub fn validate_deletion(root: &Path, path: &Path, is_dir: bool) -> std::io::Result<()> {
    let changed = || std::io::Error::other("элемент изменился после сканирования. Обновите дерево");
    let relative = path.strip_prefix(root).map_err(|_| changed())?;
    if relative.as_os_str().is_empty() {
        return Err(changed());
    }
    for ancestor in path.ancestors() {
        let metadata = std::fs::symlink_metadata(ancestor)?;
        if metadata.is_symlink() || (ancestor == path && metadata.is_dir() != is_dir) {
            return Err(changed());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err(changed());
            }
        }
        if ancestor == root {
            break;
        }
    }
    Ok(())
}

#[allow(dead_code)]
pub const MENU_TEXT: &str = "Просмотреть дерево весов";

// ---------- Открыть расположение / открыть ----------

#[cfg(windows)]
pub fn open_location(path: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn();
}
#[cfg(not(windows))]
pub fn open_location(path: &Path) {
    let dir = path.parent().unwrap_or(path);
    let _ = Command::new("xdg-open").arg(dir).spawn();
}

#[cfg(windows)]
pub fn open_item(path: &Path) {
    let _ = Command::new("explorer").arg(path).spawn();
}
#[cfg(not(windows))]
pub fn open_item(path: &Path) {
    let _ = Command::new("xdg-open").arg(path).spawn();
}

// ---------- Контекстное меню проводника (HKCU — права администратора не нужны) ----------

#[cfg(windows)]
mod imp {
    use super::MENU_TEXT;
    use std::io::{self, ErrorKind};
    use std::path::PathBuf;
    use winreg::{enums::*, RegKey};

    // (ключ, аргумент): Directory — ПКМ по папке, Background — ПКМ по пустому месту в папке, Drive — по диску.
    // Все программы хаба живут в одном подменю «ThodHUB», а не отдельными пунктами.
    const KEYS: [(&str, &str); 3] = [
        (
            r"Software\Classes\Directory\shell\ThodHUB\shell\ThodTree",
            "%1",
        ),
        (
            r"Software\Classes\Directory\Background\shell\ThodHUB\shell\ThodTree",
            "%V",
        ),
        (
            r"Software\Classes\Drive\shell\ThodHUB\shell\ThodTree",
            "%1",
        ),
    ];
    const GROUPS: [&str; 3] = [
        r"Software\Classes\Directory\shell\ThodHUB",
        r"Software\Classes\Directory\Background\shell\ThodHUB",
        r"Software\Classes\Drive\shell\ThodHUB",
    ];
    const LEGACY_KEYS: [&str; 3] = [
        r"Software\Classes\Directory\shell\ThodTree",
        r"Software\Classes\Directory\Background\shell\ThodTree",
        r"Software\Classes\Drive\shell\ThodTree",
    ];
    const GROUP: &str = "ThodHUB";
    const GROUP_MARKER: &str = "ThodHubGroup";
    const OWNER: &str = "ThodProd.ThodTree";
    const OWNER_VALUE: &str = "ThodTreeOwner";

    fn ensure_group(hkcu: &RegKey, base: &str) -> io::Result<()> {
        if let Ok(key) = hkcu.open_subkey(base) {
            if key.open_subkey("command").is_ok() {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    format!("Раздел меню занят: {base}"),
                ));
            }
            let ours = key.get_value::<u32, _>(GROUP_MARKER).is_ok_and(|value| value == 1);
            if ours {
                return Ok(());
            }
        }
        let (key, _) = hkcu.create_subkey(base)?;
        key.set_value(GROUP_MARKER, &1_u32)?;
        key.set_value("MUIVerb", &GROUP)?;
        key.set_value("SubCommands", &"")?;
        Ok(())
    }

    fn disabled_marker() -> io::Result<PathBuf> {
        Ok(crate::settings::data_dir()?.join("explorer-menu.disabled"))
    }

    fn register() -> io::Result<()> {
        let exe = std::env::current_exe()?.to_string_lossy().into_owned();
        let launcher = std::env::var_os("THODHUB_LAUNCHER").map(PathBuf::from);
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (base, _) in KEYS {
            match hkcu.open_subkey(base) {
                Ok(key) if !owned(&key) => {
                    return Err(io::Error::new(
                        ErrorKind::AlreadyExists,
                        format!("Ключ занят: {base}"),
                    ));
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        for group in GROUPS {
            ensure_group(&hkcu, group)?;
        }
        for (base, arg) in KEYS {
            let (k, _) = hkcu.create_subkey(base)?;
            k.set_value(OWNER_VALUE, &OWNER)?;
            k.set_value("", &MENU_TEXT)?;
            k.set_value("Icon", &format!("\"{exe}\",0"))?;
            k.set_value("MultiSelectModel", &"Single")?;
            let (c, _) = k.create_subkey("command")?;
            // Завершающая точка защищает кавычку после пути к корню диска.
            let command = match &launcher {
                Some(hub) => format!(
                    "\"{}\" --launch thodtree --target \"{arg}\\.\"",
                    hub.display()
                ),
                None => format!("\"{exe}\" --target \"{arg}\\.\""),
            };
            c.set_value("", &command)?;
        }
        remove_legacy(&hkcu)?;
        Ok(())
    }

    fn remove_legacy(hkcu: &RegKey) -> io::Result<()> {
        for base in LEGACY_KEYS {
            match hkcu.open_subkey(base) {
                Ok(key) if owned(&key) => {
                    drop(key);
                    absent_ok(hkcu.delete_subkey_all(base))?;
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub fn cleanup() -> io::Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (base, _) in KEYS {
            match hkcu.open_subkey(base) {
                Ok(key) if owned(&key) => {
                    drop(key);
                    absent_ok(hkcu.delete_subkey_all(base))?;
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        remove_legacy(&hkcu)?;
        for group in GROUPS {
            remove_empty_group(&hkcu, group)?;
        }
        Ok(())
    }

    fn remove_empty_group(hkcu: &RegKey, group: &str) -> io::Result<()> {
        let Ok(key) = hkcu.open_subkey(group) else {
            return Ok(());
        };
        let empty = key
            .open_subkey("shell")
            .map(|shell| shell.enum_keys().flatten().next().is_none())
            .unwrap_or(true);
        if empty && key.get_value::<u32, _>(GROUP_MARKER).is_ok_and(|value| value == 1) {
            drop(key);
            absent_ok(hkcu.delete_subkey_all(group))?;
        }
        Ok(())
    }

    pub fn configure() -> io::Result<()> {
        if disabled_marker()?.try_exists()? {
            cleanup()
        } else {
            register()
        }
    }

    pub fn set_enabled(enabled: bool) -> io::Result<()> {
        let marker = disabled_marker()?;
        if enabled {
            register()?;
            absent_ok(std::fs::remove_file(marker))
        } else {
            std::fs::create_dir_all(marker.parent().expect("каталог данных ThodTree"))?;
            std::fs::write(marker, [])?;
            cleanup()
        }
    }

    pub fn is_registered() -> bool {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        KEYS.iter().all(|(base, _)| {
            hkcu.open_subkey(base).is_ok_and(|k| {
                owned(&k)
                    && k.open_subkey("command")
                        .and_then(|c| c.get_value::<String, _>(""))
                        .is_ok_and(|v| !v.is_empty())
            })
        })
    }

    fn owned(key: &RegKey) -> bool {
        key.get_value::<String, _>(OWNER_VALUE)
            .is_ok_and(|value| value == OWNER)
    }

    fn absent_ok(result: io::Result<()>) -> io::Result<()> {
        result.or_else(|e| {
            if e.kind() == ErrorKind::NotFound {
                Ok(())
            } else {
                Err(e)
            }
        })
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn set_enabled(_: bool) -> std::io::Result<()> {
        Err(std::io::Error::other("только для Windows"))
    }
    pub fn cleanup() -> std::io::Result<()> {
        Ok(())
    }
    pub fn configure() -> std::io::Result<()> {
        Ok(())
    }
    pub fn is_registered() -> bool {
        false
    }
}

pub use imp::{cleanup, configure, is_registered, set_enabled};

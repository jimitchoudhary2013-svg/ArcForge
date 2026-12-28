use super::{Hive, Pc, Registry};
use std::path::PathBuf;
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
};
use winreg::RegKey;

const DRIVE_FIXED: u32 = 3;

pub(super) fn this_pc() -> Pc {
    let folder = |name: &str, fallback: &str| {
        std::env::var_os(name).map_or_else(|| PathBuf::from(fallback), PathBuf::from)
    };
    let user = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\Default".into());

    Pc::new(
        folder("ProgramData", r"C:\ProgramData"),
        vec![
            // Set to the 64-bit folder even inside a 32-bit program.
            folder("ProgramW6432", r"C:\Program Files"),
            folder("ProgramFiles(x86)", r"C:\Program Files (x86)"),
        ],
        folder("LOCALAPPDATA", &format!(r"{user}\AppData\Local")),
        folder("APPDATA", &format!(r"{user}\AppData\Roaming")),
        fixed_drives(),
        Box::new(WindowsRegistry),
    )
}

fn fixed_drives() -> Vec<PathBuf> {
    // SAFETY: takes no arguments and only reads.
    let present = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|index| present & (1 << index) != 0)
        .map(|index| format!("{}:\\", char::from(b'A' + index)))
        .filter(|root| {
            let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: the string is null-terminated and outlives the call.
            unsafe { GetDriveTypeW(wide.as_ptr()) == DRIVE_FIXED }
        })
        .map(PathBuf::from)
        .collect()
}

struct WindowsRegistry;

impl WindowsRegistry {
    fn open(hive: Hive, path: &str) -> impl Iterator<Item = RegKey> + '_ {
        let (root, views): (_, &[u32]) = match hive {
            Hive::LocalMachine => (HKEY_LOCAL_MACHINE, &[KEY_WOW64_64KEY, KEY_WOW64_32KEY]),
            Hive::CurrentUser => (HKEY_CURRENT_USER, &[0]),
        };
        views.iter().filter_map(move |view| {
            RegKey::predef(root)
                .open_subkey_with_flags(path, KEY_READ | view)
                .ok()
        })
    }
}

impl Registry for WindowsRegistry {
    fn subkeys(&self, hive: Hive, path: &str) -> Vec<String> {
        let mut names: Vec<String> = Self::open(hive, path)
            .flat_map(|key| key.enum_keys().filter_map(Result::ok).collect::<Vec<_>>())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    fn text(&self, hive: Hive, path: &str, name: &str) -> Option<String> {
        Self::open(hive, path).find_map(|key| {
            key.get_value::<String, _>(name)
                .or_else(|_| {
                    key.get_value::<u32, _>(name)
                        .map(|number| number.to_string())
                })
                .ok()
        })
    }
}

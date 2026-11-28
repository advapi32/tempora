//! Recognizes the suite folder recorded by Microsoft's Click-to-Run installer.

use std::path::Path;

#[cfg(windows)]
use super::windows_path_key;

#[cfg(windows)]
const PROGRAMS: &str = r"\root\office16\";

#[cfg(windows)]
pub(super) fn contains(path: &Path) -> bool {
    use super::registry::{Hive, Key};
    use windows_sys::Win32::System::Registry::{KEY_WOW64_32KEY, KEY_WOW64_64KEY};

    let path = windows_path_key(path);
    if !path.contains(PROGRAMS) {
        return false;
    }
    [KEY_WOW64_64KEY, KEY_WOW64_32KEY].into_iter().any(|view| {
        let Some(config) = Key::open_in_view(
            Hive::LocalMachine,
            r"SOFTWARE\Microsoft\Office\ClickToRun\Configuration",
            view,
        ) else {
            return false;
        };
        match (
            config.string("InstallationPath"),
            config.string("ProductReleaseIds"),
        ) {
            (Some(root), Some(products)) => matches_installation(&path, &root, &products),
            _ => false,
        }
    })
}

#[cfg(windows)]
pub(super) fn matches_installation(path: &str, root: &str, products: &str) -> bool {
    let root = windows_path_key(Path::new(root.trim().trim_matches('"')));
    let root = root.trim_end_matches('\\');
    let bytes = root.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && &bytes[1..3] == b":\\"
        && products.split(',').any(|id| !id.trim().is_empty())
        && path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with(PROGRAMS))
}

#[cfg(not(windows))]
pub(super) fn contains(_path: &Path) -> bool {
    false
}

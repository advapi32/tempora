//! Installer evidence from executable metadata and image headers.
use super::VersionInfo;
use std::path::Path;

#[cfg(any(windows, test))]
mod image;

/// The temporary Setup/Uninstall engine identifies itself this way even if the
/// downloaded bootstrapper was renamed.
fn description(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case("Setup/Uninstall")
}

/// A filename can corroborate metadata or a launcher header.
fn setup_filename(stem: &str) -> bool {
    stem.ends_with("setup")
        || stem
            .rsplit(['-', '_', '.', ' '])
            .find(|token| !token.is_empty() && !build_token(token))
            .is_some_and(role)
        || stem
            .strip_prefix("unins")
            .is_some_and(|id| id.len() == 3 && id.bytes().all(|byte| byte.is_ascii_digit()))
}

fn build_token(token: &str) -> bool {
    let number = token.strip_prefix('v').unwrap_or(token);
    matches!(
        token,
        "x86" | "x64" | "amd64" | "arm64" | "win32" | "win64" | "32bit" | "64bit"
    ) || (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

fn role(token: &str) -> bool {
    matches!(
        token,
        "install" | "setup" | "installer" | "uninstall" | "uninstaller"
    )
}

fn metadata_role(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.split_whitespace().next_back().is_some_and(role) || lower.ends_with("setup wizard")
}

pub(super) fn matches(path: &Path, version: Option<&VersionInfo>) -> bool {
    let file_description = version
        .and_then(|v| v.description.as_deref())
        .unwrap_or_default();
    if description(file_description) {
        return true;
    }
    let product = version
        .and_then(|v| v.product.as_deref())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let original = version
        .and_then(|v| v.original_filename.as_deref())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let original_stem = original.strip_suffix(".exe").unwrap_or(&original);
    if (stem == "msiexec" || matches!(original.as_str(), "msiexec.exe" | "msiexec.exe.mui"))
        && product
            .to_ascii_lowercase()
            .starts_with("windows installer")
    {
        return true;
    }
    let has_setup_metadata = metadata_role(file_description) || metadata_role(product);
    let has_setup_filename = setup_filename(&stem) || setup_filename(original_stem);
    if has_setup_metadata && has_setup_filename {
        return true;
    }
    #[cfg(windows)]
    match image::inspect(path) {
        Some(image::Format::Installer) => return true,
        Some(image::Format::Nsis) => {
            return has_setup_metadata || has_setup_filename;
        }
        None => {}
    }
    false
}

/// The recorded name was derived from metadata or fell back to the executable stem.
/// A file at this path today may belong to a different app.
pub(crate) fn stored(path: &str, name: &str) -> bool {
    let file = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let file = file.to_ascii_lowercase();
    let Some(stem) = file.strip_suffix(".exe") else {
        return description(name);
    };
    description(name)
        || (setup_filename(stem) && metadata_role(name) && !name.trim().eq_ignore_ascii_case(stem))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_filename_with_installer_metadata_survives_a_rename() {
        let version = VersionInfo {
            original_filename: Some("Setup.exe".into()),
            description: Some("Example Setup Wizard".into()),
            ..VersionInfo::default()
        };
        assert!(matches(Path::new("payload.exe"), Some(&version)));
        let ordinary = VersionInfo {
            description: Some("Device calibration".into()),
            ..version
        };
        assert!(!matches(
            Path::new("Display Setup-x64.exe"),
            Some(&ordinary)
        ));
        assert!(!matches(Path::new("Display Setup-x64.exe"), None));
    }

    #[test]
    fn recorded_filename_needs_a_distinct_installer_name() {
        let path = r"D:\Packages\Display Setup-x64.exe";
        assert!(stored(path, "Display Setup Wizard"));
        assert!(!stored(path, "Display Setup-x64"));
        assert!(!stored(path, "Device calibration"));
        assert!(!stored(r"D:\Packages\Setup.exe", "Setup"));
        assert!(stored(
            r"C:\Temp\is-00001.tmp\payload.tmp",
            "Setup/Uninstall"
        ));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires local positive and negative executable samples in TEMPORA_INSTALLER_FIXTURES"]
    fn classifies_real_images_with_neutral_filenames() {
        use crate::{
            model::{AppIdentity, Category},
            recognition::Recognizer,
        };
        let root =
            std::path::PathBuf::from(std::env::var_os("TEMPORA_INSTALLER_FIXTURES").unwrap());
        let mut recognizer = Recognizer::default();
        for (directory, expected) in [("positive", true), ("negative", false)] {
            let samples: Vec<_> = std::fs::read_dir(root.join(directory)).unwrap().collect();
            assert!(!samples.is_empty());
            for (index, sample) in samples.into_iter().enumerate() {
                let path = sample.unwrap().path();
                let fallback = AppIdentity {
                    key: "fixture".into(),
                    name: "Fixture".into(),
                    category: Category::Other,
                };
                assert_eq!(
                    recognizer.identify_executable(&path, fallback).is_none(),
                    expected,
                    "{directory} sample {index}"
                );
                assert_eq!(recognizer.is_packaged_installer(&path), expected);
                assert!(!stored(path.to_str().unwrap(), "Fixture"));
            }
        }
    }
}

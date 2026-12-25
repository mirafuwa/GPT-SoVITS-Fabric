//! Migrate legacy WebView2 user-data directories before WebView2 initializes.
//!
//! GSV 1.1.9 hybrid production layout (rebrand-mirafuwa-v1.md Sections 5 & 14):
//! - `tauri.conf.json` used dashless identifier `com.turingmirror.gptsovitsfabric`
//! - `local_api::manifest()` used dashed product_id `com.turingmirror.gpt-sovits-fabric`
//! - `Installation::new` hashed `{product_id}:{channel}:{normalized_exe}` (24 hex chars)
//! - `lib.rs` joined `{tauri_identifier}.{install_id}`, producing on-disk folder:
//!   `%LOCALAPPDATA%\com.turingmirror.gptsovitsfabric.<24-char-hash-of-dashed-product-id>`
//!
//! GSV 1.2.0 unifies both to dashless `com.mirafuwa.gptsovitsfabric`, so before
//! WebView2 creates the new directory we locate the exact legacy hybrid directory
//! (and fall back to the dashless-hashed variant) and move it non-destructively.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

pub const LEGACY_TAURI_IDENTIFIER: &str = "com.turingmirror.gptsovitsfabric";
pub const LEGACY_DASHED_PRODUCT_ID: &str = "com.turingmirror.gpt-sovits-fabric";
pub const LEGACY_DASHLESS_PRODUCT_ID: &str = "com.turingmirror.gptsovitsfabric";

const RENAME_MAX_ATTEMPTS: usize = 5;
const RENAME_RETRY_DELAY: Duration = Duration::from_millis(150);

fn is_transient_rename_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

fn rename_with_retry(src: &Path, dst: &Path) -> io::Result<()> {
    for attempt in 0..RENAME_MAX_ATTEMPTS {
        match fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(err)
                if attempt + 1 < RENAME_MAX_ATTEMPTS && is_transient_rename_error(&err) =>
            {
                std::thread::sleep(RENAME_RETRY_DELAY);
            }
            Err(err) => return Err(err),
        }
    }
    unreachable!("RENAME_MAX_ATTEMPTS is non-zero")
}

/// Mirrors `mirafuwa_app_protocol::discovery::Installation::new`'s 24-char install ID hash.
pub fn install_id_for(product_id: &str, channel: &str, executable: &Path) -> String {
    let path = executable.to_string_lossy().to_string();
    let normalized = if cfg!(windows) {
        path.to_lowercase()
    } else {
        path
    };
    let identity = format!("{product_id}:{channel}:{normalized}");
    hex::encode(Sha256::digest(identity.as_bytes()))[..24].to_owned()
}

/// Ordered candidate legacy directory names under `%LOCALAPPDATA%`.
/// Primary: 1.1.9 hybrid (`com.turingmirror.gptsovitsfabric.<hash(com.turingmirror.gpt-sovits-fabric)>`).
/// Secondary: dashless fallback (`com.turingmirror.gptsovitsfabric.<hash(com.turingmirror.gptsovitsfabric)>`).
pub fn legacy_dir_candidates(channel: &str, executable: &Path) -> [String; 2] {
    let hybrid_hash = install_id_for(LEGACY_DASHED_PRODUCT_ID, channel, executable);
    let dashless_hash = install_id_for(LEGACY_DASHLESS_PRODUCT_ID, channel, executable);
    [
        format!("{LEGACY_TAURI_IDENTIFIER}.{hybrid_hash}"),
        format!("{LEGACY_TAURI_IDENTIFIER}.{dashless_hash}"),
    ]
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum MigrationOutcome {
    SkippedTargetExists,
    NotFound,
    Migrated { from: PathBuf, to: PathBuf },
    Failed { from: PathBuf, error: String },
}

/// Migrate a legacy WebView2 data directory inside `local_app_data` to `new_identifier`.
/// Non-destructive: if the target already exists, skips migration.
/// Symlink-safe: refuses to move symlinked legacy entries.
pub fn migrate_in_dir(
    local_app_data: &Path,
    executable: &Path,
    channel: &str,
    new_identifier: &str,
) -> MigrationOutcome {
    let target = local_app_data.join(new_identifier);
    if fs::symlink_metadata(&target).is_ok() {
        return MigrationOutcome::SkippedTargetExists;
    }

    for candidate in legacy_dir_candidates(channel, executable) {
        if candidate == new_identifier {
            continue;
        }
        let source = local_app_data.join(&candidate);
        let meta = match fs::symlink_metadata(&source) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => {
                return MigrationOutcome::Failed {
                    from: source,
                    error: err.to_string(),
                };
            }
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            continue;
        }
        return match rename_with_retry(&source, &target) {
            Ok(()) => MigrationOutcome::Migrated {
                from: source,
                to: target,
            },
            Err(err) => MigrationOutcome::Failed {
                from: source,
                error: err.to_string(),
            },
        };
    }

    MigrationOutcome::NotFound
}

/// Runs before Tauri / WebView2 initializes. Never panics or aborts startup.
pub fn migrate_before_webview(executable: &Path, channel: &str, new_identifier: &str) {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base: Option<PathBuf> = None;

    let Some(local_app_data) = base else {
        return;
    };
    match migrate_in_dir(&local_app_data, executable, channel, new_identifier) {
        MigrationOutcome::Migrated { from, to } => {
            crate::logging::shell_log!(
                "Migrated WebView2 data directory: {} -> {}",
                from.display(),
                to.display()
            );
        }
        MigrationOutcome::Failed { from, error } => {
            crate::logging::shell_log!(
                "WebView2 data directory migration skipped ({}): {error}",
                from.display()
            );
        }
        MigrationOutcome::SkippedTargetExists | MigrationOutcome::NotFound => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirafuwa_app_protocol::discovery::Installation;

    #[test]
    fn hybrid_legacy_candidate_hashes_dashed_product_id_with_dashless_prefix() {
        let exe = PathBuf::from(r"D:\Apps\GPT-SoVITS Fabric\gpt-sovits-fabric.exe");
        let channel = "neptune";

        // Build an Installation with the exact 1.1.9 dashed product_id to prove hash parity.
        let mut legacy_manifest = crate::local_api::manifest();
        legacy_manifest.product_id = LEGACY_DASHED_PRODUCT_ID.into();
        legacy_manifest.channel = channel.into();
        let legacy_install = Installation::new(legacy_manifest, exe.clone(), exe.clone(), None);

        let [primary, secondary] = legacy_dir_candidates(channel, &exe);
        assert_eq!(
            primary,
            format!("com.turingmirror.gptsovitsfabric.{}", legacy_install.install_id)
        );
        assert!(primary.starts_with("com.turingmirror.gptsovitsfabric."));
        assert_ne!(primary, secondary);

        // Secondary hashes dashless product_id.
        let mut dashless_manifest = crate::local_api::manifest();
        dashless_manifest.product_id = LEGACY_DASHLESS_PRODUCT_ID.into();
        dashless_manifest.channel = channel.into();
        let dashless_install = Installation::new(dashless_manifest, exe.clone(), exe.clone(), None);
        assert_eq!(
            secondary,
            format!("com.turingmirror.gptsovitsfabric.{}", dashless_install.install_id)
        );
    }

    #[test]
    fn migrates_exact_1_1_9_hybrid_webview_directory_to_new_mirafuwa_directory() {
        let base = crate::testutil::scratch("webview-migration-hybrid");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let exe = PathBuf::from(r"D:\Custom Dir\GPT-SoVITS Fabric\gpt-sovits-fabric.exe");
        let channel = "neptune";
        let new_hash = install_id_for("com.mirafuwa.gptsovitsfabric", channel, &exe);
        let new_id = format!("com.mirafuwa.gptsovitsfabric.{new_hash}");
        let [legacy_hybrid, _] = legacy_dir_candidates(channel, &exe);

        let legacy_dir = base.join(&legacy_hybrid);
        let marker = legacy_dir.join("EBWebView").join("Default").join("Preferences");
        fs::create_dir_all(marker.parent().unwrap()).unwrap();
        fs::write(&marker, r#"{"saved":true}"#).unwrap();

        let outcome = migrate_in_dir(&base, &exe, channel, &new_id);
        assert_eq!(
            outcome,
            MigrationOutcome::Migrated {
                from: legacy_dir.clone(),
                to: base.join(&new_id),
            }
        );
        assert!(!legacy_dir.exists());
        assert_eq!(
            fs::read_to_string(base.join(&new_id).join("EBWebView/Default/Preferences")).unwrap(),
            r#"{"saved":true}"#
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn falls_back_to_dashless_hash_and_prefers_hybrid_when_both_exist() {
        let base = crate::testutil::scratch("webview-migration-fallback");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let exe = PathBuf::from(r"C:\Apps\GPT-SoVITS Fabric\gpt-sovits-fabric.exe");
        let channel = "neptune";
        let new_id = format!(
            "com.mirafuwa.gptsovitsfabric.{}",
            install_id_for("com.mirafuwa.gptsovitsfabric", channel, &exe)
        );
        let [hybrid_name, dashless_name] = legacy_dir_candidates(channel, &exe);

        // Only secondary exists -> migrated.
        let dashless_dir = base.join(&dashless_name);
        fs::create_dir_all(&dashless_dir).unwrap();
        fs::write(dashless_dir.join("state.txt"), "dashless").unwrap();

        let outcome = migrate_in_dir(&base, &exe, channel, &new_id);
        assert_eq!(
            outcome,
            MigrationOutcome::Migrated {
                from: dashless_dir.clone(),
                to: base.join(&new_id),
            }
        );
        assert_eq!(fs::read_to_string(base.join(&new_id).join("state.txt")).unwrap(), "dashless");

        // Reset and test precedence when both exist: hybrid wins.
        fs::remove_dir_all(base.join(&new_id)).unwrap();
        fs::create_dir_all(base.join(&hybrid_name)).unwrap();
        fs::write(base.join(&hybrid_name).join("state.txt"), "hybrid").unwrap();
        fs::create_dir_all(base.join(&dashless_name)).unwrap();
        fs::write(base.join(&dashless_name).join("state.txt"), "dashless").unwrap();

        let outcome = migrate_in_dir(&base, &exe, channel, &new_id);
        assert_eq!(
            outcome,
            MigrationOutcome::Migrated {
                from: base.join(&hybrid_name),
                to: base.join(&new_id),
            }
        );
        assert_eq!(fs::read_to_string(base.join(&new_id).join("state.txt")).unwrap(), "hybrid");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn skips_non_destructively_when_target_already_exists() {
        let base = crate::testutil::scratch("webview-migration-skip");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let exe = PathBuf::from(r"C:\Apps\GPT-SoVITS Fabric\gpt-sovits-fabric.exe");
        let channel = "neptune";
        let new_id = format!(
            "com.mirafuwa.gptsovitsfabric.{}",
            install_id_for("com.mirafuwa.gptsovitsfabric", channel, &exe)
        );
        let [hybrid_name, _] = legacy_dir_candidates(channel, &exe);

        fs::create_dir_all(base.join(&hybrid_name)).unwrap();
        fs::write(base.join(&hybrid_name).join("old.txt"), "old").unwrap();
        fs::create_dir_all(base.join(&new_id)).unwrap();
        fs::write(base.join(&new_id).join("new.txt"), "new").unwrap();

        assert_eq!(
            migrate_in_dir(&base, &exe, channel, &new_id),
            MigrationOutcome::SkippedTargetExists
        );
        assert_eq!(fs::read_to_string(base.join(&new_id).join("new.txt")).unwrap(), "new");
        assert!(base.join(&hybrid_name).join("old.txt").is_file());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn recognizes_windows_sharing_and_permission_errors_as_retryable() {
        assert!(is_transient_rename_error(&io::Error::from(
            io::ErrorKind::PermissionDenied
        )));
        assert!(is_transient_rename_error(&io::Error::from_raw_os_error(5)));
        assert!(is_transient_rename_error(&io::Error::from_raw_os_error(32)));
        assert!(is_transient_rename_error(&io::Error::from_raw_os_error(33)));
        assert!(!is_transient_rename_error(&io::Error::from(
            io::ErrorKind::NotFound
        )));
    }
}

//! Time-travel availability. Never assumes a layout: it probes the filesystem
//! and snapper's configs and reports one of three states, and the UI degrades
//! on anything but `Available`.
//!
//! The case this exists for: Btrfs snapshots stop at subvolume boundaries.
//! On a layout like `@home` with a nested `@home/<user>` subvolume, a snapper
//! config for `/home` does *not* capture `/home/<user>`. So we resolve the
//! innermost subvolume that actually holds the path, and only call it covered
//! if a snapper config names exactly that subvolume.

use kura_proto::SnapshotStatus;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const BTRFS_SUPER_MAGIC: i64 = 0x9123_683E;
/// Inode number of every Btrfs subvolume's root directory.
pub const BTRFS_FIRST_FREE_OBJECTID: u64 = 256;
pub const SNAPPER_CONFIG_DIR: &str = "/etc/snapper/configs";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapperConfig {
    pub name: String,
    pub subvolume: PathBuf,
}

pub fn is_btrfs(path: &Path) -> io::Result<bool> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut buf: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: c is a valid NUL-terminated string, buf is a valid out pointer.
    if unsafe { libc::statfs(c.as_ptr(), &mut buf) } != 0 {
        return Err(io::Error::last_os_error());
    }
    #[allow(clippy::unnecessary_cast)]
    Ok(buf.f_type as i64 == BTRFS_SUPER_MAGIC)
}

/// Innermost subvolume root containing `path` (which must be on Btrfs).
/// Walks up until a directory with inode 256; each subvolume also has its own
/// st_dev, so a device change is a boundary too.
pub fn subvolume_root(path: &Path) -> io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    let start = if path.is_dir() {
        path.clone()
    } else {
        path.parent().unwrap_or(&path).to_path_buf()
    };
    let dev = fs::metadata(&start)?.dev();
    let mut cur = start.as_path();
    loop {
        let meta = fs::metadata(cur)?;
        if meta.ino() == BTRFS_FIRST_FREE_OBJECTID {
            return Ok(cur.to_path_buf());
        }
        match cur.parent() {
            Some(parent) if fs::metadata(parent)?.dev() == dev => cur = parent,
            _ => return Ok(cur.to_path_buf()),
        }
    }
}

/// Parse snapper config files (shell-style `KEY="value"`) for SUBVOLUME=.
pub fn read_snapper_configs(dir: &Path) -> Vec<SnapperConfig> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for dent in rd.flatten() {
        let Ok(text) = fs::read_to_string(dent.path()) else {
            continue;
        };
        if let Some(subvolume) = parse_subvolume(&text) {
            out.push(SnapperConfig {
                name: dent.file_name().to_string_lossy().into_owned(),
                subvolume,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn parse_subvolume(text: &str) -> Option<PathBuf> {
    text.lines().find_map(|line| {
        let v = line.trim().strip_prefix("SUBVOLUME=")?;
        let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
        (!v.is_empty()).then(|| PathBuf::from(v))
    })
}

/// Pure decision, separated from probing so it is testable off Btrfs.
pub fn classify(
    btrfs: bool,
    subvolume: Option<PathBuf>,
    configs: &[SnapperConfig],
) -> SnapshotStatus {
    let Some(subvolume) = subvolume.filter(|_| btrfs) else {
        return SnapshotStatus::NotBtrfs;
    };
    match configs.iter().find(|c| c.subvolume == subvolume) {
        Some(c) => SnapshotStatus::Available {
            config: c.name.clone(),
            subvolume,
        },
        None => SnapshotStatus::NoConfig { subvolume },
    }
}

pub fn status(path: &Path, config_dir: &Path) -> io::Result<SnapshotStatus> {
    if !is_btrfs(path)? {
        return Ok(SnapshotStatus::NotBtrfs);
    }
    let sv = subvolume_root(path)?;
    Ok(classify(true, Some(sv), &read_snapper_configs(config_dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(name: &str, sv: &str) -> SnapperConfig {
        SnapperConfig {
            name: name.into(),
            subvolume: sv.into(),
        }
    }

    #[test]
    fn parses_snapper_config() {
        let text = "# comment\nFSTYPE=\"btrfs\"\nSUBVOLUME=\"/home\"\nALLOW_USERS=\"\"\n";
        assert_eq!(parse_subvolume(text), Some(PathBuf::from("/home")));
        assert_eq!(parse_subvolume("SUBVOLUME=/\n"), Some(PathBuf::from("/")));
        assert_eq!(parse_subvolume("FSTYPE=\"btrfs\"\n"), None);
    }

    #[test]
    fn reads_config_dir() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("root"), "SUBVOLUME=\"/\"\n").unwrap();
        fs::write(d.path().join("junk"), "nothing here\n").unwrap();
        assert_eq!(read_snapper_configs(d.path()), vec![cfg("root", "/")]);
        assert!(read_snapper_configs(Path::new("/nonexistent")).is_empty());
    }

    #[test]
    fn nested_home_subvolume_is_not_covered_by_home_config() {
        // @home mounted at /home, @home/roben nested at /home/roben.
        let configs = [cfg("root", "/"), cfg("home", "/home")];
        assert_eq!(
            classify(true, Some("/home/roben".into()), &configs),
            SnapshotStatus::NoConfig {
                subvolume: "/home/roben".into()
            }
        );
        assert_eq!(
            classify(true, Some("/home".into()), &configs),
            SnapshotStatus::Available {
                config: "home".into(),
                subvolume: "/home".into()
            }
        );
    }

    #[test]
    fn root_only_snapper_means_no_config_for_home() {
        assert_eq!(
            classify(true, Some("/home/roben".into()), &[cfg("root", "/")]),
            SnapshotStatus::NoConfig {
                subvolume: "/home/roben".into()
            }
        );
    }

    #[test]
    fn not_btrfs_wins() {
        assert_eq!(
            classify(false, Some("/".into()), &[cfg("root", "/")]),
            SnapshotStatus::NotBtrfs
        );
    }

    #[test]
    fn probing_real_fs_does_not_error() {
        let d = tempfile::tempdir().unwrap();
        let s = status(d.path(), Path::new("/nonexistent")).unwrap();
        if !is_btrfs(d.path()).unwrap() {
            assert_eq!(s, SnapshotStatus::NotBtrfs);
        }
    }
}

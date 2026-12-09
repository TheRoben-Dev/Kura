//! Sidebar data: the user's places, mounted devices and a folder's git state.
//! All read-only and cheap; the UI calls these on start and on demand.

use kura_proto::{Device, GitStatus, Place};
use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/".into())
}

/// `XDG_*_DIR="$HOME/..."` lines from user-dirs.dirs.
pub fn parse_user_dirs(text: &str, home: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let Some(key) = k.strip_prefix("XDG_").and_then(|k| k.strip_suffix("_DIR")) else {
            continue;
        };
        let v = v.trim().trim_matches('"');
        let path = match v.strip_prefix("$HOME") {
            Some(rest) => home.join(rest.trim_start_matches('/')),
            None if v.starts_with('/') => PathBuf::from(v),
            None => continue,
        };
        out.insert(key.to_ascii_lowercase(), path);
    }
    out
}

/// Home, the XDG user dirs that exist and differ from home, and Trash.
pub fn places() -> Vec<Place> {
    let home = home();
    let cfg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let dirs = fs::read_to_string(cfg.join("user-dirs.dirs"))
        .map(|t| parse_user_dirs(&t, &home))
        .unwrap_or_default();
    let mut out = vec![Place {
        id: "home".into(),
        name: "Home".into(),
        path: home.clone(),
    }];
    for (id, fallback) in [
        ("desktop", "Desktop"),
        ("documents", "Documents"),
        ("download", "Downloads"),
        ("pictures", "Pictures"),
        ("music", "Music"),
        ("videos", "Videos"),
    ] {
        let path = dirs.get(id).cloned().unwrap_or_else(|| home.join(fallback));
        if path != home && path.is_dir() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| fallback.into());
            out.push(Place {
                id: id.into(),
                name,
                path,
            });
        }
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    out.push(Place {
        id: "trash".into(),
        name: "Trash".into(),
        path: data.join("Trash/files"),
    });
    out
}

const REAL_FS: &[&str] = &[
    "btrfs", "ext4", "ext3", "xfs", "f2fs", "vfat", "exfat", "ntfs3", "ntfs", "fuseblk", "zfs",
    "bcachefs",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Mount {
    pub dev: String,
    pub mount_point: PathBuf,
    pub fstype: String,
    pub source: String,
}

fn unescape(s: &str) -> String {
    // mountinfo escapes space, tab, newline and backslash as \ooo.
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            out.push(u8::from_str_radix(&s[i + 1..i + 4], 8).unwrap_or(b'?'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_mountinfo(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|l| {
            let (pre, post) = l.split_once(" - ")?;
            let pre: Vec<&str> = pre.split(' ').collect();
            let post: Vec<&str> = post.split(' ').collect();
            Some(Mount {
                dev: pre.get(2)?.to_string(),
                mount_point: PathBuf::from(unescape(pre.get(4)?)),
                fstype: post.first()?.to_string(),
                source: unescape(post.get(1)?),
            })
        })
        .collect()
}

/// One row per real filesystem: the shortest mount point of each device
/// (so Btrfs subvolume mounts like /home don't each get a row), plus every
/// removable-style mount under /run/media, /media or /mnt.
pub fn pick_devices(mounts: &[Mount]) -> Vec<Mount> {
    let mut best: HashMap<&str, &Mount> = HashMap::new();
    let mut extra = Vec::new();
    for m in mounts
        .iter()
        .filter(|m| REAL_FS.contains(&m.fstype.as_str()))
    {
        let mp = m.mount_point.to_string_lossy();
        if mp.starts_with("/run/media/") || mp.starts_with("/media/") || mp.starts_with("/mnt/") {
            extra.push(m.clone());
            continue;
        }
        if mp.starts_with("/boot")
            || mp.starts_with("/efi")
            || mp.starts_with("/var/")
            || mp.starts_with("/snap")
            || mp.contains("/.snapshots")
        {
            continue;
        }
        let e = best.entry(m.dev.as_str()).or_insert(m);
        if m.mount_point.as_os_str().len() < e.mount_point.as_os_str().len() {
            *e = m;
        }
    }
    let mut out: Vec<Mount> = best.into_values().cloned().collect();
    out.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    extra.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    out.extend(extra);
    out
}

fn usage(path: &Path) -> Option<(u64, u64)> {
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: valid C string and out pointer.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let frsize = s.f_frsize as u64;
    let total = s.f_blocks as u64 * frsize;
    let free = s.f_bavail as u64 * frsize;
    Some((total, total.saturating_sub(free)))
}

fn label_for(source: &str) -> Option<String> {
    let rd = fs::read_dir("/dev/disk/by-label").ok()?;
    let target = fs::canonicalize(source).ok()?;
    rd.flatten().find_map(|e| {
        (fs::canonicalize(e.path()).ok()? == target)
            .then(|| unescape(&e.file_name().to_string_lossy().replace("\\x20", " ")))
    })
}

fn hostname() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "System".into())
}

pub fn devices() -> Vec<Device> {
    let text = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    pick_devices(&parse_mountinfo(&text))
        .into_iter()
        .map(|m| {
            let (size, used) = usage(&m.mount_point).unwrap_or((0, 0));
            let mp = m.mount_point.to_string_lossy();
            let name = if mp == "/" {
                hostname()
            } else {
                label_for(&m.source).unwrap_or_else(|| {
                    m.mount_point
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| mp.to_string())
                })
            };
            let removable = mp.starts_with("/run/media/") || mp.starts_with("/media/");
            Device {
                name,
                path: m.mount_point,
                fstype: m.fstype,
                size,
                used,
                removable,
            }
        })
        .collect()
}

/// Branch and number of changed paths for the repo containing `path`, or
/// None outside a repo or without git. Bounded so a huge repo can't stall.
pub fn git_status(path: &Path) -> Option<GitStatus> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(path)
        .args([
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "--branch",
            "--untracked-files=normal",
        ])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + Duration::from_millis(1500);
    loop {
        match child.try_wait().ok()? {
            Some(st) if st.success() => break,
            Some(_) => return None,
            None if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    let toplevel = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    Some(parse_git_status(
        &out,
        PathBuf::from(String::from_utf8_lossy(&toplevel.stdout).trim()),
    ))
}

pub fn parse_git_status(out: &str, root: PathBuf) -> GitStatus {
    let mut branch = String::from("HEAD");
    let mut changed = 0;
    for l in out.lines() {
        if let Some(b) = l.strip_prefix("## ") {
            let b = b.split("...").next().unwrap_or(b);
            branch = b
                .strip_prefix("No commits yet on ")
                .unwrap_or(b)
                .to_string();
        } else if !l.is_empty() {
            changed += 1;
        }
    }
    GitStatus {
        root,
        branch,
        changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_dirs() {
        let t = "# comment\nXDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\nXDG_MUSIC_DIR=\"/data/music\"\nXDG_TEMPLATES_DIR=\"$HOME/\"\n";
        let d = parse_user_dirs(t, Path::new("/home/r"));
        assert_eq!(d["download"], PathBuf::from("/home/r/Downloads"));
        assert_eq!(d["pictures"], PathBuf::from("/home/r/Bilder"));
        assert_eq!(d["music"], PathBuf::from("/data/music"));
        assert_eq!(d["templates"], PathBuf::from("/home/r/"));
    }

    #[test]
    fn devices_dedupe_btrfs_subvolumes() {
        let mi = "\
22 1 0:25 /@ / rw,noatime shared:1 - btrfs /dev/nvme0n1p2 rw
23 22 0:25 /@home /home rw shared:2 - btrfs /dev/nvme0n1p2 rw
24 22 0:25 /@log /var/log rw shared:3 - btrfs /dev/nvme0n1p2 rw
25 22 259:1 / /boot rw shared:4 - vfat /dev/nvme0n1p1 rw
26 22 0:5 / /proc rw shared:5 - proc proc rw
27 22 8:17 / /run/media/r/VENTOY rw shared:6 - exfat /dev/sdb1 rw
28 22 8:33 / /mnt/my\\040disk rw shared:7 - ext4 /dev/sdc1 rw
";
        let picked = pick_devices(&parse_mountinfo(mi));
        let mps: Vec<_> = picked
            .iter()
            .map(|m| m.mount_point.to_string_lossy().into_owned())
            .collect();
        assert_eq!(mps, ["/", "/mnt/my disk", "/run/media/r/VENTOY"]);
    }

    #[test]
    fn git_porcelain() {
        let s = parse_git_status(
            "## main...origin/main [ahead 1]\n M a.rs\n?? new.txt\n",
            "/r".into(),
        );
        assert_eq!((s.branch.as_str(), s.changed), ("main", 2));
        let s = parse_git_status("## No commits yet on trunk\n", "/r".into());
        assert_eq!((s.branch.as_str(), s.changed), ("trunk", 0));
    }

    #[test]
    fn git_status_of_real_repo_and_non_repo() {
        let d = tempfile::tempdir().unwrap();
        assert!(git_status(d.path()).is_none());
        let ok = Command::new("git")
            .arg("-C")
            .arg(d.path())
            .args(["init", "-q", "-b", "main"])
            .status();
        if ok.is_ok_and(|s| s.success()) {
            fs::write(d.path().join("x"), "1").unwrap();
            let s = git_status(d.path()).unwrap();
            assert_eq!((s.branch.as_str(), s.changed), ("main", 1));
        }
    }
}

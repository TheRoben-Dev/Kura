//! File operations: copy, move, rename, trash, new folder, with progress,
//! cancel and an undo journal.
//!
//! Safety rules, in order of importance:
//! 1. Never overwrite. A name clash gets a free name ("a (2).txt"), and
//!    renames use RENAME_NOREPLACE, so nothing existing is ever replaced.
//! 2. Never lose a source. A cross-device move copies, fsyncs, and only then
//!    removes the source. A failed or cancelled copy leaves the source as is.
//! 3. Never leave half a file under a real name. Files are written to a
//!    hidden ".kura-partial-*" name and renamed into place once complete;
//!    on failure the partial is removed.
//! 4. Undo never deletes: undoing a copy moves the copies to the Trash.

use std::ffi::{CString, OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CHUNK: usize = 8 << 20;
const PARTIAL_PREFIX: &str = ".kura-partial-";

/// What an op did, recorded so it can be reversed.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Undo {
    /// Paths that were created by a copy.
    Copy {
        created: Vec<PathBuf>,
    },
    /// (from, to) pairs of a move.
    Move {
        moved: Vec<(PathBuf, PathBuf)>,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Trash {
        items: Vec<Trashed>,
    },
    Mkdir {
        path: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Trashed {
    pub original: PathBuf,
    pub file: PathBuf,
    pub info: PathBuf,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Progress {
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub total_items: u64,
    pub done_items: u64,
    pub current: String,
}

/// Progress sink and cancel flag for one running op.
pub struct Ctl<'a> {
    pub cancel: &'a AtomicBool,
    pub report: &'a mut dyn FnMut(&Progress),
    pub progress: Progress,
    last: Instant,
}

impl<'a> Ctl<'a> {
    pub fn new(cancel: &'a AtomicBool, report: &'a mut dyn FnMut(&Progress)) -> Self {
        Self {
            cancel,
            report,
            progress: Progress::default(),
            last: Instant::now() - Duration::from_secs(1),
        }
    }
    fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        Ok(())
    }
    fn bytes(&mut self, n: u64) {
        self.progress.done_bytes += n;
        self.tick(false);
    }
    fn item(&mut self, name: &OsStr) {
        self.progress.done_items += 1;
        self.progress.current = name.to_string_lossy().into_owned();
        self.tick(false);
    }
    /// At most ~10 reports a second, plus a final one.
    pub fn tick(&mut self, force: bool) {
        if force || self.last.elapsed() >= Duration::from_millis(100) {
            self.last = Instant::now();
            (self.report)(&self.progress);
        }
    }
}

fn cstr(p: &Path) -> io::Result<CString> {
    CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}

/// rename(2) that fails with AlreadyExists instead of replacing.
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (cstr(from)?, cstr(to)?);
    // SAFETY: valid NUL-terminated paths; AT_FDCWD for both.
    let r = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            f.as_ptr(),
            libc::AT_FDCWD,
            t.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if r == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::EINVAL) || e.raw_os_error() == Some(libc::ENOSYS) {
        // Filesystem without RENAME_NOREPLACE (some FUSE/NFS): check-then-rename.
        if to.symlink_metadata().is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        return fs::rename(from, to);
    }
    Err(e)
}

/// "name.ext" -> first free of "name (2).ext", "name (3).ext", ... in `dir`.
/// Dotfiles and names without an extension get the suffix at the end.
pub fn free_name(dir: &Path, name: &OsStr) -> PathBuf {
    let cand = dir.join(name);
    if cand.symlink_metadata().is_err() {
        return cand;
    }
    let s = name.to_string_lossy();
    let (stem, ext) = match s.rfind('.') {
        Some(i) if i > 0 => (&s[..i], &s[i..]),
        _ => (&s[..], ""),
    };
    // Keep compound archive extensions together: "x.tar.gz" -> "x (2).tar.gz".
    let (stem, ext) = match stem.strip_suffix(".tar") {
        Some(st) if !ext.is_empty() => (st, &s[st.len()..]),
        _ => (stem, ext),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| p.symlink_metadata().is_err())
        .expect("unbounded")
}

/// Walk sources once for totals, so progress has a denominator.
pub fn measure(sources: &[PathBuf]) -> (u64, u64) {
    fn walk(p: &Path, bytes: &mut u64, items: &mut u64) {
        let Ok(m) = p.symlink_metadata() else { return };
        *items += 1;
        if m.is_dir() {
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    walk(&e.path(), bytes, items);
                }
            }
        } else if m.is_file() {
            *bytes += m.len();
        }
    }
    let (mut b, mut i) = (0, 0);
    for s in sources {
        walk(s, &mut b, &mut i);
    }
    (b, i)
}

const FICLONE: libc::c_ulong = 0x4004_9409;

/// Copy file contents: reflink if the filesystem can (Btrfs, XFS: instant,
/// shares blocks), else copy_file_range in chunks, else read/write.
fn copy_data(src: &File, dst: &File, len: u64, ctl: &mut Ctl) -> io::Result<()> {
    // SAFETY: both fds are open; FICLONE takes the source fd as its argument.
    if unsafe { libc::ioctl(dst.as_raw_fd(), FICLONE as _, src.as_raw_fd()) } == 0 {
        ctl.bytes(len);
        return Ok(());
    }
    let mut use_cfr = true;
    let mut copied = 0u64;
    let mut buf = Vec::new();
    loop {
        ctl.check()?;
        let n = if use_cfr {
            // SAFETY: null offsets use and advance the fds' file positions.
            let r = unsafe {
                libc::copy_file_range(
                    src.as_raw_fd(),
                    std::ptr::null_mut(),
                    dst.as_raw_fd(),
                    std::ptr::null_mut(),
                    CHUNK,
                    0,
                )
            };
            if r < 0 {
                let e = io::Error::last_os_error();
                match e.raw_os_error() {
                    Some(libc::EXDEV | libc::ENOSYS | libc::EINVAL | libc::EOPNOTSUPP)
                        if copied == 0 =>
                    {
                        use_cfr = false;
                        continue;
                    }
                    _ => return Err(e),
                }
            }
            r as usize
        } else {
            if buf.is_empty() {
                buf = vec![0u8; 1 << 20];
            }
            let n = (&*src).read(&mut buf)?;
            (&*dst).write_all(&buf[..n])?;
            n
        };
        if n == 0 {
            return Ok(());
        }
        copied += n as u64;
        ctl.bytes(n as u64);
    }
}

fn set_times(path: &Path, meta: &fs::Metadata) {
    let ts = [
        libc::timespec {
            tv_sec: meta.atime() as _,
            tv_nsec: meta.atime_nsec() as _,
        },
        libc::timespec {
            tv_sec: meta.mtime() as _,
            tv_nsec: meta.mtime_nsec() as _,
        },
    ];
    if let Ok(c) = cstr(path) {
        // SAFETY: valid path and a 2-element timespec array.
        unsafe {
            libc::utimensat(
                libc::AT_FDCWD,
                c.as_ptr(),
                ts.as_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
    }
}

fn copy_file(src: &Path, dst: &Path, meta: &fs::Metadata, ctl: &mut Ctl) -> io::Result<()> {
    let dir = dst.parent().unwrap_or(Path::new("."));
    let mut tmp_name = OsString::from(PARTIAL_PREFIX);
    tmp_name.push(dst.file_name().unwrap_or_default());
    let tmp = free_name(dir, &tmp_name);
    let res = (|| {
        let s = File::open(src)?;
        let d = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        copy_data(&s, &d, meta.len(), ctl)?;
        d.set_permissions(fs::Permissions::from_mode(meta.mode() & 0o7777))?;
        d.sync_all()?;
        drop(d);
        set_times(&tmp, meta);
        rename_noreplace(&tmp, dst)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// Copy `src` (file, symlink or folder tree) to exactly `dst`, which must
/// not exist. On error, whatever was created under `dst` is removed.
pub fn copy_tree(src: &Path, dst: &Path, ctl: &mut Ctl) -> io::Result<()> {
    fn inner(src: &Path, dst: &Path, ctl: &mut Ctl) -> io::Result<()> {
        ctl.check()?;
        let meta = src.symlink_metadata()?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(src)?, dst)?;
        } else if ft.is_dir() {
            fs::create_dir(dst)?;
            for e in fs::read_dir(src)? {
                let e = e?;
                inner(&e.path(), &dst.join(e.file_name()), ctl)?;
            }
            fs::set_permissions(dst, fs::Permissions::from_mode(meta.mode() & 0o7777))?;
            set_times(dst, &meta);
        } else if ft.is_file() {
            copy_file(src, dst, &meta, ctl)?;
        } else {
            // Sockets, fifos, devices: skip rather than fail the whole job.
            eprintln!("kurad: skipping special file {}", src.display());
        }
        ctl.item(src.file_name().unwrap_or_default());
        Ok(())
    }
    if dst.starts_with(src) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "can't copy a folder into itself",
        ));
    }
    let r = inner(src, dst, ctl);
    if r.is_err() {
        let _ = remove_any(dst);
    }
    r
}

fn remove_any(p: &Path) -> io::Result<()> {
    match p.symlink_metadata() {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p),
        Ok(_) => fs::remove_file(p),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Copy each source into `dest_dir`. Clashes get a free name.
pub fn copy(sources: &[PathBuf], dest_dir: &Path, ctl: &mut Ctl) -> (Vec<PathBuf>, io::Result<()>) {
    let mut created = Vec::new();
    for s in sources {
        let name = s.file_name().unwrap_or_default();
        let dst = free_name(dest_dir, name);
        match copy_tree(s, &dst, ctl) {
            Ok(()) => created.push(dst),
            Err(e) => return (created, Err(e)),
        }
    }
    (created, Ok(()))
}

/// Move each source into `dest_dir`: rename when on the same filesystem,
/// else copy + fsync + remove source. Moving onto itself is a no-op.
pub fn move_into(
    sources: &[PathBuf],
    dest_dir: &Path,
    ctl: &mut Ctl,
) -> (Vec<(PathBuf, PathBuf)>, io::Result<()>) {
    let mut moved = Vec::new();
    for s in sources {
        if let Err(e) = ctl.check() {
            return (moved, Err(e));
        }
        if s.parent() == Some(dest_dir) {
            continue;
        }
        if dest_dir.starts_with(s) {
            return (
                moved,
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "can't move a folder into itself",
                )),
            );
        }
        let name = s.file_name().unwrap_or_default();
        let dst = free_name(dest_dir, name);
        match rename_noreplace(s, &dst) {
            Ok(()) => {
                let (b, _) = measure(std::slice::from_ref(&dst));
                ctl.bytes(b);
                ctl.item(name);
                moved.push((s.clone(), dst));
            }
            Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
                if let Err(e) = copy_tree(s, &dst, ctl) {
                    return (moved, Err(e));
                }
                // The copy is complete and synced; only now drop the source.
                if let Err(e) = remove_any(s) {
                    // Keep both rather than lose either; report it.
                    moved.push((s.clone(), dst));
                    return (
                        moved,
                        Err(io::Error::new(
                            e.kind(),
                            format!("copied, but could not remove the original: {e}"),
                        )),
                    );
                }
                moved.push((s.clone(), dst));
            }
            Err(e) => return (moved, Err(e)),
        }
    }
    (moved, Ok(()))
}

pub fn rename(path: &Path, new_name: &str) -> io::Result<PathBuf> {
    if new_name.is_empty() || new_name.contains('/') || new_name == "." || new_name == ".." {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a valid file name",
        ));
    }
    let to = path.parent().unwrap_or(Path::new("/")).join(new_name);
    rename_noreplace(path, &to).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            io::Error::new(e.kind(), format!("“{new_name}” already exists"))
        } else {
            e
        }
    })?;
    Ok(to)
}

pub fn mkdir(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let p = free_name(
        dir,
        OsStr::new(if name.is_empty() { "New folder" } else { name }),
    );
    fs::create_dir(&p)?;
    Ok(p)
}

// ---- Trash (freedesktop.org Trash spec 1.0) ----

fn uid() -> u32 {
    // SAFETY: getuid never fails.
    unsafe { libc::getuid() }
}

pub fn home_trash() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("Trash")
}

fn mount_root(p: &Path) -> PathBuf {
    let dev = p.symlink_metadata().map(|m| m.dev()).unwrap_or(0);
    let mut cur = p.to_path_buf();
    while let Some(parent) = cur.parent() {
        if parent.metadata().map(|m| m.dev()).unwrap_or(0) != dev {
            break;
        }
        cur = parent.to_path_buf();
    }
    cur
}

/// Trash dir for `path`: the home trash if on the same filesystem,
/// else `$topdir/.Trash-$uid`.
pub fn trash_dir_for(path: &Path) -> PathBuf {
    let home = home_trash();
    let _ = fs::create_dir_all(&home);
    let hdev = home.metadata().map(|m| m.dev());
    let pdev = path.symlink_metadata().map(|m| m.dev());
    match (hdev, pdev) {
        (Ok(a), Ok(b)) if a == b => home,
        _ => mount_root(path.parent().unwrap_or(path)).join(format!(".Trash-{}", uid())),
    }
}

/// Percent-encode a path for the Path= key (RFC 2396, keep '/').
fn encode_path(p: &Path) -> String {
    let mut out = String::new();
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~!*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn deletion_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    // SAFETY: localtime_r writes into tm.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

pub fn trash_one(path: &Path) -> io::Result<Trashed> {
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let trash = trash_dir_for(&path);
    let files = trash.join("files");
    let infos = trash.join("info");
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&infos)?;
    if trash != home_trash() {
        let _ = fs::set_permissions(&trash, fs::Permissions::from_mode(0o700));
    }
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    // Reserve the info file first (O_EXCL), as the spec requires, so two
    // trashers never pick the same name.
    let (info, file) = loop {
        let cand = free_name(&files, name);
        let base = cand.file_name().unwrap().to_owned();
        let mut info_name = base.clone();
        info_name.push(".trashinfo");
        let info = infos.join(&info_name);
        match OpenOptions::new().write(true).create_new(true).open(&info) {
            Ok(mut f) => {
                // Home trash stores absolute paths; topdir trash relative ones.
                let stored = if trash == home_trash() {
                    path.clone()
                } else {
                    let root = trash.parent().unwrap_or(Path::new("/"));
                    path.strip_prefix(root)
                        .map(Path::to_path_buf)
                        .unwrap_or(path.clone())
                };
                write!(
                    f,
                    "[Trash Info]\nPath={}\nDeletionDate={}\n",
                    encode_path(&stored),
                    deletion_date()
                )?;
                f.sync_all()?;
                break (info, cand);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    if let Err(e) = rename_noreplace(&path, &file) {
        let _ = fs::remove_file(&info);
        return Err(e);
    }
    Ok(Trashed {
        original: path,
        file,
        info,
    })
}

pub fn restore(t: &Trashed) -> io::Result<()> {
    if let Some(parent) = t.original.parent() {
        fs::create_dir_all(parent)?;
    }
    rename_noreplace(&t.file, &t.original).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            io::Error::new(
                e.kind(),
                format!("{} already exists again", t.original.display()),
            )
        } else {
            e
        }
    })?;
    let _ = fs::remove_file(&t.info);
    Ok(())
}

/// Reverse an op. Undo never deletes: copies go to the Trash.
pub fn undo(u: &Undo, ctl: &mut Ctl) -> io::Result<Option<Undo>> {
    match u {
        Undo::Copy { created } => {
            let mut items = Vec::new();
            for p in created.iter().rev() {
                if p.symlink_metadata().is_ok() {
                    items.push(trash_one(p)?);
                }
            }
            Ok(Some(Undo::Trash { items }))
        }
        Undo::Move { moved } => {
            for (from, to) in moved.iter().rev() {
                let dir = from.parent().unwrap_or(Path::new("/"));
                match rename_noreplace(to, from) {
                    Ok(()) => {}
                    Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
                        if from.symlink_metadata().is_ok() {
                            return Err(io::Error::new(
                                io::ErrorKind::AlreadyExists,
                                format!("{} exists again", from.display()),
                            ));
                        }
                        copy_tree(to, from, ctl)?;
                        remove_any(to)?;
                    }
                    Err(e) => return Err(e),
                }
                let _ = dir;
            }
            Ok(None)
        }
        Undo::Rename { from, to } => {
            rename_noreplace(to, from)?;
            Ok(None)
        }
        Undo::Trash { items } => {
            for t in items.iter().rev() {
                restore(t)?;
            }
            Ok(None)
        }
        Undo::Mkdir { path } => {
            // Only if still empty; otherwise the user has put things in it.
            fs::remove_dir(path).map_err(|e| {
                if e.raw_os_error() == Some(libc::ENOTEMPTY) {
                    io::Error::new(e.kind(), "the new folder is no longer empty")
                } else {
                    e
                }
            })?;
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn ctl_run<T>(f: impl FnOnce(&mut Ctl) -> T) -> (T, Vec<Progress>) {
        let cancel = AtomicBool::new(false);
        let mut seen = Vec::new();
        let mut rep = |p: &Progress| seen.push(p.clone());
        let mut ctl = Ctl::new(&cancel, &mut rep);
        let t = f(&mut ctl);
        ctl.tick(true);
        drop(ctl);
        (t, seen)
    }

    fn tree(root: &Path) {
        fs::create_dir_all(root.join("sub/deeper")).unwrap();
        fs::write(root.join("a.txt"), "alpha").unwrap();
        fs::write(root.join("sub/b.bin"), vec![7u8; 3 << 20]).unwrap();
        fs::write(root.join("sub/deeper/c"), "c").unwrap();
        fs::set_permissions(root.join("a.txt"), fs::Permissions::from_mode(0o640)).unwrap();
        symlink("a.txt", root.join("link")).unwrap();
    }

    fn same(a: &Path, b: &Path) {
        let (ma, mb) = (a.symlink_metadata().unwrap(), b.symlink_metadata().unwrap());
        assert_eq!(ma.file_type(), mb.file_type(), "{}", a.display());
        if ma.is_file() {
            assert_eq!(fs::read(a).unwrap(), fs::read(b).unwrap());
            assert_eq!(ma.mode() & 0o7777, mb.mode() & 0o7777);
            assert_eq!(ma.mtime(), mb.mtime());
        } else if ma.file_type().is_symlink() {
            assert_eq!(fs::read_link(a).unwrap(), fs::read_link(b).unwrap());
        } else if ma.is_dir() {
            let mut na: Vec<_> = fs::read_dir(a)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            let mut nb: Vec<_> = fs::read_dir(b)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            na.sort();
            nb.sort();
            assert_eq!(na, nb);
            for n in na {
                same(&a.join(&n), &b.join(&n));
            }
        }
    }

    #[test]
    fn free_names() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        assert_eq!(free_name(p, OsStr::new("a.txt")), p.join("a.txt"));
        for n in ["a.txt", "a (2).txt", ".bashrc", "noext", "x.tar.gz"] {
            fs::write(p.join(n), "").unwrap();
        }
        assert_eq!(free_name(p, OsStr::new("a.txt")), p.join("a (3).txt"));
        assert_eq!(free_name(p, OsStr::new(".bashrc")), p.join(".bashrc (2)"));
        assert_eq!(free_name(p, OsStr::new("noext")), p.join("noext (2)"));
        assert_eq!(free_name(p, OsStr::new("x.tar.gz")), p.join("x (2).tar.gz"));
    }

    #[test]
    fn copy_tree_preserves_everything_and_reports_progress() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        tree(&src);
        let dest = d.path().join("dest");
        fs::create_dir(&dest).unwrap();
        let ((created, r), seen) = ctl_run(|c| {
            c.progress.total_bytes = measure(std::slice::from_ref(&src)).0;
            copy(std::slice::from_ref(&src), &dest, c)
        });
        r.unwrap();
        assert_eq!(created, [dest.join("src")]);
        same(&src, &dest.join("src"));
        let last = seen.last().unwrap();
        assert_eq!(last.done_bytes, last.total_bytes);
        assert_eq!(last.done_items, 7); // root + sub + deeper + 3 files + link
                                        // No partials left behind.
        assert!(!fs::read_dir(dest.join("src/sub")).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(PARTIAL_PREFIX)));
    }

    #[test]
    fn copy_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("f.txt"), "new").unwrap();
        fs::write(b.join("f.txt"), "old").unwrap();
        let ((created, r), _) = ctl_run(|c| copy(&[a.join("f.txt")], &b, c));
        r.unwrap();
        assert_eq!(created, [b.join("f (2).txt")]);
        assert_eq!(fs::read_to_string(b.join("f.txt")).unwrap(), "old");
        assert_eq!(fs::read_to_string(b.join("f (2).txt")).unwrap(), "new");
        // Copy into the same folder = duplicate.
        let ((created, r), _) = ctl_run(|c| copy(&[b.join("f.txt")], &b, c));
        r.unwrap();
        assert_eq!(created, [b.join("f (3).txt")]);
    }

    #[test]
    fn cancelled_copy_leaves_nothing_and_source_intact() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        tree(&src);
        let dest = d.path().join("dest");
        fs::create_dir(&dest).unwrap();
        let cancel = AtomicBool::new(true);
        let mut rep = |_: &Progress| {};
        let mut ctl = Ctl::new(&cancel, &mut rep);
        let (created, r) = copy(std::slice::from_ref(&src), &dest, &mut ctl);
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(created.is_empty());
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
        assert!(src.join("sub/b.bin").exists());
    }

    #[test]
    fn copy_into_itself_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        tree(&src);
        let ((_, r), _) = ctl_run(|c| copy(std::slice::from_ref(&src), &src.join("sub"), c));
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let ((_, r), _) = ctl_run(|c| move_into(std::slice::from_ref(&src), &src.join("sub"), c));
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert!(src.join("a.txt").exists());
    }

    #[test]
    fn move_and_undo() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        tree(&src);
        let dest = d.path().join("dest");
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("a.txt"), "already here").unwrap();
        let ((moved, r), _) =
            ctl_run(|c| move_into(&[src.join("a.txt"), src.join("sub")], &dest, c));
        r.unwrap();
        assert_eq!(
            moved,
            [
                (src.join("a.txt"), dest.join("a (2).txt")),
                (src.join("sub"), dest.join("sub"))
            ]
        );
        assert_eq!(
            fs::read_to_string(dest.join("a.txt")).unwrap(),
            "already here"
        );
        assert!(!src.join("sub").exists());
        let (r, _) = ctl_run(|c| undo(&Undo::Move { moved }, c));
        r.unwrap();
        assert_eq!(fs::read_to_string(src.join("a.txt")).unwrap(), "alpha");
        assert!(src.join("sub/deeper/c").exists());
        assert!(!dest.join("sub").exists());
    }

    #[test]
    fn rename_refuses_clash_and_bad_names() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        fs::write(p.join("a"), "a").unwrap();
        fs::write(p.join("b"), "b").unwrap();
        assert_eq!(
            rename(&p.join("a"), "b").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(p.join("b")).unwrap(), "b");
        for bad in ["", "x/y", "..", "."] {
            assert_eq!(
                rename(&p.join("a"), bad).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        let to = rename(&p.join("a"), "c").unwrap();
        assert_eq!(to, p.join("c"));
        let (r, _) = ctl_run(|c| {
            undo(
                &Undo::Rename {
                    from: p.join("a"),
                    to,
                },
                c,
            )
        });
        r.unwrap();
        assert!(p.join("a").exists() && !p.join("c").exists());
    }

    #[test]
    fn mkdir_and_undo_only_when_empty() {
        let d = tempfile::tempdir().unwrap();
        let a = mkdir(d.path(), "").unwrap();
        let b = mkdir(d.path(), "").unwrap();
        assert_eq!(
            (a.file_name().unwrap(), b.file_name().unwrap()),
            (OsStr::new("New folder"), OsStr::new("New folder (2)"))
        );
        fs::write(b.join("keep"), "").unwrap();
        let (r, _) = ctl_run(|c| undo(&Undo::Mkdir { path: b.clone() }, c));
        assert!(r.is_err() && b.join("keep").exists());
        let (r, _) = ctl_run(|c| undo(&Undo::Mkdir { path: a.clone() }, c));
        r.unwrap();
        assert!(!a.exists());
    }

    // Trash tests change XDG_DATA_HOME, so they run in one test.
    #[test]
    fn trash_restore_and_undo_copy() {
        let d = tempfile::tempdir().unwrap();
        std::env::set_var("XDG_DATA_HOME", d.path().join("data"));
        let work = d.path().join("work");
        tree(&work);
        fs::write(work.join("odd name #1.txt"), "x").unwrap();

        let t1 = trash_one(&work.join("odd name #1.txt")).unwrap();
        let t2 = trash_one(&work.join("sub")).unwrap();
        let trash = d.path().join("data/Trash");
        assert_eq!(t1.file, trash.join("files/odd name #1.txt"));
        let info = fs::read_to_string(&t1.info).unwrap();
        assert!(info.starts_with("[Trash Info]\nPath="), "{info}");
        assert!(info.contains("odd%20name%20%231.txt"), "{info}");
        assert!(info.contains("DeletionDate=20"), "{info}");
        assert!(!work.join("sub").exists() && t2.file.join("deeper/c").exists());

        // Same name trashed again gets a free name in files/ and info/.
        fs::write(work.join("odd name #1.txt"), "y").unwrap();
        let t3 = trash_one(&work.join("odd name #1.txt")).unwrap();
        assert_eq!(t3.file, trash.join("files/odd name #1 (2).txt"));
        assert!(t3.info.ends_with("odd name #1 (2).txt.trashinfo"));

        let (r, _) = ctl_run(|c| {
            undo(
                &Undo::Trash {
                    items: vec![t2.clone(), t3.clone()],
                },
                c,
            )
        });
        r.unwrap();
        assert!(work.join("sub/deeper/c").exists());
        assert_eq!(
            fs::read_to_string(work.join("odd name #1.txt")).unwrap(),
            "y"
        );
        assert!(!t2.info.exists() && !t3.info.exists());
        // Restore refuses to overwrite.
        assert_eq!(
            restore(&t1).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );

        // Undo copy = copies to Trash (nothing deleted).
        let dest = d.path().join("dest");
        fs::create_dir(&dest).unwrap();
        let ((created, r), _) = ctl_run(|c| copy(&[work.join("a.txt")], &dest, c));
        r.unwrap();
        let (r, _) = ctl_run(|c| {
            undo(
                &Undo::Copy {
                    created: created.clone(),
                },
                c,
            )
        });
        let redo = r.unwrap().unwrap();
        assert!(!dest.join("a.txt").exists());
        let Undo::Trash { items } = redo else {
            panic!()
        };
        assert!(items[0].file.exists());
        assert!(work.join("a.txt").exists());
    }
}

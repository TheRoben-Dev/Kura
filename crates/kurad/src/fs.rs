//! Plain directory listing. Sorting and filtering by name happen client side;
//! paging for 100k-entry folders comes with the model work in week 2.

use kura_proto::{DirListing, Entry, EntryKind};
use std::fs::{self, FileType};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

fn kind_of(ft: FileType) -> EntryKind {
    if ft.is_symlink() {
        EntryKind::Symlink
    } else if ft.is_dir() {
        EntryKind::Dir
    } else if ft.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    }
}

pub fn list_dir(path: &Path, show_hidden: bool) -> io::Result<DirListing> {
    let mut entries = Vec::new();
    for dent in fs::read_dir(path)? {
        let dent = dent?;
        let name = dent.file_name().to_string_lossy().into_owned();
        let hidden = name.starts_with('.');
        if hidden && !show_hidden {
            continue;
        }
        // An entry can vanish between readdir and stat; skip it rather than
        // failing the whole listing.
        // DirEntry::metadata is an lstat relative to the open directory fd:
        // no path building and no symlink traversal.
        let meta = match dent.metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let kind = kind_of(meta.file_type());
        let target_kind = if kind == EntryKind::Symlink {
            fs::metadata(dent.path())
                .ok()
                .map(|m| kind_of(m.file_type()))
        } else {
            None
        };
        entries.push(Entry {
            name,
            kind,
            target_kind,
            size: meta.len(),
            mtime: meta.mtime(),
            hidden,
        });
    }
    Ok(DirListing {
        path: path.to_path_buf(),
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_files_dirs_symlinks_and_hides_dotfiles() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        fs::write(p.join("a.txt"), b"hello").unwrap();
        fs::create_dir(p.join("sub")).unwrap();
        fs::write(p.join(".hidden"), b"").unwrap();
        std::os::unix::fs::symlink(p.join("sub"), p.join("link")).unwrap();
        std::os::unix::fs::symlink(p.join("gone"), p.join("dangling")).unwrap();

        let mut l = list_dir(p, false).unwrap().entries;
        l.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<_> = l.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a.txt", "dangling", "link", "sub"]);
        assert_eq!(l[0].kind, EntryKind::File);
        assert_eq!(l[0].size, 5);
        assert_eq!(l[1].kind, EntryKind::Symlink);
        assert_eq!(l[1].target_kind, None);
        assert_eq!(l[2].target_kind, Some(EntryKind::Dir));
        assert_eq!(l[3].kind, EntryKind::Dir);

        let all = list_dir(p, true).unwrap().entries;
        assert!(all.iter().any(|e| e.name == ".hidden" && e.hidden));
    }

    #[test]
    fn missing_dir_is_not_found() {
        let err = list_dir(Path::new("/nonexistent/kura"), false).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
}

//! A sorted, paged view of one folder. kurad keeps the rows; clients only
//! ever hold the page they are showing, so a 100k-entry folder costs the QML
//! side nothing but the visible rows.

use crate::fs::list_dir;
use kura_proto::{DirView, Entry, EntryKind, Sort, SortKey};
use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};

pub struct DirModel {
    pub path: PathBuf,
    pub show_hidden: bool,
    pub sort: Sort,
    pub generation: u64,
    rows: Vec<Entry>,
    dirs: usize,
}

pub fn is_dir(e: &Entry) -> bool {
    e.kind == EntryKind::Dir
        || (e.kind == EntryKind::Symlink && e.target_kind == Some(EntryKind::Dir))
}

/// Natural-order sort key, encoded as bytes so sorting is a plain memcmp:
/// "clip9" < "clip10", case-insensitive, numbers before text. One allocation
/// per name instead of per comparison, which is what keeps 100k rows fast.
///
/// Encoding, chunk by chunk:
///   number: 0x01, digit count (u32 BE, leading zeros stripped), digits
///   text:   0x02, lowercased UTF-8, 0x00 terminator (so "a" < "ab")
/// Numbers compare by value with no parsing or overflow, at any length.
pub fn natural_key(name: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() + 8);
    let b = name.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if b[i].is_ascii_digit() {
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let digits = &b[start..i];
            let nz = digits
                .iter()
                .position(|&d| d != b'0')
                .unwrap_or(digits.len());
            let sig = &digits[nz..];
            out.push(0x01);
            out.extend_from_slice(&(sig.len() as u32).to_be_bytes());
            out.extend_from_slice(sig);
        } else {
            while i < b.len() && !b[i].is_ascii_digit() {
                i += 1;
            }
            out.push(0x02);
            let text = &name[start..i];
            if text.is_ascii() {
                out.extend(text.bytes().map(|c| c.to_ascii_lowercase()));
            } else {
                out.extend_from_slice(text.to_lowercase().as_bytes());
            }
            out.push(0x00);
        }
    }
    out
}

pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    natural_key(a).cmp(&natural_key(b)).then_with(|| a.cmp(b))
}

fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// Sort in place. Keys are computed once per row (not per comparison), which
/// is what keeps a 100k sort in the tens of milliseconds.
pub fn sort_rows(rows: &mut Vec<Entry>, sort: Sort) {
    let mut keyed: Vec<(bool, Vec<u8>, Entry)> = rows
        .drain(..)
        .map(|e| (sort.dirs_first && !is_dir(&e), natural_key(&e.name), e))
        .collect();
    // Unstable is fine: the final tie-break on the raw name makes it total.
    keyed.sort_unstable_by(|(fa, ka, a), (fb, kb, b)| {
        // Folder grouping never flips with `descending`.
        fa.cmp(fb).then_with(|| {
            let ord = match sort.key {
                SortKey::Name => Ordering::Equal,
                SortKey::Size => a.size.cmp(&b.size),
                SortKey::Modified => a.mtime.cmp(&b.mtime),
                SortKey::Type => extension(&a.name).cmp(&extension(&b.name)),
            }
            .then_with(|| ka.cmp(kb))
            .then_with(|| a.name.cmp(&b.name));
            if sort.descending {
                ord.reverse()
            } else {
                ord
            }
        })
    });
    rows.extend(keyed.into_iter().map(|(_, _, e)| e));
}

impl DirModel {
    pub fn load(path: &Path, show_hidden: bool, sort: Sort) -> io::Result<Self> {
        let mut m = Self {
            path: path.to_path_buf(),
            show_hidden,
            sort,
            generation: 0,
            rows: Vec::new(),
            dirs: 0,
        };
        m.rescan()?;
        Ok(m)
    }

    pub fn rescan(&mut self) -> io::Result<()> {
        let mut rows = list_dir(&self.path, self.show_hidden)?.entries;
        sort_rows(&mut rows, self.sort);
        self.dirs = rows.iter().filter(|e| is_dir(e)).count();
        self.rows = rows;
        self.generation += 1;
        Ok(())
    }

    pub fn set_sort(&mut self, sort: Sort) {
        self.sort = sort;
        sort_rows(&mut self.rows, sort);
        self.generation += 1;
    }

    pub fn page(&self, offset: usize, limit: usize) -> &[Entry] {
        let start = offset.min(self.rows.len());
        let end = start.saturating_add(limit).min(self.rows.len());
        &self.rows[start..end]
    }

    pub fn view(&self, handle: u64) -> DirView {
        DirView {
            handle,
            path: self.path.clone(),
            generation: self.generation,
            total: self.rows.len(),
            dirs: self.dirs,
            files: self.rows.len() - self.dirs,
            sort: self.sort,
            select_index: None,
        }
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.rows.iter().position(|e| e.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, kind: EntryKind, size: u64, mtime: i64) -> Entry {
        Entry {
            name: name.into(),
            kind,
            target_kind: None,
            size,
            mtime,
            hidden: false,
        }
    }

    fn names(rows: &[Entry]) -> Vec<&str> {
        rows.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn natural_order() {
        let mut v = vec![
            "clip10",
            "Clip9",
            "clip9",
            "a",
            "B",
            "file007",
            "file7",
            "x99999999999999999999999999999999",
            "x100",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            [
                "a",
                "B",
                "Clip9",
                "clip9",
                "clip10",
                // Equal keys fall back to byte order of the raw name.
                "file007",
                "file7",
                "x100",
                "x99999999999999999999999999999999"
            ]
        );
    }

    #[test]
    fn dirs_first_and_keys() {
        let mut link = e("Docs", EntryKind::Symlink, 4, 5);
        link.target_kind = Some(EntryKind::Dir);
        let base = vec![
            e("b.mkv", EntryKind::File, 300, 1),
            e("a.stl", EntryKind::File, 100, 3),
            e("Zeta", EntryKind::Dir, 0, 9),
            link,
            e("c.mkv", EntryKind::File, 200, 2),
        ];
        let sorted = |sort: Sort| {
            let mut r = base.clone();
            sort_rows(&mut r, sort);
            names(&r).into_iter().map(String::from).collect::<Vec<_>>()
        };
        assert_eq!(
            sorted(Sort::default()),
            ["Docs", "Zeta", "a.stl", "b.mkv", "c.mkv"]
        );
        let size_desc = Sort {
            key: SortKey::Size,
            descending: true,
            dirs_first: true,
        };
        // Folders stay on top even when descending.
        assert_eq!(
            sorted(size_desc),
            ["Docs", "Zeta", "b.mkv", "c.mkv", "a.stl"]
        );
        let modified = Sort {
            key: SortKey::Modified,
            descending: false,
            dirs_first: false,
        };
        assert_eq!(
            sorted(modified),
            ["b.mkv", "c.mkv", "a.stl", "Docs", "Zeta"]
        );
        let typ = Sort {
            key: SortKey::Type,
            ..Sort::default()
        };
        assert_eq!(sorted(typ), ["Docs", "Zeta", "b.mkv", "c.mkv", "a.stl"]);
    }

    #[test]
    fn paging_and_rescan() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..25 {
            std::fs::write(d.path().join(format!("f{i}")), b"").unwrap();
        }
        let mut m = DirModel::load(d.path(), false, Sort::default()).unwrap();
        assert_eq!(m.view(1).total, 25);
        assert_eq!(names(m.page(0, 3)), ["f0", "f1", "f2"]);
        assert_eq!(names(m.page(23, 10)), ["f23", "f24"]);
        assert!(m.page(99, 10).is_empty());
        assert_eq!(m.page(10, usize::MAX).len(), 15);
        let g = m.generation;
        std::fs::create_dir(d.path().join("dir")).unwrap();
        m.rescan().unwrap();
        assert_eq!(m.generation, g + 1);
        assert_eq!(m.view(1).dirs, 1);
        assert_eq!(m.page(0, 1)[0].name, "dir");
    }
}

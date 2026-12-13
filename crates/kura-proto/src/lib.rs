//! Wire protocol between `kurad` and its clients (Kura window, `kura` CLI,
//! launcher provider, portal backend).
//!
//! Transport: a Unix stream socket at `$XDG_RUNTIME_DIR/kura/kurad.sock`.
//! Framing: one JSON object per line (`\n`-terminated), both directions.
//! QML reads it with Quickshell's `Socket` + `SplitParser`, so keep it line-based.
//!
//! ```text
//! -> {"id":1,"method":"list_dir","params":{"path":"/home/me","show_hidden":false}}
//! <- {"id":1,"result":{"path":"/home/me","entries":[...]}}
//! <- {"id":2,"error":{"code":"not_found","message":"..."}}
//! ```

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const PROTOCOL_VERSION: u32 = 1;

/// Default socket path: `$XDG_RUNTIME_DIR/kura/kurad.sock`.
pub fn default_socket_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("kura-{}", uid())));
    base.join("kura").join("kurad.sock")
}

fn uid() -> u32 {
    // Avoid a libc dependency here; /proc/self is always ours.
    std::fs::metadata("/proc/self")
        .map(|m| std::os::unix::fs::MetadataExt::uid(&m))
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub call: Call,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    /// Liveness + version handshake.
    Ping,
    /// One directory level, unsorted; the client sorts.
    ListDir {
        path: PathBuf,
        #[serde(default)]
        show_hidden: bool,
    },
    /// Can this path have time travel, and if not, why not.
    SnapshotStatus {
        path: PathBuf,
    },
    /// Open a live, sorted view of a folder. kurad keeps the rows and watches
    /// the folder; the client pages rows in with `dir_page` and gets a
    /// `dir_changed` event when they change. Closed with `close_dir` or when
    /// the connection ends.
    OpenDir {
        path: PathBuf,
        #[serde(default)]
        show_hidden: bool,
        #[serde(default)]
        sort: Sort,
        /// Name of a row to locate (e.g. the folder just left with "up");
        /// its index comes back as `select_index`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        select: Option<String>,
    },
    /// Rows `offset..offset+limit` of an open view (fewer at the end).
    DirPage {
        handle: u64,
        offset: usize,
        limit: usize,
    },
    /// Re-sort an open view in place; answers like `open_dir`.
    SetSort {
        handle: u64,
        sort: Sort,
    },
    CloseDir {
        handle: u64,
    },
    /// Sidebar "Places": home, XDG user dirs, Trash.
    Places,
    /// Sidebar "Devices": one row per mounted real filesystem, with usage.
    Devices,
    /// Branch and changed-file count for the repo holding `path`, or null.
    GitStatus {
        path: PathBuf,
    },
    /// Start a file operation. Answers `OpStarted` at once; progress and the
    /// outcome arrive as `op_progress` / `op_done` events, sent to every
    /// connected client (so the CLI and the window see each other's ops).
    OpStart(Op),
    /// Ask a running op to stop. Whatever finished stays, and is undoable.
    OpCancel {
        op: u64,
    },
    /// Reverse the most recent undoable op. Answers `OpStarted`; fails with
    /// `not_found` when there is nothing to undo.
    Undo,
    /// Ops still running, e.g. for a window opened mid-copy.
    Ops,
}

/// A file operation. kurad never overwrites: a name clash gets a free name
/// ("a (2).txt"), and a rename onto an existing name fails.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Op {
    Copy {
        sources: Vec<PathBuf>,
        dest: PathBuf,
    },
    Move {
        sources: Vec<PathBuf>,
        dest: PathBuf,
    },
    /// freedesktop.org Trash (home trash, or `$topdir/.Trash-$uid` on other drives).
    Trash {
        paths: Vec<PathBuf>,
    },
    Rename {
        path: PathBuf,
        name: String,
    },
    /// Empty `name` means "New folder".
    Mkdir {
        dir: PathBuf,
        #[serde(default)]
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpStarted {
    pub op: u64,
    /// Short human label, e.g. "Copying 3 items to Downloads".
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OpProgress {
    pub op: u64,
    pub label: String,
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub total_items: u64,
    pub done_items: u64,
    /// Name of the item being worked on.
    pub current: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpDone {
    pub op: u64,
    pub label: String,
    /// Set when the op failed or was cancelled; what finished before stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub cancelled: bool,
    /// Where things ended up (copies, moved items, renamed or new folder),
    /// so the UI can select them.
    pub paths: Vec<PathBuf>,
    /// Whether `undo` would now reverse this op.
    pub undoable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// home, desktop, documents, download, pictures, music, videos, trash
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub path: PathBuf,
    pub fstype: String,
    /// Bytes.
    pub size: u64,
    pub used: u64,
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitStatus {
    pub root: PathBuf,
    pub branch: String,
    pub changed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
    /// File extension, then name.
    Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    #[serde(default)]
    pub key: SortKey,
    #[serde(default)]
    pub descending: bool,
    /// Folders above files regardless of key (default true).
    #[serde(default = "yes")]
    pub dirs_first: bool,
}

fn yes() -> bool {
    true
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            descending: false,
            dirs_first: true,
        }
    }
}

/// Answer to `open_dir` / `set_sort`, and the payload of `dir_changed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirView {
    pub handle: u64,
    pub path: PathBuf,
    /// Bumped on every rescan or re-sort; pages carry it so a client can drop
    /// rows fetched before a change.
    pub generation: u64,
    pub total: usize,
    pub dirs: usize,
    pub files: usize,
    pub sort: Sort,
    /// Row index of `open_dir`'s `select` name, if it was asked for and found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select_index: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirPage {
    pub handle: u64,
    pub generation: u64,
    pub offset: usize,
    pub entries: Vec<Entry>,
}

/// Unsolicited server -> client line: `{"event": "...", "params": {...}}`.
/// Never carries an `id`, which is how a client tells it from a response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", content = "params", rename_all = "snake_case")]
pub enum Event {
    /// The folder's contents changed; previously fetched pages are stale.
    DirChanged(DirView),
    /// The folder itself was deleted or moved away; the handle is closed.
    DirGone {
        handle: u64,
        path: PathBuf,
    },
    OpProgress(OpProgress),
    OpDone(OpDone),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Result(serde_json::Value),
    Error(RpcError),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    NotFound,
    PermissionDenied,
    /// Unknown or already closed `handle`.
    NoSuchHandle,
    /// The target name is taken; nothing was changed.
    AlreadyExists,
    Io,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pong {
    pub daemon: String,
    pub version: String,
    pub protocol: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    /// For symlinks: kind of the target, if it resolves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_kind: Option<EntryKind>,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub mtime: i64,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirListing {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
}

/// Whether time travel is available for a path. The UI degrades on every
/// variant except `Available`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SnapshotStatus {
    /// Not on Btrfs: no time travel, hide the feature.
    NotBtrfs,
    /// On Btrfs, but no snapper config covers the subvolume holding this path.
    /// `subvolume` is the mount path of that subvolume (what a new snapper
    /// config's SUBVOLUME= must be). The UI offers to create one.
    NoConfig { subvolume: PathBuf },
    /// Covered by a snapper config.
    Available { config: String, subvolume: PathBuf },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_wire_format() {
        let req: Request =
            serde_json::from_str(r#"{"id":7,"method":"list_dir","params":{"path":"/tmp"}}"#)
                .unwrap();
        assert_eq!(
            req,
            Request {
                id: 7,
                call: Call::ListDir {
                    path: "/tmp".into(),
                    show_hidden: false
                }
            }
        );
        let ping: Request = serde_json::from_str(r#"{"id":1,"method":"ping"}"#).unwrap();
        assert_eq!(ping.call, Call::Ping);
    }

    #[test]
    fn response_wire_format() {
        let ok = Response {
            id: 1,
            outcome: Outcome::Result(serde_json::json!({"a":1})),
        };
        assert_eq!(
            serde_json::to_string(&ok).unwrap(),
            r#"{"id":1,"result":{"a":1}}"#
        );
        let err = Response {
            id: 2,
            outcome: Outcome::Error(RpcError {
                code: ErrorCode::NotFound,
                message: "x".into(),
            }),
        };
        assert_eq!(
            serde_json::to_string(&err).unwrap(),
            r#"{"id":2,"error":{"code":"not_found","message":"x"}}"#
        );
    }

    #[test]
    fn open_dir_defaults_and_events() {
        let req: Request =
            serde_json::from_str(r#"{"id":3,"method":"open_dir","params":{"path":"/x"}}"#).unwrap();
        assert_eq!(
            req.call,
            Call::OpenDir {
                path: "/x".into(),
                show_hidden: false,
                sort: Sort::default(),
                select: None
            }
        );
        let req: Request = serde_json::from_str(
            r#"{"id":4,"method":"set_sort","params":{"handle":1,"sort":{"key":"size","descending":true}}}"#,
        )
        .unwrap();
        assert_eq!(
            req.call,
            Call::SetSort {
                handle: 1,
                sort: Sort {
                    key: SortKey::Size,
                    descending: true,
                    dirs_first: true
                }
            }
        );
        let ev = Event::DirGone {
            handle: 2,
            path: "/x".into(),
        };
        assert_eq!(
            serde_json::to_string(&ev).unwrap(),
            r#"{"event":"dir_gone","params":{"handle":2,"path":"/x"}}"#
        );
    }

    #[test]
    fn op_wire_format() {
        let req: Request = serde_json::from_str(
            r#"{"id":5,"method":"op_start","params":{"kind":"copy","sources":["/a"],"dest":"/b"}}"#,
        )
        .unwrap();
        assert_eq!(
            req.call,
            Call::OpStart(Op::Copy {
                sources: vec!["/a".into()],
                dest: "/b".into()
            })
        );
        let req: Request = serde_json::from_str(
            r#"{"id":6,"method":"op_start","params":{"kind":"mkdir","dir":"/x"}}"#,
        )
        .unwrap();
        assert_eq!(
            req.call,
            Call::OpStart(Op::Mkdir {
                dir: "/x".into(),
                name: String::new()
            })
        );
        let undo: Request = serde_json::from_str(r#"{"id":7,"method":"undo"}"#).unwrap();
        assert_eq!(undo.call, Call::Undo);
        let ev = Event::OpProgress(OpProgress {
            op: 1,
            ..Default::default()
        });
        assert!(serde_json::to_string(&ev)
            .unwrap()
            .starts_with(r#"{"event":"op_progress","params":{"op":1,"#));
    }

    #[test]
    fn snapshot_status_wire_format() {
        let s = SnapshotStatus::NoConfig {
            subvolume: "/home/me".into(),
        };
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            r#"{"state":"no_config","subvolume":"/home/me"}"#
        );
    }
}

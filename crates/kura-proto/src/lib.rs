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
    SnapshotStatus { path: PathBuf },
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

//! Socket server: line-delimited JSON requests in, one response line each,
//! plus unsolicited `{"event":...}` lines for open folders that change.

use crate::dirmodel::DirModel;
use crate::jobs::Jobs;
use crate::{fs as kfs, snapshots};
use futures_util::StreamExt;
use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask, Watches};
use kura_proto::{
    Call, DirPage, DirView, ErrorCode, Event, Op, Outcome, Pong, Request, Response, RpcError, Sort,
    PROTOCOL_VERSION,
};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;

/// Longest accepted request line; protects against a client that never sends `\n`.
const MAX_LINE: usize = 1 << 20;

#[derive(Debug, Clone)]
pub struct Context {
    pub snapper_config_dir: PathBuf,
    /// File ops and the undo journal, shared by every connection.
    pub jobs: Arc<Jobs>,
}

impl Context {
    /// For tests: no snapper configs, undo journal kept in memory only.
    pub fn isolated(snapper_config_dir: PathBuf) -> Self {
        Self {
            snapper_config_dir,
            jobs: Arc::new(Jobs::new(None)),
        }
    }
}

impl Default for Context {
    fn default() -> Self {
        Self {
            snapper_config_dir: snapshots::SNAPPER_CONFIG_DIR.into(),
            jobs: Arc::new(Jobs::new(Some(crate::jobs::default_journal_path()))),
        }
    }
}

pub async fn serve(listener: UnixListener, ctx: Context) -> io::Result<()> {
    let ctx = Arc::new(ctx);
    loop {
        let (stream, _) = listener.accept().await?;
        let ctx = ctx.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_conn(stream, ctx).await {
                eprintln!("kurad: connection ended: {e}");
            }
        });
    }
}

/// How long to keep collecting file system events before rescanning, so a
/// 500-file copy into an open folder costs a handful of rescans, not 500.
const DEBOUNCE: Duration = Duration::from_millis(120);

/// Per-connection state: the open folder views and their inotify watches.
/// Everything is dropped (and every watch removed) when the client goes away.
pub struct Conn {
    models: HashMap<u64, DirModel>,
    next_handle: u64,
    watches: Option<Watches>,
    by_wd: HashMap<WatchDescriptor, Vec<u64>>,
    wd_of: HashMap<u64, WatchDescriptor>,
}

impl Conn {
    fn new(watches: Option<Watches>) -> Self {
        Self {
            models: HashMap::new(),
            next_handle: 1,
            watches,
            by_wd: HashMap::new(),
            wd_of: HashMap::new(),
        }
    }

    fn open(
        &mut self,
        path: &std::path::Path,
        show_hidden: bool,
        sort: Sort,
    ) -> io::Result<DirView> {
        let model = DirModel::load(path, show_hidden, sort)?;
        let handle = self.next_handle;
        self.next_handle += 1;
        if let Some(w) = self.watches.as_mut() {
            let mask = WatchMask::CREATE
                | WatchMask::DELETE
                | WatchMask::MOVED_FROM
                | WatchMask::MOVED_TO
                | WatchMask::CLOSE_WRITE
                | WatchMask::ATTRIB
                | WatchMask::DELETE_SELF
                | WatchMask::MOVE_SELF
                | WatchMask::ONLYDIR;
            // A folder we can list but not watch (e.g. inotify limit reached)
            // still works; it just won't update live.
            match w.add(path, mask) {
                Ok(wd) => {
                    self.by_wd.entry(wd.clone()).or_default().push(handle);
                    self.wd_of.insert(handle, wd);
                }
                Err(e) => eprintln!("kurad: not watching {}: {e}", path.display()),
            }
        }
        let view = model.view(handle);
        self.models.insert(handle, model);
        Ok(view)
    }

    fn close(&mut self, handle: u64) -> bool {
        let existed = self.models.remove(&handle).is_some();
        if let Some(wd) = self.wd_of.remove(&handle) {
            let last = self.by_wd.get_mut(&wd).map(|hs| {
                hs.retain(|h| *h != handle);
                hs.is_empty()
            });
            if last == Some(true) {
                self.by_wd.remove(&wd);
                if let Some(w) = self.watches.as_mut() {
                    let _ = w.remove(wd);
                }
            }
        }
        existed
    }

    fn model(&mut self, handle: u64) -> Result<&mut DirModel, RpcError> {
        self.models.get_mut(&handle).ok_or_else(|| RpcError {
            code: ErrorCode::NoSuchHandle,
            message: format!("no open folder with handle {handle}"),
        })
    }
}

type Shared = Arc<Mutex<Conn>>;

async fn handle_conn(stream: UnixStream, ctx: Arc<Context>) -> io::Result<()> {
    let (rd, mut wr) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();

    // One writer, so responses and pushed events never interleave mid-line.
    let writer = tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            if wr.write_all(&line).await.is_err() {
                break;
            }
        }
    });

    let (watches, events) = match Inotify::init() {
        Ok(ino) => {
            let w = ino.watches();
            match ino.into_event_stream(vec![0u8; 16 * 1024]) {
                Ok(stream) => (Some(w), Some(stream)),
                Err(e) => {
                    eprintln!("kurad: inotify unavailable, folders won't update live: {e}");
                    (None, None)
                }
            }
        }
        Err(e) => {
            eprintln!("kurad: inotify unavailable, folders won't update live: {e}");
            (None, None)
        }
    };
    let conn: Shared = Arc::new(Mutex::new(Conn::new(watches)));
    let watcher = events.map(|ev| tokio::spawn(watch_loop(ev, conn.clone(), tx.clone())));

    // Op progress and results go to every client.
    let mut op_events = ctx.jobs.subscribe();
    let op_tx = tx.clone();
    let forwarder = tokio::spawn(async move {
        loop {
            match op_events.recv().await {
                Ok(l) => {
                    if op_tx.send(l).is_err() {
                        return;
                    }
                }
                // A slow client misses some progress ticks; that's fine.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return,
            }
        }
    });

    let res = read_loop(rd, &ctx, &conn, &tx).await;
    forwarder.abort();
    if let Some(w) = watcher {
        w.abort();
    }
    drop(tx);
    let _ = writer.await;
    res
}

async fn read_loop(
    rd: tokio::net::unix::OwnedReadHalf,
    ctx: &Arc<Context>,
    conn: &Shared,
    tx: &mpsc::UnboundedSender<Vec<u8>>,
) -> io::Result<()> {
    let mut rd = BufReader::new(rd);
    let mut line = String::new();
    loop {
        line.clear();
        let n = (&mut rd).take(MAX_LINE as u64).read_line(&mut line).await?;
        if n == 0 {
            return Ok(());
        }
        if n >= MAX_LINE && !line.ends_with('\n') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "request line too long",
            ));
        }
        if line.trim().is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<Request>(&line) {
            Ok(req) => dispatch(req, ctx, conn).await,
            Err(e) => Response {
                id: id_hint(&line),
                outcome: Outcome::Error(RpcError {
                    code: ErrorCode::BadRequest,
                    message: e.to_string(),
                }),
            },
        };
        if tx.send(to_line(&resp)).is_err() {
            return Ok(());
        }
    }
}

fn to_line<T: serde::Serialize>(v: &T) -> Vec<u8> {
    let mut out = serde_json::to_vec(v).expect("protocol types serialize");
    out.push(b'\n');
    out
}

async fn watch_loop(
    mut events: inotify::EventStream<Vec<u8>>,
    conn: Shared,
    tx: mpsc::UnboundedSender<Vec<u8>>,
) {
    loop {
        // Wait for the first event, then gather everything else in the window.
        let Some(Ok(first)) = events.next().await else {
            return;
        };
        let mut dirty: HashSet<WatchDescriptor> = HashSet::new();
        let mut gone: HashSet<WatchDescriptor> = HashSet::new();
        let mut note = |ev: inotify::Event<std::ffi::OsString>| {
            if ev
                .mask
                .intersects(EventMask::DELETE_SELF | EventMask::MOVE_SELF)
            {
                gone.insert(ev.wd.clone());
            }
            dirty.insert(ev.wd);
        };
        note(first);
        let deadline = tokio::time::Instant::now() + DEBOUNCE;
        while let Ok(Some(Ok(ev))) = tokio::time::timeout_at(deadline, events.next()).await {
            note(ev);
        }

        let conn = conn.clone();
        let lines = tokio::task::spawn_blocking(move || {
            let mut c = conn.lock().expect("conn lock");
            let mut lines = Vec::new();
            for wd in dirty {
                let handles = c.by_wd.get(&wd).cloned().unwrap_or_default();
                for h in handles {
                    let rescanned = if gone.contains(&wd) {
                        Err(io::Error::from(io::ErrorKind::NotFound))
                    } else {
                        c.models
                            .get_mut(&h)
                            .map(|m| m.rescan().map(|_| m.view(h)))
                            .unwrap_or_else(|| Err(io::ErrorKind::NotFound.into()))
                    };
                    match rescanned {
                        Ok(view) => lines.push(to_line(&Event::DirChanged(view))),
                        Err(_) => {
                            let path = c.models.get(&h).map(|m| m.path.clone()).unwrap_or_default();
                            c.close(h);
                            lines.push(to_line(&Event::DirGone { handle: h, path }));
                        }
                    }
                }
            }
            lines
        })
        .await
        .unwrap_or_default();
        for l in lines {
            if tx.send(l).is_err() {
                return;
            }
        }
    }
}

/// Best effort: echo the id of a request we could not fully parse.
fn id_hint(line: &str) -> u64 {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()
        .and_then(|v| v.get("id")?.as_u64())
        .unwrap_or(0)
}

fn io_err(e: io::Error) -> RpcError {
    let code = match e.kind() {
        io::ErrorKind::NotFound => ErrorCode::NotFound,
        io::ErrorKind::PermissionDenied => ErrorCode::PermissionDenied,
        io::ErrorKind::AlreadyExists => ErrorCode::AlreadyExists,
        _ => ErrorCode::Io,
    };
    RpcError {
        code,
        message: e.to_string(),
    }
}

pub async fn dispatch(req: Request, ctx: &Arc<Context>, conn: &Shared) -> Response {
    let ctx = ctx.clone();
    let conn = conn.clone();
    let outcome = match tokio::task::spawn_blocking(move || run(req.call, &ctx, &conn)).await {
        Ok(Ok(v)) => Outcome::Result(v),
        Ok(Err(e)) => Outcome::Error(e),
        Err(e) => Outcome::Error(RpcError {
            code: ErrorCode::Io,
            message: e.to_string(),
        }),
    };
    Response {
        id: req.id,
        outcome,
    }
}

fn bad(message: &str) -> RpcError {
    RpcError {
        code: ErrorCode::BadRequest,
        message: message.into(),
    }
}

fn to_value<T: serde::Serialize>(v: T) -> serde_json::Value {
    serde_json::to_value(v).expect("protocol types serialize")
}

/// Upper bound for one page, so a client can't ask for 10M rows at once.
pub const MAX_PAGE: usize = 4096;

fn run(call: Call, ctx: &Context, conn: &Shared) -> Result<serde_json::Value, RpcError> {
    match call {
        Call::Ping => Ok(to_value(Pong {
            daemon: "kurad".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            protocol: PROTOCOL_VERSION,
        })),
        Call::ListDir { path, show_hidden } => kfs::list_dir(&path, show_hidden)
            .map(to_value)
            .map_err(io_err),
        Call::SnapshotStatus { path } => snapshots::status(&path, &ctx.snapper_config_dir)
            .map(to_value)
            .map_err(io_err),
        Call::OpenDir {
            path,
            show_hidden,
            sort,
            select,
        } => {
            let mut c = conn.lock().expect("conn lock");
            let mut view = c.open(&path, show_hidden, sort).map_err(io_err)?;
            if let Some(name) = select {
                view.select_index = c.model(view.handle)?.index_of(&name);
            }
            Ok(to_value(view))
        }
        Call::DirPage {
            handle,
            offset,
            limit,
        } => {
            let mut c = conn.lock().expect("conn lock");
            let m = c.model(handle)?;
            Ok(to_value(DirPage {
                handle,
                generation: m.generation,
                offset,
                entries: m.page(offset, limit.min(MAX_PAGE)).to_vec(),
            }))
        }
        Call::SetSort { handle, sort } => {
            let mut c = conn.lock().expect("conn lock");
            let m = c.model(handle)?;
            m.set_sort(sort);
            Ok(to_value(m.view(handle)))
        }
        Call::Places => Ok(to_value(crate::places::places())),
        Call::Devices => Ok(to_value(crate::places::devices())),
        Call::GitStatus { path } => Ok(to_value(crate::places::git_status(&path))),
        Call::OpStart(op) => {
            let empty = match &op {
                Op::Copy { sources, .. } | Op::Move { sources, .. } => sources.is_empty(),
                Op::Trash { paths } => paths.is_empty(),
                Op::Rename { .. } | Op::Mkdir { .. } => false,
            };
            if empty {
                return Err(bad("nothing to do: no paths given"));
            }
            Ok(to_value(ctx.jobs.start(op)))
        }
        Call::OpCancel { op } => {
            if ctx.jobs.cancel(op) {
                Ok(serde_json::Value::Null)
            } else {
                Err(RpcError {
                    code: ErrorCode::NotFound,
                    message: format!("no running op {op}"),
                })
            }
        }
        Call::Undo => ctx.jobs.undo().map(to_value).ok_or_else(|| RpcError {
            code: ErrorCode::NotFound,
            message: "nothing to undo".into(),
        }),
        Call::Ops => Ok(to_value(ctx.jobs.running())),
        Call::CloseDir { handle } => {
            let mut c = conn.lock().expect("conn lock");
            if c.close(handle) {
                Ok(serde_json::Value::Null)
            } else {
                Err(RpcError {
                    code: ErrorCode::NoSuchHandle,
                    message: format!("no open folder with handle {handle}"),
                })
            }
        }
    }
}

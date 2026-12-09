//! Socket server: line-delimited JSON requests in, one response line each.

use crate::{fs as kfs, snapshots};
use kura_proto::{Call, ErrorCode, Outcome, Pong, Request, Response, RpcError, PROTOCOL_VERSION};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

/// Longest accepted request line; protects against a client that never sends `\n`.
const MAX_LINE: usize = 1 << 20;

#[derive(Debug, Clone)]
pub struct Context {
    pub snapper_config_dir: PathBuf,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            snapper_config_dir: snapshots::SNAPPER_CONFIG_DIR.into(),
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

async fn handle_conn(stream: UnixStream, ctx: Arc<Context>) -> io::Result<()> {
    let (rd, mut wr) = stream.into_split();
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
            Ok(req) => dispatch(req, &ctx).await,
            Err(e) => Response {
                id: id_hint(&line),
                outcome: Outcome::Error(RpcError {
                    code: ErrorCode::BadRequest,
                    message: e.to_string(),
                }),
            },
        };
        let mut out = serde_json::to_vec(&resp).expect("response serializes");
        out.push(b'\n');
        wr.write_all(&out).await?;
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
        _ => ErrorCode::Io,
    };
    RpcError {
        code,
        message: e.to_string(),
    }
}

pub async fn dispatch(req: Request, ctx: &Context) -> Response {
    let ctx = ctx.clone();
    let outcome = match tokio::task::spawn_blocking(move || run(req.call, &ctx)).await {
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

fn to_value<T: serde::Serialize>(v: T) -> serde_json::Value {
    serde_json::to_value(v).expect("protocol types serialize")
}

fn run(call: Call, ctx: &Context) -> Result<serde_json::Value, RpcError> {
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
    }
}

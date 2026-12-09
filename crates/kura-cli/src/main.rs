//! `kura` CLI. Talks to kurad over its socket. Blocking std I/O on purpose:
//! it is short-lived and gets bound to keys.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use kura_proto::{Call, DirListing, EntryKind, Outcome, Request, Response, SnapshotStatus};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "kura", version, about = "Kura file browser")]
struct Args {
    /// kurad socket. Default: $XDG_RUNTIME_DIR/kura/kurad.sock
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
    /// Print raw JSON responses.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Check that kurad is running.
    Ping,
    /// List a directory through kurad.
    Ls {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(short = 'a', long)]
        all: bool,
    },
    /// Show whether time travel (snapper) is available for a path.
    Snapshots {
        #[arg(default_value = ".")]
        path: PathBuf,
    },
}

fn call(socket: &PathBuf, call: Call) -> Result<serde_json::Value> {
    let mut s = UnixStream::connect(socket).with_context(|| {
        format!(
            "connecting to kurad at {} (is it running?)",
            socket.display()
        )
    })?;
    let mut line = serde_json::to_string(&Request { id: 1, call })?;
    line.push('\n');
    s.write_all(line.as_bytes())?;
    let mut resp = String::new();
    BufReader::new(s).read_line(&mut resp)?;
    match serde_json::from_str::<Response>(&resp)?.outcome {
        Outcome::Result(v) => Ok(v),
        Outcome::Error(e) => bail!("{:?}: {}", e.code, e.message),
    }
}

fn abs(p: PathBuf) -> Result<PathBuf> {
    Ok(std::fs::canonicalize(&p).unwrap_or(std::env::current_dir()?.join(p)))
}

fn main() -> Result<()> {
    let args = Args::parse();
    let socket = args.socket.unwrap_or_else(kura_proto::default_socket_path);
    let v = match args.cmd {
        Cmd::Ping => call(&socket, Call::Ping)?,
        Cmd::Ls { path, all } => call(
            &socket,
            Call::ListDir {
                path: abs(path)?,
                show_hidden: all,
            },
        )?,
        Cmd::Snapshots { path } => call(&socket, Call::SnapshotStatus { path: abs(path)? })?,
    };
    if args.json {
        println!("{v}");
        return Ok(());
    }
    if let Ok(mut l) = serde_json::from_value::<DirListing>(v.clone()) {
        l.entries.sort_by(|a, b| {
            (a.kind != EntryKind::Dir, a.name.to_lowercase())
                .cmp(&(b.kind != EntryKind::Dir, b.name.to_lowercase()))
        });
        for e in l.entries {
            let tag = match e.kind {
                EntryKind::Dir => "/",
                EntryKind::Symlink => "@",
                _ => "",
            };
            println!("{:>12}  {}{}", e.size, e.name, tag);
        }
    } else if let Ok(s) = serde_json::from_value::<SnapshotStatus>(v.clone()) {
        match s {
            SnapshotStatus::NotBtrfs => println!("not on Btrfs: time travel unavailable"),
            SnapshotStatus::NoConfig { subvolume } => println!(
                "no snapper config for subvolume {}\n  create one: sudo snapper -c <name> create-config {}",
                subvolume.display(), subvolume.display()
            ),
            SnapshotStatus::Available { config, subvolume } => {
                println!("time travel available: snapper config '{config}' on {}", subvolume.display())
            }
        }
    } else {
        println!("{v}");
    }
    Ok(())
}

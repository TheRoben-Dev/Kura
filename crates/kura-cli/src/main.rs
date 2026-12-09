//! `kura` CLI. Talks to kurad over its socket. Blocking std I/O on purpose:
//! it is short-lived and gets bound to keys.

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use kura_proto::{Call, DirListing, EntryKind, Outcome, Request, Response, SnapshotStatus};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

mod update;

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
    /// Update Kura from the repo's main branch (rebuilds the kura-git package).
    Update {
        /// Only check; exit code 10 means an update is available.
        #[arg(long)]
        check: bool,
        /// With --check: send a desktop notification if an update is available.
        #[arg(long, requires = "check")]
        notify: bool,
        /// Install even if already up to date.
        #[arg(long)]
        force: bool,
        /// Don't ask pacman for confirmation (sudo may still prompt).
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Open the Kura window.
    Ui,
}

fn call(socket: &PathBuf, call: Call) -> Result<serde_json::Value> {
    let mut s = UnixStream::connect(socket).map_err(|e| {
        let hint = if e.kind() == std::io::ErrorKind::NotFound {
            "kurad is not running and its socket does not exist.\n  \
             Enable on-demand start:  systemctl --user enable --now kurad.socket\n  \
             Diagnose:                systemctl --user status kurad.socket kurad.service"
        } else {
            "kurad's socket exists but nothing answered.\n  \
             Diagnose:  systemctl --user status kurad.service; journalctl --user -u kurad -n 50"
        };
        anyhow::anyhow!("connecting to kurad at {}: {e}\n{hint}", socket.display())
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

/// The Wayland display to show the window on. Inside the desktop that is
/// $WAYLAND_DISPLAY. From SSH or a TTY it is unset, so fall back to the
/// session's socket in $XDG_RUNTIME_DIR (what Hyprland and niri create), which
/// opens the window on the desktop you are logged in to.
fn wayland_display() -> Option<(String, bool)> {
    if let Some(d) = std::env::var("WAYLAND_DISPLAY")
        .ok()
        .filter(|d| !d.is_empty())
    {
        return Some((d, false));
    }
    let run = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let mut socks: Vec<String> = std::fs::read_dir(run)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let is_sock = e.file_type().map(|t| {
                use std::os::unix::fs::FileTypeExt;
                t.is_socket()
            });
            (n.starts_with("wayland-") && !n.ends_with(".lock") && is_sock.unwrap_or(false))
                .then_some(n)
        })
        .collect();
    socks.sort();
    socks.into_iter().next().map(|d| (d, true))
}

/// Launch the QML front end through quickshell. KURA_QML_DIR overrides the
/// installed location (useful from a checkout: KURA_QML_DIR=app/kura).
fn ui(socket: &std::path::Path) -> Result<()> {
    use std::os::unix::process::CommandExt;
    let dir = std::env::var_os("KURA_QML_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/usr/share/kura/qml"));
    let shell = dir.join("shell.qml");
    if !shell.exists() {
        bail!("{} not found (set KURA_QML_DIR)", shell.display());
    }
    let Some((display, guessed)) = wayland_display() else {
        bail!(
            "no Wayland session found: WAYLAND_DISPLAY is unset and there is no wayland-* socket in \
             $XDG_RUNTIME_DIR.\n  Run `kura ui` from inside Hyprland/niri, or log in to the desktop first."
        );
    };
    if guessed {
        eprintln!("kura: not inside a desktop session; opening on Wayland display {display}");
    }
    if UnixStream::connect(socket).is_err() {
        eprintln!(
            "kura: warning: kurad is not reachable at {}; the window will wait for it.\n  \
             Fix: systemctl --user enable --now kurad.socket",
            socket.display()
        );
    }
    let mut cmd = std::process::Command::new("quickshell");
    cmd.arg("-p").arg(&shell).env("WAYLAND_DISPLAY", &display);
    if std::env::var_os("QT_QPA_PLATFORM").is_none() {
        cmd.env("QT_QPA_PLATFORM", "wayland");
    }
    let err = cmd.exec();
    bail!("starting quickshell: {err} (is the quickshell package installed?)")
}

fn main() -> Result<()> {
    let args = Args::parse();
    let socket = args.socket.unwrap_or_else(kura_proto::default_socket_path);
    let v = match args.cmd {
        Cmd::Update {
            check,
            notify,
            force,
            yes,
        } => {
            let status = update::check()?;
            println!("{}", update::describe(&status));
            if check {
                if notify {
                    update::notify(&status);
                }
                if status != update::Status::UpToDate {
                    std::process::exit(update::EXIT_UPDATE_AVAILABLE);
                }
                return Ok(());
            }
            if status == update::Status::UpToDate && !force {
                return Ok(());
            }
            return update::install(yes);
        }
        Cmd::Ui => return ui(&socket),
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

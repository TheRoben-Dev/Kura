use anyhow::{bail, Context as _, Result};
use clap::Parser;
use kurad::server::{self, Context};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use tokio::net::UnixListener;

#[derive(Parser)]
#[command(name = "kurad", version, about = "Kura file browser daemon")]
struct Args {
    /// Socket path. Default: $XDG_RUNTIME_DIR/kura/kurad.sock
    #[arg(long)]
    socket: Option<PathBuf>,
    /// Where snapper configs live (testing override).
    #[arg(long, default_value = kurad::snapshots::SNAPPER_CONFIG_DIR, hide = true)]
    snapper_config_dir: PathBuf,
}

fn bind(path: &Path) -> Result<UnixListener> {
    if let Some(dir) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .with_context(|| format!("creating {}", dir.display()))?;
    }
    if path.exists() {
        // A live daemon answers; a stale socket from a crash does not.
        if std::os::unix::net::UnixStream::connect(path).is_ok() {
            bail!("kurad is already running on {}", path.display());
        }
        std::fs::remove_file(path).ok();
    }
    let l = UnixListener::bind(path).with_context(|| format!("binding {}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(l)
}

/// First socket passed by systemd socket activation (sd_listen_fds), if any.
/// kurad.socket creates the socket as soon as the user manager starts, with
/// or without a graphical session, and starts kurad on the first connection.
fn activated_listener() -> Result<Option<UnixListener>> {
    use std::os::fd::FromRawFd;
    const SD_LISTEN_FDS_START: i32 = 3;
    let pid_ok = std::env::var("LISTEN_PID")
        .ok()
        .and_then(|p| p.parse::<u32>().ok())
        .is_some_and(|p| p == std::process::id());
    let fds = std::env::var("LISTEN_FDS")
        .ok()
        .and_then(|n| n.parse::<i32>().ok())
        .unwrap_or(0);
    // Don't leak these to anything we spawn later.
    std::env::remove_var("LISTEN_PID");
    std::env::remove_var("LISTEN_FDS");
    std::env::remove_var("LISTEN_FDNAMES");
    if !pid_ok || fds < 1 {
        return Ok(None);
    }
    // SAFETY: systemd hands us ownership of fd 3 for exactly this purpose.
    let std_listener =
        unsafe { std::os::unix::net::UnixListener::from_raw_fd(SD_LISTEN_FDS_START) };
    std_listener.set_nonblocking(true)?;
    Ok(Some(
        UnixListener::from_std(std_listener).context("adopting activated socket")?,
    ))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let path = args.socket.unwrap_or_else(kura_proto::default_socket_path);
    // When systemd owns the socket it also owns the file: never unlink it.
    let (listener, owns_socket) = match activated_listener()? {
        Some(l) => {
            eprintln!(
                "kurad {} started by socket activation",
                env!("CARGO_PKG_VERSION")
            );
            (l, false)
        }
        None => {
            let l = bind(&path)?;
            eprintln!(
                "kurad {} listening on {}",
                env!("CARGO_PKG_VERSION"),
                path.display()
            );
            (l, true)
        }
    };

    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let res = tokio::select! {
        r = server::serve(listener, Context { snapper_config_dir: args.snapper_config_dir, ..Context::default() }) => r.map_err(Into::into),
        _ = tokio::signal::ctrl_c() => Ok(()),
        _ = term.recv() => Ok(()),
    };
    if owns_socket {
        std::fs::remove_file(&path).ok();
    }
    res
}

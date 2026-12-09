//! `kura update`: track the repo's main branch.
//!
//! Kura is installed as the pacman package `kura-git` (packaging/arch), so an
//! update is a rebuild of that PKGBUILD: pacman stays the owner of every file
//! and `pacman -R kura-git` always cleans up. Nothing is installed silently:
//! the timer only *checks* and notifies, `kura update` asks before installing.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const INSTALLED_COMMIT: &str = env!("KURA_GIT_COMMIT");
const DEFAULT_REPO: &str = "https://github.com/TheRoben-Dev/Kura.git";
const DEFAULT_BRANCH: &str = "main";
/// Exit code of `kura update --check` when an update is available.
pub const EXIT_UPDATE_AVAILABLE: i32 = 10;

fn repo() -> String {
    std::env::var("KURA_UPDATE_REPO").unwrap_or_else(|_| DEFAULT_REPO.into())
}

fn branch() -> String {
    std::env::var("KURA_UPDATE_BRANCH").unwrap_or_else(|_| DEFAULT_BRANCH.into())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    UpToDate,
    Available { installed: String, latest: String },
}

/// First 40-hex token of `git ls-remote` output for the wanted ref.
pub fn parse_ls_remote(out: &str, refname: &str) -> Option<String> {
    out.lines().find_map(|l| {
        let (sha, r) = l.split_once('\t')?;
        (r.trim() == refname && sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| sha.to_ascii_lowercase())
    })
}

pub fn compare(installed: &str, latest: &str) -> Status {
    if installed.eq_ignore_ascii_case(latest) {
        Status::UpToDate
    } else {
        Status::Available {
            installed: installed.into(),
            latest: latest.into(),
        }
    }
}

pub fn latest_commit() -> Result<String> {
    let refname = format!("refs/heads/{}", branch());
    let out = Command::new("git")
        .args(["ls-remote", &repo(), &refname])
        .output()
        .context("running git (is it installed?)")?;
    if !out.status.success() {
        bail!(
            "git ls-remote failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    parse_ls_remote(&String::from_utf8_lossy(&out.stdout), &refname)
        .with_context(|| format!("{refname} not found in {}", repo()))
}

pub fn check() -> Result<Status> {
    Ok(compare(INSTALLED_COMMIT, &latest_commit()?))
}

fn short(c: &str) -> &str {
    &c[..c.len().min(8)]
}

pub fn describe(s: &Status) -> String {
    match s {
        Status::UpToDate => format!(
            "kura is up to date ({} on {})",
            short(INSTALLED_COMMIT),
            branch()
        ),
        Status::Available { installed, latest } => {
            format!(
                "update available: {} -> {} ({})",
                short(installed),
                short(latest),
                branch()
            )
        }
    }
}

/// Name of the pacman package that owns this binary, if any.
fn pacman_owner() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let out = Command::new("pacman").arg("-Qqo").arg(exe).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("kura")
        .join("update")
}

fn run(cmd: &mut Command) -> Result<()> {
    let st = cmd.status().with_context(|| format!("running {cmd:?}"))?;
    if !st.success() {
        bail!("{cmd:?} failed ({st})");
    }
    Ok(())
}

/// Fresh copy of the packaging files from the tracked branch. makepkg's own
/// clone of the sources sits next to the PKGBUILD and is reused between runs.
fn sync_checkout(dir: &Path) -> Result<()> {
    if dir.join(".git").exists() {
        run(Command::new("git").arg("-C").arg(dir).args([
            "fetch",
            "--depth",
            "1",
            "origin",
            &branch(),
        ]))?;
        run(Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["reset", "--hard", "FETCH_HEAD"]))?;
    } else {
        std::fs::create_dir_all(dir.parent().unwrap_or(dir))?;
        run(Command::new("git")
            .args(["clone", "--depth", "1", "--branch", &branch(), &repo()])
            .arg(dir))?;
    }
    Ok(())
}

pub fn install(yes: bool) -> Result<()> {
    let Some(pkg) = pacman_owner() else {
        bail!(
            "this kura was not installed by pacman, so it can't update itself.\n  \
             Install the package once:  cd packaging/arch && makepkg -si\n  \
             or update a dev install:   git pull && make install"
        );
    };
    let checkout = cache_dir().join("repo");
    eprintln!("updating {pkg} from {} ({})", repo(), branch());
    sync_checkout(&checkout)?;
    let mut mk = Command::new("makepkg");
    mk.current_dir(checkout.join("packaging/arch"))
        .args(["-si", "--needed", "--cleanbuild"]);
    if yes {
        mk.arg("--noconfirm");
    }
    run(&mut mk)?;
    post_install_user_units();
    eprintln!("done. Restart any open Kura window to load the new UI.");
    Ok(())
}

/// Bring the user's systemd units in line with the new package: reload unit
/// files, make sure on-demand start (kurad.socket) is on, and restart a
/// running kurad so it is the new binary. The window reconnects on its own.
fn post_install_user_units() {
    let sc = |args: &[&str]| Command::new("systemctl").arg("--user").args(args).status();
    let _ = sc(&["daemon-reload"]);
    let socket_on = sc(&["is-enabled", "--quiet", "kurad.socket"]).is_ok_and(|s| s.success());
    if socket_on {
        let _ = sc(&["try-restart", "kurad.service"]);
        return;
    }
    // Migrating from a self-binding kurad: stop it first, because on exit it
    // unlinks its socket path, which would delete the socket systemd creates.
    eprintln!("enabling kurad.socket (kurad now starts on demand, also over SSH)");
    let was_running = sc(&["is-active", "--quiet", "kurad.service"]).is_ok_and(|s| s.success());
    let _ = sc(&["stop", "kurad.service"]);
    let _ = sc(&["enable", "--now", "kurad.socket"]);
    if was_running {
        let _ = sc(&["start", "kurad.service"]);
    }
}

pub fn notify(s: &Status) {
    if let Status::Available { .. } = s {
        let _ = Command::new("notify-send")
            .args([
                "--app-name=Kura",
                "--icon=system-file-manager",
                "Kura update available",
            ])
            .arg(format!("{}\nRun: kura update", describe(s)))
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: &str = "0123456789abcdef0123456789abcdef01234567\trefs/heads/main\n\
                       fedcba9876543210fedcba9876543210fedcba98\trefs/heads/mainline\n";

    #[test]
    fn parses_exact_ref() {
        assert_eq!(
            parse_ls_remote(OUT, "refs/heads/main").as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(
            parse_ls_remote(OUT, "refs/heads/mainline").as_deref(),
            Some("fedcba9876543210fedcba9876543210fedcba98")
        );
        assert_eq!(parse_ls_remote(OUT, "refs/heads/dev"), None);
        assert_eq!(
            parse_ls_remote("garbage\trefs/heads/main", "refs/heads/main"),
            None
        );
        assert_eq!(parse_ls_remote("", "refs/heads/main"), None);
    }

    #[test]
    fn compares_commits() {
        assert_eq!(compare("ABC", "abc"), Status::UpToDate);
        assert!(matches!(
            compare("unknown", "abc"),
            Status::Available { .. }
        ));
    }

    #[test]
    fn commit_is_baked_in() {
        assert!(!INSTALLED_COMMIT.is_empty());
    }
}

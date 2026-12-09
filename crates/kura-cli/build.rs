// Bake the source commit into `kura` so `kura update` can compare it with the
// repo. PKGBUILD sets KURA_GIT_COMMIT; a plain checkout falls back to git.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=KURA_GIT_COMMIT");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs/heads");
    let commit = std::env::var("KURA_GIT_COMMIT")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let out = Command::new("git")
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        })
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=KURA_GIT_COMMIT={commit}");
}

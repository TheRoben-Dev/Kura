//! Running file ops in the background, telling every client about them, and
//! keeping the undo journal.
//!
//! An op runs on its own thread. Progress goes out as `op_progress` events
//! (at most ~10 a second) and the outcome as one `op_done`, broadcast to all
//! connections. What an op did is pushed onto the undo journal, also when it
//! failed or was cancelled half way, so the finished part can be undone.
//! The journal is saved to `$XDG_STATE_HOME/kura/undo.json`, so Ctrl+Z still
//! works after a restart of kurad or of the window.

use crate::ops::{self, Ctl, Progress, Undo};
use kura_proto::{Event, Op, OpDone, OpProgress, OpStarted};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

/// Undo depth kept on disk.
const JOURNAL_MAX: usize = 100;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct JournalEntry {
    pub label: String,
    pub undo: Undo,
}

struct Running {
    cancel: Arc<AtomicBool>,
    progress: OpProgress,
}

pub struct Jobs {
    next: AtomicU64,
    running: Mutex<HashMap<u64, Running>>,
    journal: Mutex<Vec<JournalEntry>>,
    journal_path: Option<PathBuf>,
    events: broadcast::Sender<Vec<u8>>,
}

impl std::fmt::Debug for Jobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jobs")
            .field("journal_path", &self.journal_path)
            .finish_non_exhaustive()
    }
}

pub fn default_journal_path() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("kura/undo.json")
}

fn line<T: serde::Serialize>(v: &T) -> Vec<u8> {
    let mut out = serde_json::to_vec(v).expect("protocol types serialize");
    out.push(b'\n');
    out
}

fn short(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

fn count(paths: &[PathBuf]) -> String {
    match paths {
        [one] => format!("“{}”", short(one)),
        many => format!("{} items", many.len()),
    }
}

pub fn label(op: &Op) -> String {
    match op {
        Op::Copy { sources, dest } => format!("Copy {} to {}", count(sources), short(dest)),
        Op::Move { sources, dest } => format!("Move {} to {}", count(sources), short(dest)),
        Op::Trash { paths } => format!("Move {} to Trash", count(paths)),
        Op::Rename { path, name } => format!("Rename “{}” to “{name}”", short(path)),
        Op::Mkdir { .. } => "New folder".into(),
    }
}

impl Jobs {
    pub fn new(journal_path: Option<PathBuf>) -> Self {
        let journal = journal_path
            .as_deref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let (events, _) = broadcast::channel(1024);
        Self {
            next: AtomicU64::new(1),
            running: Mutex::new(HashMap::new()),
            journal: Mutex::new(journal),
            journal_path,
            events,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Vec<u8>> {
        self.events.subscribe()
    }

    pub fn running(&self) -> Vec<OpProgress> {
        let r = self.running.lock().expect("jobs lock");
        let mut v: Vec<_> = r.values().map(|r| r.progress.clone()).collect();
        v.sort_by_key(|p| p.op);
        v
    }

    pub fn cancel(&self, op: u64) -> bool {
        match self.running.lock().expect("jobs lock").get(&op) {
            Some(r) => {
                r.cancel.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    pub fn journal(&self) -> Vec<JournalEntry> {
        self.journal.lock().expect("jobs lock").clone()
    }

    fn push(&self, e: JournalEntry) {
        let mut j = self.journal.lock().expect("jobs lock");
        j.push(e);
        let extra = j.len().saturating_sub(JOURNAL_MAX);
        j.drain(..extra);
        self.save(&j);
    }

    fn save(&self, j: &[JournalEntry]) {
        let Some(p) = &self.journal_path else { return };
        let write = || -> io::Result<()> {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            let tmp = p.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec(j).map_err(io::Error::other)?)?;
            std::fs::rename(&tmp, p)
        };
        if let Err(e) = write() {
            eprintln!("kurad: could not save undo journal {}: {e}", p.display());
        }
    }

    /// Start an op in the background.
    pub fn start(self: &Arc<Self>, op: Op) -> OpStarted {
        let label = label(&op);
        self.spawn(label, Work::Do(op))
    }

    /// Undo the latest journal entry, or None when there is nothing to undo.
    pub fn undo(self: &Arc<Self>) -> Option<OpStarted> {
        let entry = {
            let mut j = self.journal.lock().expect("jobs lock");
            let e = j.pop()?;
            self.save(&j);
            e
        };
        Some(self.spawn(format!("Undo: {}", entry.label), Work::Undo(entry)))
    }

    fn spawn(self: &Arc<Self>, label: String, work: Work) -> OpStarted {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = OpProgress {
            op: id,
            label: label.clone(),
            ..Default::default()
        };
        self.running.lock().expect("jobs lock").insert(
            id,
            Running {
                cancel: cancel.clone(),
                progress,
            },
        );
        let me = self.clone();
        let l = label.clone();
        std::thread::Builder::new()
            .name(format!("kura-op-{id}"))
            .spawn(move || me.run(id, l, work, &cancel))
            .expect("spawn op thread");
        OpStarted { op: id, label }
    }

    fn run(&self, id: u64, label: String, work: Work, cancel: &AtomicBool) {
        let mut report = |p: &Progress| {
            let ev = OpProgress {
                op: id,
                label: label.clone(),
                total_bytes: p.total_bytes,
                done_bytes: p.done_bytes,
                total_items: p.total_items,
                done_items: p.done_items,
                current: p.current.clone(),
            };
            if let Some(r) = self.running.lock().expect("jobs lock").get_mut(&id) {
                r.progress = ev.clone();
            }
            let _ = self.events.send(line(&Event::OpProgress(ev)));
        };
        let mut ctl = Ctl::new(cancel, &mut report);
        let (undo, paths, res) = execute(work, &mut ctl);
        ctl.tick(true);
        drop(ctl);

        let undoable = undo.is_some();
        if let Some(u) = undo {
            self.push(JournalEntry {
                label: label.clone(),
                undo: u,
            });
        }
        let cancelled = cancel.load(Ordering::Relaxed);
        let done = OpDone {
            op: id,
            label,
            error: match res {
                Err(e) if !cancelled => Some(e.to_string()),
                _ => None,
            },
            cancelled,
            paths,
            undoable,
        };
        self.running.lock().expect("jobs lock").remove(&id);
        let _ = self.events.send(line(&Event::OpDone(done)));
    }
}

enum Work {
    Do(Op),
    Undo(JournalEntry),
}

type Outcome = (Option<Undo>, Vec<PathBuf>, io::Result<()>);

fn totals(ctl: &mut Ctl, paths: &[PathBuf]) {
    let (bytes, items) = ops::measure(paths);
    ctl.progress.total_bytes = bytes;
    ctl.progress.total_items = items;
    ctl.tick(true);
}

/// Run one op. Returns what to put on the undo journal (also for a partly
/// finished op), the resulting paths, and how it ended.
fn execute(work: Work, ctl: &mut Ctl) -> Outcome {
    match work {
        Work::Do(Op::Copy { sources, dest }) => {
            totals(ctl, &sources);
            let (created, res) = ops::copy(&sources, &dest, ctl);
            let undo = (!created.is_empty()).then(|| Undo::Copy {
                created: created.clone(),
            });
            (undo, created, res)
        }
        Work::Do(Op::Move { sources, dest }) => {
            totals(ctl, &sources);
            let (moved, res) = ops::move_into(&sources, &dest, ctl);
            let paths = moved.iter().map(|(_, to)| to.clone()).collect();
            let undo = (!moved.is_empty()).then_some(Undo::Move { moved });
            (undo, paths, res)
        }
        Work::Do(Op::Trash { paths }) => {
            ctl.progress.total_items = paths.len() as u64;
            let mut items = Vec::new();
            let mut res = Ok(());
            for p in &paths {
                if ctl.cancel.load(Ordering::Relaxed) {
                    res = Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                    break;
                }
                match ops::trash_one(p) {
                    Ok(t) => {
                        items.push(t);
                        ctl.progress.done_items += 1;
                        ctl.progress.current = short(p);
                        ctl.tick(false);
                    }
                    Err(e) => {
                        res = Err(io::Error::new(e.kind(), format!("{}: {e}", short(p))));
                        break;
                    }
                }
            }
            let undo = (!items.is_empty()).then_some(Undo::Trash { items });
            (undo, Vec::new(), res)
        }
        Work::Do(Op::Rename { path, name }) => match ops::rename(&path, &name) {
            Ok(to) => (
                Some(Undo::Rename {
                    from: path,
                    to: to.clone(),
                }),
                vec![to],
                Ok(()),
            ),
            Err(e) => (None, Vec::new(), Err(e)),
        },
        Work::Do(Op::Mkdir { dir, name }) => match ops::mkdir(&dir, &name) {
            Ok(p) => (Some(Undo::Mkdir { path: p.clone() }), vec![p], Ok(())),
            Err(e) => (None, Vec::new(), Err(e)),
        },
        Work::Undo(entry) => {
            let paths = restored_paths(&entry.undo);
            match ops::undo(&entry.undo, ctl) {
                // Undo is not itself undoable (no redo yet); the result of
                // undoing a copy is in the Trash, which is enough.
                Ok(_) => (None, paths, Ok(())),
                Err(e) => (None, Vec::new(), Err(e)),
            }
        }
    }
}

/// Where things are after an undo, so the UI can select them.
fn restored_paths(u: &Undo) -> Vec<PathBuf> {
    match u {
        Undo::Copy { .. } | Undo::Mkdir { .. } => Vec::new(),
        Undo::Move { moved } => moved.iter().map(|(from, _)| from.clone()).collect(),
        Undo::Rename { from, .. } => vec![from.clone()],
        Undo::Trash { items } => items.iter().map(|t| t.original.clone()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    async fn done(rx: &mut broadcast::Receiver<Vec<u8>>) -> OpDone {
        loop {
            let l = tokio::time::timeout(Duration::from_secs(10), rx.recv())
                .await
                .expect("op finished in time")
                .unwrap();
            if let Event::OpDone(d) = serde_json::from_slice(&l).unwrap() {
                return d;
            }
        }
    }

    #[tokio::test]
    async fn ops_run_report_and_undo_across_restart() {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("state/undo.json");
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("f.txt"), "hi").unwrap();

        let jobs = Arc::new(Jobs::new(Some(journal.clone())));
        let mut rx = jobs.subscribe();
        let s = jobs.start(Op::Copy {
            sources: vec![a.join("f.txt")],
            dest: b.clone(),
        });
        assert_eq!(s.label, "Copy “f.txt” to b");
        let d = done(&mut rx).await;
        assert_eq!(d.op, s.op);
        assert_eq!(d.error, None);
        assert!(d.undoable);
        assert_eq!(d.paths, vec![b.join("f.txt")]);

        jobs.start(Op::Rename {
            path: b.join("f.txt"),
            name: "g.txt".into(),
        });
        assert!(done(&mut rx).await.error.is_none());
        // A clash fails and changes nothing.
        fs::write(b.join("taken"), "").unwrap();
        jobs.start(Op::Rename {
            path: b.join("g.txt"),
            name: "taken".into(),
        });
        let d = done(&mut rx).await;
        assert!(d.error.unwrap().contains("already exists"));
        assert!(!d.undoable);
        assert!(b.join("g.txt").exists());
        assert!(jobs.running().is_empty());

        // Restart: the journal comes back from disk.
        drop(jobs);
        let jobs = Arc::new(Jobs::new(Some(journal)));
        assert_eq!(jobs.journal().len(), 2);
        let mut rx = jobs.subscribe();
        jobs.undo().unwrap();
        let d = done(&mut rx).await;
        assert_eq!(d.label, "Undo: Rename “f.txt” to “g.txt”");
        assert_eq!(d.paths, vec![b.join("f.txt")]);
        assert!(b.join("f.txt").exists());
        assert_eq!(jobs.journal().len(), 1);
    }

    #[test]
    fn labels() {
        assert_eq!(
            label(&Op::Trash {
                paths: vec!["/x/a".into(), "/x/b".into()]
            }),
            "Move 2 items to Trash"
        );
        assert_eq!(
            label(&Op::Move {
                sources: vec!["/x/a".into()],
                dest: "/home/me/Downloads".into()
            }),
            "Move “a” to Downloads"
        );
    }

    #[test]
    fn nothing_to_undo() {
        let jobs = Arc::new(Jobs::new(None));
        assert!(jobs.undo().is_none());
        assert!(!jobs.cancel(42));
    }
}

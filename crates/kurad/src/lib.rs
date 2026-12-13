//! kurad: one user service per session. Owns everything that must not live
//! in the QML process: directory models, the index, watchers, the ops engine
//! and snapshot access. Every front end (window, CLI, launcher, portal) talks
//! to it over the line-delimited JSON socket defined in `kura-proto`.

pub mod dirmodel;
pub mod fs;
pub mod jobs;
pub mod ops;
pub mod places;
pub mod server;
pub mod snapshots;

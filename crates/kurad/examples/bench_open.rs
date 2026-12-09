//! Time open_dir on a big folder: the pitch's target is < 300 ms for 100k.
//!   cargo run --release -p kurad --example bench_open -- [N] [dir]
//! Creates N files in a temp dir (or uses an existing dir), then times a cold
//! model load, a re-sort, and a page fetch.
use kura_proto::{Sort, SortKey};
use kurad::dirmodel::DirModel;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let n: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(100_000);
    let tmp;
    let dir = match args.next() {
        Some(d) => std::path::PathBuf::from(d),
        None => {
            tmp = tempfile::tempdir().unwrap();
            let t = Instant::now();
            for i in 0..n {
                std::fs::write(tmp.path().join(format!("clip-{i:x}-{}.mkv", i % 997)), b"")
                    .unwrap();
            }
            eprintln!("created {n} files in {:?}", t.elapsed());
            tmp.path().to_path_buf()
        }
    };
    split(&dir);
    for round in 0..3 {
        let t = Instant::now();
        let mut m = DirModel::load(&dir, false, Sort::default()).unwrap();
        let load = t.elapsed();
        let t = Instant::now();
        m.set_sort(Sort {
            key: SortKey::Size,
            descending: true,
            dirs_first: true,
        });
        let resort = t.elapsed();
        let t = Instant::now();
        let rows = m.page(n / 2, 256).len();
        let page = t.elapsed();
        println!(
            "round {round}: {} entries · open+sort {load:?} · re-sort {resort:?} · page of {rows} {page:?}",
            m.view(0).total
        );
    }
}

fn split(dir: &std::path::Path) {
    let t = Instant::now();
    let mut rows = kurad::fs::list_dir(dir, false).unwrap().entries;
    let list = t.elapsed();
    let t = Instant::now();
    kurad::dirmodel::sort_rows(&mut rows, Sort::default());
    println!("  split: list_dir {list:?} · sort {:?}", t.elapsed());
}

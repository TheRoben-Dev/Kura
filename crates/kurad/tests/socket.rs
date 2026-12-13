//! End to end over a real Unix socket, the way the QML client talks.

use kurad::server::{serve, Context};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

async fn roundtrip(lines: &[Value]) -> Vec<Value> {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("kurad.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let ctx = Context::isolated(dir.path().join("no-snapper"));
    tokio::spawn(serve(listener, ctx));

    let stream = UnixStream::connect(&sock).await.unwrap();
    let (rd, mut wr) = stream.into_split();
    let mut rd = BufReader::new(rd).lines();
    let mut out = Vec::new();
    for l in lines {
        wr.write_all(format!("{l}\n").as_bytes()).await.unwrap();
        out.push(serde_json::from_str(&rd.next_line().await.unwrap().unwrap()).unwrap());
    }
    out
}

#[tokio::test]
async fn ping_list_errors() {
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join("bracket-v3.stl"), vec![0u8; 899]).unwrap();
    let p = data.path().to_str().unwrap();

    let r = roundtrip(&[
        json!({"id": 1, "method": "ping"}),
        json!({"id": 2, "method": "list_dir", "params": {"path": p}}),
        json!({"id": 3, "method": "list_dir", "params": {"path": "/nonexistent/kura"}}),
        json!({"id": 4, "method": "no_such_method"}),
        json!({"id": 5, "method": "snapshot_status", "params": {"path": p}}),
    ])
    .await;

    assert_eq!(r[0]["id"], 1);
    assert_eq!(r[0]["result"]["protocol"], 1);
    assert_eq!(r[1]["result"]["entries"][0]["name"], "bracket-v3.stl");
    assert_eq!(r[1]["result"]["entries"][0]["size"], 899);
    assert_eq!(r[2]["error"]["code"], "not_found");
    assert_eq!(r[3]["id"], 4);
    assert_eq!(r[3]["error"]["code"], "bad_request");
    assert!(r[4]["result"]["state"].is_string());
}

struct Client {
    rd: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
    wr: tokio::net::unix::OwnedWriteHalf,
    _dir: tempfile::TempDir,
}

impl Client {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("kurad.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let ctx = Context::isolated(dir.path().join("no-snapper"));
        tokio::spawn(serve(listener, ctx));
        let (rd, wr) = UnixStream::connect(&sock).await.unwrap().into_split();
        Client {
            rd: BufReader::new(rd).lines(),
            wr,
            _dir: dir,
        }
    }

    async fn send(&mut self, v: Value) {
        self.wr
            .write_all(format!("{v}\n").as_bytes())
            .await
            .unwrap();
    }

    /// Next line matching `pred`, skipping others; panics after 3 s.
    async fn until(&mut self, pred: impl Fn(&Value) -> bool) -> Value {
        let fut = async {
            loop {
                let l = self.rd.next_line().await.unwrap().unwrap();
                let v: Value = serde_json::from_str(&l).unwrap();
                if pred(&v) {
                    return v;
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(3), fut)
            .await
            .expect("timed out")
    }

    async fn call(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(json!({"id": id, "method": method, "params": params}))
            .await;
        self.until(|v| v["id"] == id).await
    }
}

#[tokio::test]
async fn open_page_sort_close() {
    let data = tempfile::tempdir().unwrap();
    for (name, size) in [("clip10.mkv", 10), ("clip9.mkv", 900), ("Notes", 0)] {
        if size == 0 {
            std::fs::create_dir(data.path().join(name)).unwrap();
        } else {
            std::fs::write(data.path().join(name), vec![0u8; size]).unwrap();
        }
    }
    let p = data.path().to_str().unwrap();
    let mut c = Client::start().await;

    let v = c
        .call(1, "open_dir", json!({"path": p, "select": "clip10.mkv"}))
        .await;
    let view = &v["result"];
    assert_eq!(view["select_index"], 2);
    assert_eq!(
        (
            view["total"].as_u64(),
            view["dirs"].as_u64(),
            view["files"].as_u64()
        ),
        (Some(3), Some(1), Some(2))
    );
    let h = view["handle"].as_u64().unwrap();

    let page = c
        .call(
            2,
            "dir_page",
            json!({"handle": h, "offset": 0, "limit": 10}),
        )
        .await;
    let names: Vec<_> = page["result"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Notes", "clip9.mkv", "clip10.mkv"]);

    let v = c
        .call(
            3,
            "set_sort",
            json!({"handle": h, "sort": {"key": "size", "descending": true}}),
        )
        .await;
    assert!(v["result"]["generation"].as_u64() > view["generation"].as_u64());
    let page = c
        .call(4, "dir_page", json!({"handle": h, "offset": 1, "limit": 1}))
        .await;
    assert_eq!(page["result"]["entries"][0]["name"], "clip9.mkv");

    assert!(c.call(5, "close_dir", json!({"handle": h})).await["error"].is_null());
    assert_eq!(
        c.call(6, "dir_page", json!({"handle": h, "offset": 0, "limit": 1}))
            .await["error"]["code"],
        "no_such_handle"
    );
}

#[tokio::test]
async fn live_updates_and_gone() {
    let data = tempfile::tempdir().unwrap();
    let sub = data.path().join("watched");
    std::fs::create_dir(&sub).unwrap();
    let mut c = Client::start().await;
    let v = c.call(1, "open_dir", json!({"path": sub})).await;
    let h = v["result"]["handle"].as_u64().unwrap();
    assert_eq!(v["result"]["total"], 0);

    // A burst of changes arrives as few (debounced) events; the last one has the final count.
    for i in 0..50 {
        std::fs::write(sub.join(format!("f{i}")), b"x").unwrap();
    }
    let mut changes = 0;
    loop {
        let ev = c.until(|v| v["event"] == "dir_changed").await;
        changes += 1;
        assert_eq!(ev["params"]["handle"], h);
        if ev["params"]["total"] == 50 {
            break;
        }
    }
    assert!(changes < 10, "not debounced: {changes} events for 50 files");

    std::fs::remove_dir_all(&sub).unwrap();
    let ev = c.until(|v| v["event"] == "dir_gone").await;
    assert_eq!(ev["params"]["handle"], h);
    assert_eq!(
        c.call(9, "dir_page", json!({"handle": h, "offset": 0, "limit": 1}))
            .await["error"]["code"],
        "no_such_handle"
    );
}

#[tokio::test]
async fn move_reports_and_undoes() {
    let data = tempfile::tempdir().unwrap();
    let (a, b) = (data.path().join("a"), data.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("x.stl"), vec![1u8; 4096]).unwrap();
    std::fs::write(b.join("x.stl"), "already here").unwrap();
    let mut c = Client::start().await;

    let v = c
        .call(
            1,
            "op_start",
            json!({"kind": "move", "sources": [a.join("x.stl")], "dest": b}),
        )
        .await;
    let op = v["result"]["op"].as_u64().unwrap();
    assert_eq!(v["result"]["label"], "Move “x.stl” to b");
    let done = c
        .until(|v| v["event"] == "op_done" && v["params"]["op"] == op)
        .await;
    // Never overwrite: the clash got a free name.
    assert_eq!(
        done["params"]["paths"][0],
        b.join("x (2).stl").to_str().unwrap()
    );
    assert_eq!(done["params"]["undoable"], true);
    assert_eq!(std::fs::read(b.join("x.stl")).unwrap(), b"already here");

    let v = c.call(2, "undo", Value::Null).await;
    let op = v["result"]["op"].as_u64().unwrap();
    let done = c
        .until(|v| v["event"] == "op_done" && v["params"]["op"] == op)
        .await;
    assert!(done["params"]["error"].is_null());
    assert_eq!(std::fs::read(a.join("x.stl")).unwrap().len(), 4096);
    assert!(!b.join("x (2).stl").exists());

    let v = c.call(3, "undo", Value::Null).await;
    assert_eq!(v["error"]["code"], "not_found");
    let v = c
        .call(4, "op_start", json!({"kind": "trash", "paths": []}))
        .await;
    assert_eq!(v["error"]["code"], "bad_request");
    let v = c.call(5, "ops", Value::Null).await;
    assert_eq!(v["result"], json!([]));
}

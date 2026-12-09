//! End to end over a real Unix socket, the way the QML client talks.

use kurad::server::{serve, Context};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

async fn roundtrip(lines: &[Value]) -> Vec<Value> {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("kurad.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let ctx = Context {
        snapper_config_dir: dir.path().join("no-snapper"),
    };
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

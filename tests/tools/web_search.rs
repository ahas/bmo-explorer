use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use bmo_explorer::tool::protocol::Sockets;
use bmo_explorer::tool::{Answer, Served, Session};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

use bmo_explorer::tools::web_search::WebSearch;

// The record's web helper as a socket that answers every line with one text, keeping what it heard.
fn helper(socket: &Path) -> Arc<Mutex<Vec<Value>>> {
  let heard = Arc::new(Mutex::new(Vec::new()));
  let kept = heard.clone();
  let listener = UnixListener::bind(socket).unwrap();

  tokio::spawn(async move {
    while let Ok((stream, _)) = listener.accept().await {
      let (reading, mut writing) = stream.into_split();
      let mut line = String::new();

      BufReader::new(reading).read_line(&mut line).await.unwrap();
      kept.lock().unwrap().push(serde_json::from_str(&line).unwrap());

      let said = format!("{}\n", serde_json::to_value(Answer::text("answered")).unwrap());

      writing.write_all(said.as_bytes()).await.unwrap();
    }
  });

  heard
}

#[tokio::test]
async fn a_call_is_asked_of_the_record_s_web_helper_and_answered_as_it_answers() {
  let dir = tempfile::tempdir().unwrap();
  let socket = dir.path().join("web.sock");
  let heard = helper(&socket);
  let mut session = Session {
    holder_name: "search".into(),
    capabilities: ["web.read".to_owned()].into(),
    ..Default::default()
  };

  session.sockets = Sockets {
    callback: None,
    shared: BTreeMap::from([("web".to_owned(), socket)]),
  };

  let answer = WebSearch
    .call(&session, json!({ "query": "q", "count": 5, "category": "news" }))
    .await
    .unwrap();

  assert_eq!(answer.plain(), "answered");
  assert_eq!(
    *heard.lock().unwrap(),
    [json!({ "kind": "search", "query": "q", "count": 5, "category": "news" })]
  );
}

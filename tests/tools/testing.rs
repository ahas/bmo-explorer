//! The stand-in the tool tests ask through: a socket of the host's or of a shared helper, and a session handed it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bmo_explorer::tool::Session;
use bmo_explorer::tool::protocol::Sockets;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

pub type Heard = Arc<Mutex<Vec<Value>>>;

/// A socket answering each line it is asked by `answer`, keeping what it heard.
pub fn stand_in(socket: &Path, answer: impl Fn(&Value) -> Value + Send + 'static) -> Heard {
  let heard = Heard::default();
  let kept = heard.clone();
  let listener = UnixListener::bind(socket).unwrap();

  tokio::spawn(async move {
    while let Ok((stream, _)) = listener.accept().await {
      let (reading, mut writing) = stream.into_split();
      let mut line = String::new();

      BufReader::new(reading).read_line(&mut line).await.unwrap();

      let asked: Value = serde_json::from_str(&line).unwrap();
      let said = format!("{}\n", answer(&asked));

      kept.lock().unwrap().push(asked);
      writing.write_all(said.as_bytes()).await.unwrap();
    }
  });

  heard
}

/// A session holding one capability, handed the web helper's socket and, where named, the host's call-back.
pub fn session(capability: &str, web: PathBuf, callback: Option<PathBuf>) -> Session {
  let mut session = Session {
    holder_name: "search".into(),
    capabilities: [capability.to_owned()].into(),
    ..Default::default()
  };

  session.sockets = Sockets {
    callback,
    shared: BTreeMap::from([("web".to_owned(), web)]),
  };

  session
}

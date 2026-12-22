use std::collections::BTreeMap;
use std::path::PathBuf;

use bmo_explorer::tool::protocol::{Asked, CallBack, Handed, Sockets, answer_call, answer_read};
use bmo_explorer::tool::{Answer, Session, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct Shout;

#[derive(Deserialize, JsonSchema)]
struct ShoutInput {
  text: String,
}

impl Tool for Shout {
  const NAME: &'static str = "shout";
  const NAMESPACE: &'static str = "worker";

  type Input = ShoutInput;

  async fn call(&self, session: &Session, input: ShoutInput) -> Answer {
    Answer::text(format!("{}:{}", session.holder_name, input.text.to_uppercase()))
  }
}

fn handed(asked: Value) -> Handed {
  let mut said = json!({ "protocol": 1, "session": { "holderName": "worker", "namespaces": [], "capabilities": [], "grants": [], "createdAt": 1 }, "callback": "/run/c.sock" });

  said.as_object_mut().unwrap().extend(asked.as_object().unwrap().clone());
  serde_json::from_value(said).unwrap()
}

#[test]
fn what_a_call_is_handed_reads_as_the_host_writes_it() {
  let read = handed(json!({ "kind": "call", "entry": "worker/shout", "arguments": { "text": "a" } }));

  assert_eq!(
    read.asked,
    Asked::Call {
      entry: "worker/shout".into(),
      arguments: json!({ "text": "a" })
    }
  );
  assert_eq!(serde_json::to_value(&read).unwrap()["kind"], "call");
  assert_eq!(
    serde_json::from_value::<CallBack>(json!({ "kind": "claim", "address": "https://x" })).unwrap(),
    CallBack::Claim {
      address: "https://x".into()
    }
  );
}

#[tokio::test]
async fn a_rust_tool_answers_the_entry_it_is_asked_for_and_says_which_it_does_not_hold() {
  let asked = handed(json!({ "kind": "call", "entry": "worker/shout", "arguments": { "text": "a" } }));

  assert_eq!(answer_call(&[&Shout], asked).await, Ok(Answer::text("worker:A")));

  let other = handed(json!({ "kind": "call", "entry": "worker/whisper", "arguments": {} }));

  assert!(answer_call(&[&Shout], other).await.unwrap().plain().contains("no entry worker/whisper"));
}

// Asks the call-back socket it was handed which entry claims the address, and answers what it was told.
struct Ask;

#[derive(Deserialize, JsonSchema)]
struct AskInput {
  address: String,
}

impl Tool for Ask {
  const NAME: &'static str = "ask";
  const NAMESPACE: &'static str = "worker";

  type Input = AskInput;

  async fn call(&self, session: &Session, input: AskInput) -> Answer {
    let sockets: &Sockets = &session.sockets;

    match sockets
      .call_back(&CallBack::Claim {
        address: input.address,
      })
      .await
    {
      Ok(said) => Answer::text(format!("{said} {}", sockets.helper("web").unwrap().display())),
      Err(why) => Answer::failure(why),
    }
  }
}

#[tokio::test]
async fn a_tool_reaches_the_sockets_its_call_was_handed_one_line_each_way() {
  let dir = tempfile::tempdir().unwrap();
  let socket = dir.path().join("c.sock");
  let listener = tokio::net::UnixListener::bind(&socket).unwrap();

  tokio::spawn(async move {
    let (stream, _) = listener.accept().await.unwrap();
    let (reading, mut writing) = stream.into_split();
    let mut line = String::new();

    BufReader::new(reading).read_line(&mut line).await.unwrap();

    let asked: CallBack = serde_json::from_str(&line).unwrap();
    let CallBack::Claim { address } = asked else { panic!("asked {asked:?}") };

    writing
      .write_all(format!("{}\n", json!({ "entry": address })).as_bytes())
      .await
      .unwrap();
  });

  let mut asked =
    handed(json!({ "kind": "call", "entry": "worker/ask", "arguments": { "address": "https://x" } }));

  asked.callback = Some(socket);
  asked.shared = BTreeMap::from([("web".to_owned(), PathBuf::from("/run/web.sock"))]);
  assert_eq!(
    answer_call(&[&Ask], asked).await,
    Ok(Answer::text(r#"{"entry":"https://x"} /run/web.sock"#))
  );

  // A socket nobody listens on is said to be out of reach rather than waited on.
  let gone =
    handed(json!({ "kind": "call", "entry": "worker/ask", "arguments": { "address": "https://x" } }));

  assert!(answer_call(&[&Ask], gone).await.unwrap().plain().contains("could not be reached"));
}

#[tokio::test]
async fn a_call_read_from_its_input_is_answered_on_its_output_as_a_tool_result() {
  let asked = |arguments: Value| {
    serde_json::to_vec(&handed(json!({ "kind": "call", "entry": "worker/shout", "arguments": arguments })))
      .unwrap()
  };
  let mut written = Vec::new();

  answer_read(&[&Shout], asked(json!({ "text": "a" })).as_slice(), &mut written)
    .await
    .unwrap();
  assert_eq!(serde_json::from_slice::<Answer>(&written).unwrap(), Answer::text("worker:A"));

  written.clear();
  answer_read(&[&Shout], asked(json!({ "words": "a" })).as_slice(), &mut written)
    .await
    .unwrap();
  assert!(
    serde_json::from_slice::<Answer>(&written)
      .unwrap()
      .plain()
      .contains("invalid arguments: shout")
  );

  assert!(
    answer_read(&[&Shout], b"{".as_slice(), &mut written)
      .await
      .unwrap_err()
      .contains("does not read")
  );
}

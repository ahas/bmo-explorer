use std::path::Path;

use bmo_explorer::tool::Answer;
use bmo_explorer::tool::protocol::answer_read;
use bmo_explorer::tools::web_fetch;
use bmo_explorer::web_helper::serve::start;
use serde_json::{Value, json};
use tokio::sync::oneshot;

// The record of a session that acts for a person, as the tool host hands it.
fn record(data_root: &Path) -> Value {
  json!({
    "holderName": "search",
    "namespaces": ["web"],
    "capabilities": ["web.read"],
    "grants": [{ "resource": "notes" }],
    "shown": ["web/web_search", "web/web_fetch"],
    "variables": { "BMO_DATA_DIR": data_root },
    "ownerAccount": "a1",
    "labels": { "research": { "strategy": "direct-only" } },
    "expiresAt": null,
    "createdAt": 1,
  })
}

// What `web/web_fetch` answers for an address of this machine, under a helper started for the same record: the
// address policy of the helper's reading refuses it before anything is asked of the network.
async fn fetched(root: &Path, session: &Value) -> Result<Answer, String> {
  let socket = root.join("web.sock");
  let started = json!({
    "protocol": 1, "kind": "helper", "socket": socket, "session": session, "laterWord": 1,
  })
  .to_string();
  let called = json!({
    "protocol": 1,
    "kind": "call",
    "entry": "web/web_fetch",
    "arguments": { "url": "http://localhost/" },
    "session": session,
    "shared": { "web": socket },
    "laterWord": 1,
  })
  .to_string();
  let (end, ended) = oneshot::channel::<()>();
  let helper = start(started.as_bytes(), async {
    let _ = ended.await;
  });
  let call = async {
    let mut written = Vec::new();

    answer_read(web_fetch::TOOLS, None, called.as_bytes(), &mut written).await?;
    let _ = end.send(());
    serde_json::from_slice(&written).map_err(|why| why.to_string())
  };
  // The helper is polled first, and binds its socket before it first waits, so the call finds it listening.
  let (_, answer) = tokio::try_join!(biased; helper, call)?;

  Ok(answer)
}

#[tokio::test]
async fn a_record_that_acts_for_a_person_starts_the_helper_and_is_answered() {
  let root = tempfile::tempdir().unwrap();
  let answer = fetched(root.path(), &record(root.path())).await.unwrap();

  assert!(answer.plain().starts_with("ERROR: Private web address is not allowed: localhost"));
}

#[tokio::test]
async fn a_record_and_a_grant_with_a_field_nobody_knows_start_the_helper_and_are_answered() {
  let root = tempfile::tempdir().unwrap();
  let mut session = record(root.path());

  session["laterField"] = json!({ "any": ["thing"] });
  session["grants"][0]["laterField"] = json!(true);

  let answer = fetched(root.path(), &session).await.unwrap();

  assert!(answer.plain().starts_with("ERROR: Private web address is not allowed: localhost"));
}

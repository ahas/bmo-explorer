use std::path::Path;

use bmo_explorer::tool::{Answer, Session};
use bmo_explorer::tools::web_fetch::WebFetch;
use serde_json::{Value, json};

use super::testing::{Heard, session, stand_in};

// The host's call-back: gasazip.com claimed by `web/gasazip`, whose call answers the arguments it was handed.
fn host(asked: &Value) -> Value {
  match (asked["kind"].as_str(), asked["address"].as_str()) {
    (Some("claim"), Some(address)) if address.contains("gasazip.com") => {
      json!({ "entry": "web/gasazip", "arguments": { "query": "20501" } })
    }
    (Some("claim"), _) => json!({ "entry": null }),
    _ => {
      let arguments = &asked["arguments"];

      serde_json::to_value(Answer::text(format!(
        "read {} from {}",
        arguments["query"], arguments["offset"]
      )))
      .unwrap()
    }
  }
}

fn helper(asked: &Value) -> Value {
  serde_json::to_value(Answer::text(format!("PAGE {}", asked["url"]))).unwrap()
}

fn handed(dir: &Path) -> (Session, Heard, Heard) {
  let callback = dir.join("callback.sock");
  let web = dir.join("web.sock");
  let host_heard = stand_in(&callback, host);
  let helper_heard = stand_in(&web, helper);

  (session("web.read", web, Some(callback)), host_heard, helper_heard)
}

async fn fetched(session: &Session, arguments: Value) -> String {
  bmo_explorer::tool::Served::call(&WebFetch, session, arguments).await.unwrap().plain()
}

// A page a site tool claims is answered by that tool through the host, headed with its name, the slice asked
// for handed on (docs/site-tools.md, 「A page a tool claims」).
#[tokio::test]
async fn a_claimed_page_is_answered_by_its_site_tool_through_the_host_and_headed_with_its_name() {
  let dir = tempfile::tempdir().unwrap();
  let (session, host_heard, helper_heard) = handed(dir.path());

  assert_eq!(
    fetched(&session, json!({ "url": "https://gasazip.com/20501", "offset": 40 })).await,
    "ANSWERED-BY: gasazip (the site tool for this address: a searcher calls web/gasazip itself next time)\nread \"20501\" from 40"
  );
  assert_eq!(
    *host_heard.lock().unwrap(),
    [
      json!({ "kind": "claim", "address": "https://gasazip.com/20501" }),
      json!({ "kind": "call", "entry": "web/gasazip", "arguments": { "query": "20501", "offset": 40 } }),
    ]
  );
  assert!(helper_heard.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_unclaimed_page_is_read_by_the_web_helper() {
  let dir = tempfile::tempdir().unwrap();
  let (session, _, helper_heard) = handed(dir.path());

  assert_eq!(
    fetched(&session, json!({ "url": "https://example.org/a", "max_chars": 500 })).await,
    "PAGE \"https://example.org/a\""
  );
  assert_eq!(
    *helper_heard.lock().unwrap(),
    [json!({ "kind": "fetch", "url": "https://example.org/a", "max_chars": 500, "raw": false })]
  );
}

#[tokio::test]
async fn raw_markup_is_never_claimed() {
  let dir = tempfile::tempdir().unwrap();
  let (session, host_heard, helper_heard) = handed(dir.path());

  fetched(&session, json!({ "url": "https://gasazip.com/20501", "raw": true })).await;

  assert!(host_heard.lock().unwrap().is_empty());
  assert_eq!(helper_heard.lock().unwrap()[0]["raw"], true);
}

#[tokio::test]
async fn a_call_handed_no_helper_socket_says_so() {
  let session = Session::default();
  let answer = bmo_explorer::tool::Served::call(
    &WebFetch,
    &session,
    json!({ "url": "https://example.org/", "raw": true }),
  )
  .await
  .unwrap();

  assert!(answer.is_error);
  assert_eq!(answer.plain(), "ERROR: this call was handed no socket of the shared helper `web`");
}

use bmo_explorer::tool::{Answer, Served};
use bmo_explorer::tools::web_search::WebSearch;
use serde_json::json;

use super::testing::{session, stand_in};

#[tokio::test]
async fn a_call_is_asked_of_the_record_s_web_helper_and_answered_as_it_answers() {
  let dir = tempfile::tempdir().unwrap();
  let socket = dir.path().join("web.sock");
  let heard = stand_in(&socket, |_| serde_json::to_value(Answer::text("answered")).unwrap());
  let session = session("web.read", socket, None);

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

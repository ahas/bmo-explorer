use bmo_explorer::tool::{Answer, Served};
use bmo_explorer::tools::research::Research;
use serde_json::json;

use super::testing::{session, stand_in};

#[tokio::test]
async fn a_call_asks_the_record_s_web_helper_for_one_branch_over_its_angle() {
  let dir = tempfile::tempdir().unwrap();
  let socket = dir.path().join("web.sock");
  let heard = stand_in(&socket, |_| serde_json::to_value(Answer::text("BRANCH 1 REPORT")).unwrap());
  let session = session("web.branches", socket, None);

  let answer = Research.call(&session, json!({ "angle": "what to find out" })).await.unwrap();

  assert_eq!(answer.plain(), "BRANCH 1 REPORT");
  assert_eq!(*heard.lock().unwrap(), [json!({ "kind": "branch", "angle": "what to find out" })]);
  assert!(Research.call(&session, json!({ "angle": "" })).await.is_err());
  assert!(Research.call(&session, json!({})).await.is_err());
  assert_eq!(heard.lock().unwrap().len(), 1);
}

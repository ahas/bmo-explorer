use bmo_explorer::tool::{Answer, Served};
use bmo_explorer::tools::web_captcha::WebCaptcha;
use serde_json::json;

use super::testing::{session, stand_in};

// The entry asks the record's web helper for the forcing read and answers with what the helper said, the
// attempt's line and all (docs/api.md, 「The captcha read」).
#[tokio::test]
async fn the_call_asks_the_helper_for_the_forcing_read_and_answers_with_its_line() {
  let dir = tempfile::tempdir().unwrap();
  let socket = dir.path().join("web.sock");
  let heard = stand_in(&socket, |asked| {
    serde_json::to_value(Answer::text(format!(
      "CHALLENGE CLEARED\nPAGE {}",
      asked["url"].as_str().unwrap_or_default()
    )))
    .unwrap()
  });
  let session = session("web.read", socket, None);
  let answer = WebCaptcha
    .call(&session, json!({ "url": "https://gate.example/asked", "max_chars": 500 }))
    .await
    .unwrap();

  assert!(!answer.is_error);
  assert_eq!(answer.plain(), "CHALLENGE CLEARED\nPAGE https://gate.example/asked");
  assert_eq!(
    *heard.lock().unwrap(),
    [json!({ "kind": "captcha", "url": "https://gate.example/asked", "max_chars": 500 })]
  );
}

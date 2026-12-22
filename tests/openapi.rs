//! The contract's test (docs/api.md, 「The contract」): the kept document is the one the code writes.

use bmo_explorer::openapi::openapi_json;

#[test]
fn the_kept_document_is_the_one_the_code_writes() {
  let kept = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/openapi.json")).unwrap();

  assert!(
    kept == openapi_json(),
    "docs/openapi.json differs from what the code writes; write it again with \
     cargo run -- openapi > docs/openapi.json"
  );
}

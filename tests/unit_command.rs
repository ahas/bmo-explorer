//! What the unit command answers where a deployment step asks it (`docs/api.md`, 「The unit command」).

use std::process::Command;

#[test]
fn relations_without_their_file_say_why_and_end_1() {
  let dir = tempfile::tempdir().unwrap();
  let ran = Command::new(env!("CARGO_BIN_EXE_bmo-explorer"))
    .arg("relations")
    .current_dir(dir.path())
    .env("BMO_DATA_DIR", dir.path())
    .output()
    .unwrap();

  assert_eq!(ran.status.code(), Some(1));
  let said = String::from_utf8_lossy(&ran.stderr);
  assert!(said.contains("relations.toml is not read"), "{said}");
}

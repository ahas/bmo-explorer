//! The page language: which file says it, what is sent for it, and how a file that does not read is taken
//! (docs/api.md, 「Settings and data」).

use std::path::Path;

use bmo_explorer::web::page_language::PageLanguage;

fn settings(folder: &Path) -> PageLanguage {
  PageLanguage::at(folder.join("pages.toml"), folder.join("receiver.toml"))
}

fn sent(folder: &Path) -> String {
  settings(folder).accept_language().unwrap()
}

fn write(folder: &Path, file: &str, text: &str) {
  std::fs::write(folder.join(file), text).unwrap();
}

#[test]
fn the_operators_file_comes_before_the_installations_and_an_edit_holds_from_the_next_read() {
  let folder = tempfile::tempdir().unwrap();
  let folder = folder.path();

  assert_eq!(sent(folder), "mul");
  assert_eq!(PageLanguage::default().accept_language().unwrap(), "mul");

  write(folder, "receiver.toml", "token = \"secret\"\nlanguage = \"ko\"\n\n[other]\nport = 1\n");
  assert_eq!(sent(folder), "ko-KR,ko;q=0.9,en-US;q=0.8,en;q=0.7");

  write(folder, "pages.toml", "language = \"de\"\n");
  assert_eq!(sent(folder), "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7");

  write(folder, "pages.toml", "language = \"\"\n");
  assert_eq!(sent(folder), "mul");
}

#[test]
fn an_operators_file_that_does_not_read_is_refused_by_its_name() {
  let folder = tempfile::tempdir().unwrap();
  let folder = folder.path();

  write(folder, "receiver.toml", "language = \"ko\"\n");

  for written in ["language = \"not a tag\"\n", "languages = \"de\"\n", "language = \n"] {
    write(folder, "pages.toml", written);

    let refused = settings(folder).accept_language().unwrap_err();

    assert!(refused.message.contains("pages.toml"), "{written}: {}", refused.message);
  }
}

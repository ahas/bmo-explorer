//! Each placed folder's `tool.toml`, which the host alone reads, held to the Rust tools its executable answers
//! with: the entries, their schemas, and who may be shown and call each.

use std::collections::BTreeSet;
use std::path::Path;

use bmo_explorer::tool::Served;
use bmo_explorer::tool::protocol::PROTOCOL;
use bmo_explorer::tools::{explorer, research, web_captcha, web_fetch, web_search};
use serde_json::Value;

// A folder, its tools, and the capabilities and system mark each of its entries declares.
type Placed = (&'static str, &'static [&'static dyn Served], &'static [&'static str], bool);

#[test]
fn every_manifest_declares_its_tools_entries_schemas_and_rights() {
  let folders: [Placed; 5] = [
    ("explorer", explorer::TOOLS, &[], true),
    ("research", research::TOOLS, &["web.branches"], false),
    ("web_captcha", web_captcha::TOOLS, &["web.read"], false),
    ("web_fetch", web_fetch::TOOLS, &["web.read"], false),
    ("web_search", web_search::TOOLS, &["web.read"], false),
  ];

  for (folder, tools, capabilities, system) in folders {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tools").join(folder);
    let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
    let schema =
      |file: &toml::Value| -> Value { serde_json::from_str(&read(file.as_str().unwrap())).unwrap() };
    let manifest: toml::Table = toml::from_str(&read("tool.toml")).unwrap();
    let entries = manifest["entry"].as_array().unwrap();
    let full_name = |namespace: &str, name: &str| format!("{namespace}/{name}");
    let declared: BTreeSet<String> = entries
      .iter()
      .map(|entry| full_name(entry["namespace"].as_str().unwrap(), entry["name"].as_str().unwrap()))
      .collect();
    let answered: BTreeSet<String> =
      tools.iter().map(|tool| full_name(tool.namespace(), tool.name())).collect();

    assert_eq!(manifest["tool"]["protocol"].as_integer(), Some(PROTOCOL.into()), "{folder}");
    assert_eq!(declared, answered, "{folder}");

    for entry in entries {
      let name = entry["name"].as_str().unwrap();
      let tool = tools.iter().find(|tool| tool.name() == name).unwrap();
      let named: Vec<&str> = entry
        .get("capabilities")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .map(|one| one.as_str().unwrap())
        .collect();

      assert_eq!(schema(&entry["input"]), tool.input_schema(), "{name}");
      assert_eq!(entry.get("output").map(schema), tool.output_schema(), "{name}");
      assert_eq!(named, capabilities, "{name}");
      assert_eq!(entry.get("system").and_then(toml::Value::as_bool).unwrap_or(false), system, "{name}");
      assert!(entry.get("grant").is_none() && entry.get("bundle").is_none(), "{name}");
    }
  }
}

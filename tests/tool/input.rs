use bmo_explorer::tool::NonEmpty;

#[test]
fn an_empty_string_is_refused_and_any_other_is_taken_as_it_stands() {
  assert!(serde_json::from_value::<NonEmpty>("".into()).is_err());
  assert_eq!(&*serde_json::from_value::<NonEmpty>("\u{e9}".into()).unwrap(), "\u{e9}");
}

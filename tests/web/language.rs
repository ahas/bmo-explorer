use bmo_explorer::web::search::language::{Declaration, Language, accept_language};
use sha2::{Digest, Sha256};

fn tag(language: Option<Language>) -> Option<String> {
  language.map(|language| language.tag())
}

#[test]
fn a_querys_language_and_region_are_read_from_how_it_is_written() {
  for (query, expected) in [
    ("날씨", Some("ko-KR")),
    ("site:namu.wiki nodejs 설치", Some("ko-KR")),
    ("Next.js app router server actions 사용법", Some("ko-KR")),
    ("Fahrradreparatur selber machen Anleitung", Some("de-DE")),
    ("ベランダ レタス 育て方", Some("ja-JP")),
    ("как вырастить салат на балконе", Some("ru-RU")),
    ("วิธีปลูกผักสลัดที่ระเบียง", Some("th-TH")),
    ("recette facile pour le dîner", Some("fr-FR")),
    ("por qué mi pan no sube", Some("es-ES")),
    ("che tempo fa domani in montagna", Some("it-IT")),
    ("jak naprawić cieknący kran", Some("pl-PL")),
    ("why does my bread not rise", Some("en-US")),
    ("NVIDIA RTX 5090", None),
    ("ThinkPad X1 Carbon", None),
    ("Raspberry Pi 5", None),
    ("Ada Lovelace", None),
    ("Docker Compose", None),
    ("NullPointerException", None),
  ] {
    assert_eq!(tag(Language::of(query)).as_deref(), expected, "{query}");
  }
}

#[test]
fn a_named_tag_comes_before_the_querys_own_language_and_an_unreadable_one_does_not() {
  for (named, expected) in [
    ("ko", "ko-KR"),
    ("en-GB", "en-GB"),
    ("zh-Hant", "zh-TW"),
    ("ko_KR", "de-DE"),
    ("korean", "de-DE"),
    ("und", "de-DE"),
    (" ", "de-DE"),
  ] {
    let found = Language::of_search("Fahrradreparatur selber machen Anleitung", Some(named));

    assert_eq!(tag(found).as_deref(), Some(expected), "{named:?}");
  }
}

#[test]
fn accept_language_lists_each_language_once() {
  assert_eq!(accept_language(Language::named("en-GB").as_ref()), "en-GB,en;q=0.9,en-US;q=0.8");
  assert_eq!(accept_language(Language::named("en-US").as_ref()), "en-US,en;q=0.9");
}

#[test]
fn an_engines_language_names_its_every_region_and_a_region_only_itself() {
  let declared = |written: &str| Declaration::try_from(written.to_owned());
  let names = |written: &str, tag: &str| declared(written).unwrap().names(&Language::named(tag).unwrap());

  assert!(names("ko", "ko-KR"));
  assert!(names("zh-TW", "zh-Hant"));
  assert!(!names("zh-TW", "zh-CN"));
  assert!(!names("*", "ko-KR"));
  assert!(declared("*").unwrap().every());

  for refused in ["", "und", "ko_KR", "zh-Hant", "korean"] {
    assert!(declared(refused).is_err(), "{refused:?}");
  }
}

// The model's licence has it passed on unchanged; its notice names the same checksum.
#[test]
fn the_built_in_language_model_is_the_file_its_author_published() {
  let digest = Sha256::digest(include_bytes!("../../src/web/search/lid.176.ftz"));
  let written: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();

  assert_eq!(written, "8f3472cfe8738a7b6099e8e999c3cbfae0dcd15696aac7d7738a8039db603e83");
  assert!(include_str!("../../src/web/search/lid.176.NOTICE.md").contains(&written));
}

//! The language of a search (docs/web-access.md, 「Search engines」): the one the search names, else the one its
//! query is written in, decided one way for every language from the built-in model (`lid.176.NOTICE.md`) and
//! the Unicode data.

use std::sync::LazyLock;

use fasttext::FastText;
use icu_locale::subtags::Region;
use icu_locale::{LanguageIdentifier, Locale, LocaleExpander};
use icu_properties::props::Script;
use icu_properties::{CodePointMapData, PropertyNamesShort};
use serde::Deserialize;

// The model's probability under which its label is a guess.
const SURE: f32 = 0.6;
// The same for Latin letters alone, `floor + share / letters`: names and codes score high on few letters.
const LATIN_FLOOR: f32 = 0.4;
const LATIN_SHARE: f32 = 5.5;

static MODEL: LazyLock<FastText> = LazyLock::new(|| {
  FastText::load(&mut &include_bytes!("lid.176.ftz")[..]).expect("the built-in language model reads")
});

/// A language and the region it is asked for in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
  language: icu_locale::subtags::Language,
  region: Option<Region>,
}

impl Language {
  /// The language of a search: the one `named` tags, where it is a tag, else the one `query` is written in.
  pub fn of_search(query: &str, named: Option<&str>) -> Option<Self> {
    named.and_then(Self::named).or_else(|| Self::of(query))
  }

  /// The language a BCP 47 tag names, with the region that language is likeliest used in where the tag names
  /// none; none where the text is no tag or names no language.
  pub fn named(tag: &str) -> Option<Self> {
    let mut id: LanguageIdentifier = Locale::try_from_str(tag.trim()).ok()?.id;

    LocaleExpander::new_extended().maximize(&mut id);

    (!id.language.is_unknown()).then_some(Self {
      language: id.language,
      region: id.region,
    })
  }

  /// The language `query` is written in, or none where that is not clear. Letters of another script than Latin
  /// decide alone, since names and code in Latin letters stand in queries of every language; where the model is
  /// unsure of them, their script names the language. Latin letters alone need a surer answer the fewer they
  /// are, so that most names and codes name no language.
  pub fn of(query: &str) -> Option<Self> {
    let scripts = CodePointMapData::<Script>::new();
    // In the order first seen, so a tie goes to the script the query opens with.
    let mut counts: Vec<(Script, usize)> = Vec::new();
    let others: String = query
      .chars()
      .map(|c| {
        let script = scripts.get(c);

        match script {
          Script::Latin => ' ',
          Script::Common if !c.is_alphabetic() => ' ',
          Script::Common | Script::Inherited => c,
          _ => {
            if c.is_alphabetic() {
              match counts.iter_mut().find(|(one, _)| *one == script) {
                Some((_, count)) => *count += 1,
                None => counts.push((script, 1)),
              }
            }
            c
          }
        }
      })
      .collect();
    let (read, bound) = if counts.is_empty() {
      let letters = query.chars().filter(|c| c.is_alphabetic()).count();

      (query.replace(['\n', '\r'], " "), LATIN_FLOOR + LATIN_SHARE / letters as f32)
    } else {
      (others.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase(), SURE)
    };
    let sure = MODEL
      .predict(&read, 1, bound)
      .first()
      .and_then(|found| Self::named(found.label.strip_prefix("__label__")?));

    sure.or_else(|| {
      let (script, _) = counts.into_iter().rev().max_by_key(|(_, count)| *count)?;

      Self::named(&format!("und-{}", PropertyNamesShort::<Script>::new().get(script)?))
    })
  }

  pub fn language(&self) -> &str {
    self.language.as_str()
  }

  pub fn region(&self) -> Option<&str> {
    self.region.as_ref().map(Region::as_str)
  }

  /// `ko-KR`, or the language alone where no region is known.
  pub fn tag(&self) -> String {
    match self.region() {
      Some(region) => format!("{}-{region}", self.language()),
      None => self.language().to_owned(),
    }
  }
}

/// A language an engine declares it answers: `*` for every language, a language for each of its regions, or a
/// language and a region for that one alone.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Declaration(Option<(icu_locale::subtags::Language, Option<Region>)>);

impl Declaration {
  pub fn every(&self) -> bool {
    self.0.is_none()
  }

  /// Whether it names `language` itself, which `*` does not.
  pub fn names(&self, language: &Language) -> bool {
    self.0.is_some_and(|(named, region)| {
      named == language.language && region.is_none_or(|region| language.region == Some(region))
    })
  }
}

impl TryFrom<String> for Declaration {
  type Error = String;

  fn try_from(written: String) -> Result<Self, String> {
    if written == "*" {
      return Ok(Self(None));
    }

    LanguageIdentifier::try_from_str(&written)
      .ok()
      .filter(|id| !id.language.is_unknown() && id.script.is_none() && id.variants.is_empty())
      .map(|id| Self(Some((id.language, id.region))))
      .ok_or_else(|| format!("{written:?} is not *, a language or a language and a region"))
  }
}

impl std::fmt::Display for Declaration {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self.0 {
      None => f.write_str("*"),
      Some((language, None)) => f.write_str(language.as_str()),
      Some((language, Some(region))) => write!(f, "{language}-{region}"),
    }
  }
}

/// `Accept-Language` for a search in `language`: its tag and language, then English.
pub fn accept_language(language: Option<&Language>) -> String {
  preferred_languages(language)
    .iter()
    .enumerate()
    .map(|(at, one)| match at {
      0 => one.clone(),
      _ => format!("{one};q=0.{}", 10 - at),
    })
    .collect::<Vec<_>>()
    .join(",")
}

/// The languages asked for, in the order they are preferred.
pub fn preferred_languages(language: Option<&Language>) -> Vec<String> {
  let mut wanted: Vec<String> = language
    .map(|language| vec![language.tag(), language.language().to_owned()])
    .unwrap_or_default();

  wanted.extend(["en-US".to_owned(), "en".to_owned()]);

  let mut seen = Vec::new();

  wanted.retain(|one| {
    let new = !seen.contains(one);

    seen.push(one.clone());
    new
  });
  wanted
}

//! The language a page is asked for in (docs/web-access.md): `pages.toml` in this repository's folder of the
//! data root, else the installation's `language` in `env/receiver.toml`, else none. Read at every page read,
//! so an edit holds from the next one on and outlives an update.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde::Deserialize;

use crate::web::error::{Failure, WebError, WebResult};
use crate::web::search::language::{Language, accept_language, preferred_languages};

/// The settings file's name in this repository's folder of the data root.
pub const FILE: &str = "pages.toml";

// What a page is asked for in where no language is set: multiple languages, none of them ahead.
const NO_LANGUAGE: &str = "mul";

/// Where the two files stand; nowhere on a reading that names none, which has no page language.
#[derive(Clone, Debug, Default)]
pub struct PageLanguage {
  places: Option<Places>,
}

#[derive(Clone, Debug)]
struct Places {
  written: PathBuf,
  installed: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
  language: String,
}

// The installation's file holds other settings and secrets, none of them read here.
#[derive(Deserialize)]
struct Installed {
  language: String,
}

impl PageLanguage {
  /// The files of one data root.
  pub fn under(root: &Path) -> Self {
    Self::at(root.join(crate::store::FOLDER).join(FILE), root.join("env").join("receiver.toml"))
  }

  /// The operator's file and the installation's, at places of the caller's own.
  pub fn at(written: impl Into<PathBuf>, installed: impl Into<PathBuf>) -> Self {
    Self {
      places: Some(Places {
        written: written.into(),
        installed: installed.into(),
      }),
    }
  }

  /// The language set, or none. The operator's file decides where it stands, an empty value meaning none, and
  /// is refused where it does not read; the installation's file never fails a page read.
  pub fn read(&self) -> WebResult<Option<Language>> {
    let Some(places) = &self.places else {
      return Ok(None);
    };
    let place = &places.written;
    let refused = |why: String| {
      WebError::new(
        format!("Page language settings at {} are not read: {why}", place.display()),
        Failure::Transport,
      )
    };
    let text = match std::fs::read_to_string(place) {
      Ok(text) => text,
      Err(why) if why.kind() == ErrorKind::NotFound => return Ok(installed(&places.installed)),
      Err(why) => return Err(refused(why.to_string())),
    };
    let written: Written = toml::from_str(&text).map_err(|why| refused(why.message().to_owned()))?;

    if written.language.is_empty() {
      return Ok(None);
    }

    Language::named(&written.language)
      .map(Some)
      .ok_or_else(|| refused("`language` is no language tag".to_owned()))
  }

  /// The languages a browser started now prefers, in order; none where no language is set, which leaves it
  /// its own.
  pub fn browser_languages(&self) -> WebResult<Vec<String>> {
    Ok(match self.read()? {
      Some(language) => preferred_languages(Some(&language)),
      None => Vec::new(),
    })
  }

  /// `Accept-Language` of a page read as the settings stand now.
  pub fn accept_language(&self) -> WebResult<String> {
    Ok(match self.read()? {
      Some(language) => accept_language(Some(&language)),
      None => NO_LANGUAGE.to_owned(),
    })
  }
}

// The installation's language. What stands in the file is never said, since it holds secrets.
fn installed(place: &Path) -> Option<Language> {
  static SAID: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

  let language = std::fs::read_to_string(place)
    .ok()
    .and_then(|text| toml::from_str::<Installed>(&text).ok())
    .and_then(|installed| Language::named(&installed.language));

  if language.is_none() && SAID.lock().unwrap_or_else(|held| held.into_inner()).insert(place.to_owned()) {
    eprintln!(
      "bmo-explorer: no `language` is read from {}; pages are asked for in no language",
      place.display()
    );
  }

  language
}

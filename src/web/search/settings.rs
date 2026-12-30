//! The operator's word on the engines (docs/api.md, 「Settings and data」): `search-engines.toml` in this
//! repository's folder of the data root, laid over the roster and read at each search, so an edit holds from the
//! next one on and outlives an update.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::web::error::{Failure, WebError, WebResult};
use crate::web::search::engine::declared;
use crate::web::search::language::Declaration;

/// The settings file's name in this repository's folder of the data root.
pub const FILE: &str = "search-engines.toml";

/// Where the operator's file stands; nowhere on a reading that names none, which takes the roster as it is.
#[derive(Clone, Debug, Default)]
pub struct EngineSettings {
  pub place: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
  #[serde(default)]
  engine: HashMap<String, Entry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
  languages: Vec<Declaration>,
}

/// The settings as one reading of the file found them.
#[derive(Debug, Default)]
pub struct Settled(Written);

impl Settled {
  /// The languages an engine answers: the file's, where it names the engine, else the roster's.
  pub fn languages(&self, engine: &str) -> &[Declaration] {
    self
      .0
      .engine
      .get(engine)
      .map_or_else(|| declared(engine).languages, |entry| &entry.languages)
  }
}

impl EngineSettings {
  /// The settings file of one data root.
  pub fn under(root: &Path) -> Self {
    Self::at(root.join(crate::store::FOLDER).join(FILE))
  }

  /// The settings file at a place of the caller's own.
  pub fn at(place: impl Into<PathBuf>) -> Self {
    Self {
      place: Some(place.into()),
    }
  }

  /// The settings as they stand now: the roster's where no file stands, and a refusal naming the file and why
  /// where one stands and does not read. An engine this build does not ask is passed over.
  pub fn read(&self) -> WebResult<Settled> {
    let Some(place) = &self.place else {
      return Ok(Settled::default());
    };
    let refused = |why: String| {
      WebError::new(
        format!("Search engine settings at {} are not read: {why}", place.display()),
        Failure::Transport,
      )
    };

    match std::fs::read_to_string(place) {
      Ok(written) => toml::from_str(&written).map(Settled).map_err(|why| refused(why.to_string())),
      Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(Settled::default()),
      Err(why) => Err(refused(why.to_string())),
    }
  }
}

//! The machine's browser places (docs/web-access.md, 「Lifetime and cleanup」): a browser holds one for as long
//! as it lives, so no more than this many run on the machine at once, whichever process started them. A
//! place is an advisory lock on a file in the temporary directory — the same lock `flock(1)` takes, so
//! every process on the machine counts the same places — let go with the process holding it however it ends.

use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::time::Duration;

// How often a start that found every place taken looks again.
const POLL: Duration = Duration::from_millis(250);

// How many places the machine has where `BMO_CHROME_PLACES` names no other number (docs/web-access.md,
// 「Lifetime and cleanup」).
const PLACES: usize = 3;

/// The places' lock files: `BMO_CHROME_PLACES` of them, three where it is not set, in
/// `BMO_CHROME_PLACES_DIR` or the temporary directory; or why a number it names does not read.
pub fn place_paths() -> Result<Vec<PathBuf>, String> {
  let count = match std::env::var("BMO_CHROME_PLACES") {
    Err(std::env::VarError::NotPresent) => PLACES,
    Err(std::env::VarError::NotUnicode(_)) => return Err("BMO_CHROME_PLACES is not text".to_owned()),
    Ok(named) => named
      .parse::<usize>()
      .ok()
      .filter(|n| *n > 0)
      .ok_or_else(|| format!("BMO_CHROME_PLACES is {named}, not a whole number of places above 0"))?,
  };
  let dir = std::env::var_os("BMO_CHROME_PLACES_DIR")
    .filter(|dir| !dir.is_empty())
    .map_or_else(std::env::temp_dir, PathBuf::from);

  Ok((1..=count).map(|at| dir.join(format!("bmo-chrome-place-{at}.lock"))).collect())
}

/// A place held; given back when dropped.
pub struct Place {
  _file: File,
}

// The place at `path` where it is free, none where another holds it, or why its lock file cannot be opened.
fn take(path: &PathBuf) -> std::io::Result<Option<Place>> {
  let file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
  // SAFETY: an advisory lock on a file this process holds open.
  let taken = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;

  Ok(taken.then_some(Place { _file: file }))
}

/// The first free place, waited for however long every place stays taken; why not, where no place's lock
/// file can be opened at all.
pub async fn take_any(paths: &[PathBuf]) -> Result<Place, String> {
  loop {
    let mut opened = false;
    let mut refusal = None;

    for path in paths {
      match take(path) {
        Ok(Some(place)) => return Ok(place),
        Ok(None) => opened = true,
        Err(why) => refusal = Some(format!("{}: {why}", path.display())),
      }
    }

    if !opened {
      return Err(refusal.unwrap_or_else(|| "this machine names no browser place".to_owned()));
    }

    tokio::time::sleep(POLL).await;
  }
}

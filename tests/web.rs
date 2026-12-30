//! The web layer's tests (docs/web-access.md), one module per module of `bmo_explorer::web`, and the stand-ins
//! they read the web through in `testing`.

mod address;
mod browser;
mod browser_challenge;
mod browser_copy;
mod browser_ddddocr;
mod browser_display;
mod browser_firefox;
mod browser_places;
mod browser_profile;
mod browser_proxy;
mod browser_road;
mod browser_road_change;
mod browser_track;
mod classify;
mod client;
mod error;
mod identity;
mod jar;
mod language;
mod pacing;
mod page_language;
mod pdf;
mod picture;
mod picture_raster;
mod search;
mod session;
mod slice;
mod vision;

pub(crate) mod testing;

//! Openly licensed music for Mint. `server` answers Mint, `catalog` puts the sources together, and
//! `archive` and `openaudio` each know one of them.

pub mod archive;
pub mod catalog;
pub mod covers;
pub mod entry;
pub mod licence;
pub mod openaudio;
pub mod server;
pub mod shelves;
pub mod text;
pub mod web;

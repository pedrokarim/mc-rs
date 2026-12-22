//! Illageois en groupe : capitaines et patrouilles de pillards, puis raids sur les villages.
//!
//! PMMP n'a ni patrouilles ni raids : la référence est le comportement de BDS 1.26.70.3, relevé par les suites
//! de parité `patrouilles` et `raids` (`scripts/dev/bds_capture/harnesses/88-*.json`), et les définitions du pack
//! de comportement (`pillager.json`, `vindicator.json`, `spawn_rules/pillager_patrol.json`).

pub mod captain;
pub mod celebration;
pub mod march;
pub mod patrol;
pub mod patrol_walk;
pub mod raids;
pub mod waves;

pub use raids::Raids;

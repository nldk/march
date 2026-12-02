//! Starting armies (Studio part 4, track C): the `army` language
//! (packs/hoi4/lib/army.march) lowered to the game's order-of-battle
//! files, the changes to the country's history file that load them, the
//! game data it is checked against, and reading / importing the game's own
//! armies. Spec: docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md §3, §7.

pub mod country;
pub mod data;
pub mod import;
pub mod lower;
pub mod read;
pub mod setup;

pub use country::{DlcCond, army_patch_ops, drop_later_oob_resets, replaced_keys};
pub use import::{import_army, import_army_from_install, render_army};
pub use lower::{ArmyCx, ArmyLowered, OOB_KEYS, lower_army, oob_name};
pub use read::{read_army_start, read_oob, registered_oobs};
pub use setup::{SetupArmies, setup_armies};

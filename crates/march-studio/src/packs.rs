//! The one place in the Studio that names game packs.

use march_gamepack::GamePack;
use std::sync::Arc;

/// Game packs compiled into the Studio.
pub fn packs() -> Vec<Arc<dyn GamePack>> {
    match march_hoi4::Hoi4Pack::bundled() {
        Ok(pack) => vec![Arc::new(pack)],
        Err(_) => Vec::new(),
    }
}

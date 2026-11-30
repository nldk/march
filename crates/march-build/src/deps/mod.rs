//! MARCH libraries: `march-lib.toml`, path and git resolution, version
//! unification and `march.lock`.

mod checksum;
pub mod git;
pub mod library;
mod resolve;
mod unify;

pub use checksum::checksum;
pub use library::{LIBRARY_FILE, LibraryManifest};
pub use resolve::{
    Resolution, ResolveOptions, ResolvedLibrary, default_cache_dir, resolve_libraries,
};
pub use unify::{Requirement, UnifyError, compat_key, unify};

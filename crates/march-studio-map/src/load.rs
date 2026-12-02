//! Loading the map off the UI thread: where it comes from (the project's
//! game pack, the install, the pack's cache folder) and why it may not be
//! there.

use crate::look::LookImages;
use march_gamepack::GamePack;
use march_map::{CacheStatus, Map};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

/// Why there is no map to show: a title and a sentence for the empty state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailable {
    pub title: String,
    pub body: String,
}

impl Unavailable {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Unavailable {
        Unavailable {
            title: title.into(),
            body: body.into(),
        }
    }

    /// The game is not installed (or not found).
    pub fn no_install() -> Unavailable {
        Unavailable::new(
            "Game not found",
            "The map is read from your installed game, and none was found. Install the \
             game, or set MARCH_GAME_DIR to its folder and reopen the project. Everything \
             else in the Studio works without it.",
        )
    }

    /// The game pack has no map support.
    pub fn no_map_support() -> Unavailable {
        Unavailable::new(
            "No map for this game",
            "This project's game pack does not read a map, so there is nothing to show here.",
        )
    }
}

/// A loaded map, ready to show.
pub struct Loaded {
    pub map: Arc<Map>,
    pub look: Option<Arc<LookImages>>,
    pub status: CacheStatus,
    pub took: Duration,
}

/// Where to load the map from.
#[derive(Clone)]
pub struct MapSpec {
    pub pack: Arc<dyn GamePack>,
    pub install: PathBuf,
    pub cache: PathBuf,
}

impl MapSpec {
    /// The map of `pack`'s game: the install from `MARCH_GAME_DIR` or the
    /// pack's detection, the cache in `$MARCH_CACHE_DIR/packs/<pack>` or
    /// the user cache folder.
    pub fn from_pack(pack: Arc<dyn GamePack>) -> Result<MapSpec, Unavailable> {
        let install = std::env::var_os("MARCH_GAME_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| pack.detect_install());
        MapSpec::with_install(pack, install)
    }

    /// The map of `pack`'s game installed at `install` (the folder the
    /// host already found, e.g. from its settings); the cache as in
    /// [`MapSpec::from_pack`].
    pub fn with_install(
        pack: Arc<dyn GamePack>,
        install: Option<PathBuf>,
    ) -> Result<MapSpec, Unavailable> {
        if pack.map_source().is_none() {
            return Err(Unavailable::no_map_support());
        }
        let install = install
            .filter(|d| d.is_dir())
            .ok_or_else(Unavailable::no_install)?;
        let cache = std::env::var_os("MARCH_CACHE_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                march_gamepack::platform::UserDirs::current()
                    .cache
                    .map(|c| c.join("march"))
            })
            .map(|d| d.join("packs").join(pack.id()))
            .unwrap_or_else(|| std::env::temp_dir().join("march-cache").join(pack.id()));
        Ok(MapSpec {
            pack,
            install,
            cache,
        })
    }

    /// Where the map's country flags come from.
    pub fn flags(&self) -> crate::flags::FlagSource {
        crate::flags::FlagSource {
            pack: self.pack.clone(),
            install: self.install.clone(),
        }
    }

    /// Loads the map (cached) and the game's look images.
    pub fn load(&self) -> Result<Loaded, Unavailable> {
        let start = Instant::now();
        let source = self
            .pack
            .map_source()
            .ok_or_else(Unavailable::no_map_support)?;
        let (map, status) =
            march_map::load_cached(source, &self.install, &self.cache).map_err(|e| {
                Unavailable::new(
                    "The map could not be read",
                    format!("Reading the map from {}: {e}", self.install.display()),
                )
            })?;
        let look = crate::look::load(source, &self.install).map(Arc::new);
        Ok(Loaded {
            map: Arc::new(map),
            look,
            status,
            took: start.elapsed(),
        })
    }
}

/// A map loading on a background thread.
pub struct Loading {
    rx: Receiver<Result<Loaded, Unavailable>>,
    pub since: Instant,
}

impl Loading {
    pub fn start(spec: MapSpec, notify: impl Fn() + Send + 'static) -> Loading {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("march-map-load".into())
            .spawn(move || {
                let _ = tx.send(spec.load());
                notify();
            })
            .expect("spawn map loading thread");
        Loading {
            rx,
            since: Instant::now(),
        }
    }

    /// The result, once there.
    pub fn poll(&self) -> Option<Result<Loaded, Unavailable>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Unavailable::new(
                "The map could not be read",
                "Loading stopped unexpectedly.",
            ))),
        }
    }
}

//! Where a game's map comes from ([`MapSource`]) and the binary cache that
//! makes opening it fast.
//!
//! The cache file is `<cache dir>/<game version>/map.bin`: the magic
//! `MARCHMAP`, a format number, the SHA-256 fingerprint of the game version
//! and every input file's path, size and modification time, then the
//! rasterised map ([`Parts`]; the raster run-length encoded). Anything that
//! does not match is rebuilt from the game files; failing to write the
//! cache is not an error.

use crate::bin::{Codec, Reader, Writer, record};
use crate::input::{
    Adjacency, AdjacencyKind, Country, MapInput, ProvinceDef, ProvinceKind, Railway, Region, State,
};
use crate::map::{Map, Parts, ProvinceRaster};
use crate::{MapError, MapWarning};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// How a game pack reads its game's map (contract 2 §6,
/// `GamePack::map_source`). Implementations know the file names and
/// formats; this crate does everything else.
pub trait MapSource: Send + Sync {
    /// Version of the game at `install` (part of the cache key).
    fn version(&self, install: &Path) -> Option<String>;
    /// Every file or folder [`MapSource::read`] reads. Folders are walked
    /// recursively; a change in size or modification time of anything below
    /// them rebuilds the cache.
    fn inputs(&self, install: &Path) -> Vec<PathBuf>;
    /// Reads the map from the game files.
    fn read(&self, install: &Path) -> Result<MapInput, MapError>;
    /// Where the game's own map pictures are, for drawing the map the way
    /// the game does (none by default). They are read at runtime by the
    /// viewer and never cached or copied.
    fn look(&self, _install: &Path) -> MapLook {
        MapLook::default()
    }
    /// Images of country `tag`'s flag that exist in the install, best
    /// first (the one the game shows at the start, then plainer ones);
    /// TGA, PNG or DDS, read at runtime by the viewer and never cached or
    /// copied. None by default.
    fn flag(&self, _install: &Path, _tag: &str) -> Vec<PathBuf> {
        Vec::new()
    }
}

/// The game's own map pictures ([`MapSource::look`]); every one optional.
/// All cover the whole map, rows top-down, at any resolution.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapLook {
    /// Land colour (a DDS or 24-bit BMP).
    pub colormap: Option<PathBuf>,
    /// Water colour (a DDS or 24-bit BMP).
    pub water_colormap: Option<PathBuf>,
    /// Height, an 8-bit indexed BMP whose palette is grey levels.
    pub heightmap: Option<PathBuf>,
    /// Rivers, an 8-bit indexed BMP: indices below 254 are river pixels.
    pub rivers: Option<PathBuf>,
    /// Height (0–1) of the sea surface in the height map.
    pub sea_level: Option<f32>,
}

/// Whether [`load_cached`] used the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheStatus {
    /// Read from the cache file.
    Hit,
    /// Read from the game files (and the cache written, if possible).
    Built,
}

const MAGIC: &[u8; 8] = b"MARCHMAP";
/// Bump when the encoding or `Parts` change.
const FORMAT: u32 = 3;

/// The game version as a folder name: characters outside `[A-Za-z0-9._-]`
/// become `_`.
fn version_folder(version: Option<&str>) -> String {
    match version {
        Some(v) if !v.is_empty() => v
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "._-".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect(),
        _ => "unknown".into(),
    }
}

/// Where [`load_cached`] keeps the map of the game at `install`.
pub fn cache_path(source: &dyn MapSource, install: &Path, cache_dir: &Path) -> PathBuf {
    cache_dir
        .join(version_folder(source.version(install).as_deref()))
        .join("map.bin")
}

fn hash_path(h: &mut Sha256, path: &Path) {
    h.update(path.to_string_lossy().as_bytes());
    h.update([0]);
    let Ok(meta) = std::fs::metadata(path) else {
        h.update(b"missing\0");
        return;
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    h.update(meta.len().to_le_bytes());
    h.update(mtime.to_le_bytes());
    if meta.is_dir()
        && let Ok(entries) = std::fs::read_dir(path)
    {
        let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        children.sort();
        for child in children {
            hash_path(h, &child);
        }
    }
}

fn fingerprint(source: &dyn MapSource, install: &Path) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(FORMAT.to_le_bytes());
    h.update(source.version(install).unwrap_or_default().as_bytes());
    h.update([0]);
    for path in source.inputs(install) {
        hash_path(&mut h, &path);
    }
    h.finalize().into()
}

/// Loads the map of the game at `install`, from the cache below
/// `cache_dir` when it is up to date (a game pack's cache folder, e.g.
/// `<user cache>/march/packs/<pack id>`), else from the game files.
pub fn load_cached(
    source: &dyn MapSource,
    install: &Path,
    cache_dir: &Path,
) -> Result<(Map, CacheStatus), MapError> {
    let path = cache_path(source, install, cache_dir);
    let key = fingerprint(source, install);
    if let Ok(bytes) = std::fs::read(&path)
        && let Ok(parts) = decode(&bytes, &key)
    {
        return Ok((Map::from_parts(parts), CacheStatus::Hit));
    }
    let parts = Parts::from_input(source.read(install)?);
    let _ = write_atomic(&path, &encode(&parts, &key));
    Ok((Map::from_parts(parts), CacheStatus::Built))
}

/// Loads the map from the game files without a cache.
pub fn load(source: &dyn MapSource, install: &Path) -> Result<Map, MapError> {
    Ok(Map::build(source.read(install)?))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("map.bin.{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn encode(parts: &Parts, key: &[u8; 32]) -> Vec<u8> {
    let mut w = Writer::new();
    w.buf.extend_from_slice(MAGIC);
    w.buf.extend_from_slice(&FORMAT.to_le_bytes());
    w.buf.extend_from_slice(key);
    w.put(parts);
    w.buf
}

fn decode(bytes: &[u8], key: &[u8; 32]) -> Result<Parts, MapError> {
    let mut r = Reader::new(bytes);
    let stale = || MapError::Cache("out of date".into());
    if r.bytes(8)? != MAGIC || r.bytes(4)? != FORMAT.to_le_bytes() || r.bytes(32)? != key {
        return Err(stale());
    }
    let parts: Parts = r.get()?;
    if !r.at_end() {
        return Err(MapError::Cache("file is damaged".into()));
    }
    Ok(parts)
}

impl Codec for ProvinceRaster {
    /// Run-length encoded: (id, run length) pairs over the rows.
    fn put(&self, w: &mut Writer) {
        w.put(&self.width);
        w.put(&self.height);
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for &id in &self.ids {
            match runs.last_mut() {
                Some((last, n)) if *last == id => *n += 1,
                _ => runs.push((id, 1)),
            }
        }
        w.put(&runs);
    }

    fn get(r: &mut Reader) -> Result<Self, MapError> {
        let width: u32 = r.get()?;
        let height: u32 = r.get()?;
        let runs: Vec<(u32, u32)> = r.get()?;
        let total = width as usize * height as usize;
        let mut ids = Vec::with_capacity(total);
        for (id, n) in runs {
            if ids.len() + n as usize > total {
                return Err(MapError::Cache("file is damaged".into()));
            }
            ids.extend(std::iter::repeat_n(id, n as usize));
        }
        if ids.len() != total {
            return Err(MapError::Cache("file is damaged".into()));
        }
        Ok(ProvinceRaster { width, height, ids })
    }
}

macro_rules! unit_enum {
    ($t:ty { $($v:ident = $n:literal),* }) => {
        impl Codec for $t {
            fn put(&self, w: &mut Writer) {
                let n: u8 = match self { $(<$t>::$v => $n,)* };
                w.put(&n);
            }
            fn get(r: &mut Reader) -> Result<Self, MapError> {
                match r.get::<u8>()? {
                    $($n => Ok(<$t>::$v),)*
                    _ => Err(MapError::Cache("file is damaged".into())),
                }
            }
        }
    };
}
unit_enum!(ProvinceKind { Land = 0, Sea = 1, Lake = 2 });
unit_enum!(AdjacencyKind { Crossing = 0, Impassable = 1 });

record!(ProvinceDef {
    id,
    color,
    kind,
    coastal,
    terrain,
    continent
});
record!(Adjacency {
    from,
    to,
    kind,
    through
});
record!(State {
    id,
    key,
    name,
    provinces,
    owner,
    controller,
    cores,
    claims,
    manpower,
    category,
    buildings,
    province_buildings,
    victory_points,
    impassable,
    resources,
});
record!(Railway { level, provinces });
record!(Country {
    tag,
    name,
    color,
    capital
});
record!(Region {
    id,
    key,
    name,
    provinces
});
record!(Parts {
    raster,
    defs,
    adjacencies,
    states,
    countries,
    regions,
    continents,
    wrap_x,
    supply_nodes,
    railways,
    warnings,
});

impl Codec for MapWarning {
    fn put(&self, w: &mut Writer) {
        use MapWarning::*;
        match self {
            UnknownColor {
                color,
                x,
                y,
                pixels,
            } => {
                w.put(&0u8);
                w.put(color);
                w.put(x);
                w.put(y);
                w.put(pixels);
            }
            DuplicateColor {
                color,
                first,
                second,
            } => {
                w.put(&1u8);
                w.put(color);
                w.put(first);
                w.put(second);
            }
            DuplicateProvince { province } => {
                w.put(&2u8);
                w.put(province);
            }
            ProvinceWithoutPixels { province } => {
                w.put(&3u8);
                w.put(province);
            }
            ProvinceInTwoStates {
                province,
                first,
                second,
            } => {
                w.put(&4u8);
                w.put(province);
                w.put(first);
                w.put(second);
            }
            UnknownProvince { state, province } => {
                w.put(&5u8);
                w.put(state);
                w.put(province);
            }
            DuplicateState { state } => {
                w.put(&6u8);
                w.put(state);
            }
            UnknownCountry { state, tag } => {
                w.put(&7u8);
                w.put(state);
                w.put(tag);
            }
            Source { file, message } => {
                w.put(&8u8);
                w.put(file);
                w.put(message);
            }
        }
    }

    fn get(r: &mut Reader) -> Result<Self, MapError> {
        use MapWarning::*;
        Ok(match r.get::<u8>()? {
            0 => UnknownColor {
                color: r.get()?,
                x: r.get()?,
                y: r.get()?,
                pixels: r.get()?,
            },
            1 => DuplicateColor {
                color: r.get()?,
                first: r.get()?,
                second: r.get()?,
            },
            2 => DuplicateProvince { province: r.get()? },
            3 => ProvinceWithoutPixels { province: r.get()? },
            4 => ProvinceInTwoStates {
                province: r.get()?,
                first: r.get()?,
                second: r.get()?,
            },
            5 => UnknownProvince {
                state: r.get()?,
                province: r.get()?,
            },
            6 => DuplicateState { state: r.get()? },
            7 => UnknownCountry {
                state: r.get()?,
                tag: r.get()?,
            },
            8 => Source {
                file: r.get()?,
                message: r.get()?,
            },
            _ => return Err(MapError::Cache("file is damaged".into())),
        })
    }
}

mod common;

use march_map::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A source whose "game" is one file in a folder: `version.txt` holds the
/// version; any change to `data.txt` must rebuild.
struct Fake {
    reads: AtomicUsize,
}

impl Fake {
    fn new() -> Fake {
        Fake {
            reads: AtomicUsize::new(0),
        }
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl MapSource for Fake {
    fn version(&self, install: &Path) -> Option<String> {
        std::fs::read_to_string(install.join("version.txt")).ok()
    }

    fn inputs(&self, install: &Path) -> Vec<PathBuf> {
        vec![install.join("data")]
    }

    fn read(&self, _install: &Path) -> Result<MapInput, MapError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let mut input = common::input();
        input.warnings.push(MapWarning::Source {
            file: "data/x.txt".into(),
            message: "bad line".into(),
        });
        input.states[0].victory_points.push((1, 2.5));
        input.states[0].buildings.insert("infrastructure".into(), 3);
        input.adjacencies.push(Adjacency {
            from: 1,
            to: 6,
            kind: AdjacencyKind::Crossing,
            through: Some(5),
        });
        input.regions.push(Region {
            id: 1,
            key: "REGION_1".into(),
            name: "North".into(),
            provinces: vec![1, 2, 5],
        });
        input.continents.push("europe".into());
        input.states[0].resources.insert("oil".into(), 12.0);
        input.states[1].resources.insert("steel".into(), 4.5);
        input.supply_nodes = vec![1, 3];
        input.railways.push(Railway {
            level: 2,
            provinces: vec![1, 2, 4],
        });
        Ok(input)
    }
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("march-map-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("install/data/sub")).unwrap();
    std::fs::write(dir.join("install/version.txt"), "1.2.3").unwrap();
    std::fs::write(dir.join("install/data/sub/a.txt"), "a").unwrap();
    dir
}

#[test]
fn second_load_is_a_cache_hit_with_the_same_map() {
    let dir = temp("hit");
    let (install, cache) = (dir.join("install"), dir.join("cache"));
    let source = Fake::new();
    let (first, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Built);
    assert!(cache_path(&source, &install, &cache).is_file());
    assert_eq!(
        cache_path(&source, &install, &cache),
        cache.join("1.2.3").join("map.bin")
    );
    let (second, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Hit);
    assert_eq!(source.reads(), 1);
    assert_eq!(first, second);
    assert_eq!(first, Map::build(source.read(&install).unwrap()));
}

#[test]
fn stale_cache_is_rebuilt() {
    let dir = temp("stale");
    let (install, cache) = (dir.join("install"), dir.join("cache"));
    let source = Fake::new();
    load_cached(&source, &install, &cache).unwrap();
    // A changed file deep inside an input folder (size changes too, so the
    // check does not depend on the file system's time resolution).
    std::fs::write(install.join("data/sub/a.txt"), "changed").unwrap();
    let (_, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Built);
    // A new file.
    std::fs::write(install.join("data/b.txt"), "b").unwrap();
    let (_, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Built);
    assert_eq!(source.reads(), 3);
}

#[test]
fn corrupt_cache_is_rebuilt() {
    let dir = temp("corrupt");
    let (install, cache) = (dir.join("install"), dir.join("cache"));
    let source = Fake::new();
    let (map, _) = load_cached(&source, &install, &cache).unwrap();
    let path = cache_path(&source, &install, &cache);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    let (again, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Built);
    assert_eq!(map, again);
    std::fs::write(&path, b"garbage").unwrap();
    let (_, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Built);
    let (_, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Hit, "rewritten after the rebuild");
}

#[test]
fn new_version_gets_its_own_file() {
    let dir = temp("version");
    let (install, cache) = (dir.join("install"), dir.join("cache"));
    let source = Fake::new();
    load_cached(&source, &install, &cache).unwrap();
    std::fs::write(install.join("version.txt"), "1.3/beta").unwrap();
    let (_, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Built);
    assert_eq!(
        cache_path(&source, &install, &cache),
        cache.join("1.3_beta").join("map.bin")
    );
}

#[test]
fn unwritable_cache_still_loads() {
    let dir = temp("unwritable");
    let install = dir.join("install");
    // The cache "folder" is a file: nothing can be written below it.
    let cache = dir.join("cache-file");
    std::fs::write(&cache, "x").unwrap();
    let source = Fake::new();
    let (map, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Built);
    assert_eq!(map.state_of(1), Some(10));
}

#[test]
fn resources_and_supply_round_trip_cache() {
    let dir = temp("supply");
    let (install, cache) = (dir.join("install"), dir.join("cache"));
    let source = Fake::new();
    let (built, _) = load_cached(&source, &install, &cache).unwrap();
    let (hit, status) = load_cached(&source, &install, &cache).unwrap();
    assert_eq!(status, CacheStatus::Hit);
    for map in [&built, &hit] {
        assert_eq!(map.state(10).unwrap().resources["oil"], 12.0);
        assert_eq!(map.state(11).unwrap().resources["steel"], 4.5);
        assert_eq!(map.supply_nodes(), &[1, 3]);
        assert_eq!(map.railways()[0].level, 2);
        assert_eq!(map.railways()[0].provinces, vec![1, 2, 4]);
    }
}

//! Process-wide read-only cache for 104319 runtime test fixtures.
//!
//! Avoids repeatedly decompressing and deserializing `game_maps_174.json`,
//! `game_graphs_174.json.gz`, `statescript_codecs_174.json`, `game_heroes_174.json`,
//! `game_schemas_174.json`, and `SceneAssets` across 280+ `tier:t3a-runtime` tests.
//! Strictly immutable: never store mutable room state here.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use crate::game_content::MapCatalog;
use crate::scene_assets::SceneAssets;
use crate::script_codecs::CodecTable;
use crate::script_graph::GraphStore;

pub(crate) struct SharedRuntime104319 {
    pub(crate) root: PathBuf,
    maps: OnceLock<Arc<MapCatalog>>,
    scene_assets: OnceLock<Arc<SceneAssets>>,
    graphs: OnceLock<Arc<GraphStore>>,
    codecs: OnceLock<Arc<CodecTable>>,
}

static SHARED_RUNTIME: OnceLock<Arc<SharedRuntime104319>> = OnceLock::new();

pub(crate) fn runtime_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ORPHEUS_RUNTIME_DIR") {
        return PathBuf::from(dir);
    }
    panic!(
        "ORPHEUS_RUNTIME_DIR is not set. Point it to your derived 104319 runtime \
         (e.g. %LOCALAPPDATA%\\ORPHEUS\\runtime-104319-fresh)."
    );
}

pub(crate) fn shared_runtime_104319() -> Arc<SharedRuntime104319> {
    SHARED_RUNTIME
        .get_or_init(|| {
            Arc::new(SharedRuntime104319 {
                root: runtime_dir(),
                maps: OnceLock::new(),
                scene_assets: OnceLock::new(),
                graphs: OnceLock::new(),
                codecs: OnceLock::new(),
            })
        })
        .clone()
}

impl SharedRuntime104319 {
    pub(crate) fn root_dir(&self) -> &std::path::Path {
        &self.root
    }

    pub(crate) fn maps(&self) -> Arc<MapCatalog> {
        self.maps
            .get_or_init(|| {
                Arc::new(
                    MapCatalog::load(self.root.join("data/game_maps_174.json"))
                        .expect("load data/game_maps_174.json from ORPHEUS_RUNTIME_DIR"),
                )
            })
            .clone()
    }

    pub(crate) fn scene_assets(&self) -> Arc<SceneAssets> {
        self.scene_assets
            .get_or_init(|| {
                Arc::new(
                    SceneAssets::load(&self.root)
                        .expect("load SceneAssets from ORPHEUS_RUNTIME_DIR"),
                )
            })
            .clone()
    }

    pub(crate) fn graphs(&self) -> Arc<GraphStore> {
        self.graphs
            .get_or_init(|| {
                Arc::new(
                    GraphStore::load(self.root.join("data/game_graphs_174.json.gz"))
                        .expect("load data/game_graphs_174.json.gz from ORPHEUS_RUNTIME_DIR"),
                )
            })
            .clone()
    }

    pub(crate) fn codecs(&self) -> Arc<CodecTable> {
        self.codecs
            .get_or_init(|| {
                Arc::new(
                    CodecTable::load(self.root.join("data/statescript_codecs_174.json"))
                        .expect("load data/statescript_codecs_174.json from ORPHEUS_RUNTIME_DIR"),
                )
            })
            .clone()
    }
}

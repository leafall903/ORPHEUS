use std::io;

use super::SceneAssets;
use crate::{game_content::GameMap, room_primitives::MAP_ENTITY_BIT};

impl SceneAssets {
    pub(super) fn prepare_voice_placements(&self, map: &mut GameMap) -> io::Result<()> {
        for voice in self.maps.voice_placements(map.map_guid, map.mode_guid) {
            if voice.placeable & MAP_ENTITY_BIT != 0
                || !voice
                    .position
                    .iter()
                    .all(|coordinate| coordinate.is_finite())
                || voice.script_bindings.is_empty()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid voice placement {}", voice.placeable),
                ));
            }
            if !self
                .actor_voice
                .as_ref()
                .is_some_and(|catalog| catalog.has_voice_set(voice.voice_set))
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "voice placement {} references missing voice set {:016X}",
                        voice.placeable, voice.voice_set
                    ),
                ));
            }
            for binding in &voice.script_bindings {
                if self.graphs.graph(binding.graph).is_none() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "voice placement {} references missing graph {:04X}",
                            voice.placeable, binding.graph
                        ),
                    ));
                }
            }
            if !map.placeables.contains(&voice.placeable) {
                map.placeables.push(voice.placeable);
            }
        }
        Ok(())
    }
}

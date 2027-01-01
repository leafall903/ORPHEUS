//! Skirmish maps, for the solo launch override and imported Workshop modes.

use super::*;

const MODE_SKIRMISH: u64 = 0x0230_0000_0000_0010;

impl MapCatalog {
    /// The map a solo Practice Range launch opens. `ORPHEUS_PRACTICE_MAP` names another
    /// map (display name or hex GUID), which then runs Skirmish instead of the training mode.
    pub fn practice_launch_map(&self) -> GameMap {
        std::env::var("ORPHEUS_PRACTICE_MAP")
            .ok()
            .and_then(|wanted| {
                let map = self.skirmish_map(wanted.trim());
                if map.is_none() {
                    orpheus_core::log_warn!(
                        "lobby",
                        "ORPHEUS_PRACTICE_MAP={wanted}: no such Skirmish map"
                    );
                }
                map
            })
            .or_else(|| {
                self.game_map(
                    PRACTICE_RANGE_MAP,
                    PRACTICE_RANGE_MODE,
                    PRACTICE_RANGE_DISPLAY,
                    false,
                    &[1, 0],
                )
            })
            .unwrap_or_else(GameMap::practice_range)
    }

    pub fn skirmish_map(&self, wanted: &str) -> Option<GameMap> {
        let guid = wanted
            .strip_prefix("0x")
            .and_then(|hex| u64::from_str_radix(hex, 16).ok());
        let map = self.map_catalog().into_iter().find(|listing| {
            Some(listing.guid) == guid || listing.name.eq_ignore_ascii_case(wanted)
        })?;
        (map.guid != PRACTICE_RANGE_MAP)
            .then(|| self.skirmish(map.guid))
            .flatten()
    }

    /// The map imported Workshop modes play on. Found by identity: display names follow the
    /// language of the client install.
    pub fn workshop_map(&self) -> Option<GameMap> {
        self.skirmish(WORKSHOP_CHAMBER_MAP)
    }

    fn skirmish(&self, map_guid: u64) -> Option<GameMap> {
        self.game_map(map_guid, MODE_SKIRMISH, "Skirmish", false, &[6, 6])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workshop_map_does_not_depend_on_the_client_language() {
        for name in [
            "Workshop Chamber",
            "\u{5730}\u{56fe}\u{5de5}\u{574a}\u{5ba4}\u{5185}",
            "[!! Wörkshöp !!]",
        ] {
            let catalog = MapCatalog::from_json(
                &serde_json::json!({ format!("{WORKSHOP_CHAMBER_MAP:#018X}"): {
                    "name": name,
                    "modes": [format!("{MODE_SKIRMISH:#018X}")],
                    "spawns": [{ "team": 0, "position": [0.0, 1.0, 2.0] }],
                }})
                .to_string(),
            )
            .unwrap();
            let map = catalog.workshop_map().expect(name);
            assert_eq!(
                (map.map_guid, map.mode_guid),
                (WORKSHOP_CHAMBER_MAP, MODE_SKIRMISH)
            );
        }
    }
}

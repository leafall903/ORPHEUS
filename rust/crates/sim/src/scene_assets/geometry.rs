use super::*;

pub(super) fn append_scene_collision(cache: &mut CollisionCache, placements: &[SceneCollision]) {
    // Append so that the base cache's existing placement and breakable indices keep their meaning.
    let mut models = BTreeMap::new();
    for row in placements {
        let model = *models.entry(row.placement.model).or_insert_with(|| {
            let index = cache.models.len() as u32;
            cache.models.push(row.shapes.to_vec());
            index
        });
        cache.placements.push(Placement {
            model,
            ..row.placement
        });
    }
    cache.header.models = cache.models.len();
    cache.header.placements = cache.placements.len();
}

pub(super) fn load_combat_geometry(
    movement_path: &Path,
    map: &GameMap,
    identifiers: &BTreeSet<u64>,
) -> io::Result<Option<(CollisionScene, ContactWorld)>> {
    let file = match File::open(movement_path.with_extension("rays.col")) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let data = movement_path
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| invalid("missing runtime directory for combat ray cache"))?
        .join("data");
    let map_guid = map.map_guid;
    let map_key = format!("0x{map_guid:016X}");
    let keys: serde_json::Value = serde_json::from_reader(BufReader::new(File::open(
        data.join("collision_keys_174.json"),
    )?))
    .map_err(invalid)?;
    let collision_ckey = keys[&map_key]["ckey"]
        .as_str()
        .ok_or_else(|| invalid("missing map collision key"))?;
    let props: serde_json::Value = serde_json::from_reader(BufReader::new(File::open(
        data.join("collision_props_174.json"),
    )?))
    .map_err(invalid)?;
    let identity = RayCacheIdentity {
        map_guid,
        collision_ckey,
        placement_ckey: props["maps"][&map_key]["ckey"].as_str(),
        prop_records_sha256: None,
    };
    let mut cache = read_ray_cache(BufReader::new(file), identity).map_err(invalid)?;
    append_scene_collision(&mut cache, &map.scene_collision);
    let rays = CollisionScene::expanded_rays(&cache, identifiers, identity).map_err(invalid)?;
    let sweeps =
        ContactWorld::from_expanded_ray_cache(cache, identifiers, identity).map_err(invalid)?;
    Ok(Some((rays, sweeps)))
}

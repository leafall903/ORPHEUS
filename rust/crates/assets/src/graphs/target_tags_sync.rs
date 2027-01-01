use super::{Assets, INDEX, Json, Result, component, parse_hex_guid, target_tags_hex_sorted};

pub(in crate::graphs) fn apply_target_tags_and_component92(
    assets: &Assets<'_>,
    bundle: &mut Json,
) -> Result<()> {
    for ptr in ["/bodies", "/entities", "/junkenstein/entities"] {
        let Some(records) = bundle.pointer_mut(ptr).and_then(Json::as_object_mut) else {
            continue;
        };
        for (key, record) in records {
            let index = parse_hex_guid(key)? & INDEX;
            let asset = assets.entity(index)?;
            let tags = target_tags_hex_sorted(&asset)?;
            let comp92 = component(&asset, "STU_76AF64F0")?.is_some();
            if let Some(obj) = record.as_object_mut() {
                obj.insert("target_tags".into(), Json::Array(tags));
                obj.insert("component92_present".into(), Json::Bool(comp92));
            }
        }
    }
    Ok(())
}

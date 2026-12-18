use std::collections::BTreeMap;

use orpheus_stu::{Asset, Object, Types, Value};
use serde_json::{Value as Json, json};

use crate::{
    Result, asset_error, guid_type,
    prop_shapes::{ModelShape, single_root_rigid_sphere},
};

use super::extract::{component, entity_components};

const RIGID_BODY_CONFIG: u32 = 0x9317_8192;
const HOLDER_FIELDS: [u32; 8] = [
    0x3115_DC66,
    0x7ACA_B593,
    0xF1C1_F010,
    0xBA0D_381D,
    0x7CBA_482F,
    0x9927_7E66,
    0x6CC4_5E85,
    0xCC99_A0E8,
];

pub(super) fn entity_rigid_sphere(
    entity: &Asset,
    read_model: impl FnOnce(u64) -> Result<Option<Asset>>,
) -> Result<Option<Json>> {
    if component(entity, "STUStatescriptComponent")?.is_none() {
        return Ok(None);
    }
    let mut models = entity_components(entity)?.filter(|model| {
        model.class_name() == Some("STUModelComponent")
            && matches!(model.stored(RIGID_BODY_CONFIG), Some(Value::Object(_)))
    });
    let Some(model_component) = models.next() else {
        return Ok(None);
    };
    if models.next().is_some() {
        return Ok(None);
    }
    let model = model_component.guid("m_model");
    if model == 0 {
        return Ok(None);
    }
    if guid_type(model) != 0x00C {
        return Err(asset_error("rigid body must reference a model"));
    }
    let Some(stu) = read_model(model)? else {
        return Ok(None);
    };
    let Some((
        holder,
        ModelShape::Sphere {
            mask,
            centre,
            radius,
        },
    )) = single_root_rigid_sphere(&stu)
    else {
        return Ok(None);
    };
    if !radius.is_finite() || radius <= 0.0 || centre.iter().any(|axis| !axis.is_finite()) {
        return Err(asset_error("invalid rigid sphere geometry"));
    }
    let contact_set = component(entity, "STUContactSetComponent")?
        .map(|component| component.guid("m_contactSet"))
        .filter(|&guid| guid != 0);
    Ok(Some(json!({
        "model": model,
        "contact_set": contact_set,
        "collision_mask": mask,
        "center": centre,
        "radius": radius,
        "holder": holder_values(holder)?,
        "root_hardpoints": root_hardpoints(&stu)?,
    })))
}

fn holder_values(holder: &Object) -> Result<BTreeMap<String, f64>> {
    let types = Types::get();
    HOLDER_FIELDS
        .into_iter()
        .map(|hash| {
            let value = holder
                .stored(hash)
                .or_else(|| types.field(holder.class, hash).map(|field| &field.default));
            let Some(Value::Float(value)) =
                value.filter(|value| matches!(value, Value::Float(number) if number.is_finite()))
            else {
                return Err(asset_error(format!(
                    "invalid rigid sphere holder field {hash:08X}"
                )));
            };
            Ok((format!("{hash:08x}"), *value))
        })
        .collect()
}

fn root_hardpoints(stu: &Asset) -> Result<BTreeMap<u64, [f32; 3]>> {
    let Some(Value::Array(hardpoints)) = stu.root().and_then(|root| root.get("m_hardPoints"))
    else {
        return Ok(BTreeMap::new());
    };
    let mut output = BTreeMap::new();
    for point in hardpoints.iter().filter_map(|point| stu.resolve(point)) {
        let id = point.u64_or_guid("m_EDF0511C");
        if point.class_name() != Some("STUModelHardpoint")
            || point.u64_or_guid("m_FF592924") != 0
            || guid_type(id) != 0x03C
        {
            continue;
        }
        let position = point.vec3("m_position").unwrap_or([0.0; 3]);
        if position.iter().any(|axis| !axis.is_finite()) || output.insert(id, position).is_some() {
            return Err(asset_error("invalid or duplicate rigid sphere hardpoint"));
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests;

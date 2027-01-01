//! Selected NPC character movers parsed directly from STUv2 binary `.003`
//! entity definitions (zero DataTool XML / `roxmltree` dependency, zero defaults).
use super::{RuntimeError, at};
use orpheus_stu::{Asset, Value as StuValue};
use serde_json::{Map, Value, json};
use std::{fs, io, io::Read, path::Path};

const STU_CHARACTER_MOVER_COMPONENT: u32 = 0x6EFD_BD73;

const FIELDS: &[(u32, &str)] = &[
    (0x1972_C687, "stand_height"),
    (0x7A70_E3E3, "stand_radius"),
    (0x4A57_6BC2, "stand_pogo"),
    (0x03E0_4168, "crouch_height"),
    (0x915F_F368, "crouch_radius"),
    (0xD97B_3735, "crouch_pogo"),
    (0xD4AE_9D05, "ground_circle_radius"),
    (0x5C6B_4602, "ground_circle_rays"),
    (0x6B7F_DB90, "pogo_frequency"),
    (0xE544_38F7, "pogo_damping"),
    (0xAEBA_D1B0, "max_slope"),
    (0x08FF_AA0A, "step_down"),
    (0xCFD3_E635, "run_forward"),
    (0x61D6_B4E9, "run_backward"),
    (0x1945_2F15, "run_strafe"),
    (0xB470_B8DA, "crouch_forward"),
    (0xAA6F_4CE1, "crouch_backward"),
    (0x0DDD_18C3, "crouch_strafe"),
    (0xDAA0_618B, "accel_ground"),
    (0xE631_BA84, "accel_air"),
    (0xD24B_F4E6, "accel_air_touching"),
    (0xE0A0_FE25, "decel_ground_base"),
    (0x6F25_AA23, "decel_ground_base_speed"),
    (0x4E03_E892, "decel_ground_per_speed"),
    (0x142D_A8D4, "decel_air_base"),
    (0x031F_E7EE, "decel_air_base_speed"),
    (0x8895_A9C8, "decel_air_per_speed"),
    (0xEC28_9987, "jump_speed"),
    (0xC2C4_0969, "gravity_scale"),
    (0xB742_45E8, "terminal_velocity"),
    (0x975F_21A5, "terminal_velocity_up"),
    (0xB99E_C983, "ground_gravity_accel"),
    (0xCEF4_898C, "ground_gravity_decel"),
    (0xD4A3_C694, "character_collision"),
];

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn stu_number(value: &StuValue) -> Option<f64> {
    match value {
        StuValue::Float(v) => Some(*v),
        StuValue::Int(v) => Some(*v as f64),
        StuValue::UInt(v) => Some(*v as f64),
        _ => None,
    }
}

fn character_mover_from_asset(asset: &Asset) -> io::Result<Value> {
    let mut movers = asset
        .instances
        .iter()
        .flatten()
        .filter(|obj| obj.class == STU_CHARACTER_MOVER_COMPONENT);
    let mover = movers
        .next()
        .ok_or_else(|| invalid("missing NPC STUCharacterMoverComponent"))?;
    if movers.next().is_some() {
        return Err(invalid("duplicate STUCharacterMoverComponent"));
    }
    let mut result = Map::new();
    for &(hash, name) in FIELDS {
        let raw = mover
            .fields
            .iter()
            .find(|(h, _)| *h == hash)
            .map(|(_, v)| v)
            .ok_or_else(|| invalid(format!("missing mover field 0x{hash:08X} ({name})")))?;
        let number = stu_number(raw)
            .ok_or_else(|| invalid(format!("non-numeric mover field 0x{hash:08X} ({name})")))?;
        if !number.is_finite() || number < 0.0 {
            return Err(invalid(format!(
                "invalid mover field 0x{hash:08X} ({name})"
            )));
        }
        let json = if matches!(name, "ground_circle_rays" | "character_collision") {
            if number.fract() != 0.0 || number > f64::from(u32::MAX) {
                return Err(invalid(format!("invalid integer mover field {name}")));
            }
            json!(number as u32)
        } else {
            json!(number)
        };
        result.insert(name.into(), json);
    }
    for (height, radius) in [
        ("stand_height", "stand_radius"),
        ("crouch_height", "crouch_radius"),
    ] {
        let r = result[radius].as_f64().unwrap_or(0.0);
        let h = result[height].as_f64().unwrap_or(0.0);
        if r <= 0.0 || h < 2.0 * r {
            return Err(invalid("invalid mover capsule"));
        }
    }
    Ok(Value::Object(result))
}

fn character_mover(bytes: &[u8]) -> io::Result<Value> {
    let asset = orpheus_stu::read(bytes)
        .map_err(|e| invalid(format!("failed to decode STUv2 .003 asset: {e}")))?;
    character_mover_from_asset(&asset)
}

pub(super) fn enrich(
    table: &Path,
    catalog: &Path,
    entity_dir: &Path,
) -> Result<Vec<u8>, RuntimeError> {
    let mut table_value: Value = at(
        table,
        serde_json::from_reader(std::io::BufReader::new(fs::File::open(table).map_err(
            |e| RuntimeError::Io {
                path: table.into(),
                source: e,
            },
        )?))
        .map_err(invalid),
    )?;
    let records = at(
        table,
        table_value
            .as_object_mut()
            .ok_or_else(|| invalid("expected mover table")),
    )?;
    let catalog_value: Value = at(
        catalog,
        serde_json::from_reader(std::io::BufReader::new(fs::File::open(catalog).map_err(
            |e| RuntimeError::Io {
                path: catalog.into(),
                source: e,
            },
        )?))
        .map_err(invalid),
    )?;
    if catalog_value["format_version"].as_u64() != Some(1) {
        return at(catalog, Err(invalid("unsupported NPC catalog")));
    }
    let definitions = at(
        catalog,
        catalog_value["definitions"]
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or_else(|| invalid("missing NPC definitions")),
    )?;
    let mut seen = std::collections::BTreeSet::new();
    for row in definitions {
        let body = at(
            catalog,
            row["body"]
                .as_str()
                .and_then(super::format::parse_guid)
                .filter(|g| g >> 48 == 0x0400 && g & 0x0000_ffff_ffff_ffff != 0)
                .ok_or_else(|| invalid("invalid NPC body")),
        )?;
        if !seen.insert(body) {
            return at(catalog, Err(invalid("duplicate NPC body")));
        }
        let path = entity_dir.join(format!("{:012X}.003", body & 0x0000_ffff_ffff_ffff));
        let mut bytes = Vec::new();
        at(
            &path,
            at(&path, fs::File::open(&path))?
                .take(16 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes),
        )?;
        if bytes.len() > 16 * 1024 * 1024 {
            return at(&path, Err(invalid("entity STUv2 exceeds size limit")));
        }
        let mut mover = at(&path, character_mover(&bytes))?;
        mover["name"] = row["name"].clone();
        records.insert(format!("0x{body:016X}"), mover);
    }
    serde_json::to_vec_pretty(&table_value).map_err(RuntimeError::Manifest)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use orpheus_stu::Object;

    pub(crate) fn fixture_asset(overrides: &[(u32, StuValue)]) -> Asset {
        let mut fields = Vec::with_capacity(FIELDS.len());
        for &(hash, name) in FIELDS {
            let val = if let Some((_, v)) = overrides.iter().find(|(h, _)| *h == hash) {
                v.clone()
            } else if name.ends_with("height") {
                StuValue::Float(4.0)
            } else if matches!(name, "ground_circle_rays") {
                StuValue::UInt(4)
            } else if matches!(name, "character_collision") {
                StuValue::UInt(1)
            } else if name == "ground_circle_radius" {
                StuValue::Float(0.25)
            } else if name == "accel_air_touching" {
                StuValue::Float(0.5)
            } else {
                StuValue::Float(1.0)
            };
            fields.push((hash, val));
        }
        let stored = fields.len();
        Asset {
            instances: vec![Some(Object {
                class: STU_CHARACTER_MOVER_COMPONENT,
                fields,
                stored,
            })],
        }
    }

    #[test]
    fn reads_only_the_selected_stuv2_mover_with_zero_defaults() {
        let asset = fixture_asset(&[]);
        let mover = character_mover_from_asset(&asset).unwrap();
        assert_eq!(mover["run_forward"], json!(1.0));
        assert_eq!(mover["ground_circle_rays"], json!(4));
        assert_eq!(mover["accel_air_touching"], json!(0.5));

        let nan_asset = fixture_asset(&[(0xCFD3_E635, StuValue::Float(f64::NAN))]);
        assert!(character_mover_from_asset(&nan_asset).is_err());

        let bad_capsule = fixture_asset(&[(0x7A70_E3E3, StuValue::Float(3.0))]);
        assert!(character_mover_from_asset(&bad_capsule).is_err());

        let mut missing = fixture_asset(&[]);
        missing.instances[0]
            .as_mut()
            .unwrap()
            .fields
            .retain(|(h, _)| *h != 0xD4AE_9D05);
        assert!(character_mover_from_asset(&missing).is_err());
    }
}

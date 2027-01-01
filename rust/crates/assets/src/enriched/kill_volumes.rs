//! Pure-Rust extraction of retail 104319 CASC water/hazard `AREA` OBB volumes
//! linked from `0x0400_0000_0000_0109` (`STUImpactEffectOverrideComponent`,
//! component kind `5`, instance class `0x6E7ED1C2`).

use std::collections::HashMap;

use serde_json::{Value as JsonValue, json};

use super::r3;
use crate::Install;

const IMPACT_OVERRIDE_AREA_COMP_KIND: u32 = 5;
const IMPACT_OVERRIDE_AREA_CLASS: u32 = 0x6E7E_D1C2;

fn u16_le(data: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([data[off], data[off + 1]])
}

fn u32_le(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn f32_le(data: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn read_placeables(data: &[u8]) -> Vec<(usize, u8)> {
    if data.len() < 12 {
        return Vec::new();
    }
    let count = u32_le(data, 0) as usize;
    let mut offset = u32_le(data, 8) as usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if offset + 24 > data.len() {
            break;
        }
        let kind = data[offset + 16];
        let length = u32_le(data, offset + 20) as usize;
        if length < 24 || offset + length > data.len() {
            break;
        }
        out.push((offset, kind));
        offset += length;
    }
    out
}

/// Parse `AREA` box records in retail `0x0A` chunk layout:
/// `[qx, qy, qz, qw, cx, cy, cz, hx, hy, hz]` (40 bytes per box).
fn read_area_obbs(data: &[u8], offset: usize) -> Option<([u8; 16], Vec<[f64; 10]>)> {
    let body = offset + 24;
    let end = offset + u32_le(data, offset + 20) as usize;
    if end < body + 44 || end > data.len() {
        return None;
    }
    let boxes = u16_le(data, body + 12) as usize;
    let other_shapes = (1..5).any(|i| u16_le(data, body + 12 + i * 2) != 0);
    let start = body + u32_le(data, body + 24) as usize;
    if boxes == 0 || other_shapes || start < body + 44 || start + boxes * 40 > end {
        return None;
    }
    let uuid: [u8; 16] = data[offset..offset + 16].try_into().ok()?;
    let obbs = (0..boxes)
        .map(|index| {
            std::array::from_fn(|component| {
                f64::from(f32_le(data, start + index * 40 + component * 4))
            })
        })
        .collect();
    Some((uuid, obbs))
}

/// Extract validated OBB lethal volume JSON entries from a map's `0x0A` (`AREA`)
/// and `0x0B` (`ENTITY`) chunks.
pub(super) fn extract_area_obbs_from_chunks(
    area_data: &[u8],
    entity_data: &[u8],
) -> Vec<JsonValue> {
    let mut areas: HashMap<[u8; 16], Vec<[f64; 10]>> = HashMap::new();
    for (offset, _kind) in read_placeables(area_data) {
        if let Some((uuid, boxes)) = read_area_obbs(area_data, offset) {
            areas.insert(uuid, boxes);
        }
    }
    if areas.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (offset, _kind) in read_placeables(entity_data) {
        let body = offset + 24;
        if body + 112 > entity_data.len() {
            continue;
        }
        let comp_count = u32_le(entity_data, body + 64) as usize;
        for ci in 0..comp_count {
            let entry = body + 112 + ci * 8;
            if entry + 8 > entity_data.len() {
                break;
            }
            let comp_kind = u32_le(entity_data, entry);
            let rel = u32_le(entity_data, entry + 4) as usize;
            if comp_kind != IMPACT_OVERRIDE_AREA_COMP_KIND {
                continue;
            }
            let Some(blob) = entry.checked_add(rel) else {
                continue;
            };
            if blob + 12 > entity_data.len() || &entity_data[blob..blob + 4] != b"DUTS" {
                continue;
            }
            let inst_off = blob + u32_le(entity_data, blob + 8) as usize;
            if inst_off + 8 > entity_data.len() {
                continue;
            }
            if u32_le(entity_data, inst_off) != IMPACT_OVERRIDE_AREA_CLASS {
                continue;
            }
            let scan_end = (inst_off + 128).min(entity_data.len());
            for pos in (inst_off..scan_end.saturating_sub(16)).step_by(4) {
                let Ok(uuid) = <[u8; 16]>::try_from(&entity_data[pos..pos + 16]) else {
                    continue;
                };
                let Some(boxes) = areas.get(&uuid) else {
                    continue;
                };
                for b in boxes {
                    let (qx, qy, qz, qw) = (b[0], b[1], b[2], b[3]);
                    let (cx, cy, cz) = (b[4], b[5], b[6]);
                    let (hx, hy, hz) = (b[7], b[8], b[9]);
                    let q_norm_sq = qx * qx + qy * qy + qz * qz + qw * qw;
                    if !q_norm_sq.is_finite()
                        || q_norm_sq <= 1e-12
                        || ![cx, cy, cz, hx, hy, hz].into_iter().all(f64::is_finite)
                        || hx <= 0.0
                        || hy <= 0.0
                        || hz <= 0.0
                    {
                        continue;
                    }
                    let center = [r3(cx), r3(cy), r3(cz)];
                    let half_extents = [r3(hx), r3(hy), r3(hz)];
                    let rotation = [r3(qx), r3(qy), r3(qz), r3(qw)];
                    let key = format!("{center:?}|{half_extents:?}|{rotation:?}");
                    if seen.insert(key) {
                        out.push(json!({
                            "center": center,
                            "half_extents": half_extents,
                            "rotation": rotation,
                        }));
                    }
                }
                break;
            }
        }
    }
    out
}

pub(super) fn read_map_casc_lethal_obbs(install: &Install, map_guid: u64) -> Vec<JsonValue> {
    let idx = map_guid & 0xFFFF_FFFF;
    let area_guid = 0x0DD0_000A_0000_0000 | idx;
    let entity_guid = 0x0DD0_000B_0000_0000 | idx;
    let (Ok(area_bytes), Ok(entity_bytes)) = (
        install.game().read(area_guid),
        install.game().read(entity_guid),
    ) else {
        return Vec::new();
    };
    extract_area_obbs_from_chunks(&area_bytes, &entity_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_impact_override_area_obb_layout() {
        // Build minimal 0x0A chunk with 1 AREA containing 1 box [qx,qy,qz,qw,cx,cy,cz,hx,hy,hz].
        let uuid: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let mut area = vec![0u8; 12];
        area[0..4].copy_from_slice(&1u32.to_le_bytes());
        area[8..12].copy_from_slice(&12u32.to_le_bytes());
        let mut rec = vec![0u8; 24 + 44 + 40];
        rec[0..16].copy_from_slice(&uuid);
        rec[16] = 8;
        let rec_len = rec.len() as u32;
        rec[20..24].copy_from_slice(&rec_len.to_le_bytes());
        rec[24 + 12..24 + 14].copy_from_slice(&1u16.to_le_bytes());
        rec[24 + 24..24 + 28].copy_from_slice(&44u32.to_le_bytes());
        let vals: [f32; 10] = [0.0, 0.0, 0.0, 1.0, 62.1, -18.4, -60.0, 53.2, 15.2, 73.0];
        for (i, v) in vals.iter().enumerate() {
            rec[24 + 44 + i * 4..24 + 44 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        area.extend_from_slice(&rec);

        // Build minimal 0x0B chunk with 1 ENTITY linking that UUID via comp_kind=5, cls=0x6E7ED1C2.
        let mut ent = vec![0u8; 12];
        ent[0..4].copy_from_slice(&1u32.to_le_bytes());
        ent[8..12].copy_from_slice(&12u32.to_le_bytes());
        let mut erec = vec![0u8; 24 + 112 + 8 + 48];
        erec[16] = 9;
        let erec_len = erec.len() as u32;
        erec[20..24].copy_from_slice(&erec_len.to_le_bytes());
        erec[24 + 64..24 + 68].copy_from_slice(&1u32.to_le_bytes());
        let entry_off = 24 + 112;
        erec[entry_off..entry_off + 4]
            .copy_from_slice(&IMPACT_OVERRIDE_AREA_COMP_KIND.to_le_bytes());
        erec[entry_off + 4..entry_off + 8].copy_from_slice(&8u32.to_le_bytes());
        let blob = entry_off + 8;
        erec[blob..blob + 4].copy_from_slice(b"DUTS");
        erec[blob + 8..blob + 12].copy_from_slice(&12u32.to_le_bytes());
        let inst = blob + 12;
        erec[inst..inst + 4].copy_from_slice(&IMPACT_OVERRIDE_AREA_CLASS.to_le_bytes());
        erec[inst + 16..inst + 32].copy_from_slice(&uuid);
        ent.extend_from_slice(&erec);

        let obbs = extract_area_obbs_from_chunks(&area, &ent);
        assert_eq!(obbs.len(), 1);
        assert_eq!(obbs[0]["center"], json!([62.1, -18.4, -60.0]));
        assert_eq!(obbs[0]["half_extents"], json!([53.2, 15.2, 73.0]));
        assert_eq!(obbs[0]["rotation"], json!([0.0, 0.0, 0.0, 1.0]));
    }

    #[test]
    #[ignore = "tier:t3b-casc: requires local 104319 Overwatch install in ORPHEUS_GAME_DIR"]
    fn live_104319_extracts_rialto_and_ilios_well_obbs() {
        let dir = std::env::var_os("ORPHEUS_GAME_DIR").expect("set ORPHEUS_GAME_DIR");
        let install = Install::open(std::path::Path::new(&dir), "zhCN").expect("open install");
        for (name, map_guid) in [
            ("Rialto", 0x0800_0000_0000_0871_u64),
            ("IliosWell", 0x0800_0000_0000_073A_u64),
        ] {
            let obbs = read_map_casc_lethal_obbs(&install, map_guid);
            eprintln!("{name}: obbs={}", obbs.len());
            for o in &obbs {
                eprintln!("  {o}");
            }
            assert!(!obbs.is_empty(), "{name} should yield >= 1 CASC OBB");
        }
    }
}

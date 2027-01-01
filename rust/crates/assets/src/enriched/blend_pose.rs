//! Structural `STUAnimBlendTreeSet` pose lookups (crouch, sentry/turret, form aliases).

use std::collections::HashSet;

use orpheus_stu::{Asset, Object, Value};

use super::{
    ANIM_TYPE, STU_ANIM_BLEND_TREE_SET, STU_ANIM_GAME_DATA, STU_CATEGORY_NODE, STU_EMBED_NODE,
    STU_LEAF_NODE, STU_SWITCH_NODE, first_anim_node,
};
use crate::{Install, guid_type};

pub(super) const STU_STATESCRIPT_STATE_ANIM: u32 = 0xCA60_E86E;
pub(super) const STU_BALL_ROLL_STATE: u32 = 0xC537_444C;
pub(super) const CROUCH_ANIM_CATEGORY: u32 = 0x0004;
pub(super) const SENTRY_ANIM_CATEGORY: u32 = 0x008D;

fn lookup_blend_tree_item<'a>(
    asset: &'a Asset,
    set: &'a Object,
    alias_guid: u64,
) -> Option<&'a Object> {
    let Value::Array(aliases) = set.get("m_253EE7C8")? else {
        return None;
    };
    let Value::Array(items) = set.get("m_blendTreeItems")? else {
        return None;
    };
    for (alias_val, item_val) in aliases.iter().zip(items.iter()) {
        if let Value::UInt(u) | Value::Guid(u) = alias_val {
            if *u == alias_guid {
                return asset.resolve(item_val);
            }
        }
    }
    None
}

fn first_anim_in_data(asset: &Asset, gd: &Object, idx: usize) -> u64 {
    let Some(Value::Array(anim_datas)) = gd.get("m_animDatas") else {
        return 0;
    };
    let Some(ad) = anim_datas.get(idx).and_then(|v| asset.resolve(v)) else {
        return 0;
    };
    for field in ["m_584DEF6E", "m_9FCB2C8A"] {
        let g = ad.u64_or_guid(field);
        if g != 0 && guid_type(g) == ANIM_TYPE {
            return g;
        }
    }
    0
}

fn find_cat_anim_in_node(
    asset: &Asset,
    set: &Object,
    gd: &Object,
    node: Option<&Object>,
    target_cat: u32,
    depth: usize,
    visited_aliases: &mut HashSet<u64>,
) -> u64 {
    if depth >= 32 {
        return 0;
    }
    let Some(node) = node else {
        return 0;
    };
    if node.class == STU_LEAF_NODE {
        // Only accept a leaf node when no unmatched category filter is still pending.
        if target_cat != 0 {
            return 0;
        }
        if let Some(idx) = node.i64("m_9D16E038").and_then(|i| usize::try_from(i).ok()) {
            return first_anim_in_data(asset, gd, idx);
        }
        return 0;
    }
    if node.class == STU_EMBED_NODE {
        if let Some(nested) = node.get("m_EB45D767").and_then(|v| asset.resolve(v)) {
            if nested.class == STU_ANIM_GAME_DATA {
                return find_cat_anim_in_node(
                    asset,
                    set,
                    nested,
                    first_anim_node(asset, nested),
                    target_cat,
                    depth + 1,
                    visited_aliases,
                );
            }
        }
        if let Some(Value::UInt(alias_ref) | Value::Guid(alias_ref)) = node.stored(0xF9C9_453C) {
            if *alias_ref != 0 && visited_aliases.insert(*alias_ref) {
                if let Some(item) = lookup_blend_tree_item(asset, set, *alias_ref) {
                    if let Some(sub_gd) = item.get("m_gameData").and_then(|v| asset.resolve(v)) {
                        if sub_gd.class == STU_ANIM_GAME_DATA {
                            return find_cat_anim_in_node(
                                asset,
                                set,
                                sub_gd,
                                first_anim_node(asset, sub_gd),
                                target_cat,
                                depth + 1,
                                visited_aliases,
                            );
                        }
                    }
                }
            }
        }
        return 0;
    }
    if node.class == STU_CATEGORY_NODE {
        if let (Some(Value::Array(sels)), Some(Value::Array(children)), Some(Value::Array(nodes))) = (
            node.get("m_9F7CA0BB"),
            node.get("m_540E2FC8"),
            gd.get("m_nodes"),
        ) {
            if target_cat != 0 {
                for (sv, cv) in sels.iter().zip(children.iter()) {
                    let sel = match sv {
                        Value::UInt(u) => *u as u32,
                        Value::Int(i) => *i as u32,
                        _ => continue,
                    };
                    if (sel & 0x7FFF_FFFF) == target_cat {
                        let ci = match cv {
                            Value::UInt(u) => *u as usize,
                            Value::Int(i) => match usize::try_from(*i) {
                                Ok(v) => v,
                                Err(_) => continue,
                            },
                            _ => continue,
                        };
                        if let Some(child) = nodes.get(ci).and_then(|v| asset.resolve(v)) {
                            let found = find_cat_anim_in_node(
                                asset,
                                set,
                                gd,
                                Some(child),
                                0,
                                depth + 1,
                                visited_aliases,
                            );
                            if found != 0 {
                                return found;
                            }
                        }
                    }
                }
                return 0;
            }
            for (sv, cv) in sels.iter().zip(children.iter()) {
                let sel = match sv {
                    Value::UInt(u) => *u as u32,
                    Value::Int(i) => *i as u32,
                    _ => continue,
                };
                if sel == 0 {
                    let ci = match cv {
                        Value::UInt(u) => *u as usize,
                        Value::Int(i) => match usize::try_from(*i) {
                            Ok(v) => v,
                            Err(_) => continue,
                        },
                        _ => continue,
                    };
                    if let Some(child) = nodes.get(ci).and_then(|v| asset.resolve(v)) {
                        return find_cat_anim_in_node(
                            asset,
                            set,
                            gd,
                            Some(child),
                            0,
                            depth + 1,
                            visited_aliases,
                        );
                    }
                }
            }
        }
        return 0;
    }
    if node.class == STU_SWITCH_NODE {
        if let (Some(Value::Array(children)), Some(Value::Array(nodes))) =
            (node.get("m_540E2FC8"), gd.get("m_nodes"))
        {
            for cv in children {
                let ci = match cv {
                    Value::UInt(u) => *u as usize,
                    Value::Int(i) => match usize::try_from(*i) {
                        Ok(v) => v,
                        Err(_) => continue,
                    },
                    _ => continue,
                };
                if let Some(child) = nodes.get(ci).and_then(|v| asset.resolve(v)) {
                    let found = find_cat_anim_in_node(
                        asset,
                        set,
                        gd,
                        Some(child),
                        target_cat,
                        depth + 1,
                        visited_aliases,
                    );
                    if found != 0 {
                        return found;
                    }
                }
            }
        }
    }
    0
}

pub(super) fn find_root_anim_alias(install: &Install, blend_tree_set_guid: u64) -> u64 {
    let Ok(asset) = install.stu(blend_tree_set_guid) else {
        return 0;
    };
    let Some(set) = asset.instance(STU_ANIM_BLEND_TREE_SET) else {
        return 0;
    };
    set.u64_or_guid("m_rootAnimAliasGUID")
}

/// Structurally resolve an `ANIM_TYPE` (`0x006` / `0x0A00...`) GUID inside `blend_tree_set_guid`
/// for the given `alias_guid` and `STUAnimCategory` index (e.g. `0x0004` = crouch).
pub(super) fn find_anim_guid_for_category(
    install: &Install,
    blend_tree_set_guid: u64,
    alias_guid: u64,
    category_idx: u32,
) -> u64 {
    if blend_tree_set_guid == 0 || alias_guid == 0 {
        return 0;
    }
    let Ok(asset) = install.stu(blend_tree_set_guid) else {
        return 0;
    };
    let Some(set) = asset.instance(STU_ANIM_BLEND_TREE_SET) else {
        return 0;
    };
    let Some(item) = lookup_blend_tree_item(&asset, set, alias_guid) else {
        return 0;
    };
    let Some(gd) = item.get("m_gameData").and_then(|v| asset.resolve(v)) else {
        return 0;
    };
    if gd.class != STU_ANIM_GAME_DATA {
        return 0;
    }
    let mut visited = HashSet::new();
    visited.insert(alias_guid);
    find_cat_anim_in_node(
        &asset,
        set,
        gd,
        first_anim_node(&asset, gd),
        category_idx,
        0,
        &mut visited,
    )
}

/// Structurally resolve an `ANIM_TYPE` GUID for `alias_guid` (default category `0`
/// or first valid `m_animDatas` entry if no tree leaf was directly resolved).
pub(super) fn find_anim_guid_for_alias(
    install: &Install,
    blend_tree_set_guid: u64,
    alias_guid: u64,
) -> u64 {
    if blend_tree_set_guid == 0 || alias_guid == 0 {
        return 0;
    }
    let found = find_anim_guid_for_category(install, blend_tree_set_guid, alias_guid, 0);
    if found != 0 {
        return found;
    }
    let Ok(asset) = install.stu(blend_tree_set_guid) else {
        return 0;
    };
    let Some(set) = asset.instance(STU_ANIM_BLEND_TREE_SET) else {
        return 0;
    };
    let Some(item) = lookup_blend_tree_item(&asset, set, alias_guid) else {
        return 0;
    };
    let Some(gd) = item.get("m_gameData").and_then(|v| asset.resolve(v)) else {
        return 0;
    };
    if let Some(Value::Array(ads)) = gd.get("m_animDatas") {
        for i in 0..ads.len() {
            let g = first_anim_in_data(&asset, gd, i);
            if g != 0 {
                return g;
            }
        }
    }
    0
}

/// Scan a `STUAnimBlendTreeSet` for any item whose category node selects `category_idx`
/// (e.g. `0x008D` sentry/turret stance) and return the resolved `ANIM_TYPE` GUID.
pub(super) fn find_anim_guid_for_category_in_set(
    install: &Install,
    blend_tree_set_guid: u64,
    category_idx: u32,
) -> u64 {
    if blend_tree_set_guid == 0 || category_idx == 0 {
        return 0;
    }
    let Ok(asset) = install.stu(blend_tree_set_guid) else {
        return 0;
    };
    let Some(set) = asset.instance(STU_ANIM_BLEND_TREE_SET) else {
        return 0;
    };
    let (Some(Value::Array(aliases)), Some(Value::Array(items))) =
        (set.get("m_253EE7C8"), set.get("m_blendTreeItems"))
    else {
        return 0;
    };
    let root_alias = set.u64_or_guid("m_rootAnimAliasGUID");
    if root_alias != 0 {
        let g = find_anim_guid_for_category(install, blend_tree_set_guid, root_alias, category_idx);
        if g != 0 {
            return g;
        }
    }
    for (av, iv) in aliases.iter().zip(items.iter()) {
        let ag = match av {
            Value::Guid(g) | Value::UInt(g) => *g,
            _ => continue,
        };
        let Some(item) = asset.resolve(iv) else {
            continue;
        };
        let Some(gd) = item.get("m_gameData").and_then(|v| asset.resolve(v)) else {
            continue;
        };
        if gd.class != STU_ANIM_GAME_DATA {
            continue;
        }
        let mut visited = HashSet::new();
        visited.insert(ag);
        let g = find_cat_anim_in_node(
            &asset,
            set,
            gd,
            first_anim_node(&asset, gd),
            category_idx,
            0,
            &mut visited,
        );
        if g != 0 {
            return g;
        }
    }
    0
}

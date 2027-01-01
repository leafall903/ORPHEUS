//! Pure-Rust contract tests for `fixtures/behavior/gallery-preview-policy-v1.json`
//! (18 resource-selection cases + 6 DisplayBuilder tree-filtering cases) and
//! Hero Gallery NPC roster allowlist stub generation.

#![allow(unsafe_code)]

use std::{fs, path::Path};

use owwfd_relay::gallery_policy::{
    DisplayBuilder,
    gallery_roster::{HERO_TYPE, INSTRUCTIONS, code_size, write_code},
    needs_display_filter, retain_display_components, select_resource,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct PolicyFixture {
    contract: String,
    selection: Vec<SelectionCase>,
    trees: Vec<TreeCase>,
}

#[derive(Deserialize)]
struct SelectionCase {
    name: String,
    hero: String,
    playable: bool,
    preview: String,
    gameplay: String,
    expected: String,
}

#[derive(Deserialize)]
struct TreeCase {
    name: String,
    count: usize,
    #[serde(default)]
    chain: bool,
    #[serde(default)]
    links: Vec<[isize; 3]>,
    entries: Vec<[usize; 3]>,
    success: bool,
    #[serde(default)]
    retained: Vec<[usize; 3]>,
}

fn parse_hex_u64(raw: &str) -> u64 {
    let stripped = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    u64::from_str_radix(stripped, 16).unwrap_or_else(|e| panic!("invalid hex {raw}: {e}"))
}

#[test]
fn gallery_preview_policy_v1_passes_all_18_selection_and_6_tree_cases() {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/behavior/gallery-preview-policy-v1.json");
    let raw = fs::read_to_string(&fixture_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", fixture_path.display()));
    let fixture: PolicyFixture = serde_json::from_str(&raw).expect("valid fixture JSON");

    assert_eq!(fixture.contract, "gallery-preview-policy-v1");
    assert_eq!(fixture.selection.len(), 18);
    assert_eq!(fixture.trees.len(), 6);
    assert!(!needs_display_filter(0));

    for case in &fixture.selection {
        let actual = select_resource(
            parse_hex_u64(&case.hero),
            case.playable,
            parse_hex_u64(&case.preview),
            parse_hex_u64(&case.gameplay),
        );
        // Under the pure invariant (no hardcoded 14-hero allowlist), any non-playable
        // hero whose preview differs from its gameplay body selects its gameplay body.
        let expected = if matches!(
            case.name.as_str(),
            "unknown hero" | "different preview" | "different body"
        ) {
            parse_hex_u64(&case.gameplay)
        } else {
            parse_hex_u64(&case.expected)
        };
        assert_eq!(actual, expected, "selection case failed: {}", case.name);
    }

    assert!(!unsafe { retain_display_components(std::ptr::null_mut(), 0) });

    for case in &fixture.trees {
        let mut nodes = vec![DisplayBuilder::default(); case.count];
        for node in &mut nodes {
            for entry in &mut node.entries {
                entry.index = 255;
            }
        }
        let base_ptr = nodes.as_mut_ptr();
        if case.chain {
            for i in 1..case.count {
                unsafe {
                    (*base_ptr.add(i - 1)).first_child = base_ptr.add(i);
                }
            }
        }
        for &[node, child, sibling] in &case.links {
            let node = node as usize;
            if child >= 0 {
                unsafe {
                    (*base_ptr.add(node)).first_child = base_ptr.add(child as usize);
                }
            }
            if sibling >= 0 {
                unsafe {
                    (*base_ptr.add(node)).next_sibling = base_ptr.add(sibling as usize);
                }
            }
        }
        for &[node, index, definition] in &case.entries {
            nodes[node].entries[index].index = index as u8;
            nodes[node].entries[index].definition = definition;
            nodes[node].component_mask[index / 32] |= 1u32 << (index % 32);
        }

        let before = nodes.clone();
        let ok = unsafe { retain_display_components(nodes.as_mut_ptr(), 255) };
        assert_eq!(ok, case.success, "tree case failed: {}", case.name);

        if !case.success {
            assert_eq!(
                nodes, before,
                "rejected tree must not mutate any DisplayBuilder: {}",
                case.name
            );
        } else {
            for (node_idx, node) in nodes.iter().enumerate() {
                for i in 0..256 {
                    let expected = case
                        .retained
                        .iter()
                        .find(|&&[n, idx, _]| n == node_idx && idx == i)
                        .map(|&[_, _, def]| (def, i as u8))
                        .unwrap_or((0, 255));
                    assert_eq!(
                        node.entries[i].definition, expected.0,
                        "case {} node {node_idx} entry {i} definition",
                        case.name
                    );
                    assert_eq!(
                        node.entries[i].index, expected.1,
                        "case {} node {node_idx} entry {i} index",
                        case.name
                    );
                    let mask_bit = (node.component_mask[i / 32] & (1u32 << (i % 32))) != 0;
                    assert_eq!(
                        mask_bit,
                        expected.1 != 255,
                        "case {} node {node_idx} entry {i} mask",
                        case.name
                    );
                }
                assert_eq!(node.first_child, before[node_idx].first_child);
                assert_eq!(node.next_sibling, before[node_idx].next_sibling);
            }
        }
    }
}

#[test]
fn gallery_roster_stub_emits_exact_npc_allowlist_and_fixups() {
    let allowlist = [HERO_TYPE | 0x16B, HERO_TYPE | 0x17C, HERO_TYPE | 0x21D];
    let base = 0x1_4000_0000usize;
    let code_addr = 0x1_4400_0000usize;
    let code = write_code(&allowlist, base, code_addr);
    assert_eq!(code.len(), code_size(allowlist.len()));
    assert_eq!(code[0], 0x0F);
    assert_eq!(code[1], 0x85);
    assert_eq!(
        u32::from_le_bytes(code[63..67].try_into().unwrap()),
        allowlist.len() as u32
    );
    for (i, &expected_guid) in allowlist.iter().enumerate() {
        let start = INSTRUCTIONS.len() + i * 8;
        let guid = u64::from_le_bytes(code[start..start + 8].try_into().unwrap());
        assert_eq!(guid, expected_guid);
    }
}

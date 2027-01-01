//! Retail 104319 Hero Gallery NPC preview policy and roster allowlist stub
//! builder.
//!
//! Mirrors `relay/gallery_preview_policy.h` and `relay/gallery_roster.h` 1:1,
//! verified against `fixtures/behavior/gallery-preview-policy-v1.json`.

use std::ptr;

use std::sync::{Mutex, OnceLock};

fn swapped_display_resources() -> &'static Mutex<Vec<u64>> {
    static SWAPPED: OnceLock<Mutex<Vec<u64>>> = OnceLock::new();
    SWAPPED.get_or_init(|| Mutex::new(Vec::new()))
}

/// Pure invariant: for non-playable heroes whose authored preview model differs
/// from their gameplay body, display the gameplay body directly.
pub fn select_resource(_hero: u64, playable: bool, preview: u64, gameplay: u64) -> u64 {
    if !playable && preview != 0 && gameplay != 0 && preview != gameplay {
        if let Ok(mut list) = swapped_display_resources().lock() {
            if !list.contains(&gameplay) {
                list.push(gameplay);
            }
        }
        gameplay
    } else {
        preview
    }
}

/// True when `resource` was previously selected by `select_resource` as a
/// swapped gameplay-body display model.
pub fn needs_display_filter(resource: u64) -> bool {
    resource != 0
        && swapped_display_resources()
            .lock()
            .is_ok_and(|list| list.contains(&resource))
}

/// 104319's native component index table `F525E0`.
pub const MODEL_COMPONENT: u8 = 4;
pub const LOCAL_IDLE_COMPONENT: u8 = 42;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BuilderEntry {
    pub index: u8,
    pub padding: [u8; 7],
    pub definition: usize,
    pub extra: [usize; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DisplayBuilder {
    pub vtable: usize,
    pub entries: [BuilderEntry; 256],
    pub component_mask: [u32; 8],
    pub cursor: u32,
    pub padding: u32,
    pub first_child: *mut DisplayBuilder,
    pub next_sibling: *mut DisplayBuilder,
}

impl Default for DisplayBuilder {
    fn default() -> Self {
        Self {
            vtable: 0,
            entries: [BuilderEntry::default(); 256],
            component_mask: [0; 8],
            cursor: 0,
            padding: 0,
            first_child: ptr::null_mut(),
            next_sibling: ptr::null_mut(),
        }
    }
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<usize>() == 8);
    assert!(std::mem::size_of::<BuilderEntry>() == 0x20);
    assert!(std::mem::offset_of!(DisplayBuilder, component_mask) == 0x2008);
    assert!(std::mem::offset_of!(DisplayBuilder, first_child) == 0x2030);
    assert!(std::mem::offset_of!(DisplayBuilder, next_sibling) == 0x2038);
};

/// Validate the entire owned child tree before changing any entries.
///
/// # Safety
/// Every non-null `first_child` and `next_sibling` pointer reachable from `root`
/// must point to a valid, exclusively mutable `DisplayBuilder`.
#[allow(unsafe_code)]
pub unsafe fn retain_display_components(root: *mut DisplayBuilder, absent_index: u8) -> bool {
    if root.is_null() {
        return false;
    }
    let mut nodes: [*mut DisplayBuilder; 64] = [ptr::null_mut(); 64];
    nodes[0] = root;
    let mut count = 1usize;
    let mut current = 0usize;
    while current < count {
        // SAFETY: caller guarantees reachable child/sibling pointers are valid.
        let mut child = unsafe { (*nodes[current]).first_child };
        while !child.is_null() {
            if count == 64 {
                return false;
            }
            for existing in &nodes[..count] {
                if *existing == child {
                    return false;
                }
            }
            nodes[count] = child;
            count += 1;
            // SAFETY: caller guarantees reachable sibling pointers are valid.
            child = unsafe { (*child).next_sibling };
        }
        current += 1;
    }
    for &node in &nodes[..count] {
        // SAFETY: validated acyclic list of distinct builders.
        let builder = unsafe { &mut *node };
        builder.component_mask = [0; 8];
        for (i, entry) in builder.entries.iter_mut().enumerate() {
            let keep = (i == usize::from(MODEL_COMPONENT)
                || i == usize::from(LOCAL_IDLE_COMPONENT))
                && usize::from(entry.index) == i;
            if keep {
                builder.component_mask[i / 32] |= 1u32 << (i % 32);
            } else {
                *entry = BuilderEntry {
                    index: absent_index,
                    ..BuilderEntry::default()
                };
            }
        }
    }
    true
}

/// x64 machine-code stub generator for the 104319 Hero Gallery NPC roster
/// allowlist (`relay/gallery_roster.h`). The allowlist GUIDs are supplied
/// dynamically at runtime rather than hardcoded in the relay binary.
pub mod gallery_roster {
    pub const BRANCH_RVA: usize = 0x7F11F0;
    pub const GRID_CALL_RVA: usize = 0xA7E1C0;
    pub const ROWS_CALL_RVA: usize = 0xA7EDA2;
    pub const HERO_TYPE: u64 = 0x02E0_0000_0000_0000;

    pub const INSTRUCTIONS: [u8; 94] = [
        0x0F, 0x85, 0, 0, 0, 0, // jne accept (already playable)
        0x4C, 0x8B, 0x5C, 0x24, 0x28, // mov r11, [rsp+28h]
        0x4C, 0x8D, 0x15, 0, 0, 0, 0, // lea r10, [rip+grid_return]
        0x4D, 0x39, 0xD3, // cmp r11, r10
        0x0F, 0x84, 0, 0, 0, 0, // je lookup
        0x4C, 0x8D, 0x15, 0, 0, 0, 0, // lea r10, [rip+rows_return]
        0x4D, 0x39, 0xD3, // cmp r11, r10
        0x0F, 0x85, 0, 0, 0, 0, // jne skip
        0x4C, 0x8B, 0x15, 0, 0, 0, 0, // lookup: mov r10, [rip+roster]
        0x4D, 0x8B, 0x14, 0x1A, // mov r10, [r10+rbx]
        0x48, 0x8D, 0x0D, 0, 0, 0, 0, // lea rcx, [rip+allowlist]
        0x41, 0xBB, 0, 0, 0, 0, // mov r11d, allowlist length (patched)
        0x4C, 0x39, 0x11, // next: cmp [rcx], r10
        0x0F, 0x84, 0, 0, 0, 0, // je accept (allowlisted)
        0x48, 0x83, 0xC1, 0x08, // add rcx, 8
        0x41, 0xFF, 0xCB, // dec r11d
        0x0F, 0x85, 0, 0, 0, 0, // jne next
        0xE9, 0, 0, 0, 0, // jmp skip
    ];

    const LEN_IMM_OFFSET: usize = 63;

    pub fn code_size(allowlist_len: usize) -> usize {
        INSTRUCTIONS.len() + allowlist_len * 8
    }

    pub fn rel32(output: &mut [u8], origin: usize, target: usize) {
        let displacement = (target as i64 - (origin as i64 + 4)) as i32;
        output[..4].copy_from_slice(&displacement.to_le_bytes());
    }

    pub fn write_code(allowlist: &[u64], base: usize, code_address: usize) -> Vec<u8> {
        let mut output = vec![0u8; code_size(allowlist.len())];
        output[..INSTRUCTIONS.len()].copy_from_slice(&INSTRUCTIONS);
        let len_u32 = allowlist.len() as u32;
        output[LEN_IMM_OFFSET..LEN_IMM_OFFSET + 4].copy_from_slice(&len_u32.to_le_bytes());
        let fixups: [(usize, usize); 10] = [
            (2, base + 0x7F11F6),
            (14, base + GRID_CALL_RVA + 5),
            (23, code_address + 43),
            (30, base + ROWS_CALL_RVA + 5),
            (39, base + 0x7F1272),
            (46, base + 0x2F5E4A8),
            (57, code_address + INSTRUCTIONS.len()),
            (72, base + 0x7F11F6),
            (85, code_address + 67),
            (90, base + 0x7F1272),
        ];
        for (offset, target) in fixups {
            rel32(&mut output[offset..], code_address + offset, target);
        }
        let mut offset = INSTRUCTIONS.len();
        for &guid in allowlist {
            output[offset..offset + 8].copy_from_slice(&guid.to_le_bytes());
            offset += 8;
        }
        output
    }

    /// Parse newline- or comma-separated hex hero GUIDs (`0x02E0...`) from the
    /// `ORPHEUS_GALLERY_ROSTER` environment variable.
    pub fn parse_allowlist(raw: &str) -> Vec<u64> {
        raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter_map(|tok| {
                let s = tok.trim();
                let hex = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
                let guid = u64::from_str_radix(hex, 16).ok()?;
                ((guid & 0xFFFF_0000_0000_0000) == HERO_TYPE).then_some(guid)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::gallery_roster::*;

    #[test]
    fn write_code_patches_dynamic_allowlist_len_and_guids() {
        let list = [HERO_TYPE | 0x16B, HERO_TYPE | 0x21D];
        let buf = write_code(&list, 0x1_4000_0000, 0x1_4001_0000);
        assert_eq!(buf.len(), INSTRUCTIONS.len() + 16);
        assert_eq!(u32::from_le_bytes(buf[63..67].try_into().unwrap()), 2);
        assert_eq!(
            u64::from_le_bytes(
                buf[INSTRUCTIONS.len()..INSTRUCTIONS.len() + 8]
                    .try_into()
                    .unwrap()
            ),
            HERO_TYPE | 0x16B
        );
        assert_eq!(
            u64::from_le_bytes(
                buf[INSTRUCTIONS.len() + 8..INSTRUCTIONS.len() + 16]
                    .try_into()
                    .unwrap()
            ),
            HERO_TYPE | 0x21D
        );
    }

    #[test]
    fn parse_allowlist_filters_only_hero_guids() {
        let parsed = parse_allowlist("0x02E000000000016B, 0x0400000000000123 0x02E000000000021D");
        assert_eq!(parsed, vec![HERO_TYPE | 0x16B, HERO_TYPE | 0x21D]);
    }
}

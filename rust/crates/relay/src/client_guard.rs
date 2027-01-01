//! Portable in-memory client stability guards for Overwatch 1 (`1.74.0.0.104319`).
//!
//! Reuses the atomic 8-byte patcher in [`crate::gallery_patch`]. Verifies exact
//! `SizeOfImage` and unpacked byte signatures before writing any bytes, and
//! patches aligned 8-byte slots in ascending address order so the early return
//! (`31 C0 C3`) lands before any trailing `nop` padding.

use crate::gallery_patch::{
    ERROR_INVALID_DATA, ERROR_RETRY, ERROR_SUCCESS, PatchOps, PatchOutcome, patch_aligned8_with_ops,
};

/// Expected `SizeOfImage` for retail Overwatch `1.74.0.0.104319`.
pub const EXPECTED_IMAGE_SIZE: usize = 0x0379_9000;

/// Win32 `ERROR_BAD_EXE_FORMAT`.
pub const ERROR_BAD_EXE_FORMAT: u32 = 193;

const MAX_SIG_LEN: usize = 32;

const STOCK_PRIMARY: [u8; 24] = [
    0x48, 0x83, 0xEC, 0x28, 0x33, 0xC0, 0x49, 0x8D, 0x48, 0x78, 0x4C, 0x8D, 0x44, 0x24, 0x40, 0x48,
    0x89, 0x44, 0x24, 0x48, 0x45, 0x33, 0xC9, 0x89,
];
const PATCH_PRIMARY: [u8; 3] = [0x31, 0xC0, 0xC3];

const STOCK_SECONDARY: [u8; 29] = [
    0x4C, 0x8B, 0xC7, 0x48, 0x8B, 0xD3, 0x48, 0x8B, 0xCE, 0x48, 0x8B, 0x5C, 0x24, 0x30, 0x48, 0x8B,
    0x74, 0x24, 0x38, 0x48, 0x83, 0xC4, 0x20, 0x5F, 0xE9, 0xE6, 0xCA, 0x02, 0x00,
];
const PATCH_SECONDARY: [u8; 5] = [0x31, 0xC0, 0xC3, 0x90, 0x90];

/// Specification for one in-memory signature-verified client guard.
#[derive(Clone, Copy, Debug)]
pub struct GuardSpec {
    pub name: &'static str,
    pub sig_rva: usize,
    pub patch_offset: usize,
    pub stock_sig: &'static [u8],
    pub patch_bytes: &'static [u8],
}

/// Primary client stability guard (enabled by default).
pub const PRIMARY_GUARD: GuardSpec = GuardSpec {
    name: "guard-primary",
    sig_rva: 0x0077_8D40,
    patch_offset: 0,
    stock_sig: &STOCK_PRIMARY,
    patch_bytes: &PATCH_PRIMARY,
};

/// Optional extended client stability guard (`ORPHEUS_RELAY_CLIENT_GUARD=extra`).
pub const SECONDARY_GUARD: GuardSpec = GuardSpec {
    name: "guard-secondary",
    sig_rva: 0x007A_A42D,
    patch_offset: 0x18,
    stock_sig: &STOCK_SECONDARY,
    patch_bytes: &PATCH_SECONDARY,
};

/// Client guard mode selected via `ORPHEUS_RELAY_CLIENT_GUARD`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuardMode {
    Disabled,
    Primary,
    Extra,
}

/// Parse `ORPHEUS_RELAY_CLIENT_GUARD` environment variable text.
///
/// Unset, empty, and unrecognized values default to [`GuardMode::Primary`].
pub fn parse_guard_mode(raw: Option<&str>) -> GuardMode {
    let Some(value) = raw else {
        return GuardMode::Primary;
    };
    let normalized = value.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "0" | "off" | "false" | "disable" | "disabled" | "none" => GuardMode::Disabled,
        "extra" | "all" | "2" | "full" => GuardMode::Extra,
        "" | "1" | "on" | "true" | "primary" | "default" => GuardMode::Primary,
        _ => GuardMode::Primary,
    }
}

/// Result state of a single guard installation attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuardState {
    Waiting,
    Installed,
    AlreadyPatched,
    Failed,
}

/// Outcome returned by [`apply_guard_with_ops`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuardResult {
    pub state: GuardState,
    pub stage: &'static str,
    pub error: u32,
    pub outcome: Option<PatchOutcome>,
}

/// Read-only memory abstraction so guard logic stays portable and testable.
pub trait MemoryReader {
    fn read_bytes(&mut self, address: usize, dst: &mut [u8]) -> bool;
}

/// Verify image size and unpacked byte signature, then apply `spec` using
/// atomic 8-byte aligned patches in ascending address order.
pub fn apply_guard_with_ops<R: MemoryReader, O: PatchOps>(
    reader: &mut R,
    ops: &mut O,
    base: usize,
    end: usize,
    spec: &GuardSpec,
) -> GuardResult {
    let sig_len = spec.stock_sig.len();
    let patch_len = spec.patch_bytes.len();
    if end < base || end - base != EXPECTED_IMAGE_SIZE {
        return GuardResult {
            state: GuardState::Failed,
            stage: "guard image size mismatch",
            error: ERROR_BAD_EXE_FORMAT,
            outcome: None,
        };
    }
    if sig_len == 0
        || sig_len > MAX_SIG_LEN
        || patch_len == 0
        || spec.patch_offset.saturating_add(patch_len) > sig_len
        || spec.sig_rva.saturating_add(sig_len) > EXPECTED_IMAGE_SIZE
    {
        return GuardResult {
            state: GuardState::Failed,
            stage: "guard invalid spec bounds",
            error: ERROR_INVALID_DATA,
            outcome: None,
        };
    }

    let sig_addr = base + spec.sig_rva;
    let mut observed = [0u8; MAX_SIG_LEN];
    if !reader.read_bytes(sig_addr, &mut observed[..sig_len]) {
        return GuardResult {
            state: GuardState::Waiting,
            stage: "guard signature unreadable",
            error: ERROR_SUCCESS,
            outcome: None,
        };
    }

    let mut expected_patched = [0u8; MAX_SIG_LEN];
    expected_patched[..sig_len].copy_from_slice(spec.stock_sig);
    expected_patched[spec.patch_offset..spec.patch_offset + patch_len]
        .copy_from_slice(spec.patch_bytes);

    if observed[..sig_len] == expected_patched[..sig_len] {
        return GuardResult {
            state: GuardState::AlreadyPatched,
            stage: "guard already applied",
            error: ERROR_SUCCESS,
            outcome: None,
        };
    }
    if &observed[..sig_len] != spec.stock_sig {
        return GuardResult {
            state: GuardState::Waiting,
            stage: "guard unpacked signature",
            error: ERROR_SUCCESS,
            outcome: None,
        };
    }

    let patch_addr = sig_addr + spec.patch_offset;
    let first_slot = patch_addr & !7usize;
    let last_slot = (patch_addr + patch_len - 1) & !7usize;
    let mut last_outcome = None;

    let mut slot_addr = first_slot;
    while slot_addr <= last_slot {
        let mut expected = [0u8; 8];
        if !reader.read_bytes(slot_addr, &mut expected) {
            return GuardResult {
                state: GuardState::Waiting,
                stage: "guard slot read",
                error: ERROR_SUCCESS,
                outcome: last_outcome,
            };
        }
        let mut replacement = expected;
        for (idx, byte) in spec.patch_bytes.iter().enumerate() {
            let target = patch_addr + idx;
            if target >= slot_addr && target < slot_addr + 8 {
                replacement[target - slot_addr] = *byte;
            }
        }
        let outcome = patch_aligned8_with_ops(ops, slot_addr, expected, replacement);
        last_outcome = Some(outcome);
        if !outcome.applied() {
            if outcome.error == ERROR_RETRY {
                return GuardResult {
                    state: GuardState::Waiting,
                    stage: "guard atomic retry",
                    error: outcome.error,
                    outcome: Some(outcome),
                };
            }
            return GuardResult {
                state: GuardState::Failed,
                stage: "guard patch write",
                error: outcome.error,
                outcome: Some(outcome),
            };
        }
        slot_addr = slot_addr.saturating_add(8);
    }

    let mut verified = [0u8; MAX_SIG_LEN];
    if !reader.read_bytes(sig_addr, &mut verified[..sig_len])
        || verified[..sig_len] != expected_patched[..sig_len]
    {
        return GuardResult {
            state: GuardState::Failed,
            stage: "guard post-verify",
            error: ERROR_INVALID_DATA,
            outcome: last_outcome,
        };
    }

    GuardResult {
        state: GuardState::Installed,
        stage: "guard active",
        error: ERROR_SUCCESS,
        outcome: last_outcome,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use crate::gallery_patch::{
        ERROR_INVALID_PARAMETER, MEM_COMMIT, MEM_MAPPED, MemoryRegionInfo, PAGE_EXECUTE_READ,
        PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY,
    };

    use super::*;

    const TEST_BASE: usize = 0x1_4000_0000;
    const TEST_END: usize = TEST_BASE + EXPECTED_IMAGE_SIZE;

    struct MockMemory {
        bytes: BTreeMap<usize, u8>,
        protect: u32,
        region_type: u32,
        fail_first_rw: bool,
        force_retry_once: bool,
        cas_calls: Vec<(usize, [u8; 8], [u8; 8])>,
    }

    impl MockMemory {
        fn new(sig_rva: usize, data: &[u8]) -> Self {
            let mut bytes = BTreeMap::new();
            let start = TEST_BASE + sig_rva;
            let aligned_start = start & !7usize;
            let aligned_end = (start + data.len() + 7) & !7usize;
            for addr in aligned_start..aligned_end {
                bytes.insert(addr, 0xCC);
            }
            for (i, b) in data.iter().enumerate() {
                bytes.insert(start + i, *b);
            }
            Self {
                bytes,
                protect: PAGE_EXECUTE_READ,
                region_type: MEM_MAPPED,
                fail_first_rw: false,
                force_retry_once: false,
                cas_calls: Vec::new(),
            }
        }
    }

    impl MemoryReader for MockMemory {
        fn read_bytes(&mut self, address: usize, dst: &mut [u8]) -> bool {
            for (i, out) in dst.iter_mut().enumerate() {
                let Some(value) = self.bytes.get(&(address + i)) else {
                    return false;
                };
                *out = *value;
            }
            true
        }
    }

    impl PatchOps for MockMemory {
        fn is_wine(&self) -> bool {
            false
        }

        fn query_region(&mut self, _address: usize) -> Option<MemoryRegionInfo> {
            Some(MemoryRegionInfo {
                state: MEM_COMMIT,
                protect: self.protect,
                type_: self.region_type,
            })
        }

        fn protect8(&mut self, _address: usize, new_protect: u32) -> Result<u32, u32> {
            if self.fail_first_rw && new_protect == PAGE_EXECUTE_READWRITE {
                self.fail_first_rw = false;
                return Err(ERROR_INVALID_PARAMETER);
            }
            let prev = self.protect;
            self.protect = new_protect;
            Ok(prev)
        }

        fn compare_exchange8(
            &mut self,
            address: usize,
            expected: [u8; 8],
            replacement: [u8; 8],
        ) -> bool {
            if self.force_retry_once {
                self.force_retry_once = false;
                return false;
            }
            self.cas_calls.push((address, expected, replacement));
            for (i, want) in expected.iter().enumerate() {
                if self.bytes.get(&(address + i)).copied() != Some(*want) {
                    return false;
                }
            }
            for (i, new_b) in replacement.iter().enumerate() {
                self.bytes.insert(address + i, *new_b);
            }
            true
        }

        fn flush8(&mut self, _address: usize) -> Result<(), u32> {
            Ok(())
        }
    }

    fn apply_shared(
        mem: &mut MockMemory,
        base: usize,
        end: usize,
        spec: &GuardSpec,
    ) -> GuardResult {
        struct Shared<'a>(&'a RefCell<&'a mut MockMemory>);
        impl MemoryReader for Shared<'_> {
            fn read_bytes(&mut self, address: usize, dst: &mut [u8]) -> bool {
                self.0.borrow_mut().read_bytes(address, dst)
            }
        }
        impl PatchOps for Shared<'_> {
            fn is_wine(&self) -> bool {
                self.0.borrow().is_wine()
            }
            fn query_region(&mut self, address: usize) -> Option<MemoryRegionInfo> {
                self.0.borrow_mut().query_region(address)
            }
            fn protect8(&mut self, address: usize, new_protect: u32) -> Result<u32, u32> {
                self.0.borrow_mut().protect8(address, new_protect)
            }
            fn compare_exchange8(
                &mut self,
                address: usize,
                expected: [u8; 8],
                replacement: [u8; 8],
            ) -> bool {
                self.0
                    .borrow_mut()
                    .compare_exchange8(address, expected, replacement)
            }
            fn flush8(&mut self, address: usize) -> Result<(), u32> {
                self.0.borrow_mut().flush8(address)
            }
        }

        let cell = RefCell::new(mem);
        let mut reader = Shared(&cell);
        let mut ops = Shared(&cell);
        apply_guard_with_ops(&mut reader, &mut ops, base, end, spec)
    }

    #[test]
    fn parses_guard_mode_env_values() {
        assert_eq!(parse_guard_mode(None), GuardMode::Primary);
        assert_eq!(parse_guard_mode(Some("")), GuardMode::Primary);
        assert_eq!(parse_guard_mode(Some("1")), GuardMode::Primary);
        assert_eq!(parse_guard_mode(Some(" primary ")), GuardMode::Primary);
        assert_eq!(parse_guard_mode(Some("0")), GuardMode::Disabled);
        assert_eq!(parse_guard_mode(Some("off")), GuardMode::Disabled);
        assert_eq!(parse_guard_mode(Some("FALSE")), GuardMode::Disabled);
        assert_eq!(parse_guard_mode(Some("extra")), GuardMode::Extra);
        assert_eq!(parse_guard_mode(Some("EXTRA")), GuardMode::Extra);
        assert_eq!(parse_guard_mode(Some("all")), GuardMode::Extra);
        assert_eq!(parse_guard_mode(Some("unknown")), GuardMode::Primary);
    }

    #[test]
    fn primary_guard_patches_single_aligned_slot_and_is_idempotent() {
        let mut shared = MockMemory::new(PRIMARY_GUARD.sig_rva, PRIMARY_GUARD.stock_sig);
        let res = apply_shared(&mut shared, TEST_BASE, TEST_END, &PRIMARY_GUARD);
        assert_eq!(res.state, GuardState::Installed);
        assert_eq!(shared.cas_calls.len(), 1);
        assert_eq!(shared.cas_calls[0].0, TEST_BASE + 0x0077_8D40);
        let mut out = [0u8; 24];
        assert!(shared.read_bytes(TEST_BASE + PRIMARY_GUARD.sig_rva, &mut out));
        assert_eq!(&out[..3], &PATCH_PRIMARY);
        assert_eq!(&out[3..], &STOCK_PRIMARY[3..]);

        let second = apply_shared(&mut shared, TEST_BASE, TEST_END, &PRIMARY_GUARD);
        assert_eq!(second.state, GuardState::AlreadyPatched);
        assert_eq!(shared.cas_calls.len(), 1);
    }

    #[test]
    fn secondary_guard_patches_lower_slot_before_upper_slot() {
        let mut shared = MockMemory::new(SECONDARY_GUARD.sig_rva, SECONDARY_GUARD.stock_sig);
        let res = apply_shared(&mut shared, TEST_BASE, TEST_END, &SECONDARY_GUARD);
        assert_eq!(res.state, GuardState::Installed);
        assert_eq!(shared.cas_calls.len(), 2);
        // Lower slot writes `31 C0 C3` at offset 5..8 before upper slot writes `90 90`.
        assert_eq!(shared.cas_calls[0].0, TEST_BASE + 0x007A_A440);
        assert_eq!(&shared.cas_calls[0].2[5..8], &[0x31, 0xC0, 0xC3]);
        assert_eq!(shared.cas_calls[1].0, TEST_BASE + 0x007A_A448);
        assert_eq!(&shared.cas_calls[1].2[0..2], &[0x90, 0x90]);

        let mut out = [0u8; 29];
        assert!(shared.read_bytes(TEST_BASE + SECONDARY_GUARD.sig_rva, &mut out));
        assert_eq!(&out[..0x18], &STOCK_SECONDARY[..0x18]);
        assert_eq!(&out[0x18..], &PATCH_SECONDARY);

        let second = apply_shared(&mut shared, TEST_BASE, TEST_END, &SECONDARY_GUARD);
        assert_eq!(second.state, GuardState::AlreadyPatched);
        assert_eq!(shared.cas_calls.len(), 2);
    }

    #[test]
    fn waits_while_signature_is_packed_or_unreadable() {
        let mut packed = MockMemory::new(PRIMARY_GUARD.sig_rva, &[0xAA; 24]);
        let res = apply_shared(&mut packed, TEST_BASE, TEST_END, &PRIMARY_GUARD);
        assert_eq!(res.state, GuardState::Waiting);
        assert_eq!(res.stage, "guard unpacked signature");
        assert!(packed.cas_calls.is_empty());

        let mut empty = MockMemory::new(PRIMARY_GUARD.sig_rva, &[]);
        let res = apply_shared(&mut empty, TEST_BASE, TEST_END, &PRIMARY_GUARD);
        assert_eq!(res.state, GuardState::Waiting);
        assert_eq!(res.stage, "guard signature unreadable");
        assert!(empty.cas_calls.is_empty());
    }

    #[test]
    fn rejects_mismatched_image_size() {
        let mut mem = MockMemory::new(PRIMARY_GUARD.sig_rva, PRIMARY_GUARD.stock_sig);
        let res = apply_shared(&mut mem, TEST_BASE, TEST_END + 0x1000, &PRIMARY_GUARD);
        assert_eq!(res.state, GuardState::Failed);
        assert_eq!(res.error, ERROR_BAD_EXE_FORMAT);
        assert!(mem.cas_calls.is_empty());
    }

    #[test]
    fn handles_execute_writecopy_fallback_and_retry() {
        let mut mem = MockMemory::new(PRIMARY_GUARD.sig_rva, PRIMARY_GUARD.stock_sig);
        mem.fail_first_rw = true;
        let res = apply_shared(&mut mem, TEST_BASE, TEST_END, &PRIMARY_GUARD);
        assert_eq!(res.state, GuardState::Installed);
        assert_eq!(res.outcome.map(|o| o.used_execute_writecopy), Some(true));
        assert_eq!(mem.protect, PAGE_EXECUTE_READ);
        let _ = PAGE_EXECUTE_WRITECOPY;

        let mut retrying = MockMemory::new(PRIMARY_GUARD.sig_rva, PRIMARY_GUARD.stock_sig);
        retrying.force_retry_once = true;
        let res = apply_shared(&mut retrying, TEST_BASE, TEST_END, &PRIMARY_GUARD);
        assert_eq!(res.state, GuardState::Waiting);
        assert_eq!(res.error, ERROR_RETRY);
    }
}

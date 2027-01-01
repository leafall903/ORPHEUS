//! Optional P5 passive read-only sampler (`G2`/`G3`) for `Overwatch.exe (104319)`.
//!
//! Strictly read-only (`PROCESS_VM_READ | PROCESS_QUERY_INFORMATION`) and
//! quarantined inside `orpheus-launcher` per the workspace unsafe-code gate.

use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read},
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeFingerprint {
    pub time_date_stamp: u32,
    pub size_of_image: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointerChain {
    pub base_rva: u64,
    pub offsets: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessModuleInfo {
    pub pid: u32,
    pub module_base: u64,
    pub module_size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryRegion {
    pub base: u64,
    pub size: usize,
    pub protect: u32,
    pub region_type: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct P5Sample {
    pub timestamp_ms: u64,
    pub g2_pos: Option<[f32; 3]>,
    pub g2_vel: Option<[f32; 3]>,
    pub g3_reticle: Option<[f32; 3]>,
}

fn read_le_u16(bytes: &[u8], off: usize) -> io::Result<u16> {
    let slice = bytes
        .get(off..off + 2)
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "PE u16 out of bounds"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_le_u32(bytes: &[u8], off: usize) -> io::Result<u32> {
    let slice = bytes
        .get(off..off + 4)
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "PE u32 out of bounds"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Parse `TimeDateStamp` and `SizeOfImage` from a PE32/PE32+ header buffer.
pub fn parse_pe_fingerprint(bytes: &[u8]) -> io::Result<PeFingerprint> {
    if read_le_u16(bytes, 0)? != 0x5A4D {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing MZ DOS signature",
        ));
    }
    let e_lfanew = usize::try_from(read_le_u32(bytes, 0x3C)?)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid e_lfanew"))?;
    if read_le_u32(bytes, e_lfanew)? != 0x0000_4550 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing PE\\0\\0 signature",
        ));
    }
    let time_date_stamp = read_le_u32(bytes, e_lfanew + 8)?;
    let opt_off = e_lfanew + 24;
    let opt_magic = read_le_u16(bytes, opt_off)?;
    if opt_magic != 0x010B && opt_magic != 0x020B {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported PE optional header magic",
        ));
    }
    let size_of_image = read_le_u32(bytes, opt_off + 56)?;
    Ok(PeFingerprint {
        time_date_stamp,
        size_of_image,
    })
}

/// Read only the leading PE header bytes of `exe_path` and extract its fingerprint.
pub fn read_pe_fingerprint(exe_path: &Path) -> io::Result<PeFingerprint> {
    let mut file = File::open(exe_path)?;
    let mut buf = vec![0u8; 4096];
    let n = file.read(&mut buf)?;
    buf.truncate(n);
    parse_pe_fingerprint(&buf)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_readonly {
    use std::{ffi::c_void, io, mem, ptr};

    use super::{MemoryRegion, ProcessModuleInfo};

    const PROCESS_VM_READ: u32 = 0x0010;
    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const TH32CS_SNAPMODULE: u32 = 0x0000_0008;
    const TH32CS_SNAPMODULE32: u32 = 0x0000_0010;
    const ERROR_NO_MORE_FILES: i32 = 18;
    const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_PRIVATE: u32 = 0x0002_0000;
    const MEM_IMAGE: u32 = 0x0100_0000;
    const PAGE_READONLY: u32 = 0x02;
    const PAGE_READWRITE: u32 = 0x04;
    const PAGE_WRITECOPY: u32 = 0x08;
    const PAGE_EXECUTE_READ: u32 = 0x20;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;
    const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
    const PAGE_GUARD: u32 = 0x100;
    const PAGE_NOACCESS: u32 = 0x01;

    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: *mut c_void,
        allocation_base: *mut c_void,
        allocation_protect: u32,
        partition_id: u16,
        _pad0: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        region_type: u32,
        _pad1: u32,
    }

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[repr(C)]
    struct ModuleEntry32W {
        dw_size: u32,
        th32_module_id: u32,
        th32_process_id: u32,
        glblcnt_usage: u32,
        proccnt_usage: u32,
        mod_base_addr: *mut u8,
        mod_base_size: u32,
        h_module: *mut c_void,
        sz_module: [u16; 256],
        sz_exe_path: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn ReadProcessMemory(
            process: *mut c_void,
            base: *const c_void,
            buffer: *mut c_void,
            size: usize,
            read: *mut usize,
        ) -> i32;
        fn VirtualQueryEx(
            process: *mut c_void,
            address: *const c_void,
            buffer: *mut MemoryBasicInformation,
            length: usize,
        ) -> usize;
        fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> *mut c_void;
        fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn Module32FirstW(snapshot: *mut c_void, entry: *mut ModuleEntry32W) -> i32;
        fn Module32NextW(snapshot: *mut c_void, entry: *mut ModuleEntry32W) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub(super) struct Handle(*mut c_void);

    impl Handle {
        pub(super) fn open_readonly(pid: u32) -> io::Result<Self> {
            // Strictly read-only access: no write, VM_OPERATION, or thread injection flags.
            let handle =
                unsafe { OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, 0, pid) };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(handle))
        }

        pub(super) fn read_bytes(&self, addr: u64, len: usize) -> io::Result<Vec<u8>> {
            let mut out = vec![0u8; len];
            let mut bytes_read = 0usize;
            let ok = unsafe {
                ReadProcessMemory(
                    self.0,
                    addr as usize as *const c_void,
                    out.as_mut_ptr().cast::<c_void>(),
                    len,
                    ptr::addr_of_mut!(bytes_read),
                )
            };
            if ok == 0 || bytes_read != len {
                return Err(io::Error::last_os_error());
            }
            Ok(out)
        }

        pub(super) fn enumerate_readable_regions(&self) -> io::Result<Vec<MemoryRegion>> {
            let mut regions = Vec::new();
            let mut cursor: usize = 0;
            let mut mbi = unsafe { mem::zeroed::<MemoryBasicInformation>() };
            loop {
                let queried = unsafe {
                    VirtualQueryEx(
                        self.0,
                        cursor as *const c_void,
                        &mut mbi,
                        mem::size_of::<MemoryBasicInformation>(),
                    )
                };
                if queried == 0 {
                    break;
                }
                let base = mbi.base_address as usize;
                let size = mbi.region_size;
                let readable_prot = matches!(
                    mbi.protect & 0xFF,
                    PAGE_READONLY
                        | PAGE_READWRITE
                        | PAGE_WRITECOPY
                        | PAGE_EXECUTE_READ
                        | PAGE_EXECUTE_READWRITE
                        | PAGE_EXECUTE_WRITECOPY
                );
                let safe_prot = (mbi.protect & (PAGE_GUARD | PAGE_NOACCESS)) == 0 && readable_prot;
                let wanted_type = (mbi.region_type & (MEM_PRIVATE | MEM_IMAGE)) != 0;
                if mbi.state == MEM_COMMIT && safe_prot && wanted_type && size > 0 {
                    regions.push(MemoryRegion {
                        base: base as u64,
                        size,
                        protect: mbi.protect,
                        region_type: mbi.region_type,
                    });
                }
                match base.checked_add(size) {
                    Some(next) if next > cursor => cursor = next,
                    _ => break,
                }
            }
            Ok(regions)
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                let closed = unsafe { CloseHandle(self.0) };
                debug_assert_ne!(closed, 0, "CloseHandle failed");
            }
        }
    }

    fn utf16_z(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    pub(super) fn find_process_module(exe_name: &str) -> io::Result<Option<ProcessModuleInfo>> {
        let snap = Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) });
        if snap.0.is_null() || snap.0 == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let mut pe = unsafe { mem::zeroed::<ProcessEntry32W>() };
        pe.dw_size = mem::size_of::<ProcessEntry32W>() as u32;
        if unsafe { Process32FirstW(snap.0, &mut pe) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut matched_pid = None;
        loop {
            if utf16_z(&pe.sz_exe_file).eq_ignore_ascii_case(exe_name) {
                matched_pid = Some(pe.th32_process_id);
                break;
            }
            if unsafe { Process32NextW(snap.0, &mut pe) } == 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(ERROR_NO_MORE_FILES) {
                    break;
                }
                return Err(err);
            }
        }
        let Some(pid) = matched_pid else {
            return Ok(None);
        };
        let mod_snap = Handle(unsafe {
            CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid)
        });
        if mod_snap.0.is_null() || mod_snap.0 == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let mut me = unsafe { mem::zeroed::<ModuleEntry32W>() };
        me.dw_size = mem::size_of::<ModuleEntry32W>() as u32;
        if unsafe { Module32FirstW(mod_snap.0, &mut me) } == 0 {
            return Err(io::Error::last_os_error());
        }
        loop {
            if utf16_z(&me.sz_module).eq_ignore_ascii_case(exe_name) {
                return Ok(Some(ProcessModuleInfo {
                    pid,
                    module_base: me.mod_base_addr as usize as u64,
                    module_size: me.mod_base_size,
                }));
            }
            if unsafe { Module32NextW(mod_snap.0, &mut me) } == 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(ERROR_NO_MORE_FILES) {
                    break;
                }
                return Err(err);
            }
        }
        Ok(None)
    }
}

/// Locate a running process by executable name (e.g. `"Overwatch.exe"`) and return its PID and
/// main module base/size using read-only Win32 toolhelp snapshots.
#[cfg_attr(not(windows), allow(unused_variables))]
pub fn find_process_module(exe_name: &str) -> io::Result<Option<ProcessModuleInfo>> {
    #[cfg(windows)]
    {
        win_readonly::find_process_module(exe_name)
    }
    #[cfg(not(windows))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "process module lookup is only supported on Windows",
        ))
    }
}

pub struct ReadOnlyProcessSampler {
    #[cfg(windows)]
    handle: win_readonly::Handle,
    #[cfg(not(windows))]
    _pid: u32,
}

impl ReadOnlyProcessSampler {
    #[cfg_attr(not(windows), allow(unused_variables))]
    pub fn attach_readonly(pid: u32) -> io::Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                handle: win_readonly::Handle::open_readonly(pid)?,
            })
        }
        #[cfg(not(windows))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "read-only process memory sampling is only supported on Windows",
            ))
        }
    }

    #[cfg_attr(not(windows), allow(unused_variables))]
    pub fn read_bytes(&self, addr: u64, len: usize) -> io::Result<Vec<u8>> {
        #[cfg(windows)]
        {
            self.handle.read_bytes(addr, len)
        }
        #[cfg(not(windows))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "read-only process memory sampling is only supported on Windows",
            ))
        }
    }

    pub fn read_u64(&self, addr: u64) -> io::Result<u64> {
        let bytes = self.read_bytes(addr, 8)?;
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn read_vec3(&self, addr: u64) -> io::Result<[f32; 3]> {
        let bytes = self.read_bytes(addr, 12)?;
        let v = [
            f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            f32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            f32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
        ];
        if !v.iter().all(|c| c.is_finite()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "non-finite vec3 sampled",
            ));
        }
        Ok(v)
    }

    pub fn resolve_chain(&self, module_base: u64, chain: &PointerChain) -> io::Result<u64> {
        let mut cursor = module_base
            .checked_add(chain.base_rva)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "base_rva overflow"))?;
        for &offset in &chain.offsets {
            let ptr = self.read_u64(cursor)?;
            if ptr == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "null pointer in P5 chain",
                ));
            }
            cursor = ptr
                .checked_add(offset)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "offset overflow"))?;
        }
        Ok(cursor)
    }

    pub fn sample_once(
        &self,
        timestamp_ms: u64,
        module_base: u64,
        g2_pos_chain: Option<&PointerChain>,
        g2_vel_chain: Option<&PointerChain>,
        g3_reticle_chain: Option<&PointerChain>,
    ) -> P5Sample {
        let read_opt = |chain_opt: Option<&PointerChain>| -> Option<[f32; 3]> {
            let chain = chain_opt?;
            let addr = self.resolve_chain(module_base, chain).ok()?;
            self.read_vec3(addr).ok()
        };
        P5Sample {
            timestamp_ms,
            g2_pos: read_opt(g2_pos_chain),
            g2_vel: read_opt(g2_vel_chain),
            g3_reticle: read_opt(g3_reticle_chain),
        }
    }

    pub fn enumerate_readable_regions(&self) -> io::Result<Vec<MemoryRegion>> {
        #[cfg(windows)]
        {
            self.handle.enumerate_readable_regions()
        }
        #[cfg(not(windows))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "memory region enumeration is only supported on Windows",
            ))
        }
    }

    fn read_readable_spans(&self, base: u64, len: usize) -> Vec<(u64, Vec<u8>)> {
        if let Ok(buf) = self.read_bytes(base, len) {
            return vec![(base, buf)];
        }
        const PAGE: u64 = 4096;
        let mut spans: Vec<(u64, Vec<u8>)> = Vec::new();
        if len <= PAGE as usize {
            return spans;
        }
        let end = base.saturating_add(len as u64);
        let mut cursor = base;
        while cursor < end {
            let next_boundary = ((cursor / PAGE) + 1) * PAGE;
            let step_end = end.min(next_boundary);
            let step = (step_end - cursor) as usize;
            if let Ok(page_buf) = self.read_bytes(cursor, step) {
                if let Some((span_base, span_buf)) = spans.last_mut() {
                    if *span_base + span_buf.len() as u64 == cursor {
                        span_buf.extend_from_slice(&page_buf);
                        cursor = step_end;
                        continue;
                    }
                }
                spans.push((cursor, page_buf));
            }
            cursor = step_end;
        }
        spans
    }

    /// Scan committed readable private/image memory in a single pass for 4-byte aligned
    /// `[f32; 3]` values matching any `(target, tolerance)` pair in `targets`.
    pub fn scan_vec3_multi(
        &self,
        targets: &[([f32; 3], f32)],
        max_per_target: usize,
    ) -> io::Result<Vec<Vec<u64>>> {
        let mut out = vec![Vec::new(); targets.len()];
        if targets.is_empty() || max_per_target == 0 {
            return Ok(out);
        }
        const CHUNK: usize = 4 * 1024 * 1024;
        const PAGE_READWRITE: u32 = 0x04;
        const PAGE_WRITECOPY: u32 = 0x08;
        const PAGE_EXECUTE_READWRITE: u32 = 0x40;
        const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        for &(tgt, tol) in targets {
            min_x = min_x.min(tgt[0] - tol);
            max_x = max_x.max(tgt[0] + tol);
        }
        let regions = self.enumerate_readable_regions()?;
        for reg in regions {
            let prot = reg.protect & 0xFF;
            if !matches!(
                prot,
                PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
            ) {
                continue;
            }
            if reg.size > 256 * 1024 * 1024 {
                continue;
            }
            let mut offset = 0usize;
            while offset + 12 <= reg.size && out.iter().any(|v| v.len() < max_per_target) {
                let to_read = (reg.size - offset).min(CHUNK);
                for (span_base, buf) in self.read_readable_spans(reg.base + offset as u64, to_read)
                {
                    let align_rem = (span_base % 4) as usize;
                    let mut i = if align_rem == 0 { 0 } else { 4 - align_rem };
                    while i + 12 <= buf.len() {
                        let x = f32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                        if !x.is_finite() || x < min_x || x > max_x {
                            i += 4;
                            continue;
                        }
                        let y =
                            f32::from_le_bytes([buf[i + 4], buf[i + 5], buf[i + 6], buf[i + 7]]);
                        let z =
                            f32::from_le_bytes([buf[i + 8], buf[i + 9], buf[i + 10], buf[i + 11]]);
                        if y.is_finite() && z.is_finite() {
                            let addr = span_base + i as u64;
                            for (idx, &(tgt, tol)) in targets.iter().enumerate() {
                                if out[idx].len() < max_per_target
                                    && (x - tgt[0]).abs() <= tol
                                    && (y - tgt[1]).abs() <= tol
                                    && (z - tgt[2]).abs() <= tol
                                {
                                    out[idx].push(addr);
                                }
                            }
                        }
                        i += 4;
                    }
                }
                if to_read <= 8 {
                    break;
                }
                offset += to_read - 8;
            }
            if out.iter().all(|v| v.len() >= max_per_target) {
                break;
            }
        }
        Ok(out)
    }

    /// Scan committed readable private/image memory for 4-byte aligned `[f32; 3]` values within
    /// `tolerance` of `target`.
    pub fn scan_vec3_candidates(
        &self,
        target: [f32; 3],
        tolerance: f32,
        max_candidates: usize,
    ) -> io::Result<Vec<u64>> {
        let mut multi = self.scan_vec3_multi(&[(target, tolerance)], max_candidates)?;
        Ok(multi.pop().unwrap_or_default())
    }

    /// Re-read each address in `candidates` and retain those within `tolerance` of `target`.
    pub fn filter_vec3_candidates(
        &self,
        candidates: &[u64],
        target: [f32; 3],
        tolerance: f32,
    ) -> Vec<u64> {
        candidates
            .iter()
            .copied()
            .filter(|&addr| {
                self.read_vec3(addr).is_ok_and(|v| {
                    (v[0] - target[0]).abs() <= tolerance
                        && (v[1] - target[1]).abs() <= tolerance
                        && (v[2] - target[2]).abs() <= tolerance
                })
            })
            .collect()
    }

    /// Reverse-scan committed writable/module memory using a low-memory streaming multi-pass
    /// BFS to discover static `module_base + base_rva` pointer chains (up to `max_depth` hops,
    /// each offset in `0..=max_offset`) reaching `targets`.
    pub fn find_static_pointer_chains(
        &self,
        module_base: u64,
        module_size: u32,
        targets: &[u64],
        max_offset: u64,
        max_depth: usize,
        max_chains: usize,
    ) -> io::Result<Vec<PointerChain>> {
        if targets.is_empty() || max_depth == 0 || max_chains == 0 {
            return Ok(Vec::new());
        }
        const CHUNK: usize = 4 * 1024 * 1024;
        const MAX_FRONTIER: usize = 4096;
        const PAGE_READWRITE: u32 = 0x04;
        const PAGE_WRITECOPY: u32 = 0x08;
        const PAGE_EXECUTE_READWRITE: u32 = 0x40;
        const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
        let mod_end = module_base.saturating_add(u64::from(module_size));
        let regions = self.enumerate_readable_regions()?;
        let scan_regions: Vec<MemoryRegion> = regions
            .into_iter()
            .filter(|reg| {
                let prot = reg.protect & 0xFF;
                let in_mod = reg.base >= module_base && reg.base < mod_end;
                let is_rw = matches!(
                    prot,
                    PAGE_READWRITE
                        | PAGE_WRITECOPY
                        | PAGE_EXECUTE_READWRITE
                        | PAGE_EXECUTE_WRITECOPY
                );
                (is_rw || in_mod) && reg.size <= 256 * 1024 * 1024
            })
            .collect();

        let mut chains = Vec::new();
        let mut visited: HashSet<u64> = targets.iter().copied().collect();
        let mut frontier: Vec<(u64, Vec<u64>, u64)> =
            targets.iter().map(|&t| (t, Vec::new(), t)).collect();

        for _depth in 0..max_depth {
            if frontier.is_empty() || chains.len() >= max_chains {
                break;
            }
            frontier.sort_unstable_by_key(|&(addr, _, _)| addr);
            let mut next_frontier: Vec<(u64, Vec<u64>, u64)> = Vec::new();

            for reg in &scan_regions {
                if chains.len() >= max_chains {
                    break;
                }
                let mut offset = 0usize;
                while offset + 8 <= reg.size && chains.len() < max_chains {
                    let to_read = (reg.size - offset).min(CHUNK);
                    for (span_base, buf) in
                        self.read_readable_spans(reg.base + offset as u64, to_read)
                    {
                        let align_rem = (span_base % 8) as usize;
                        let mut i = if align_rem == 0 { 0 } else { 8 - align_rem };
                        while i + 8 <= buf.len() {
                            let ptr = u64::from_le_bytes([
                                buf[i],
                                buf[i + 1],
                                buf[i + 2],
                                buf[i + 3],
                                buf[i + 4],
                                buf[i + 5],
                                buf[i + 6],
                                buf[i + 7],
                            ]);
                            if (0x1_0000..0x7FFF_FFFF_FFFF).contains(&ptr) && (ptr & 0x3) == 0 {
                                let idx = frontier.partition_point(|&(a, _, _)| a < ptr);
                                for &(addr, ref rev_offs, orig_target) in &frontier[idx..] {
                                    if addr - ptr > max_offset {
                                        break;
                                    }
                                    let off = addr - ptr;
                                    if (off & 0x3) != 0 {
                                        continue;
                                    }
                                    let site = span_base + i as u64;
                                    if site >= module_base && site < mod_end {
                                        let mut offsets = rev_offs.clone();
                                        offsets.push(off);
                                        offsets.reverse();
                                        let chain = PointerChain {
                                            base_rva: site - module_base,
                                            offsets,
                                        };
                                        if self.resolve_chain(module_base, &chain).ok()
                                            == Some(orig_target)
                                        {
                                            chains.push(chain);
                                            if chains.len() >= max_chains {
                                                break;
                                            }
                                        }
                                    } else if next_frontier.len() < MAX_FRONTIER
                                        && visited.insert(site)
                                    {
                                        let mut next_offs = rev_offs.clone();
                                        next_offs.push(off);
                                        next_frontier.push((site, next_offs, orig_target));
                                    }
                                }
                            }
                            if chains.len() >= max_chains {
                                break;
                            }
                            i += 8;
                        }
                    }
                    offset += to_read;
                }
            }
            frontier = next_frontier;
        }
        Ok(chains)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_pe_header_and_rejects_corrupt_magic() {
        let mut buf = vec![0u8; 512];
        buf[0..2].copy_from_slice(&0x5A4D_u16.to_le_bytes());
        buf[0x3C..0x40].copy_from_slice(&0x80_u32.to_le_bytes());
        buf[0x80..0x84].copy_from_slice(&0x0000_4550_u32.to_le_bytes());
        buf[0x88..0x8C].copy_from_slice(&0x6312_ABCD_u32.to_le_bytes());
        let opt = 0x80 + 24;
        buf[opt..opt + 2].copy_from_slice(&0x020B_u16.to_le_bytes());
        buf[opt + 56..opt + 60].copy_from_slice(&0x0450_0000_u32.to_le_bytes());

        let fp = parse_pe_fingerprint(&buf).expect("parse synthetic PE");
        assert_eq!(fp.time_date_stamp, 0x6312_ABCD);
        assert_eq!(fp.size_of_image, 0x0450_0000);

        buf[0] = 0x00;
        assert!(parse_pe_fingerprint(&buf).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn self_process_readonly_sampler_reads_pointer_chain_vec3() {
        #[repr(C)]
        struct TargetState {
            _pad: [u64; 2],
            pos: [f32; 3],
        }
        let target = TargetState {
            _pad: [0x11, 0x22],
            pos: [54.5625, 1.0, 42.125],
        };
        let target_ptr = std::ptr::from_ref(&target) as u64;
        let root_addr = std::ptr::from_ref(&target_ptr) as u64;

        let sampler = ReadOnlyProcessSampler::attach_readonly(std::process::id())
            .expect("attach read-only to self process");
        let chain = PointerChain {
            base_rva: 0,
            offsets: vec![16],
        };
        let sample = sampler.sample_once(16, root_addr, Some(&chain), None, None);
        assert_eq!(sample.timestamp_ms, 16);
        assert_eq!(sample.g2_pos, Some([54.5625, 1.0, 42.125]));
        assert_eq!(sample.g2_vel, None);
        assert_eq!(sample.g3_reticle, None);
    }

    #[cfg(windows)]
    #[test]
    fn self_process_scan_filter_and_static_chain_discovery() {
        #[repr(C)]
        struct Leaf {
            pad: [u64; 3],
            pos: [f32; 3],
        }
        let leaf = Box::new(Leaf {
            pad: [0; 3],
            pos: [123.25, 4.5, -67.75],
        });
        let leaf_addr = std::ptr::from_ref(&*leaf) as u64;
        let holder = Box::new(leaf_addr);
        static STATIC_ROOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let holder_addr = std::ptr::from_ref(&*holder) as u64;
        STATIC_ROOT.store(holder_addr, std::sync::atomic::Ordering::SeqCst);
        let static_root_addr = std::ptr::from_ref(&STATIC_ROOT) as u64;
        let target_pos_addr = std::ptr::from_ref(&leaf.pos) as u64;

        let exe_name = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .expect("current exe name");
        let mod_info = find_process_module(&exe_name)
            .expect("find self module")
            .expect("self module present");
        assert_eq!(mod_info.pid, std::process::id());

        let sampler =
            ReadOnlyProcessSampler::attach_readonly(mod_info.pid).expect("attach self readonly");
        let regions = sampler.enumerate_readable_regions().expect("regions");
        assert!(!regions.is_empty());

        let hits = sampler
            .scan_vec3_candidates([123.25, 4.5, -67.75], 0.01, 256)
            .expect("scan vec3");
        assert!(hits.contains(&target_pos_addr));
        let filtered = sampler.filter_vec3_candidates(&hits, [123.25, 4.5, -67.75], 0.01);
        assert!(filtered.contains(&target_pos_addr));

        if static_root_addr >= mod_info.module_base
            && static_root_addr < mod_info.module_base + u64::from(mod_info.module_size)
        {
            let chains = sampler
                .find_static_pointer_chains(
                    mod_info.module_base,
                    mod_info.module_size,
                    &[target_pos_addr],
                    64,
                    3,
                    16,
                )
                .expect("find chains");
            assert!(
                !chains.is_empty(),
                "expected at least one static chain to leaf.pos"
            );
            let resolved = sampler
                .resolve_chain(mod_info.module_base, &chains[0])
                .expect("resolve discovered chain");
            assert_eq!(resolved, target_pos_addr);
        }
        std::hint::black_box((&*leaf, &*holder));
    }
}

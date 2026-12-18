//! Optional P5 passive read-only sampler (`G2`/`G3`) for `Overwatch.exe (104319)`.
//!
//! Strictly read-only (`PROCESS_VM_READ | PROCESS_QUERY_INFORMATION`) and
//! quarantined inside `orpheus-launcher` per the workspace unsafe-code gate.

use std::{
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
    use std::{ffi::c_void, io, ptr};

    const PROCESS_VM_READ: u32 = 0x0010;
    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;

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
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub(super) struct Handle(*mut c_void);

    impl Handle {
        pub(super) fn open_readonly(pid: u32) -> io::Result<Self> {
            // Strictly read-only access: no write, VM_OPERATION, or thread injection flags.
            let handle =
                unsafe { OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, 0, pid) };
            if handle.is_null() {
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
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }
}

pub struct ReadOnlyProcessSampler {
    #[cfg(windows)]
    handle: win_readonly::Handle,
    #[cfg(not(windows))]
    _pid: u32,
}

impl ReadOnlyProcessSampler {
    pub fn attach_readonly(pid: u32) -> io::Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                handle: win_readonly::Handle::open_readonly(pid)?,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "read-only process memory sampling is only supported on Windows",
            ))
        }
    }

    pub fn read_bytes(&self, addr: u64, len: usize) -> io::Result<Vec<u8>> {
        #[cfg(windows)]
        {
            self.handle.read_bytes(addr, len)
        }
        #[cfg(not(windows))]
        {
            let _ = (addr, len);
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
}

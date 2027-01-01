//! Optional Win32 foreground input helper for live `Overwatch.exe (104319)`
//! active client-prediction conformance testing.
//!
//! Strictly quarantined inside `orpheus-launcher` per the workspace unsafe-code gate.

use std::io;

pub const SC_W: u16 = 0x11;
pub const SC_A: u16 = 0x1E;
pub const SC_S: u16 = 0x1F;
pub const SC_D: u16 = 0x20;
pub const SC_SPACE: u16 = 0x39;
pub const SC_LSHIFT: u16 = 0x2A;
pub const SC_E: u16 = 0x12;
pub const SC_Q: u16 = 0x10;
pub const SC_H: u16 = 0x23;
pub const SC_V: u16 = 0x2F;
pub const SC_LCTRL: u16 = 0x1D;

pub const VK_W: u16 = 0x57;
pub const VK_A: u16 = 0x41;
pub const VK_S: u16 = 0x53;
pub const VK_D: u16 = 0x44;
pub const VK_SPACE: u16 = 0x20;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_E: u16 = 0x45;
pub const VK_Q: u16 = 0x51;
pub const VK_H: u16 = 0x48;
pub const VK_V: u16 = 0x56;
pub const VK_CONTROL: u16 = 0x11;

#[derive(Clone, Debug)]
pub struct FocusInfo {
    pub found: bool,
    pub is_foreground: bool,
    pub width: i32,
    pub height: i32,
    pub class_name: String,
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_input {
    use std::{ffi::c_void, io, mem, ptr};

    use super::FocusInfo;

    const INPUT_MOUSE: u32 = 0;
    const INPUT_KEYBOARD: u32 = 1;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_SCANCODE: u32 = 0x0008;
    const MOUSEEVENTF_MOVE: u32 = 0x0001;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
    const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
    const SW_HIDE: i32 = 0;
    const SW_RESTORE: i32 = 9;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_HIDEWINDOW: u32 = 0x0080;
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    const WS_EX_APPWINDOW: isize = 0x0004_0000;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    const ASFW_ANY: u32 = 0xFFFF_FFFF;
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_KEYUP: u32 = 0x0101;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONDOWN: u32 = 0x0204;
    const WM_RBUTTONUP: u32 = 0x0205;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct HardwareInput {
        u_msg: u32,
        w_param_l: u16,
        w_param_h: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) union InputUnion {
        mi: MouseInput,
        ki: KeybdInput,
        hi: HardwareInput,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct Input {
        kind: u32,
        union: InputUnion,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(
            cb: unsafe extern "system" fn(*mut c_void, isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn GetClassNameW(hwnd: *mut c_void, lp_class_name: *mut u16, n_max_count: i32) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, f_attach: i32) -> i32;
        fn AllowSetForegroundWindow(dw_process_id: u32) -> i32;
        fn BringWindowToTop(hwnd: *mut c_void) -> i32;
        fn SetFocus(hwnd: *mut c_void) -> *mut c_void;
        fn ShowWindow(hwnd: *mut c_void, cmd_show: i32) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn SetWindowPos(
            hwnd: *mut c_void,
            hwnd_insert_after: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, new_long: isize) -> isize;
        fn SetCursorPos(x: i32, y: i32) -> i32;
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
        fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    struct EnumTarget {
        pid: u32,
        best_hwnd: *mut c_void,
        best_area: i64,
        best_class: String,
        found_tank: bool,
    }

    fn read_class_name(hwnd: *mut c_void) -> String {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }

    unsafe extern "system" fn enum_cb(hwnd: *mut c_void, lparam: isize) -> i32 {
        let target = unsafe { &mut *(lparam as *mut EnumTarget) };
        let mut win_pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut win_pid) };
        if win_pid == target.pid {
            let cls = read_class_name(hwnd);
            if cls.eq_ignore_ascii_case("TankWindowClass") {
                target.best_hwnd = hwnd;
                target.best_class = cls;
                target.found_tank = true;
                return 0;
            }
            if !target.found_tank && unsafe { IsWindowVisible(hwnd) } != 0 {
                let mut rect = Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
                    let w = rect.right - rect.left;
                    let h = rect.bottom - rect.top;
                    if w >= 100 && h >= 100 {
                        let area = i64::from(w) * i64::from(h);
                        if area > target.best_area {
                            target.best_hwnd = hwnd;
                            target.best_area = area;
                            target.best_class = cls;
                        }
                    }
                }
            }
        }
        1
    }

    fn find_target_window(pid: u32) -> (*mut c_void, String) {
        let mut target = EnumTarget {
            pid,
            best_hwnd: ptr::null_mut(),
            best_area: 0,
            best_class: String::new(),
            found_tank: false,
        };
        unsafe {
            EnumWindows(enum_cb, std::ptr::from_mut(&mut target) as isize);
        }
        (target.best_hwnd, target.best_class)
    }

    fn send_one(input: Input) -> io::Result<()> {
        let sent = unsafe { SendInput(1, &input, mem::size_of::<Input>() as i32) };
        if sent != 1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn hide_process_window(pid: u32) -> io::Result<bool> {
        let (hwnd, _) = find_target_window(pid);
        if hwnd.is_null() {
            return Ok(false);
        }
        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next_style = (ex_style | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) & !WS_EX_APPWINDOW;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_style);
            if SetWindowPos(
                hwnd,
                ptr::null_mut(),
                -32000,
                -32000,
                320,
                240,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            ) == 0
            {
                orpheus_core::log_warn!(
                    "p5_input",
                    "SetWindowPos failed hiding pid {pid}: {}",
                    io::Error::last_os_error()
                );
            }
            ShowWindow(hwnd, SW_HIDE);
        }
        Ok(true)
    }

    pub(super) fn focus_process_window(pid: u32) -> io::Result<FocusInfo> {
        let (hwnd, class_name) = find_target_window(pid);
        if hwnd.is_null() {
            return Ok(FocusInfo {
                found: false,
                is_foreground: false,
                width: 0,
                height: 0,
                class_name,
            });
        }
        let cur_tid = unsafe { GetCurrentThreadId() };
        let fg_hwnd = unsafe { GetForegroundWindow() };
        let fg_tid = if fg_hwnd.is_null() {
            0
        } else {
            unsafe { GetWindowThreadProcessId(fg_hwnd, ptr::null_mut()) }
        };
        let target_tid = unsafe { GetWindowThreadProcessId(hwnd, ptr::null_mut()) };

        let attached_fg = fg_tid != 0
            && fg_tid != cur_tid
            && unsafe { AttachThreadInput(cur_tid, fg_tid, 1) != 0 };
        let attached_tgt = target_tid != 0
            && target_tid != cur_tid
            && target_tid != fg_tid
            && unsafe { AttachThreadInput(cur_tid, target_tid, 1) != 0 };

        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            ShowWindow(hwnd, SW_RESTORE);
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }

        if attached_tgt {
            let detached = unsafe { AttachThreadInput(cur_tid, target_tid, 0) };
            debug_assert_ne!(detached, 0, "AttachThreadInput detach target failed");
        }
        if attached_fg {
            let detached = unsafe { AttachThreadInput(cur_tid, fg_tid, 0) };
            debug_assert_ne!(detached, 0, "AttachThreadInput detach fg failed");
        }

        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let (width, height) = if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            let cx = rect.left + w / 2;
            let cy = rect.top + h / 2;
            if unsafe { SetCursorPos(cx, cy) } == 0 {
                orpheus_core::log_warn!(
                    "p5_input",
                    "SetCursorPos failed: {}",
                    io::Error::last_os_error()
                );
            }
            if let Err(err) = send_mouse_button(false, true) {
                orpheus_core::log_warn!("p5_input", "focus click down failed: {err}");
            }
            if let Err(err) = send_mouse_button(false, false) {
                orpheus_core::log_warn!("p5_input", "focus click up failed: {err}");
            }
            (w, h)
        } else {
            (0, 0)
        };
        let is_foreground = unsafe { GetForegroundWindow() == hwnd };
        Ok(FocusInfo {
            found: true,
            is_foreground,
            width,
            height,
            class_name,
        })
    }

    pub(super) fn post_key_to_process_window(
        pid: u32,
        vk: u16,
        scancode: u16,
        down: bool,
    ) -> io::Result<bool> {
        let (hwnd, _) = find_target_window(pid);
        if hwnd.is_null() {
            return Ok(false);
        }
        let msg = if down { WM_KEYDOWN } else { WM_KEYUP };
        let lparam: isize = if down {
            1 | ((scancode as isize) << 16)
        } else {
            1 | ((scancode as isize) << 16) | (1 << 30) | (1 << 31)
        };
        let ok = unsafe { PostMessageW(hwnd, msg, usize::from(vk), lparam) };
        Ok(ok != 0)
    }

    pub(super) fn post_mouse_to_process_window(
        pid: u32,
        right: bool,
        down: bool,
    ) -> io::Result<bool> {
        let (hwnd, _) = find_target_window(pid);
        if hwnd.is_null() {
            return Ok(false);
        }
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let (cx, cy) = if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
            ((rect.right - rect.left) / 2, (rect.bottom - rect.top) / 2)
        } else {
            (640, 360)
        };
        let msg = match (right, down) {
            (false, true) => WM_LBUTTONDOWN,
            (false, false) => WM_LBUTTONUP,
            (true, true) => WM_RBUTTONDOWN,
            (true, false) => WM_RBUTTONUP,
        };
        let wparam: usize = if !down {
            0
        } else if right {
            2
        } else {
            1
        };
        let lparam: isize = ((cy as isize) << 16) | ((cx as isize) & 0xFFFF);
        let ok = unsafe { PostMessageW(hwnd, msg, wparam, lparam) };
        Ok(ok != 0)
    }

    pub(super) fn send_scancode_key(scancode: u16, down: bool) -> io::Result<()> {
        let flags = if down {
            KEYEVENTF_SCANCODE
        } else {
            KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP
        };
        send_one(Input {
            kind: INPUT_KEYBOARD,
            union: InputUnion {
                ki: KeybdInput {
                    w_vk: 0,
                    w_scan: scancode,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        })
    }

    pub(super) fn send_mouse_button(right: bool, down: bool) -> io::Result<()> {
        let flags = match (right, down) {
            (false, true) => MOUSEEVENTF_LEFTDOWN,
            (false, false) => MOUSEEVENTF_LEFTUP,
            (true, true) => MOUSEEVENTF_RIGHTDOWN,
            (true, false) => MOUSEEVENTF_RIGHTUP,
        };
        send_one(Input {
            kind: INPUT_MOUSE,
            union: InputUnion {
                mi: MouseInput {
                    dx: 0,
                    dy: 0,
                    mouse_data: 0,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        })
    }

    pub(super) fn send_mouse_move_rel(dx: i32, dy: i32) -> io::Result<()> {
        send_one(Input {
            kind: INPUT_MOUSE,
            union: InputUnion {
                mi: MouseInput {
                    dx,
                    dy,
                    mouse_data: 0,
                    dw_flags: MOUSEEVENTF_MOVE,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        })
    }
}

pub fn hide_process_window(
    #[cfg_attr(not(windows), allow(unused_variables))] pid: u32,
) -> io::Result<bool> {
    #[cfg(windows)]
    {
        win_input::hide_process_window(pid)
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}

pub fn focus_process_window(
    #[cfg_attr(not(windows), allow(unused_variables))] pid: u32,
) -> io::Result<FocusInfo> {
    #[cfg(windows)]
    {
        win_input::focus_process_window(pid)
    }
    #[cfg(not(windows))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "foreground window input is only supported on Windows",
        ))
    }
}

#[cfg_attr(not(windows), allow(unused_variables))]
pub fn post_key_to_process_window(
    pid: u32,
    vk: u16,
    scancode: u16,
    down: bool,
) -> io::Result<bool> {
    #[cfg(windows)]
    {
        win_input::post_key_to_process_window(pid, vk, scancode, down)
    }
    #[cfg(not(windows))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window message input is only supported on Windows",
        ))
    }
}

#[cfg_attr(not(windows), allow(unused_variables))]
pub fn send_scancode_key(scancode: u16, down: bool) -> io::Result<()> {
    #[cfg(windows)]
    {
        win_input::send_scancode_key(scancode, down)
    }
    #[cfg(not(windows))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "scancode input is only supported on Windows",
        ))
    }
}

#[cfg_attr(not(windows), allow(unused_variables))]
pub fn send_mouse_button(right: bool, down: bool) -> io::Result<()> {
    #[cfg(windows)]
    {
        win_input::send_mouse_button(right, down)
    }
    #[cfg(not(windows))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "mouse input is only supported on Windows",
        ))
    }
}

#[cfg_attr(not(windows), allow(unused_variables))]
pub fn send_mouse_move_rel(dx: i32, dy: i32) -> io::Result<()> {
    #[cfg(windows)]
    {
        win_input::send_mouse_move_rel(dx, dy)
    }
    #[cfg(not(windows))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "mouse move input is only supported on Windows",
        ))
    }
}

/// RAII guard that releases all held scancodes and mouse buttons on drop so a
/// failed or panicked test never leaves keys stuck down.
#[derive(Default)]
pub struct InputReleaseGuard {
    held_keys: Vec<u16>,
    held_lmb: bool,
    held_rmb: bool,
}

impl InputReleaseGuard {
    pub fn press_key(&mut self, scancode: u16) -> io::Result<()> {
        send_scancode_key(scancode, true)?;
        if !self.held_keys.contains(&scancode) {
            self.held_keys.push(scancode);
        }
        Ok(())
    }

    pub fn release_key(&mut self, scancode: u16) -> io::Result<()> {
        self.held_keys.retain(|&k| k != scancode);
        send_scancode_key(scancode, false)
    }

    pub fn press_mouse(&mut self, right: bool) -> io::Result<()> {
        send_mouse_button(right, true)?;
        if right {
            self.held_rmb = true;
        } else {
            self.held_lmb = true;
        }
        Ok(())
    }

    pub fn release_mouse(&mut self, right: bool) -> io::Result<()> {
        if right {
            self.held_rmb = false;
        } else {
            self.held_lmb = false;
        }
        send_mouse_button(right, false)
    }

    pub fn release_all(&mut self) {
        while let Some(sc) = self.held_keys.pop() {
            if let Err(err) = send_scancode_key(sc, false) {
                orpheus_core::log_warn!("p5_input", "release scancode {sc} failed: {err}");
            }
        }
        if self.held_lmb {
            if let Err(err) = send_mouse_button(false, false) {
                orpheus_core::log_warn!("p5_input", "release LMB failed: {err}");
            }
            self.held_lmb = false;
        }
        if self.held_rmb {
            if let Err(err) = send_mouse_button(true, false) {
                orpheus_core::log_warn!("p5_input", "release RMB failed: {err}");
            }
            self.held_rmb = false;
        }
    }
}

impl Drop for InputReleaseGuard {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg_attr(not(windows), allow(unused_variables))]
pub fn post_mouse_to_process_window(pid: u32, right: bool, down: bool) -> io::Result<bool> {
    #[cfg(windows)]
    {
        win_input::post_mouse_to_process_window(pid, right, down)
    }
    #[cfg(not(windows))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window message input is only supported on Windows",
        ))
    }
}

/// RAII guard that sends `PostMessageW` key/mouse events directly to the target
/// process's `TankWindowClass` window and releases all held inputs on drop.
pub struct WindowInputGuard {
    pid: u32,
    held_keys: Vec<(u16, u16)>,
    held_lmb: bool,
    held_rmb: bool,
}

impl WindowInputGuard {
    #[must_use]
    pub fn new(pid: u32) -> Self {
        Self {
            pid,
            held_keys: Vec::new(),
            held_lmb: false,
            held_rmb: false,
        }
    }

    pub fn press_key(&mut self, vk: u16, scancode: u16) -> io::Result<()> {
        post_key_to_process_window(self.pid, vk, scancode, true)?;
        if !self.held_keys.contains(&(vk, scancode)) {
            self.held_keys.push((vk, scancode));
        }
        Ok(())
    }

    pub fn release_key(&mut self, vk: u16, scancode: u16) -> io::Result<()> {
        self.held_keys.retain(|&k| k != (vk, scancode));
        post_key_to_process_window(self.pid, vk, scancode, false)?;
        Ok(())
    }

    pub fn press_mouse(&mut self, right: bool) -> io::Result<()> {
        post_mouse_to_process_window(self.pid, right, true)?;
        if right {
            self.held_rmb = true;
        } else {
            self.held_lmb = true;
        }
        Ok(())
    }

    pub fn release_mouse(&mut self, right: bool) -> io::Result<()> {
        if right {
            self.held_rmb = false;
        } else {
            self.held_lmb = false;
        }
        post_mouse_to_process_window(self.pid, right, false)?;
        Ok(())
    }

    pub fn release_all(&mut self) {
        while let Some((vk, sc)) = self.held_keys.pop() {
            if let Err(err) = post_key_to_process_window(self.pid, vk, sc, false) {
                orpheus_core::log_warn!("p5_input", "release window key {vk} failed: {err}");
            }
        }
        if self.held_lmb {
            if let Err(err) = post_mouse_to_process_window(self.pid, false, false) {
                orpheus_core::log_warn!("p5_input", "release window LMB failed: {err}");
            }
            self.held_lmb = false;
        }
        if self.held_rmb {
            if let Err(err) = post_mouse_to_process_window(self.pid, true, false) {
                orpheus_core::log_warn!("p5_input", "release window RMB failed: {err}");
            }
            self.held_rmb = false;
        }
    }
}

impl Drop for WindowInputGuard {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::win_input;

    #[test]
    fn win32_input_struct_matches_x64_abi_size() {
        assert_eq!(std::mem::size_of::<win_input::Input>(), 40);
    }
}

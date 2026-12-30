//! Ask IOKit directly. Spawning pmset on every power check wakes another process.
use std::ffi::{CStr, c_char, c_void};

type Ref = *const c_void;
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> Ref;
    fn IOPSGetProvidingPowerSourceType(info: Ref) -> Ref;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringGetCString(s: Ref, out: *mut c_char, capacity: isize, encoding: u32) -> u8;
    fn CFRelease(value: Ref);
}

pub(in crate::optimize) fn plugged() -> Option<bool> {
    const UTF8: u32 = 0x0800_0100;
    let mut out = [0; 32];
    // SAFETY: the string is borrowed from the retained snapshot. Copy it
    // before releasing the snapshot, and only read a successful conversion.
    unsafe {
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return None;
        }
        let source = IOPSGetProvidingPowerSourceType(info);
        let ok = !source.is_null()
            && CFStringGetCString(source, out.as_mut_ptr(), out.len() as isize, UTF8) != 0;
        CFRelease(info);
        if !ok {
            return None;
        }
        match CStr::from_ptr(out.as_ptr()).to_bytes() {
            b"AC Power" => Some(true),
            b"Battery Power" => Some(false),
            _ => None,
        }
    }
}

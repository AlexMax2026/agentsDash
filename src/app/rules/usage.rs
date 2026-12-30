use crate::{
    activity::reports::interval::{self, Bars, Point, Slot},
    infra::paths::Paths,
};
use serde_json::json;
use std::{
    ffi::{CString, c_char},
    ptr,
};

#[unsafe(no_mangle)]
pub extern "C" fn agentsdash_usage() -> *mut c_char {
    let report = Paths::from_env().and_then(|paths| crate::app::usage(&paths));
    let value = report.unwrap_or_else(|e| json!({"error":e.to_string()}));
    CString::new(value.to_string()).map_or(ptr::null_mut(), CString::into_raw)
}

// SAFETY: the C caller lends exactly count initialized elements for this call, or null for empty.
unsafe fn borrowed<'a, T>(data: *const T, count: usize) -> &'a [T] {
    if data.is_null() {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, count) }
    }
}

/// A selection moves to whole bars.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn agentsdash_bars(
    slots: *const Slot,
    count: usize,
    from: i64,
    until: i64,
) -> Bars {
    interval::bars(unsafe { borrowed(slots, count) }, from, until)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn agentsdash_used(points: *const Point, count: usize, time: i64) -> f64 {
    interval::used(unsafe { borrowed(points, count) }, time).unwrap_or(f64::NAN)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn agentsdash_add_drop(
    previous: f64,
    points: *const Point,
    count: usize,
    from: i64,
    until: i64,
) -> f64 {
    let previous = previous.is_finite().then_some(previous);
    interval::add_drop(previous, unsafe { borrowed(points, count) }, from, until)
        .unwrap_or(f64::NAN)
}

//! Rules that the Mac app needs while it draws, so it asks them directly instead of through a query.
//! Each name rule takes a text and answers with JSON, which goes back to `agentsdash_free`. The answer is null
//! for text that is not UTF-8.
mod usage;

use crate::activity::{
    model::Model,
    reports::words::{Tool, status_name},
};
use serde::Serialize;
use std::{
    ffi::{CStr, CString, c_char},
    ptr,
};

fn answer<'a, T: Serialize>(text: *const c_char, rule: impl FnOnce(&'a str) -> T) -> *mut c_char {
    // SAFETY: the caller passes a string that stays valid for the call.
    let text = unsafe { CStr::from_ptr(text) };
    let json = text
        .to_str()
        .ok()
        .and_then(|text| serde_json::to_string(&rule(text)).ok())
        .and_then(|json| CString::new(json).ok());
    json.map_or(ptr::null_mut(), CString::into_raw)
}

/// The desktop webview and the CLI preview use the same presentation rules as Swift.
#[derive(serde::Deserialize)]
pub(super) struct Labels {
    models: Vec<String>,
    tools: Vec<String>,
    statuses: Vec<String>,
}

impl Labels {
    pub(super) fn resolve(&self) -> serde_json::Value {
        use std::collections::BTreeMap;
        let models: BTreeMap<_, _> = self.models.iter().map(|id| (id, Model::of(id))).collect();
        let tools: BTreeMap<_, _> = self
            .tools
            .iter()
            .map(|name| (name, Tool::of(name)))
            .collect();
        let statuses: BTreeMap<_, _> = self.statuses.iter().map(|s| (s, status_name(s))).collect();
        serde_json::json!({"models": models, "tools": tools, "statuses": statuses})
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn agentsdash_model(id: *const c_char) -> *mut c_char {
    answer(id, Model::of)
}

#[unsafe(no_mangle)]
pub extern "C" fn agentsdash_tool(name: *const c_char) -> *mut c_char {
    answer(name, Tool::of)
}

#[unsafe(no_mangle)]
pub extern "C" fn agentsdash_status(status: *const c_char) -> *mut c_char {
    answer(status, status_name)
}

#[unsafe(no_mangle)]
pub extern "C" fn agentsdash_free(text: *mut c_char) {
    if !text.is_null() {
        // SAFETY: bridge results come from CString::into_raw and are returned only once.
        drop(unsafe { CString::from_raw(text) });
    }
}

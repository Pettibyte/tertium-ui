//! C ABI for the native host's synchronous Rust session operations.
//!
//! The Swift caller owns the opaque session. The bridge owns response strings
//! until Swift copies and frees them. Calls on a session must be serial.

use std::ffi::{CStr, CString, c_char};

use serde::Serialize;
use tertium_session::{SessionError, TertiumAppSession};

/// Transfer a new app session to the host, or return null if it cannot open.
pub fn into_handle(session: Result<TertiumAppSession, SessionError>) -> *mut TertiumAppSession {
    // Keep the Rust object at a stable address until the host closes it.
    session.map_or(std::ptr::null_mut(), |session| {
        Box::into_raw(Box::new(session))
    })
}

/// Fetch the startup surface as a JSON-encoded `Result` with the original text.
///
/// # Safety
/// `session` must be a live, exclusively owned handle or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tertium_ios_surface(session: *mut TertiumAppSession) -> *mut c_char {
    // Do not parse the bundled screen here. The renderer receives the original text.
    let result = unsafe { session.as_ref() }
        .ok_or_else(|| "Missing app session".to_owned())
        .and_then(|session| session.surface_json().map_err(|err| err.to_string()));
    response(result)
}

/// Dispatch one UTF-8 JSON action and return a JSON-encoded `Result` of patches.
///
/// # Safety
/// `session` must be a live, exclusively owned handle or null. `action` must be
/// null or readable up to and including a terminating NUL for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tertium_ios_dispatch(
    session: *mut TertiumAppSession,
    action: *const c_char,
) -> *mut c_char {
    // Only this call borrows the input string and the session.
    response((|| {
        let session = unsafe { session.as_mut() }.ok_or("Missing app session")?;
        if action.is_null() {
            return Err("Missing action".to_owned());
        }
        let input = unsafe { CStr::from_ptr(action) }.to_bytes();
        let action = serde_json::from_slice(input).map_err(|err| err.to_string())?;
        session.dispatch(action).map_err(|err| err.to_string())
    })())
}

/// Dispatch an ordered event and return a JSON-encoded `Result` containing its batch.
///
/// # Safety
/// `session` must be a live, exclusively owned handle or null. `event` must be
/// null or readable up to and including a terminating NUL for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tertium_ios_event(
    session: *mut TertiumAppSession,
    event: *const c_char,
) -> *mut c_char {
    // Keep the event codec and dispatch semantics identical to the Web boundary.
    response((|| {
        let session = unsafe { session.as_mut() }.ok_or("Missing app session")?;
        if event.is_null() {
            return Err("Missing event".to_owned());
        }
        let input = unsafe { CStr::from_ptr(event) }.to_bytes();
        let event = serde_json::from_slice(input).map_err(|err| err.to_string())?;
        session.dispatch_event(event).map_err(|err| err.to_string())
    })())
}

/// Recover an active page without replaying requests above the host watermark.
///
/// # Safety
/// `session` must be a live, exclusively owned handle or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tertium_ios_recover(
    session: *mut TertiumAppSession,
    watermark: u32,
) -> *mut c_char {
    // The runtime decides whether the missing sequence can be recovered safely.
    let result = unsafe { session.as_mut() }
        .ok_or_else(|| "Missing app session".to_owned())
        .and_then(|session| session.recover(watermark).map_err(|err| err.to_string()));
    response(result)
}

/// Close and destroy the host's session. Null is a no-op.
///
/// # Safety
/// A non-null pointer must come from [`into_handle`] and must not be used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tertium_ios_close(session: *mut TertiumAppSession) {
    // Closing consumes the only handle; no Rust session memory remains borrowed.
    if !session.is_null() {
        let mut session = unsafe { Box::from_raw(session) };
        session.close();
    }
}

/// Release a response after the host copies it. Null is a no-op.
///
/// # Safety
/// The caller must give back a non-null response pointer at most once, unmodified.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tertium_ios_free(response: *mut c_char) {
    // Rust, not the C allocator, owns the response memory.
    if !response.is_null() {
        drop(unsafe { CString::from_raw(response) });
    }
}

fn response<T: Serialize>(result: Result<T, String>) -> *mut c_char {
    // JSON escapes embedded NULs, so each response can use a single C string.
    serde_json::to_vec(&result)
        .ok()
        .and_then(|bytes| CString::new(bytes).ok())
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use tertium_session::APP_SESSION_VERSION;

    #[test]
    fn rejects_version_mismatch_and_round_trips_actions() {
        // The host cannot create or dispatch to an incompatible session.
        assert!(into_handle(TertiumAppSession::open(0, "test", "{ }\n")).is_null());
        let mut session = TertiumAppSession::open(APP_SESSION_VERSION, "test", "{ }\n").unwrap();
        session
            .register("echo", "button", |text: String| {
                vec![("/status".into(), json!(text))]
            })
            .unwrap();
        let handle = into_handle(Ok(session));
        let read = |response: *mut c_char| {
            assert!(!response.is_null());
            let value: Value =
                serde_json::from_slice(unsafe { CStr::from_ptr(response) }.to_bytes()).unwrap();
            unsafe { tertium_ios_free(response) };
            value
        };
        assert_eq!(
            read(unsafe { tertium_ios_surface(handle) }),
            json!({"Ok":"{ }\n"})
        );
        let bad = read(unsafe { tertium_ios_dispatch(handle, c"{}".as_ptr()) });
        assert!(bad.get("Err").is_some());
        let action = c"{\"name\":\"echo\",\"surfaceId\":\"test\",\"sourceComponentId\":\"button\",\"context\":\"AB\"}";
        let patches = read(unsafe { tertium_ios_dispatch(handle, action.as_ptr()) });
        assert_eq!(
            patches,
            json!({"Ok":[{"surfaceId":"test","path":"/status","value":"AB"}]})
        );
        unsafe { tertium_ios_close(handle) };
    }
}

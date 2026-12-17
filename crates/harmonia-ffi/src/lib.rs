//! C ABI for the Harmonia iOS app.
//!
//! Every exported function matches `include/harmonia_core.h` exactly. All
//! entry points catch panics so unwinding never crosses the FFI boundary, and
//! every pointer argument is checked for null before use. Handles are plain
//! boxed Rust values; callers must free them with the matching `_free`
//! function.

// C ABI entry points take raw pointers by definition. Each function validates
// pointers and buffer expectations, catches panics, and never unwinds across
// the boundary; C/Swift callers must pass valid buffers as documented in
// include/harmonia_core.h.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use harmonia_audio::{Analyzer, AnalyzerConfig};
use harmonia_core::{estimate_position_ms, PlaybackQueue};
use harmonia_protocol::{
    PairingPayload, PositionAnchor, RepeatMode, PROTOCOL_VERSION, PRODUCT_VERSION,
};
use serde_json::json;
use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

// ---------------------------------------------------------------------------
// Strings and pairing
// ---------------------------------------------------------------------------

fn make_c_string(text: &str) -> *mut c_char {
    // A C string cannot contain interior NUL bytes; replace them so that the
    // function never returns null for otherwise valid text.
    let cleaned: String = text
        .chars()
        .map(|ch| if ch == '\0' { ' ' } else { ch })
        .collect();
    match CString::new(cleaned) {
        Ok(value) => value.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

fn json_c_string(value: serde_json::Value) -> *mut c_char {
    match serde_json::to_string(&value) {
        Ok(text) => make_c_string(&text),
        Err(_) => make_c_string(r#"{"ok":false,"error":"could not encode response"}"#),
    }
}

fn pairing_error(message: &str) -> serde_json::Value {
    json!({ "ok": false, "error": message })
}

/// # Safety
/// `ptr` must be null or a valid NUL-terminated UTF-8 C string.
unsafe fn read_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        None
    } else {
        CStr::from_ptr(ptr).to_str().ok()
    }
}

#[no_mangle]
pub extern "C" fn harmonia_protocol_version() -> u32 {
    PROTOCOL_VERSION
}

#[no_mangle]
pub extern "C" fn harmonia_core_version() -> *mut c_char {
    catch_unwind(|| make_c_string(PRODUCT_VERSION)).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn harmonia_pairing_parse(uri: *const c_char) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Some(input) = (unsafe { read_str(uri) }) else {
            return json_c_string(pairing_error(if uri.is_null() {
                "missing pairing link"
            } else {
                "pairing link is not valid UTF-8"
            }));
        };
        match PairingPayload::parse_uri(input) {
            Ok(payload) => match payload.ws_url() {
                Ok(ws_url) => json_c_string(json!({
                    "ok": true,
                    "url": payload.url,
                    "token": payload.token,
                    "ws_url": ws_url,
                })),
                Err(error) => json_c_string(pairing_error(&error.to_string())),
            },
            Err(error) => json_c_string(pairing_error(&error.to_string())),
        }
    }));
    result.unwrap_or_else(|_| json_c_string(pairing_error("internal error while parsing pairing link")))
}

/// # Safety
/// `value` must be null or a pointer previously returned by this library that
/// has not yet been freed.
#[no_mangle]
pub extern "C" fn harmonia_string_free(value: *mut c_char) {
    if value.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(value));
    }));
}

#[no_mangle]
pub extern "C" fn harmonia_estimate_position_ms(
    position_ms: i64,
    timestamp_ms: i64,
    speed: f64,
    now_ms: i64,
    duration_ms: i64,
) -> i64 {
    catch_unwind(|| {
        let anchor = PositionAnchor {
            position_ms: position_ms.max(0) as u64,
            timestamp_ms,
            speed,
        };
        let duration = if duration_ms > 0 {
            Some(duration_ms as u64)
        } else {
            None
        };
        let estimated = estimate_position_ms(&anchor, now_ms, duration);
        estimated.min(i64::MAX as u64) as i64
    })
    .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// FFT analyzer
// ---------------------------------------------------------------------------

struct FfiAnalyzer {
    analyzer: Analyzer,
    bands: usize,
    waveform_points: usize,
}

#[no_mangle]
pub extern "C" fn harmonia_analyzer_new(bands: u32, waveform_points: u32) -> *mut c_void {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let config = match AnalyzerConfig::new(bands as usize, waveform_points as usize) {
            Ok(config) => config,
            Err(_) => return ptr::null_mut(),
        };
        match Analyzer::new(config) {
            Ok(analyzer) => Box::into_raw(Box::new(FfiAnalyzer {
                analyzer,
                bands: config.bands,
                waveform_points: config.waveform_points,
            })) as *mut c_void,
            Err(_) => ptr::null_mut(),
        }
    }));
    result.unwrap_or(ptr::null_mut())
}

/// # Safety
/// `handle` must be null or a pointer returned by [`harmonia_analyzer_new`].
#[no_mangle]
pub extern "C" fn harmonia_analyzer_free(handle: *mut c_void) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(Box::from_raw(handle as *mut FfiAnalyzer));
    }));
}

/// # Safety
/// * `handle` must be a live pointer from [`harmonia_analyzer_new`].
/// * `samples` must point to `sample_count` readable `f32` values (may be null
///   when `sample_count` is 0).
/// * `bands_out`, `waveform_out` and `levels_out` must point to writable
///   buffers sized for the analyzer's configuration (64, 128 and 4 floats by
///   default).
#[no_mangle]
pub extern "C" fn harmonia_analyzer_process(
    handle: *mut c_void,
    samples: *const f32,
    sample_count: u32,
    sample_rate: u32,
    bands_out: *mut f32,
    waveform_out: *mut f32,
    levels_out: *mut f32,
) -> u32 {
    if handle.is_null()
        || bands_out.is_null()
        || waveform_out.is_null()
        || levels_out.is_null()
        || (samples.is_null() && sample_count > 0)
    {
        return 0;
    }
    if (sample_count as usize) > (isize::MAX as usize) / std::mem::size_of::<f32>() {
        return 0;
    }

    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        let state = &mut *(handle as *mut FfiAnalyzer);
        let input: &[f32] = if sample_count == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(samples, sample_count as usize)
        };
        let frame = state.analyzer.process(input, sample_rate);
        ptr::copy_nonoverlapping(frame.bands.as_ptr(), bands_out, state.bands);
        ptr::copy_nonoverlapping(
            frame.waveform.as_ptr(),
            waveform_out,
            state.waveform_points,
        );
        let levels = [
            frame.rms,
            frame.peak,
            frame.energy,
            if frame.beat { 1.0 } else { 0.0 },
        ];
        ptr::copy_nonoverlapping(levels.as_ptr(), levels_out, levels.len());
        1u32
    }));
    result.unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Local playback queue
// ---------------------------------------------------------------------------

struct FfiQueue {
    queue: PlaybackQueue,
}

fn queue_index_to_c(index: Option<usize>) -> i32 {
    match index {
        Some(index) => i32::try_from(index).unwrap_or(-1),
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn harmonia_queue_new() -> *mut c_void {
    catch_unwind(|| Box::into_raw(Box::new(FfiQueue { queue: PlaybackQueue::new() })) as *mut c_void)
        .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `handle` must be null or a pointer returned by [`harmonia_queue_new`].
#[no_mangle]
pub extern "C" fn harmonia_queue_free(handle: *mut c_void) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(Box::from_raw(handle as *mut FfiQueue));
    }));
}

/// # Safety
/// * `handle` must be a live pointer from [`harmonia_queue_new`].
/// * `items_json` must be null or a NUL-terminated UTF-8 JSON string.
/// * `repeat` must be null or a NUL-terminated UTF-8 string.
#[no_mangle]
pub extern "C" fn harmonia_queue_replace(
    handle: *mut c_void,
    items_json: *const c_char,
    start_at: i32,
    shuffle: i32,
    repeat: *const c_char,
    seed: u64,
) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &mut *(handle as *mut FfiQueue) };
        let repeat_mode = unsafe { read_str(repeat) }
            .and_then(|text| text.parse::<RepeatMode>().ok())
            .unwrap_or(RepeatMode::Off);

        let parsed_items = unsafe { read_str(items_json) }
            .and_then(|text| serde_json::from_str::<Vec<String>>(text).ok());

        match parsed_items {
            Some(items) => {
                let start = if start_at >= 0 {
                    let index = start_at as usize;
                    if index < items.len() {
                        Some(index)
                    } else {
                        None
                    }
                } else {
                    None
                };
                state.queue.replace(items, start, shuffle != 0, seed);
                state.queue.set_repeat(repeat_mode);
            }
            None => {
                // Invalid JSON or non-string array: clear the queue.
                state.queue.replace(Vec::new(), None, false, 0);
                state.queue.set_repeat(RepeatMode::Off);
            }
        }
    }));
}

/// # Safety
/// `handle` must be a live pointer from [`harmonia_queue_new`].
#[no_mangle]
pub extern "C" fn harmonia_queue_next(handle: *mut c_void, manual: i32) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &mut *(handle as *mut FfiQueue) };
        queue_index_to_c(state.queue.next(manual != 0))
    }))
    .unwrap_or(-1)
}

/// # Safety
/// `handle` must be a live pointer from [`harmonia_queue_new`].
#[no_mangle]
pub extern "C" fn harmonia_queue_previous(handle: *mut c_void) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &mut *(handle as *mut FfiQueue) };
        queue_index_to_c(state.queue.previous())
    }))
    .unwrap_or(-1)
}

/// # Safety
/// `handle` must be a live pointer from [`harmonia_queue_new`].
#[no_mangle]
pub extern "C" fn harmonia_queue_current(handle: *mut c_void) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &*(handle as *const FfiQueue) };
        queue_index_to_c(state.queue.current_index())
    }))
    .unwrap_or(-1)
}

/// # Safety
/// `handle` must be a live pointer from [`harmonia_queue_new`].
#[no_mangle]
pub extern "C" fn harmonia_queue_set_shuffle(handle: *mut c_void, enabled: i32, seed: u64) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &mut *(handle as *mut FfiQueue) };
        state.queue.set_shuffle(enabled != 0, seed);
        queue_index_to_c(state.queue.current_index())
    }))
    .unwrap_or(-1)
}

/// # Safety
/// * `handle` must be a live pointer from [`harmonia_queue_new`].
/// * `repeat` must be null or a NUL-terminated UTF-8 string.
#[no_mangle]
pub extern "C" fn harmonia_queue_set_repeat(handle: *mut c_void, repeat: *const c_char) -> i32 {
    if handle.is_null() || repeat.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let Some(text) = (unsafe { read_str(repeat) }) else {
            return -1;
        };
        let Ok(mode) = text.parse::<RepeatMode>() else {
            return -1;
        };
        let state = unsafe { &mut *(handle as *mut FfiQueue) };
        state.queue.set_repeat(mode);
        0
    }))
    .unwrap_or(-1)
}

/// # Safety
/// `handle` must be a live pointer from [`harmonia_queue_new`].
#[no_mangle]
pub extern "C" fn harmonia_queue_jump(handle: *mut c_void, item_index: i32) -> i32 {
    if handle.is_null() || item_index < 0 {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &mut *(handle as *mut FfiQueue) };
        queue_index_to_c(state.queue.jump_to_item(item_index as usize))
    }))
    .unwrap_or(-1)
}

/// Number of items queued after the current item (in play order).
#[no_mangle]
pub extern "C" fn harmonia_queue_upcoming_count(handle: *mut c_void) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &*(handle as *const FfiQueue) };
        state.queue.upcoming().len() as i32
    }))
    .unwrap_or(0)
}

/// Item index of the `position`-th upcoming entry, or -1 when out of range.
#[no_mangle]
pub extern "C" fn harmonia_queue_upcoming_at(handle: *mut c_void, position: i32) -> i32 {
    if handle.is_null() || position < 0 {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &*(handle as *const FfiQueue) };
        state
            .queue
            .upcoming()
            .get(position as usize)
            .map(|index| *index as i32)
            .unwrap_or(-1)
    }))
    .unwrap_or(-1)
}

/// Number of items already played in this pass (most recent first).
#[no_mangle]
pub extern "C" fn harmonia_queue_played_count(handle: *mut c_void) -> i32 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &*(handle as *const FfiQueue) };
        state.queue.played().len() as i32
    }))
    .unwrap_or(0)
}

/// Item index of the `position`-th played entry, or -1 when out of range.
#[no_mangle]
pub extern "C" fn harmonia_queue_played_at(handle: *mut c_void, position: i32) -> i32 {
    if handle.is_null() || position < 0 {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &*(handle as *const FfiQueue) };
        state
            .queue
            .played()
            .get(position as usize)
            .map(|index| *index as i32)
            .unwrap_or(-1)
    }))
    .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c_string(text: &str) -> CString {
        CString::new(text).unwrap()
    }

    unsafe fn take_string(ptr: *mut c_char) -> String {
        assert!(!ptr.is_null(), "FFI returned a null string");
        let text = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        harmonia_string_free(ptr);
        text
    }

    #[test]
    fn versions_and_string_free() {
        assert_eq!(harmonia_protocol_version(), PROTOCOL_VERSION);
        let version = unsafe { take_string(harmonia_core_version()) };
        assert_eq!(version, PRODUCT_VERSION);
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
        harmonia_string_free(ptr::null_mut());
    }

    #[test]
    fn pairing_parse_success_and_errors() {
        let token = "A".repeat(43);
        let payload = PairingPayload::new("https://music.example.com", &token).unwrap();
        let uri = c_string(&payload.to_uri());
        let json: serde_json::Value =
            serde_json::from_str(&unsafe { take_string(harmonia_pairing_parse(uri.as_ptr())) }).unwrap();
        assert_eq!(json["ok"], true);
        assert_eq!(json["url"], "https://music.example.com");
        assert_eq!(json["token"], token);
        assert_eq!(json["ws_url"], "wss://music.example.com/v1/ws");

        let local = c_string(
            &PairingPayload::new("http://127.0.0.1:8787", &token)
                .unwrap()
                .to_uri(),
        );
        let local_json: serde_json::Value =
            serde_json::from_str(&unsafe { take_string(harmonia_pairing_parse(local.as_ptr())) })
                .unwrap();
        assert_eq!(local_json["ws_url"], "ws://127.0.0.1:8787/v1/ws");

        let wrong = c_string("https://example.com/pair?token=abc");
        let wrong_json: serde_json::Value =
            serde_json::from_str(&unsafe { take_string(harmonia_pairing_parse(wrong.as_ptr())) })
                .unwrap();
        assert_eq!(wrong_json["ok"], false);
        assert!(wrong_json["error"].as_str().unwrap().contains("harmonia://pair"));

        let uri_json: serde_json::Value =
            serde_json::from_str(&unsafe { take_string(harmonia_pairing_parse(ptr::null())) }).unwrap();
        assert_eq!(uri_json["ok"], false);
        assert_eq!(uri_json["error"], "missing pairing link");

        // Invalid UTF-8 is rejected without panicking.
        let bad_bytes = [0xFFu8, 0xFE, 0x00];
        let bad: serde_json::Value = serde_json::from_str(&unsafe {
            take_string(harmonia_pairing_parse(bad_bytes.as_ptr() as *const c_char))
        })
        .unwrap();
        assert_eq!(bad["ok"], false);
    }

    #[test]
    fn position_estimation_matches_core() {
        assert_eq!(
            harmonia_estimate_position_ms(1_000, 5_000, 1.5, 7_000, 60_000),
            4_000
        );
        // Unknown duration (-1) does not clamp.
        assert_eq!(
            harmonia_estimate_position_ms(1_000, 5_000, 1.0, 90_000, -1),
            86_000
        );
        assert_eq!(
            harmonia_estimate_position_ms(1_000, 5_000, 1.0, 90_000, 0),
            86_000
        );
        // Clamps to known duration.
        assert_eq!(
            harmonia_estimate_position_ms(1_000, 5_000, 1.0, 900_000, 60_000),
            60_000
        );
        // Paused.
        assert_eq!(
            harmonia_estimate_position_ms(4_200, 5_000, 0.0, 99_000, 60_000),
            4_200
        );
        // Negative inputs and non-finite speed are contained.
        assert_eq!(
            harmonia_estimate_position_ms(-50, 5_000, 1.0, 6_000, 60_000),
            1_000
        );
        assert_eq!(
            harmonia_estimate_position_ms(500, 5_000, f64::NAN, 6_000, 60_000),
            500
        );
    }

    #[test]
    fn analyzer_ffi_validates_arguments_and_fills_buffers() {
        assert!(harmonia_analyzer_new(0, 128).is_null());
        assert!(harmonia_analyzer_new(64, 1025).is_null());
        assert!(harmonia_analyzer_new(300, 128).is_null());
        let handle = harmonia_analyzer_new(32, 64);
        assert!(!handle.is_null());

        let samples: Vec<f32> = (0..2048 * 4)
            .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.7)
            .collect();
        let mut bands = vec![-9.0f32; 32];
        let mut waveform = vec![-9.0f32; 64];
        let mut levels = vec![-9.0f32; 4];

        for chunk in samples.chunks(2048) {
            let ok = harmonia_analyzer_process(
                handle,
                chunk.as_ptr(),
                chunk.len() as u32,
                48_000,
                bands.as_mut_ptr(),
                waveform.as_mut_ptr(),
                levels.as_mut_ptr(),
            );
            assert_eq!(ok, 1);
        }
        assert!(bands.iter().all(|v| (0.0..=1.0).contains(v)), "{bands:?}");
        assert!(waveform.iter().all(|v| (-1.0..=1.0).contains(v)));
        assert!(levels.iter().all(|v| (0.0..=1.0).contains(v)), "{levels:?}");
        assert!((0.0..=1.0).contains(&levels[3]));
        assert!(bands.iter().any(|v| *v > 0.1));

        // Null / invalid arguments return 0 and do not touch the handle.
        let safe_bands = bands.clone();
        assert_eq!(
            harmonia_analyzer_process(ptr::null_mut(), samples.as_ptr(), 10, 48_000, bands.as_mut_ptr(), waveform.as_mut_ptr(), levels.as_mut_ptr()),
            0
        );
        assert_eq!(
            harmonia_analyzer_process(handle, ptr::null(), 10, 48_000, bands.as_mut_ptr(), waveform.as_mut_ptr(), levels.as_mut_ptr()),
            0
        );
        assert_eq!(
            harmonia_analyzer_process(handle, samples.as_ptr(), samples.len() as u32, 48_000, ptr::null_mut(), waveform.as_mut_ptr(), levels.as_mut_ptr()),
            0
        );
        assert_eq!(
            harmonia_analyzer_process(handle, samples.as_ptr(), samples.len() as u32, 48_000, bands.as_mut_ptr(), ptr::null_mut(), levels.as_mut_ptr()),
            0
        );
        assert_eq!(
            harmonia_analyzer_process(handle, samples.as_ptr(), samples.len() as u32, 48_000, bands.as_mut_ptr(), waveform.as_mut_ptr(), ptr::null_mut()),
            0
        );
        assert_eq!(bands, safe_bands);

        // Empty input with a null samples pointer is valid.
        assert_eq!(
            harmonia_analyzer_process(handle, ptr::null(), 0, 48_000, bands.as_mut_ptr(), waveform.as_mut_ptr(), levels.as_mut_ptr()),
            1
        );
        // An unsupported sample rate still fills the buffers with zeros.
        assert_eq!(
            harmonia_analyzer_process(handle, samples.as_ptr(), 128, 0, bands.as_mut_ptr(), waveform.as_mut_ptr(), levels.as_mut_ptr()),
            1
        );
        assert_eq!(levels[0], 0.0);

        harmonia_analyzer_free(handle);
        harmonia_analyzer_free(ptr::null_mut());
    }

    #[test]
    fn queue_ffi_follows_header_semantics() {
        assert_eq!(harmonia_queue_next(ptr::null_mut(), 0), -1);
        assert_eq!(harmonia_queue_previous(ptr::null_mut()), -1);
        assert_eq!(harmonia_queue_current(ptr::null_mut()), -1);
        assert_eq!(harmonia_queue_set_shuffle(ptr::null_mut(), 1, 1), -1);
        assert_eq!(harmonia_queue_set_repeat(ptr::null_mut(), ptr::null()), -1);
        assert_eq!(harmonia_queue_jump(ptr::null_mut(), 0), -1);
        harmonia_queue_free(ptr::null_mut());

        let handle = harmonia_queue_new();
        assert!(!handle.is_null());
        assert_eq!(harmonia_queue_current(handle), -1);

        let items = c_string(r#"["a","b","c","d"]"#);
        let repeat_off = c_string("off");
        harmonia_queue_replace(handle, items.as_ptr(), -1, 0, repeat_off.as_ptr(), 0);
        assert_eq!(harmonia_queue_current(handle), -1);
        assert_eq!(harmonia_queue_next(handle, 0), 0);
        assert_eq!(harmonia_queue_current(handle), 0);
        assert_eq!(harmonia_queue_next(handle, 0), 1);

        let repeat_track = c_string("track");
        assert_eq!(harmonia_queue_set_repeat(handle, repeat_track.as_ptr()), 0);
        assert_eq!(harmonia_queue_next(handle, 0), 1, "auto-next repeats track");
        assert_eq!(harmonia_queue_next(handle, 1), 2, "manual next advances");

        let repeat_context = c_string("context");
        assert_eq!(harmonia_queue_set_repeat(handle, repeat_context.as_ptr()), 0);
        assert_eq!(harmonia_queue_next(handle, 1), 3);
        assert_eq!(harmonia_queue_next(handle, 1), 0, "context wraps");
        assert_eq!(harmonia_queue_previous(handle), -1, "previous does not wrap");

        let repeat_bad = c_string("sometimes");
        assert_eq!(harmonia_queue_set_repeat(handle, repeat_bad.as_ptr()), -1);
        assert_eq!(harmonia_queue_set_repeat(handle, ptr::null()), -1);

        // Jump is by item index, not play-order position.
        harmonia_queue_replace(handle, items.as_ptr(), -1, 0, repeat_off.as_ptr(), 0);
        assert_eq!(harmonia_queue_jump(handle, 2), 2);
        assert_eq!(harmonia_queue_current(handle), 2);
        assert_eq!(harmonia_queue_jump(handle, -1), -1);
        assert_eq!(harmonia_queue_jump(handle, 99), -1);
        assert_eq!(harmonia_queue_next(handle, 0), 3);
        assert_eq!(harmonia_queue_next(handle, 0), -1);
        assert_eq!(harmonia_queue_previous(handle), 2);

        // start_at selects immediately; shuffle keeps the current item.
        harmonia_queue_replace(handle, items.as_ptr(), 1, 1, repeat_off.as_ptr(), 42);
        assert_eq!(harmonia_queue_current(handle), 1);
        assert_eq!(harmonia_queue_set_shuffle(handle, 0, 7), 1);
        assert_eq!(harmonia_queue_next(handle, 0), 2);
        assert_eq!(harmonia_queue_set_shuffle(handle, 1, 7), 2);

        // Invalid JSON or non-string items clear the queue.
        let broken = c_string("[1, 2, 3]");
        harmonia_queue_replace(handle, broken.as_ptr(), 0, 0, repeat_track.as_ptr(), 1);
        assert_eq!(harmonia_queue_current(handle), -1);
        assert_eq!(harmonia_queue_next(handle, 0), -1);

        let not_json = c_string("not json");
        harmonia_queue_replace(handle, not_json.as_ptr(), -1, 0, repeat_off.as_ptr(), 0);
        assert_eq!(harmonia_queue_next(handle, 0), -1);

        harmonia_queue_replace(handle, ptr::null(), 0, 0, repeat_off.as_ptr(), 0);
        assert_eq!(harmonia_queue_current(handle), -1);

        // Out-of-range start_at stays idle but keeps the queue.
        harmonia_queue_replace(handle, items.as_ptr(), 99, 0, repeat_off.as_ptr(), 0);
        assert_eq!(harmonia_queue_current(handle), -1);
        assert_eq!(harmonia_queue_next(handle, 0), 0);

        harmonia_queue_free(handle);
    }

    #[test]
    fn queue_shuffle_visits_every_item_once() {
        let handle = harmonia_queue_new();
        let items = c_string(r#"["0","1","2","3","4","5","6","7","8","9"]"#);
        let repeat_off = c_string("off");
        harmonia_queue_replace(handle, items.as_ptr(), 4, 1, repeat_off.as_ptr(), 12345);
        assert_eq!(harmonia_queue_current(handle), 4);
        let mut seen = vec![4i32];
        loop {
            let idx = harmonia_queue_next(handle, 0);
            if idx < 0 {
                break;
            }
            seen.push(idx);
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..10).collect::<Vec<i32>>());
        harmonia_queue_free(handle);
    }

    #[test]
    fn queue_upcoming_and_played_views() {
        let handle = harmonia_queue_new();
        assert_eq!(harmonia_queue_upcoming_count(ptr::null_mut()), 0);
        assert_eq!(harmonia_queue_upcoming_at(ptr::null_mut(), 0), -1);
        assert_eq!(harmonia_queue_played_count(ptr::null_mut()), 0);
        assert_eq!(harmonia_queue_played_at(ptr::null_mut(), 0), -1);

        let items = c_string(r#"["a","b","c","d"]"#);
        let repeat_off = c_string("off");
        harmonia_queue_replace(handle, items.as_ptr(), 1, 0, repeat_off.as_ptr(), 0);
        assert_eq!(harmonia_queue_current(handle), 1);
        assert_eq!(harmonia_queue_upcoming_count(handle), 2);
        assert_eq!(harmonia_queue_upcoming_at(handle, 0), 2);
        assert_eq!(harmonia_queue_upcoming_at(handle, 1), 3);
        assert_eq!(harmonia_queue_upcoming_at(handle, 2), -1);
        assert_eq!(harmonia_queue_played_count(handle), 1);
        assert_eq!(harmonia_queue_played_at(handle, 0), 0);

        assert_eq!(harmonia_queue_next(handle, 0), 2);
        assert_eq!(harmonia_queue_played_count(handle), 2);
        assert_eq!(harmonia_queue_played_at(handle, 0), 1);
        assert_eq!(harmonia_queue_played_at(handle, 1), 0);
        assert_eq!(harmonia_queue_upcoming_count(handle), 1);
        assert_eq!(harmonia_queue_upcoming_at(handle, 0), 3);

        harmonia_queue_free(handle);
    }
}

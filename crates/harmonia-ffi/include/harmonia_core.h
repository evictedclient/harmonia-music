/*
 * Harmonia core C ABI — linked by the iOS app as libharmonia_ffi.a.
 *
 * All strings returned by this library are UTF-8, NUL-terminated and owned by
 * the caller; release them with harmonia_string_free(). Input strings are
 * UTF-8 and only read for the duration of the call.
 *
 * Handles are not thread-safe. Use each handle from one thread at a time.
 */
#ifndef HARMONIA_CORE_H
#define HARMONIA_CORE_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Protocol version implemented by the linked Rust library (currently 1). */
uint32_t harmonia_protocol_version(void);

/* Product version string, e.g. "0.1.0". Free with harmonia_string_free(). */
char *harmonia_core_version(void);

/*
 * Parse and validate a scanned pairing link.
 *
 * Returns a JSON object:
 *   {"ok":true,"url":"https://…","token":"…","ws_url":"wss://…/v1/ws"}
 * or
 *   {"ok":false,"error":"plain English reason"}
 *
 * NULL input yields {"ok":false,"error":"missing pairing link"}.
 */
char *harmonia_pairing_parse(const char *uri);

/* Free any string returned by this library. NULL is a no-op. */
void harmonia_string_free(char *value);

/*
 * Estimate playback position from an anchor using the shared core logic.
 * duration_ms <= 0 means the duration is unknown. Returns milliseconds.
 */
int64_t harmonia_estimate_position_ms(int64_t position_ms,
                                      int64_t timestamp_ms,
                                      double speed,
                                      int64_t now_ms,
                                      int64_t duration_ms);

/* ---------------------------------------------------------------------- */
/* FFT analyser (harmonia-audio)                                          */
/* ---------------------------------------------------------------------- */

/*
 * Create an analyser. bands must be 8..=256, waveform_points 16..=1024.
 * Returns NULL when arguments are invalid or allocation fails.
 * Free with harmonia_analyzer_free().
 */
void *harmonia_analyzer_new(uint32_t bands, uint32_t waveform_points);
void harmonia_analyzer_free(void *handle);

/*
 * Process mono PCM samples in [-1, 1] at sample_rate Hz.
 *
 * bands_out:          `bands` floats in 0..1 (log-spaced, smoothed)
 * waveform_out:       `waveform_points` floats in -1..1 (most recent window)
 * levels_out:         4 floats: [rms, peak, energy, beat (0.0 or 1.0)]
 *
 * Returns 1 when the buffers were filled, 0 on invalid arguments / NULL.
 * Call once per audio buffer (e.g. 1024..4096 samples); it is safe to call
 * at any rate, including from an AVAudioEngine tap callback.
 */
uint32_t harmonia_analyzer_process(void *handle,
                                   const float *samples,
                                   uint32_t sample_count,
                                   uint32_t sample_rate,
                                   float *bands_out,
                                   float *waveform_out,
                                   float *levels_out);

/* ---------------------------------------------------------------------- */
/* Local playback queue (harmonia-core)                                   */
/* ---------------------------------------------------------------------- */

/* Create an empty queue. Free with harmonia_queue_free(). */
void *harmonia_queue_new(void);
void harmonia_queue_free(void *handle);

/*
 * Replace the queue.
 *   items_json: JSON array of strings, e.g. ["file-a","file-b"]
 *   start_at:   item index to select immediately, or -1 to stay idle
 *   shuffle:    0 or 1
 *   repeat:     "off", "context" or "track"
 *   seed:       seed for deterministic shuffle (0 is allowed)
 * Invalid input clears the queue. Call once when loading a list and again
 * with the current index when toggling shuffle/repeat as needed.
 */
void harmonia_queue_replace(void *handle,
                            const char *items_json,
                            int32_t start_at,
                            int32_t shuffle,
                            const char *repeat,
                            uint64_t seed);

/*
 * Advance to the next item and return its item index, or -1 at the end of a
 * non-repeating queue. manual != 0 means the user pressed Next (repeat-track
 * does not repeat automatically). Repeat-context wraps to the first item.
 */
int32_t harmonia_queue_next(void *handle, int32_t manual);

/* Move to the previous item and return its index, or -1 if at the start. */
int32_t harmonia_queue_previous(void *handle);

/* Current item index, or -1 before playback starts. */
int32_t harmonia_queue_current(void *handle);

/*
 * Enable/disable shuffle while keeping the current item. Returns the current
 * item index after the change, or -1 when idle.
 */
int32_t harmonia_queue_set_shuffle(void *handle, int32_t enabled, uint64_t seed);

/* Set repeat ("off" | "context" | "track"). Returns 0 on success, -1 if invalid. */
int32_t harmonia_queue_set_repeat(void *handle, const char *repeat);

/* Jump to an item index. Returns the item index, or -1 if out of range. */
int32_t harmonia_queue_jump(void *handle, int32_t item_index);

/*
 * Queue views for UIs. Item indices refer to the items array passed to
 * harmonia_queue_replace(). Upcoming entries are in play order after the
 * current item; played entries are most recent first. "at" returns -1 when
 * the position is out of range; count functions return 0 for NULL handles.
 */
int32_t harmonia_queue_upcoming_count(void *handle);
int32_t harmonia_queue_upcoming_at(void *handle, int32_t position);
int32_t harmonia_queue_played_count(void *handle);
int32_t harmonia_queue_played_at(void *handle, int32_t position);

#ifdef __cplusplus
}
#endif

#endif /* HARMONIA_CORE_H */

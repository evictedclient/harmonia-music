//! Playback-position interpolation shared by every client.
//!
//! Playback updates carry an anchor (`position_ms` at `timestamp_ms` with a
//! speed multiplier). Clients must extrapolate locally between anchors so
//! progress bars stay smooth without polling the backend.

use harmonia_protocol::PositionAnchor;

/// Estimate the current track position in milliseconds.
///
/// * `now_ms` and `anchor.timestamp_ms` must use the same clock (the backend
///   sends `server_time`, so clients should offset their local clock).
/// * Negative elapsed time (clock skew) does not move the position backwards.
/// * When `duration_ms` is known the result is clamped to it.
pub fn estimate_position_ms(
    anchor: &PositionAnchor,
    now_ms: i64,
    duration_ms: Option<u64>,
) -> u64 {
    let elapsed = now_ms.saturating_sub(anchor.timestamp_ms).max(0) as f64;
    let speed = if anchor.speed.is_finite() {
        anchor.speed.clamp(0.0, 4.0)
    } else {
        0.0
    };
    let raw = anchor.position_ms as f64 + elapsed * speed;
    if !raw.is_finite() || raw <= 0.0 {
        return 0;
    }
    let mut value = raw.round().min(u64::MAX as f64) as u64;
    if let Some(duration) = duration_ms {
        value = value.min(duration);
    }
    value
}

/// Progress in the range `0.0..=1.0` for a track of `duration_ms`.
pub fn position_progress(
    anchor: &PositionAnchor,
    now_ms: i64,
    duration_ms: u64,
) -> f64 {
    if duration_ms == 0 {
        return 0.0;
    }
    (estimate_position_ms(anchor, now_ms, Some(duration_ms)) as f64 / duration_ms as f64)
        .clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(position_ms: u64, timestamp_ms: i64, speed: f64) -> PositionAnchor {
        PositionAnchor {
            position_ms,
            timestamp_ms,
            speed,
        }
    }

    #[test]
    fn advances_with_speed() {
        let a = anchor(45_000, 1_000, 1.0);
        assert_eq!(estimate_position_ms(&a, 3_500, Some(210_000)), 47_500);
    }

    #[test]
    fn paused_position_stays_put() {
        let a = anchor(12_345, 1_000, 0.0);
        assert_eq!(estimate_position_ms(&a, 99_000, Some(210_000)), 12_345);
    }

    #[test]
    fn clock_skew_never_rewinds() {
        let a = anchor(10_000, 5_000, 1.0);
        assert_eq!(estimate_position_ms(&a, 4_000, None), 10_000);
    }

    #[test]
    fn clamps_to_duration() {
        let a = anchor(200_000, 0, 1.0);
        assert_eq!(estimate_position_ms(&a, 60_000, Some(210_000)), 210_000);
        assert_eq!(position_progress(&a, 5_000, 210_000), 205_000.0 / 210_000.0);
    }

    #[test]
    fn handles_bad_speed_and_zero_duration() {
        let bad = anchor(100, 0, f64::NAN);
        assert_eq!(estimate_position_ms(&bad, 1_000, None), 100);
        let a = anchor(100, 0, 1.0);
        assert_eq!(position_progress(&a, 1_000, 0), 0.0);
    }
}

//! Local playback queue with shuffle and repeat.
//!
//! Used by the iOS local-file player (through the FFI crate) and by tests and
//! tools that need deterministic queue behaviour. Items are opaque strings:
//! Spotify URIs or local file identifiers. Duplicate items are allowed.

use harmonia_protocol::RepeatMode;

/// Deterministic, allocation-light queue state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackQueue {
    items: Vec<String>,
    /// Play order as indices into `items`.
    order: Vec<usize>,
    /// Index into `order`, or `None` before playback starts.
    cursor: Option<usize>,
    shuffle: bool,
    repeat: RepeatMode,
    rng: u64,
}

impl Default for PlaybackQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackQueue {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            order: Vec::new(),
            cursor: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }

    pub fn order(&self) -> &[usize] {
        &self.order
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat = self.repeat.next();
        self.repeat
    }

    /// Item index of the current track, if playback has started.
    pub fn current_index(&self) -> Option<usize> {
        self.cursor.and_then(|pos| self.order.get(pos).copied())
    }

    pub fn current(&self) -> Option<&str> {
        self.current_index().and_then(|idx| self.items.get(idx)).map(String::as_str)
    }

    /// Replace the queue contents.
    ///
    /// * `start_at = Some(i)` selects item `i` immediately (and puts it first
    ///   in a shuffled order).
    /// * `start_at = None` leaves `current()` empty; the first `next()` starts
    ///   playback from the first item in the play order.
    pub fn replace(
        &mut self,
        items: Vec<String>,
        start_at: Option<usize>,
        shuffle: bool,
        seed: u64,
    ) {
        self.items = items;
        self.shuffle = shuffle;
        self.rng = normalize_seed(seed);
        self.rebuild_order(start_at);
    }

    /// Append one item to the current play order. It plays after everything
    /// already queued.
    pub fn append(&mut self, item: String) {
        let idx = self.items.len();
        self.items.push(item);
        self.order.push(idx);
    }

    /// Insert an item directly after the current track. If nothing is playing,
    /// it becomes the next item to play. Returns the new item's index.
    pub fn insert_next(&mut self, item: String) -> usize {
        let idx = self.items.len();
        self.items.push(item);
        let insert_pos = match self.cursor {
            Some(pos) => pos + 1,
            None => 0,
        };
        self.order.insert(insert_pos, idx);
        idx
    }

    /// Enable or disable shuffle while keeping the current track playing.
    pub fn set_shuffle(&mut self, enabled: bool, seed: u64) {
        if self.shuffle == enabled {
            return;
        }
        let current_item = self.current_index();
        self.shuffle = enabled;
        self.rng = normalize_seed(seed);
        if enabled {
            self.rebuild_order_preserving_current(current_item);
        } else {
            self.order = (0..self.items.len()).collect();
            self.cursor = current_item.filter(|idx| *idx < self.items.len());
        }
    }

    /// Select an item by its position in `items`. Returns its item index.
    pub fn jump_to_item(&mut self, item_index: usize) -> Option<usize> {
        let pos = self.order.iter().position(|idx| *idx == item_index)?;
        self.cursor = Some(pos);
        Some(item_index)
    }

    /// Advance to the next track. Returns its item index, or `None` at the end
    /// of a non-repeating queue.
    ///
    /// `manual = true` is a user pressing Next: repeat-track does not keep the
    /// same song. Repeat-context wraps to the start of the play order.
    pub fn next(&mut self, manual: bool) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        let current_item = self.current_index();
        if !manual && self.repeat == RepeatMode::Track {
            if let Some(item) = current_item {
                return Some(item);
            }
        }
        let next_pos = match self.cursor {
            None => 0,
            Some(pos) if pos + 1 < self.order.len() => pos + 1,
            Some(_) if self.repeat == RepeatMode::Context => 0,
            Some(_) => return None,
        };
        self.cursor = Some(next_pos);
        self.current_index()
    }

    /// Move to the previous track. Does not wrap around; the player decides
    /// when "restart current track" is more appropriate.
    pub fn previous(&mut self) -> Option<usize> {
        let pos = self.cursor?;
        if pos == 0 {
            return None;
        }
        self.cursor = Some(pos - 1);
        self.current_index()
    }

    /// Upcoming item indices in play order (excludes the current item).
    pub fn upcoming(&self) -> Vec<usize> {
        match self.cursor {
            Some(pos) => self.order.iter().skip(pos + 1).copied().collect(),
            None => self.order.clone(),
        }
    }

    /// Items already played in this pass, most recent first.
    pub fn played(&self) -> Vec<usize> {
        match self.cursor {
            Some(pos) => self.order.iter().take(pos).rev().copied().collect(),
            None => Vec::new(),
        }
    }

    fn rebuild_order(&mut self, start_at: Option<usize>) {
        self.order = (0..self.items.len()).collect();
        if self.shuffle {
            shuffle_slice(&mut self.order, &mut self.rng);
        }
        if self.order.is_empty() {
            self.cursor = None;
            return;
        }
        match start_at {
            Some(item) if item < self.items.len() => {
                if self.shuffle {
                    let pos = self
                        .order
                        .iter()
                        .position(|idx| *idx == item)
                        .expect("order contains every item");
                    self.order.swap(0, pos);
                    self.cursor = Some(0);
                } else {
                    self.cursor = Some(item);
                }
            }
            _ => self.cursor = None,
        }
    }

    fn rebuild_order_preserving_current(&mut self, current_item: Option<usize>) {
        let mut rest: Vec<usize> = (0..self.items.len()).collect();
        if let Some(current) = current_item {
            rest.retain(|idx| *idx != current);
        }
        if self.shuffle {
            shuffle_slice(&mut rest, &mut self.rng);
        }
        if let Some(current) = current_item {
            let mut order = Vec::with_capacity(rest.len() + 1);
            order.push(current);
            order.extend(rest);
            self.order = order;
            self.cursor = Some(0);
        } else {
            self.order = rest;
            self.cursor = None;
        }
    }
}

fn normalize_seed(seed: u64) -> u64 {
    if seed == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        seed
    }
}

/// xorshift64* — fast, deterministic and good enough for shuffle order.
fn next_random(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

fn shuffle_slice(values: &mut [usize], state: &mut u64) {
    for i in (1..values.len()).rev() {
        let j = (next_random(state) % (i as u64 + 1)) as usize;
        values.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    #[test]
    fn sequential_playback_and_end() {
        let mut q = PlaybackQueue::new();
        q.replace(items(&["a", "b", "c"]), None, false, 1);
        assert_eq!(q.current(), None);
        assert_eq!(q.next(false), Some(0));
        assert_eq!(q.current(), Some("a"));
        assert_eq!(q.next(false), Some(1));
        assert_eq!(q.next(true), Some(2));
        assert_eq!(q.next(false), None);
        assert_eq!(q.previous(), Some(1));
    }

    #[test]
    fn repeat_track_only_on_automatic_advance() {
        let mut q = PlaybackQueue::new();
        q.replace(items(&["a", "b"]), Some(0), false, 1);
        q.set_repeat(RepeatMode::Track);
        assert_eq!(q.next(false), Some(0));
        assert_eq!(q.next(true), Some(1));
        assert_eq!(q.next(false), Some(1));
    }

    #[test]
    fn repeat_context_wraps_but_previous_does_not() {
        let mut q = PlaybackQueue::new();
        q.replace(items(&["a", "b"]), Some(1), false, 1);
        q.set_repeat(RepeatMode::Context);
        assert_eq!(q.next(false), Some(0));
        assert_eq!(q.previous(), None);
        assert_eq!(q.current(), Some("a"));
    }

    #[test]
    fn shuffle_puts_current_first_and_visits_everything_once() {
        let mut q = PlaybackQueue::new();
        let list = items(&["a", "b", "c", "d", "e", "f"]);
        q.replace(list.clone(), Some(3), true, 42);
        assert_eq!(q.current(), Some("d"));
        let mut seen = vec![q.current_index().unwrap()];
        while let Some(next) = q.next(false) {
            seen.push(next);
        }
        let mut sorted = seen.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..6).collect::<Vec<_>>());
        assert_eq!(seen[0], 3);
    }

    #[test]
    fn shuffle_is_deterministic_for_a_seed() {
        let list = items(&["a", "b", "c", "d", "e", "f", "g"]);
        let mut q1 = PlaybackQueue::new();
        let mut q2 = PlaybackQueue::new();
        q1.replace(list.clone(), None, true, 7);
        q2.replace(list, None, true, 7);
        assert_eq!(q1.order(), q2.order());
    }

    #[test]
    fn disabling_shuffle_restores_original_order_and_keeps_current() {
        let mut q = PlaybackQueue::new();
        q.replace(items(&["a", "b", "c", "d", "e"]), Some(2), true, 99);
        assert_eq!(q.current(), Some("c"));
        q.set_shuffle(false, 100);
        assert_eq!(q.current(), Some("c"));
        assert_eq!(q.order(), &[0, 1, 2, 3, 4]);
        assert_eq!(q.next(false), Some(3));
    }

    #[test]
    fn enabling_shuffle_keeps_current_first() {
        let mut q = PlaybackQueue::new();
        q.replace(items(&["a", "b", "c", "d", "e"]), Some(1), false, 1);
        q.set_shuffle(true, 5);
        assert_eq!(q.current(), Some("b"));
        assert_eq!(q.upcoming().len(), 4);
        assert_eq!(q.order()[0], 1);
    }

    #[test]
    fn insert_next_and_append() {
        let mut q = PlaybackQueue::new();
        q.replace(items(&["a", "b"]), Some(0), false, 1);
        assert_eq!(q.insert_next("x".into()), 2);
        q.append("y".into());
        assert_eq!(q.next(false), Some(2));
        assert_eq!(q.current(), Some("x"));
        assert_eq!(q.next(false), Some(1));
        assert!(q.jump_to_item(3).is_some());
        assert_eq!(q.current(), Some("y"));
    }

    #[test]
    fn replace_with_invalid_start_starts_idle() {
        let mut q = PlaybackQueue::new();
        q.replace(items(&["a"]), Some(9), false, 1);
        assert_eq!(q.current(), None);
        q.replace(Vec::new(), None, true, 1);
        assert_eq!(q.next(false), None);
    }
}

//! Monotonic timer queue backing `setTimeout`, `setInterval`, and `requestAnimationFrame`
//! inside the headless V8 runtime.

use std::collections::BTreeMap;

#[derive(Debug, Clone)]
struct TimerEntry {
    due_ms: f64,
    interval_ms: Option<f64>,
}

/// Manages active timers scheduled from JavaScript.
#[derive(Default)]
pub struct TimerQueue {
    next_id: u32,
    entries: BTreeMap<u32, TimerEntry>,
}

impl TimerQueue {
    pub fn schedule(&mut self, now_ms: f64, delay_ms: f64, repeat: bool) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = self.next_id;
        let clamped_delay = if delay_ms.is_finite() && delay_ms > 0.0 {
            delay_ms
        } else {
            0.0
        };
        let interval_ms = repeat.then_some(clamped_delay.max(1.0));
        self.entries.insert(
            id,
            TimerEntry {
                due_ms: now_ms + clamped_delay,
                interval_ms,
            },
        );
        id
    }

    pub fn cancel(&mut self, id: u32) {
        self.entries.remove(&id);
    }

    /// Pop all timer IDs whose deadline is `<= now_ms`, rescheduling repeating intervals.
    pub fn pop_due(&mut self, now_ms: f64) -> Vec<u32> {
        let mut due: Vec<(f64, u32)> = self
            .entries
            .iter()
            .filter_map(|(&id, entry)| (entry.due_ms <= now_ms).then_some((entry.due_ms, id)))
            .collect();
        due.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut ready = Vec::with_capacity(due.len());
        for (_, id) in due {
            if let Some(entry) = self.entries.get_mut(&id) {
                if let Some(interval) = entry.interval_ms {
                    entry.due_ms = now_ms + interval;
                } else {
                    self.entries.remove(&id);
                }
                ready.push(id);
            }
        }
        ready
    }

    /// Return the earliest deadline among scheduled timers, if any.
    pub fn next_due_ms(&self) -> Option<f64> {
        self.entries
            .values()
            .map(|e| e.due_ms)
            .min_by(f64::total_cmp)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oneshot_and_interval_timers_fire_in_order() {
        let mut q = TimerQueue::default();
        let a = q.schedule(10.0, 20.0, false); // due 30
        let b = q.schedule(10.0, 5.0, false); // due 15
        let c = q.schedule(10.0, 10.0, true); // due 20, repeats every 10

        assert_eq!(q.pop_due(14.0), Vec::<u32>::new());
        assert_eq!(q.pop_due(15.0), vec![b]);
        assert_eq!(q.pop_due(25.0), vec![c]);
        assert_eq!(q.pop_due(35.0), vec![a, c]);

        q.cancel(c);
        assert!(q.is_empty());
    }
}

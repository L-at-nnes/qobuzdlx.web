use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use crate::settings::RateLimit;

const HOUR: Duration = Duration::from_secs(3600);

/// Start times in the last hour. Keeping the newest 1000 is sufficient for every supported cap.
#[derive(Debug, Default)]
pub(super) struct Pacer {
    starts: VecDeque<Instant>,
}

impl Pacer {
    pub(super) fn wait(&self, at: Instant, limit: u32) -> Option<Duration> {
        if limit == 0 {
            return None;
        }
        let index = self.starts.len().checked_sub(limit as usize)?;
        let wait = (self.starts[index] + HOUR).saturating_duration_since(at);
        (!wait.is_zero()).then_some(wait)
    }

    pub(super) fn reserve(&mut self, at: Instant, limit: u32) -> Option<Duration> {
        if let Some(wait) = self.wait(at, limit) {
            return Some(wait);
        }
        while self.starts.front().is_some_and(|start| *start + HOUR <= at)
            || self.starts.len() >= RateLimit::TRACKS_PER_HOUR_MAX as usize
        {
            self.starts.pop_front();
        }
        self.starts.push_back(at);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_starts_fill_the_rolling_window() {
        let mut pacer = Pacer::default();
        let at = Instant::now();
        assert_eq!(pacer.reserve(at, 2), None);
        assert_eq!(pacer.reserve(at + Duration::from_secs(1), 2), None);
        assert_eq!(
            pacer.reserve(at + Duration::from_secs(2), 2),
            Some(HOUR - Duration::from_secs(2))
        );
        assert_eq!(pacer.reserve(at + HOUR, 2), None);
        assert_eq!(pacer.reserve(at + HOUR, 0), None);
    }
}

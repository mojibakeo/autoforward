use std::time::Duration;

pub struct ReconnectPolicy {
    initial: Duration,
    max: Duration,
    current: Duration,
}

impl ReconnectPolicy {
    pub fn new(initial: Duration, max: Duration) -> Self {
        Self {
            initial,
            max,
            current: initial,
        }
    }

    pub fn next_delay(&mut self) -> Duration {
        let delay = self.current;
        self.current = (self.current * 2).min(self.max);
        delay
    }

    pub fn reset(&mut self) {
        self.current = self.initial;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exponential_backoff() {
        let mut policy = ReconnectPolicy::new(Duration::from_secs(1), Duration::from_secs(60));

        assert_eq!(policy.next_delay(), Duration::from_secs(1));
        assert_eq!(policy.next_delay(), Duration::from_secs(2));
        assert_eq!(policy.next_delay(), Duration::from_secs(4));
        assert_eq!(policy.next_delay(), Duration::from_secs(8));
        assert_eq!(policy.next_delay(), Duration::from_secs(16));
        assert_eq!(policy.next_delay(), Duration::from_secs(32));
    }

    #[test]
    fn test_max_not_exceeded() {
        let mut policy = ReconnectPolicy::new(Duration::from_secs(1), Duration::from_secs(10));

        for _ in 0..10 {
            let delay = policy.next_delay();
            assert!(delay <= Duration::from_secs(10));
        }
    }

    #[test]
    fn test_reset() {
        let mut policy = ReconnectPolicy::new(Duration::from_secs(1), Duration::from_secs(60));

        policy.next_delay();
        policy.next_delay();
        policy.next_delay();
        policy.reset();

        assert_eq!(policy.next_delay(), Duration::from_secs(1));
    }
}

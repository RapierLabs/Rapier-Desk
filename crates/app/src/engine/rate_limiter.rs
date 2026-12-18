use std::time::{Duration, Instant};

/// Token-bucket rate limiter for outbound CTP `ReqQry*` requests.
/// SFIT CTP enforces ~1 query request per second; exceeding it returns `-2`/`-3`.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct QueryRateLimiter {
    capacity: f64,
    tokens: f64,
    refill_per_sec: f64,
    last_refill: Instant,
}

#[allow(dead_code)]
impl QueryRateLimiter {
    /// Create a new rate limiter (default SFIT-safe: 1.0 req/sec, burst capacity 1.0).
    pub fn new(refill_per_sec: f64, capacity: f64) -> Self {
        let cap = capacity.max(1.0);
        Self {
            capacity: cap,
            tokens: cap,
            refill_per_sec: refill_per_sec.max(0.1),
            last_refill: Instant::now(),
        }
    }

    pub fn sfit_default() -> Self {
        Self::new(1.0, 1.0)
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.last_refill).as_secs_f64();
        if elapsed > 0.0 {
            self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
            self.last_refill = now;
        }
    }

    /// Attempt to consume 1 token at `now`. Returns `Ok(())` if allowed, or `Err(wait_duration)`.
    pub fn try_acquire_at(&mut self, now: Instant) -> Result<(), Duration> {
        self.refill(now);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Ok(())
        } else {
            let needed = 1.0 - self.tokens;
            let secs = needed / self.refill_per_sec;
            Err(Duration::from_secs_f64(secs.max(0.001)))
        }
    }

    pub fn try_acquire(&mut self) -> Result<(), Duration> {
        self.try_acquire_at(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_one_request_per_second() {
        let start = Instant::now();
        let mut limiter = QueryRateLimiter::sfit_default();
        limiter.last_refill = start;

        assert!(limiter.try_acquire_at(start).is_ok());
        let err = limiter
            .try_acquire_at(start + Duration::from_millis(200))
            .expect_err("second immediate query should be throttled");
        assert!(err >= Duration::from_millis(750));

        assert!(
            limiter
                .try_acquire_at(start + Duration::from_millis(1050))
                .is_ok()
        );
    }
}

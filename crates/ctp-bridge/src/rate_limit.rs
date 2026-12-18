use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::BridgeError;

struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

/// Token-bucket rate limiter for outbound CTP query requests (`ReqQry*`).
///
/// SFIT CTP fronts typically enforce ~1 query request per second.
pub struct QueryRateLimiter {
    rate_per_sec: f64,
    capacity: f64,
    state: Mutex<BucketState>,
}

impl QueryRateLimiter {
    /// Create a new token bucket with the given refill rate (tokens/sec) and burst capacity.
    ///
    /// If `rate_per_sec <= 0.0`, rate limiting is disabled (all acquires succeed immediately).
    pub fn new(rate_per_sec: f64, capacity: f64) -> Self {
        Self::new_at(rate_per_sec, capacity, Instant::now())
    }

    /// Create a token bucket initialized at an explicit `Instant` (useful for deterministic tests).
    pub fn new_at(rate_per_sec: f64, capacity: f64, now: Instant) -> Self {
        let cap = capacity.max(1.0);
        Self {
            rate_per_sec: rate_per_sec.max(0.0),
            capacity: cap,
            state: Mutex::new(BucketState {
                tokens: cap,
                last_refill: now,
            }),
        }
    }

    /// Default SFIT CTP query limiter: 1.0 req/sec with burst capacity of 1.
    pub fn default_ctp() -> Self {
        Self::new(1.0, 1.0)
    }

    /// Attempt to acquire 1 token immediately without blocking.
    pub fn try_acquire(&self) -> Result<(), BridgeError> {
        self.try_acquire_at(Instant::now())
    }

    /// Deterministic version of `try_acquire` using a caller-provided timestamp.
    pub fn try_acquire_at(&self, now: Instant) -> Result<(), BridgeError> {
        if self.rate_per_sec <= 0.0 {
            return Ok(());
        }

        let mut state = self.state.lock().expect("rate limiter mutex poisoned");
        if now > state.last_refill {
            let elapsed = now.duration_since(state.last_refill).as_secs_f64();
            state.tokens = (state.tokens + elapsed * self.rate_per_sec).min(self.capacity);
            state.last_refill = now;
        }

        if state.tokens >= 1.0 {
            state.tokens -= 1.0;
            Ok(())
        } else {
            let deficit = 1.0 - state.tokens;
            let wait_secs = deficit / self.rate_per_sec;
            Err(BridgeError::RateLimited {
                retry_after: Duration::from_secs_f64(wait_secs.max(0.001)),
            })
        }
    }

    /// Acquire 1 token, sleeping on the calling thread if necessary (never call from UI thread).
    pub fn acquire_blocking(&self) -> Result<(), BridgeError> {
        loop {
            match self.try_acquire() {
                Ok(()) => return Ok(()),
                Err(BridgeError::RateLimited { retry_after }) => {
                    std::thread::sleep(retry_after);
                }
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_one_req_per_sec_and_refills() {
        let t0 = Instant::now();
        let limiter = QueryRateLimiter::new_at(1.0, 1.0, t0);

        // First query succeeds immediately using initial burst token.
        assert!(limiter.try_acquire_at(t0).is_ok());

        // Immediate second query is rate-limited with ~1s retry_after.
        match limiter.try_acquire_at(t0 + Duration::from_millis(100)) {
            Err(BridgeError::RateLimited { retry_after }) => {
                assert!(retry_after >= Duration::from_millis(850));
                assert!(retry_after <= Duration::from_millis(950));
            }
            other => panic!("expected RateLimited, got {other:?}"),
        }

        // After 1.0s has elapsed, another token is available.
        assert!(limiter.try_acquire_at(t0 + Duration::from_secs(1)).is_ok());
        assert!(limiter.try_acquire_at(t0 + Duration::from_secs(1)).is_err());
    }

    #[test]
    fn disabled_limiter_always_allows() {
        let t0 = Instant::now();
        let limiter = QueryRateLimiter::new_at(0.0, 1.0, t0);
        for _ in 0..10 {
            assert!(limiter.try_acquire_at(t0).is_ok());
        }
    }
}

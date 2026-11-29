use std::time::{Duration, Instant};

use tokio::sync::Mutex;

/// Simple token-bucket rate limiter for throttling download throughput.
pub struct RateLimiter {
    limit_bytes_per_sec: Option<u64>,
    state: Mutex<LimiterState>,
}

struct LimiterState {
    start: Instant,
    total_bytes: u64,
}

impl RateLimiter {
    pub fn new(limit_bytes_per_sec: Option<u64>) -> Self {
        Self {
            limit_bytes_per_sec: limit_bytes_per_sec.filter(|&v| v > 0),
            state: Mutex::new(LimiterState {
                start: Instant::now(),
                total_bytes: 0,
            }),
        }
    }

    /// Records `bytes` transferred and sleeps if the average rate exceeds `limit_bytes_per_sec`.
    pub async fn consume(&self, bytes: u64) {
        let Some(limit) = self.limit_bytes_per_sec else {
            return;
        };
        if bytes == 0 {
            return;
        }

        let sleep_dur = {
            let mut st = self.state.lock().await;
            st.total_bytes = st.total_bytes.saturating_add(bytes);
            let expected_secs = st.total_bytes as f64 / limit as f64;
            let elapsed_secs = st.start.elapsed().as_secs_f64();
            if expected_secs > elapsed_secs {
                Some(Duration::from_secs_f64(expected_secs - elapsed_secs))
            } else {
                None
            }
        };

        if let Some(dur) = sleep_dur {
            tokio::time::sleep(dur).await;
        }
    }
}

//! Fixed-step clock with a bounded catch-up budget (port of `keystone.clock`).

use crate::error::{KeystoneError, Result};

/// Accumulates wall time and releases whole deterministic simulation steps.
#[derive(Debug, Clone)]
pub struct FixedStepClock {
    pub step: f64,
    pub max_frame: f64,
    last: Option<f64>,
    accumulator: f64,
}

impl FixedStepClock {
    pub fn new(step: f64, max_frame: f64) -> Result<Self> {
        if !step.is_finite() || step <= 0.0 {
            return Err(KeystoneError::invalid("step must be positive and finite"));
        }
        if !max_frame.is_finite() || max_frame < step {
            return Err(KeystoneError::invalid("max_frame must be at least one step and finite"));
        }
        Ok(Self { step, max_frame, last: None, accumulator: 0.0 })
    }

    pub fn with_defaults() -> Self {
        Self::new(1.0 / 60.0, 0.25).expect("default clock parameters are valid")
    }

    pub fn reset(&mut self, now: Option<f64>) -> Result<()> {
        if let Some(value) = now {
            if !value.is_finite() {
                return Err(KeystoneError::invalid("now must be finite"));
            }
        }
        self.last = now;
        self.accumulator = 0.0;
        Ok(())
    }

    /// Return the list of whole steps released by this wall-clock sample.
    pub fn advance(&mut self, now: f64) -> Result<Vec<f64>> {
        if !now.is_finite() {
            return Err(KeystoneError::invalid("now must be finite"));
        }
        match self.last {
            None => {
                self.last = Some(now);
                Ok(Vec::new())
            }
            Some(last) if now < last => Ok(Vec::new()),
            Some(last) => {
                let delta = (now - last).min(self.max_frame);
                self.last = Some(now);
                self.accumulator += delta;
                let mut steps = Vec::new();
                while self.accumulator >= self.step - 1e-12 {
                    steps.push(self.step);
                    self.accumulator = (self.accumulator - self.step).max(0.0);
                }
                Ok(steps)
            }
        }
    }

    pub fn accumulator(&self) -> f64 {
        self.accumulator
    }

    pub fn last(&self) -> Option<f64> {
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_sample_establishes_baseline() {
        let mut c = FixedStepClock::new(0.1, 1.0).unwrap();
        assert!(c.advance(0.0).unwrap().is_empty());
        assert_eq!(c.last(), Some(0.0));
    }

    #[test]
    fn releases_whole_steps_and_caps_catch_up() {
        let mut c = FixedStepClock::new(0.1, 0.3).unwrap();
        c.advance(0.0).unwrap();
        assert_eq!(c.advance(0.25).unwrap().len(), 2);
        assert!(c.accumulator() <= 0.1);
        // A huge jump is clamped to max_frame, so at most 3 steps are released.
        assert_eq!(c.advance(10.0).unwrap().len(), 3);
    }

    #[test]
    fn rejects_invalid_parameters_and_time() {
        assert!(FixedStepClock::new(0.0, 1.0).is_err());
        assert!(FixedStepClock::new(0.2, 0.1).is_err());
        let mut c = FixedStepClock::with_defaults();
        assert!(c.advance(f64::NAN).is_err());
        assert!(c.reset(Some(f64::INFINITY)).is_err());
    }

    #[test]
    fn backward_time_is_ignored() {
        let mut c = FixedStepClock::new(0.1, 1.0).unwrap();
        c.advance(5.0).unwrap();
        assert!(c.advance(4.0).unwrap().is_empty());
        assert_eq!(c.last(), Some(5.0));
    }
}

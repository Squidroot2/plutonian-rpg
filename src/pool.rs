//! One fractional balance pool backing `Health`, `Stamina`, and `Uumma`.
//!
//! The pool owns the current and maximum balance plus the fractional
//! recovery accrual. Health and Uumma accrue fractionally and land whole
//! points, keeping whole-point balances between ticks; stamina recovers
//! fractionally straight into its balance. Both modes clamp at the maximum.
//! Whole-point spends subtract whole points and clamp at zero, so
//! whole-number damage lands exactly and death needs no epsilon comparison.
//! Per-resource policy (post-hit waits, recovery eligibility) stays with
//! each resource's own systems; only the balance arithmetic is shared.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pool {
    current: f64,
    maximum: f64,
    accrued: f64,
}

impl Pool {
    pub(crate) fn new(maximum: f64) -> Self {
        Self {
            current: maximum,
            maximum,
            accrued: 0.0,
        }
    }

    pub(crate) fn current(&self) -> f64 {
        self.current
    }

    pub(crate) fn maximum(&self) -> f64 {
        self.maximum
    }

    /// Balance as a fraction of the maximum, for status bars.
    pub(crate) fn fraction(&self) -> f64 {
        self.current / self.maximum
    }

    /// The pool is full once recovery has clamped it to its maximum.
    pub(crate) fn is_full(&self) -> bool {
        self.current >= self.maximum
    }

    /// The balance is at or below zero; the combat resolver clamps spends at
    /// zero, so whole-number damage lands exactly here.
    pub(crate) fn is_empty(&self) -> bool {
        self.current <= 0.0
    }

    pub(crate) fn restore(&mut self) {
        self.current = self.maximum;
    }

    /// Raising the maximum preserves the current amount, as health, stamina,
    /// and Uumma have always done; lowering it clamps the current amount.
    pub(crate) fn set_maximum(&mut self, maximum: f64) {
        self.maximum = maximum;
        self.current = self.current.min(maximum);
    }

    pub(crate) fn set_current(&mut self, value: f64) {
        self.current = value.clamp(0.0, self.maximum);
    }

    /// Subtract whole points, clamping at zero.
    pub(crate) fn spend(&mut self, amount: f64) {
        self.current = (self.current - amount).max(0.0);
    }

    /// Accrue fractional recovery, landing whole points clamped at the
    /// maximum. A full pool keeps its leftover accrual untouched.
    pub(crate) fn accrue(&mut self, amount: f64) {
        if self.is_full() {
            return;
        }
        self.accrued += amount;
        let whole = self.accrued.floor();
        if whole > 0.0 {
            self.accrued -= whole;
            self.current = (self.current + whole).min(self.maximum);
        }
    }

    /// Recover fractionally straight into the balance, clamped at the
    /// maximum.
    pub(crate) fn recover(&mut self, amount: f64) {
        if self.is_full() {
            return;
        }
        self.current = (self.current + amount).min(self.maximum);
    }

    #[cfg(test)]
    pub(crate) fn accrued(&self) -> f64 {
        self.accrued
    }

    /// Discard fractional progress, for the post-hit recovery restart.
    pub(crate) fn clear_accrual(&mut self) {
        self.accrued = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_point_spends_clamp_at_zero_without_an_epsilon() {
        let mut pool = Pool::new(100.0);
        pool.spend(30.0);
        assert_eq!(pool.current(), 70.0);
        assert!(!pool.is_empty());
        pool.spend(70.0);
        assert_eq!(pool.current(), 0.0);
        assert!(pool.is_empty());
        pool.spend(10.0);
        assert_eq!(pool.current(), 0.0);
    }

    #[test]
    fn raising_the_maximum_preserves_the_balance_and_lowering_clamps_it() {
        let mut pool = Pool::new(100.0);
        pool.spend(60.0);
        pool.set_maximum(104.0);
        assert_eq!((pool.current(), pool.maximum()), (40.0, 104.0));
        pool.set_maximum(20.0);
        assert_eq!((pool.current(), pool.maximum()), (20.0, 20.0));
        assert!(pool.is_full());
    }

    #[test]
    fn recovery_accrues_fractionally_and_clamps_at_the_maximum() {
        let mut pool = Pool::new(100.0);
        pool.spend(10.0);
        pool.accrue(0.5);
        assert_eq!(pool.current(), 90.0);
        pool.accrue(0.75);
        assert_eq!((pool.current(), pool.accrued()), (91.0, 0.25));
        pool.accrue(9.5);
        assert_eq!(pool.current(), 100.0);
        assert!(pool.is_full());
        assert!(pool.accrued() < 1.0);
    }

    #[test]
    fn direct_recovery_lands_fractionally_and_clamps_at_the_maximum() {
        let mut pool = Pool::new(100.0);
        pool.spend(20.0);
        pool.recover(0.390_625);
        assert_eq!(pool.current(), 80.390_625);
        pool.recover(25.0);
        assert_eq!(pool.current(), 100.0);
        assert!(pool.is_full());
    }

    #[test]
    fn restoring_and_setting_current_return_to_whole_point_values() {
        let mut pool = Pool::new(100.0);
        pool.spend(20.0);
        pool.restore();
        assert_eq!((pool.current(), pool.fraction()), (100.0, 1.0));
        pool.set_current(21.0);
        assert_eq!(pool.current(), 21.0);
        pool.set_current(140.0);
        assert_eq!(pool.current(), 100.0);
    }
}

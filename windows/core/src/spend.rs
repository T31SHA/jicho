use crate::providers::PricePerMtok;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpendCheck {
    Warn,
    Ok,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapReached;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SpendLedger {
    pub month: String,
    pub spent_usd: f64,
    pub cap_usd: Option<f64>,
    pub warn_at: f64,
}
impl Default for SpendLedger {
    fn default() -> Self {
        Self {
            month: current_month(),
            spent_usd: 0.0,
            cap_usd: None,
            warn_at: 0.8,
        }
    }
}
fn current_month() -> String {
    let days = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400) as i64;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = mp + if mp < 10 { 3 } else { -9 };
    y += if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}")
}
impl SpendLedger {
    pub fn rollover(&mut self, month: &str) {
        if self.month != month {
            self.month = month.to_string();
            self.spent_usd = 0.0;
        }
    }
    pub fn check_before_dispatch(
        &self,
        price: Option<PricePerMtok>,
        est_input_tokens: u64,
        max_tokens: u64,
    ) -> Result<SpendCheck, CapReached> {
        let Some(price) = price else {
            return Ok(SpendCheck::Ok);
        };
        let estimate = (est_input_tokens as f64 * price.input + max_tokens as f64 * price.output) / 1_000_000.0;
        if self.cap_usd.is_some_and(|cap| self.spent_usd + estimate > cap) {
            return Err(CapReached);
        }
        Ok(
            if self
                .cap_usd
                .is_some_and(|cap| cap > 0.0 && self.spent_usd + estimate >= cap * self.warn_at)
            {
                SpendCheck::Warn
            } else {
                SpendCheck::Ok
            },
        )
    }
    pub fn record(&mut self, usage_in: u64, usage_out: u64, price: Option<PricePerMtok>) {
        if let Some(p) = price {
            self.spent_usd += (usage_in as f64 * p.input + usage_out as f64 * p.output) / 1_000_000.0;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p() -> Option<PricePerMtok> {
        Some(PricePerMtok { input: 1.0, output: 1.0 })
    }
    #[test]
    fn cap_and_warning_threshold() {
        let mut l = SpendLedger::default();
        l.cap_usd = Some(1.0);
        assert_eq!(l.check_before_dispatch(p(), 800_000, 0), Ok(SpendCheck::Warn));
        assert_eq!(l.check_before_dispatch(p(), 1_000_000, 0), Ok(SpendCheck::Warn));
        l.spent_usd = 1.0;
        assert!(l.check_before_dispatch(p(), 1, 0).is_err());
    }
    #[test]
    fn rollover_and_unpriced_bypass() {
        let mut l = SpendLedger::default();
        l.spent_usd = 4.0;
        l.rollover("2000-01");
        assert_eq!(l.spent_usd, 0.0);
        l.cap_usd = Some(0.0);
        assert_eq!(l.check_before_dispatch(None, 99, 99), Ok(SpendCheck::Ok));
        l.record(5, 5, None);
        assert_eq!(l.spent_usd, 0.0);
    }
}

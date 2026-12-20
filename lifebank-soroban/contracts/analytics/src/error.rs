use soroban_sdk::contracterror;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum AnalyticsError {
    AlreadyInitialized = 900,
    NotInitialized = 901,
    Unauthorized = 902,
    InvalidPeriod = 903,
    PeriodNotFound = 904,
    MetricNotFound = 905,
    InvalidAmount = 906,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reserved discriminant range for the analytics contract, as documented in
    /// `lifebank-soroban/docs/error-codes.md`. Codes are never renumbered.
    const ANALYTICS_ERROR_RANGE: core::ops::RangeInclusive<u32> = 900..=999;

    const ALL_ERRORS: [AnalyticsError; 7] = [
        AnalyticsError::AlreadyInitialized,
        AnalyticsError::NotInitialized,
        AnalyticsError::Unauthorized,
        AnalyticsError::InvalidPeriod,
        AnalyticsError::PeriodNotFound,
        AnalyticsError::MetricNotFound,
        AnalyticsError::InvalidAmount,
    ];

    #[test]
    fn error_codes_are_unique_and_in_reserved_range() {
        let mut seen = std::vec::Vec::new();
        for error in ALL_ERRORS.iter() {
            let code = *error as u32;
            assert!(
                ANALYTICS_ERROR_RANGE.contains(&code),
                "AnalyticsError code {code} is outside the reserved range {ANALYTICS_ERROR_RANGE:?}"
            );
            assert!(
                !seen.contains(&code),
                "Duplicate AnalyticsError discriminant: {code}"
            );
            seen.push(code);
        }
    }
}
/// Errors raised by testkit assertion helpers and setup routines.
///
/// Assertion helpers throughout this crate panic deliberately when a
/// contract under test misbehaves — that panic is their contract with the
/// caller — but they always panic with a `TestkitError` as context rather
/// than a bare string, so the failure carries a stable, matchable message.
///
/// # Example
///
/// ```
/// use soroban_testkit::core::TestkitError;
///
/// let err = TestkitError::Misuse("events were never captured".into());
/// assert_eq!(
///     err.to_string(),
///     "misuse of testkit API: events were never captured"
/// );
/// ```
#[derive(Debug, thiserror::Error)]
pub enum TestkitError {
    /// An assertion helper's expectation about contract state or behavior
    /// was not met (for example, an expected event was never emitted, or a
    /// conservation invariant did not hold).
    #[error("assertion failed: {0}")]
    AssertionFailed(String),

    /// A captured value could not be decoded into the requested type.
    #[error("failed to decode value: {0}")]
    DecodeFailed(String),

    /// The testkit API was used in a way its contract does not allow (for
    /// example, asserting on events before capture was enabled, or warping
    /// the ledger clock backwards).
    #[error("misuse of testkit API: {0}")]
    Misuse(String),
}

impl TestkitError {
    /// A stable, machine-readable code identifying which kind of error this
    /// is, independent of the human-readable message.
    ///
    /// The message text is meant for people and may be reworded; the code is
    /// meant for tooling (log filters, CI annotations, `match` on a
    /// caught panic payload) and is part of this crate's compatibility
    /// promise: an existing variant's code never changes, and a code is
    /// never reused for a different variant. New variants get new codes.
    ///
    /// | Variant | Code |
    /// |---|---|
    /// | [`TestkitError::AssertionFailed`] | `TESTKIT_ASSERTION_FAILED` |
    /// | [`TestkitError::DecodeFailed`] | `TESTKIT_DECODE_FAILED` |
    /// | [`TestkitError::Misuse`] | `TESTKIT_MISUSE` |
    ///
    /// ## Changelog
    ///
    /// Tooling authors matching on `code()` should watch this crate's
    /// release notes for entries here. New rows only ever *add* a code;
    /// existing rows never change.
    ///
    /// | Version | Change |
    /// |---|---|
    /// | 0.1.0 | Initial codes: `TESTKIT_ASSERTION_FAILED`, `TESTKIT_DECODE_FAILED`, `TESTKIT_MISUSE` |
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestkitError;
    ///
    /// let err = TestkitError::Misuse("events were never captured".into());
    /// assert_eq!(err.code(), "TESTKIT_MISUSE");
    /// ```
    pub fn code(&self) -> &'static str {
        match self {
            TestkitError::AssertionFailed(_) => "TESTKIT_ASSERTION_FAILED",
            TestkitError::DecodeFailed(_) => "TESTKIT_DECODE_FAILED",
            TestkitError::Misuse(_) => "TESTKIT_MISUSE",
        }
    }

    /// Borrow the detail text without the display prefix.
    ///
    /// Returns the original detail exactly as stored, including Unicode and
    /// line breaks, without the variant-specific prefix that appears in the
    /// [`Display`](std::fmt::Display) output.
    /// Returns the message exactly as it was stored, including Unicode and
    /// line breaks, without the variant-specific prefix that
    /// [`Display`](std::fmt::Display) adds. Use it when a custom reporter needs
    /// the original message rather than the rendered one. The variant code and
    /// the `Display` output are unchanged.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestkitError;
    ///
    /// let err = TestkitError::Misuse("events were never captured".into());
    /// assert_eq!(err.detail(), "events were never captured");
    /// assert_eq!(err.to_string(), "misuse of testkit API: events were never captured");
    /// ```
    pub fn detail(&self) -> &str {
        match self {
            TestkitError::AssertionFailed(detail) => detail,
            TestkitError::DecodeFailed(detail) => detail,
            TestkitError::Misuse(detail) => detail,
    /// assert_eq!(
    ///     err.to_string(),
    ///     "misuse of testkit API: events were never captured"
    /// );
    /// ```
    pub fn detail(&self) -> &str {
        match self {
            TestkitError::AssertionFailed(detail)
            | TestkitError::DecodeFailed(detail)
            | TestkitError::Misuse(detail) => detail.as_str(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assertion_failed_message() {
        let err = TestkitError::AssertionFailed("deposited != withdrawn".into());
        assert_eq!(err.to_string(), "assertion failed: deposited != withdrawn");
    }

    #[test]
    fn decode_failed_message() {
        let err = TestkitError::DecodeFailed("expected i128, got Symbol".into());
        assert_eq!(
            err.to_string(),
            "failed to decode value: expected i128, got Symbol"
        );
    }

    #[test]
    fn misuse_message() {
        let err = TestkitError::Misuse("events were never captured".into());
        assert_eq!(
            err.to_string(),
            "misuse of testkit API: events were never captured"
        );
    }

    // The literals below are the public contract: changing one is a
    // breaking change for anyone matching on codes.
    #[test]
    fn each_variant_has_its_documented_code() {
        assert_eq!(
            TestkitError::AssertionFailed("x".into()).code(),
            "TESTKIT_ASSERTION_FAILED"
        );
        assert_eq!(
            TestkitError::DecodeFailed("x".into()).code(),
            "TESTKIT_DECODE_FAILED"
        );
        assert_eq!(TestkitError::Misuse("x".into()).code(), "TESTKIT_MISUSE");
    }

    #[test]
    fn codes_are_unique_across_variants() {
        let codes = [
            TestkitError::AssertionFailed(String::new()).code(),
            TestkitError::DecodeFailed(String::new()).code(),
            TestkitError::Misuse(String::new()).code(),
        ];
        for i in 0..codes.len() {
            for j in (i + 1)..codes.len() {
                assert_ne!(codes[i], codes[j]);
            }
        }
    }

    #[test]
    fn code_does_not_depend_on_the_message() {
        assert_eq!(
            TestkitError::Misuse(String::new()).code(),
            TestkitError::Misuse("a much longer, different message".into()).code()
        );
    }

    #[test]
    fn codes_are_screaming_snake_case() {
        let errors = [
            TestkitError::AssertionFailed(String::new()),
            TestkitError::DecodeFailed(String::new()),
            TestkitError::Misuse(String::new()),
        ];
        for err in &errors {
            let code = err.code();
            assert!(!code.is_empty());
            assert!(
                code.chars().all(|c| c.is_ascii_uppercase() || c == '_'),
                "code {code:?} is not SCREAMING_SNAKE_CASE"
            );
        }
    }

    #[test]
    fn code_is_not_added_to_the_display_message() {
        let err = TestkitError::Misuse("boom".into());
        assert!(!err.to_string().contains(err.code()));
    }

    #[test]
    fn representative_diagnostics_snapshot() {
        let snapshot = [
            TestkitError::AssertionFailed("expected balance of `alice` to be 100, found 90".into())
                .to_string(),
            TestkitError::DecodeFailed("expected i128, got Symbol".into()).to_string(),
            TestkitError::Misuse("advance_days(2) requires a positive duration".into()).to_string(),
        ];

        assert_eq!(
            snapshot,
            [
                "assertion failed: expected balance of `alice` to be 100, found 90",
                "failed to decode value: expected i128, got Symbol",
                "misuse of testkit API: advance_days(2) requires a positive duration",
            ]
        );
    }

    #[test]
    fn detail_returns_the_exact_string_without_prefix() {
        let detail_text = "expected balance of `alice` to be 100, found 90";
        let err = TestkitError::AssertionFailed(detail_text.into());
        assert_eq!(err.detail(), detail_text);
        assert!(!err.to_string().contains(detail_text));
    // --- detail ----------------------------------------------------------

    #[test]
    fn detail_returns_the_stored_text_without_the_prefix() {
        let text = "expected balance of `alice` to be 100, found 90";
        let err = TestkitError::AssertionFailed(text.into());
        assert_eq!(err.detail(), text);
        assert!(err.to_string().starts_with("assertion failed: "));
    }

    #[test]
    fn detail_preserves_unicode_and_line_breaks() {
        let detail_text = "line one\nline two\nприём данных";
        let err = TestkitError::Misuse(detail_text.into());
        assert_eq!(err.detail(), detail_text);
    }

    #[test]
    fn detail_matches_all_variants() {
        let cases = [
            (
                TestkitError::AssertionFailed("assertion detail".into()),
                "assertion detail",
            ),
            (
                TestkitError::DecodeFailed("decode detail".into()),
                "decode detail",
            ),
            (TestkitError::Misuse("misuse detail".into()), "misuse detail"),
        ];
        for (err, expected_detail) in &cases {
            assert_eq!(err.detail(), *expected_detail);
        }
        let text = "line one\nline two\nприём данных";
        assert_eq!(TestkitError::Misuse(text.into()).detail(), text);
    }

    #[test]
    fn detail_is_the_payload_of_every_variant() {
        assert_eq!(TestkitError::AssertionFailed("a".into()).detail(), "a");
        assert_eq!(TestkitError::DecodeFailed("d".into()).detail(), "d");
        assert_eq!(TestkitError::Misuse("m".into()).detail(), "m");
    }

    #[test]
    fn detail_of_an_empty_message_is_empty_and_display_is_unchanged() {
        let err = TestkitError::DecodeFailed(String::new());
        assert_eq!(err.detail(), "");
        assert_eq!(err.to_string(), "failed to decode value: ");
    }
}

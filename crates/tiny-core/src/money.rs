//! Money as integer cents, formatted and parsed without floating point.
//! `f64` can't represent most decimal amounts exactly, so converting
//! through it rounds (e.g. 0.29 * 100 = 28.999…).

use crate::error::CodeError;

/// Cents as a plain decimal, e.g. `1234` → `12.34`, `-5` → `-0.05`.
/// Suitable for form inputs (round-trips through [`parse_decimal`]).
pub fn format_decimal(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// Cents with a currency code, e.g. `12.34 EUR`.
pub fn format_amount(cents: i64, currency: &str) -> String {
    format!("{} {currency}", format_decimal(cents))
}

/// Parse a decimal amount into cents, as people type it in either
/// language (ADR 47): `12`, `12.5`, `12,50`, `1.234,56`, `1,234.56`,
/// `1 234,56`, `1.234` (= 1234). The rule needs no locale:
/// - a separator followed by one or two final digits is the decimal
///   separator; amounts have at most two decimals, so three digits
///   after the only separator are a thousands group;
/// - every other separator groups thousands: all the same character,
///   not the decimal one, with groups of exactly three digits.
///
/// Anything else (`1.2.3`, `12.`, `.5`, `$12`, `1e3`, `NaN`) is
/// rejected rather than guessed.
///
/// Errors are coded (i18n plan step 5): `amount-invalid` with the
/// offending input as the `value` arg, so callers render a localized
/// message via `tr.t_code(err.code, &err.args)`.
pub fn parse_decimal(input: &str) -> Result<i64, CodeError> {
    let err = || CodeError::new("amount-invalid").arg("value", input);
    let s: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(&s)),
    };
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',') {
        return Err(err());
    }
    // The decimal part: after the last separator, when one or two digits follow.
    let (int_part, frac, decimal_sep) = match s.rfind(['.', ',']) {
        Some(i) if (1..=2).contains(&(s.len() - i - 1)) => (&s[..i], &s[i + 1..], Some(s.as_bytes()[i])),
        _ => (s, "", None),
    };
    // The integer part: digits, or groups of three after a first group of one to three.
    let seps: Vec<u8> = int_part.bytes().filter(|b| !b.is_ascii_digit()).collect();
    if let Some(&group_sep) = seps.first() {
        if seps.iter().any(|&b| b != group_sep) || Some(group_sep) == decimal_sep {
            return Err(err());
        }
        let mut groups = int_part.split(group_sep as char);
        let first = groups.next().unwrap_or("");
        if !(1..=3).contains(&first.len()) || groups.any(|g| g.len() != 3) {
            return Err(err());
        }
    }
    let digits: String = int_part.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return Err(err());
    }
    let whole: i64 = digits.parse().map_err(|_| err())?;
    let frac: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().map_err(|_| err())? * 10,
        _ => frac.parse().map_err(|_| err())?,
    };
    let cents = whole.checked_mul(100).and_then(|c| c.checked_add(frac)).ok_or_else(err)?;
    Ok(if negative { -cents } else { cents })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_exactly() {
        assert_eq!(format_decimal(0), "0.00");
        assert_eq!(format_decimal(29), "0.29");
        assert_eq!(format_decimal(-5), "-0.05");
        assert_eq!(format_decimal(123456), "1234.56");
        assert_eq!(format_amount(1999, "EUR"), "19.99 EUR");
    }

    #[test]
    fn parses_exactly() {
        assert_eq!(parse_decimal("0.29"), Ok(29));
        assert_eq!(parse_decimal("19.99"), Ok(1999));
        assert_eq!(parse_decimal("12"), Ok(1200));
        assert_eq!(parse_decimal("12.5"), Ok(1250));
        assert_eq!(parse_decimal("12,50"), Ok(1250));
        assert_eq!(parse_decimal(" -3.10 "), Ok(-310));
        // Grouped as in German or English, and spaced (ADR 47).
        assert_eq!(parse_decimal("1.234,56"), Ok(123456));
        assert_eq!(parse_decimal("1,234.56"), Ok(123456));
        assert_eq!(parse_decimal("1.234"), Ok(123400));
        assert_eq!(parse_decimal("1,234"), Ok(123400));
        assert_eq!(parse_decimal("12.345.678,9"), Ok(1234567890));
        assert_eq!(parse_decimal("1\u{202f}234,56"), Ok(123456));
        assert_eq!(parse_decimal("-1.000"), Ok(-100000));
        for bad in [
            "",
            "abc",
            "$12",
            "NaN",
            "inf",
            "12.",
            ".5",
            "1e3",
            "-",
            "1.2.3",
            "1.23.456",
            "1234.567",
            "1.234.5",
            "1,234,5",
            "1.234.567.89,1.0",
            "12,34,56",
            "1.000,000",
            ",5",
            "1..000",
        ] {
            assert!(parse_decimal(bad).is_err(), "accepted {bad:?}");
        }
        assert!(parse_decimal("99999999999999999999").is_err());
    }

    #[test]
    fn round_trips() {
        for cents in [0, 1, 99, 100, 1999, -42, 123456789] {
            assert_eq!(parse_decimal(&format_decimal(cents)), Ok(cents));
        }
    }
}

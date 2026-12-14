use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

/// How much of the date and time the text carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Precision {
    Date,
    Minutes,
    Seconds,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ParsedDate {
    pub value: NaiveDateTime,
    pub precision: Precision,
    /// False for a time without a date (`08:45`).
    pub has_date: bool,
}

/// The formats the lab reports and the tables use: `2026-03-09`,
/// `2026-03-09 08:45`, `2026-03-09 08:45:00`, `8:45` and `08:45:00`.
pub(crate) fn parse(text: &str) -> Option<ParsedDate> {
    let text = text.trim();
    for (format, precision) in [
        ("%Y-%m-%d %H:%M:%S", Precision::Seconds),
        ("%Y-%m-%d %H:%M", Precision::Minutes),
    ] {
        if let Ok(value) = NaiveDateTime::parse_from_str(text, format) {
            return Some(ParsedDate {
                value,
                precision,
                has_date: true,
            });
        }
    }
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some(ParsedDate {
            value: date.and_hms_opt(0, 0, 0)?,
            precision: Precision::Date,
            has_date: true,
        });
    }
    for (format, precision) in [
        ("%H:%M:%S", Precision::Seconds),
        ("%H:%M", Precision::Minutes),
    ] {
        if let Ok(time) = NaiveTime::parse_from_str(text, format) {
            let date = NaiveDate::from_ymd_opt(1900, 1, 1)?;
            return Some(ParsedDate {
                value: date.and_time(time),
                precision,
                has_date: false,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dates_and_times_with_and_without_seconds() {
        for (text, precision, has_date) in [
            ("2026-03-09", Precision::Date, true),
            ("2026-03-09 08:45", Precision::Minutes, true),
            ("2026-03-09 08:45:12", Precision::Seconds, true),
            ("8:45", Precision::Minutes, false),
            ("08:45:12", Precision::Seconds, false),
        ] {
            let parsed = parse(text).unwrap_or_else(|| panic!("{text} no se leyó"));
            assert_eq!(
                (parsed.precision, parsed.has_date),
                (precision, has_date),
                "{text}"
            );
        }
        assert!(parse("09/03/2026").is_none());
        assert!(parse("").is_none());
    }
}

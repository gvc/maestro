//! Times as Go's `time` package reads and writes them with the `time.RFC3339` layout.
//!
//! Task files hold times written by Go (`2026-12-08T18:30:00-03:00`), and the TUI prints a time
//! in the offset it was written with. So a time is a [`ZonedDateTime`] in a fixed offset, and
//! parsing accepts exactly what Go's `time.Parse(time.RFC3339, s)` accepts, leniencies included:
//! a one-digit hour, a fraction after `.` or `,`, an offset up to `+24:60`.

use jiff::ZonedDateTime;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{Offset, TimeZone};

/// Parses `s` as Go's `time.Parse(time.RFC3339, s)` does. The time keeps its offset; `Z` is UTC.
///
/// One gap: jiff's times end at 9999-12-30T22:00:00.999999999Z, so a later time, which Go reads,
/// gives `None`.
pub fn parse_rfc3339(s: &str) -> Option<ZonedDateTime> {
    let mut sc = Scanner::new(s);
    let date = sc.date(true)?;
    sc.literal(b'T')?;
    let time = sc.time(TimeDigits::Rfc3339)?;
    let offset = sc.zone()?;
    sc.end()?;
    let offset = Offset::from_seconds(offset).ok()?;
    DateTime::from_parts(date, time)
        .to_zoned_datetime(TimeZone::fixed(offset))
        .ok()
}

/// Formats `t` as Go's `t.Format(time.RFC3339)`: whole seconds, then `Z` for a zero offset or
/// `±hh:mm`.
pub fn format_rfc3339(t: &ZonedDateTime) -> String {
    format(t, false)
}

/// Formats `t` as Go's `t.Format(time.RFC3339Nano)`: as [`format_rfc3339`], with the fraction of
/// a second after the seconds, trailing zeros dropped.
pub fn format_rfc3339_nano(t: &ZonedDateTime) -> String {
    format(t, true)
}

fn format(t: &ZonedDateTime, nanos: bool) -> String {
    let dt = t.datetime();
    let mut out = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    );
    let fraction = dt.subsec_nanosecond();
    if nanos && fraction != 0 {
        out.push('.');
        out.push_str(format!("{fraction:09}").trim_end_matches('0'));
    }
    let seconds = t.offset().seconds();
    if seconds == 0 {
        out.push('Z');
    } else {
        // Go drops the seconds of the offset, and takes the sign of what is left.
        let minutes = seconds / 60;
        let sign = if minutes < 0 { '-' } else { '+' };
        let minutes = minutes.unsigned_abs();
        out.push_str(&format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60));
    }
    out
}

/// Unix seconds of Go's zero time, 0001-01-01T00:00:00Z.
const GO_ZERO_SECONDS: i64 = -62_135_596_800;

/// Formats `t` as Go's `Time.MarshalJSON`, without the quotes: [`format_rfc3339_nano`], with
/// `None` standing for Go's zero time. Fails, as Go does, on a year outside 0 to 9999 and on an
/// offset of 24 hours or more.
pub fn format_json(t: Option<&ZonedDateTime>) -> Result<String, &'static str> {
    let Some(t) = t else {
        return Ok("0001-01-01T00:00:00Z".to_owned());
    };
    if !(0..=9999).contains(&t.datetime().year()) {
        return Err("year outside of range [0,9999]");
    }
    if t.offset().seconds().unsigned_abs() / 3600 >= 24 {
        return Err("timezone hour outside of range [0,23]");
    }
    Ok(format_rfc3339_nano(t))
}

/// Parses `s` as Go's `Time.UnmarshalJSON` does with the content of a JSON string: as
/// [`parse_rfc3339`]. Go's zero time, at offset zero, gives `None`. The error is Go's text, short
/// of the detail Go gives after it.
pub fn parse_json(s: &str) -> Result<Option<ZonedDateTime>, String> {
    let t = parse_rfc3339(s).ok_or_else(|| {
        format!(
            "parsing time {} as \"2006-01-02T15:04:05Z07:00\"",
            crate::error::quote(s)
        )
    })?;
    let ts = t.timestamp();
    let zero = ts.as_second() == GO_ZERO_SECONDS
        && ts.subsec_nanosecond() == 0
        && t.offset().seconds() == 0;
    Ok((!zero).then_some(t))
}

/// How a time of day spells its fields.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TimeDigits {
    /// Go layout `15:04:05`: hour of 1 or 2 digits, minute and second of 2.
    Rfc3339,
    /// Go layout `15:4:5`: every field of 1 or 2 digits.
    Short,
}

/// Reads the fields of a Go time layout from the start of a string, as Go's `time.parse` does.
pub(crate) struct Scanner<'a> {
    rest: &'a [u8],
}

impl<'a> Scanner<'a> {
    pub(crate) fn new(s: &'a str) -> Scanner<'a> {
        Scanner { rest: s.as_bytes() }
    }

    /// Reads a date, Go layout `2006-01-02` when `fixed`, else `2006-1-2`, and checks that the day
    /// exists.
    pub(crate) fn date(&mut self, fixed: bool) -> Option<Date> {
        let year = self.year()?;
        self.literal(b'-')?;
        let month = self.number(fixed)?;
        if !(1..=12).contains(&month) {
            return None;
        }
        self.literal(b'-')?;
        let day = self.number(fixed)?;
        Date::new(year, month, day).ok()
    }

    /// Reads a time of day and an optional fraction of a second after `.` or `,` (Go keeps 9
    /// digits and drops the rest).
    pub(crate) fn time(&mut self, digits: TimeDigits) -> Option<Time> {
        let hour = self.number(false)?;
        self.literal(b':')?;
        let minute = self.number(digits == TimeDigits::Rfc3339)?;
        self.literal(b':')?;
        let second = self.number(digits == TimeDigits::Rfc3339)?;
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        let mut nanos = 0;
        if let [b'.' | b',', d, ..] = self.rest
            && d.is_ascii_digit()
        {
            let n = 1 + self.rest[1..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            let kept = &self.rest[1..n.min(10)];
            let value: i32 = kept.iter().fold(0, |v, d| v * 10 + i32::from(d - b'0'));
            nanos = value * 10_i32.pow(9 - kept.len() as u32);
            self.rest = &self.rest[n..];
        }
        Time::new(hour, minute, second, nanos).ok()
    }

    /// Reads a Go `Z07:00` zone: `Z`, or a sign, 2-digit hours up to 24, `:` and 2-digit minutes
    /// up to 60. Returns the offset in seconds.
    pub(crate) fn zone(&mut self) -> Option<i32> {
        if let [b'Z', rest @ ..] = self.rest {
            self.rest = rest;
            return Some(0);
        }
        let [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2, rest @ ..] = self.rest else {
            return None;
        };
        let hours = two_digits(*h1, *h2)?;
        let minutes = two_digits(*m1, *m2)?;
        if hours > 24 || minutes > 60 {
            return None;
        }
        self.rest = rest;
        let seconds = (i32::from(hours) * 60 + i32::from(minutes)) * 60;
        Some(if *sign == b'-' { -seconds } else { seconds })
    }

    /// Consumes `byte`, which must come next.
    pub(crate) fn literal(&mut self, byte: u8) -> Option<()> {
        let (first, rest) = self.rest.split_first()?;
        if *first != byte {
            return None;
        }
        self.rest = rest;
        Some(())
    }

    /// Succeeds when nothing is left.
    pub(crate) fn end(&self) -> Option<()> {
        self.rest.is_empty().then_some(())
    }

    fn year(&mut self) -> Option<i16> {
        let [a, b, c, d, rest @ ..] = self.rest else {
            return None;
        };
        let digits = [*a, *b, *c, *d];
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.rest = rest;
        Some(digits.iter().fold(0, |y, d| y * 10 + i16::from(d - b'0')))
    }

    /// Reads one or two digits, as Go's `getnum`: two when two are there, and `fixed` requires two.
    fn number(&mut self, fixed: bool) -> Option<i8> {
        match self.rest {
            [a, b, rest @ ..] if a.is_ascii_digit() && b.is_ascii_digit() => {
                self.rest = rest;
                two_digits(*a, *b)
            }
            [a, rest @ ..] if a.is_ascii_digit() && !fixed => {
                self.rest = rest;
                Some((a - b'0') as i8)
            }
            _ => None,
        }
    }
}

fn two_digits(a: u8, b: u8) -> Option<i8> {
    (a.is_ascii_digit() && b.is_ascii_digit()).then(|| ((a - b'0') * 10 + (b - b'0')) as i8)
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;

    /// A time as Go reads it: Unix seconds, nanoseconds, offset seconds and
    /// `Format(time.RFC3339)`.
    type GoTime = (i64, i32, i32, &'static str);

    /// Inputs and what Go's `time.Parse(time.RFC3339, s)` gives for them (Go 1.27.5); `None` for
    /// an error.
    const PARSED: &[(&str, Option<GoTime>)] = &[
        (
            "2026-12-01T09:30:00-03:00",
            Some((1796128200, 0, -10800, "2026-12-01T09:30:00-03:00")),
        ),
        (
            "2026-12-08T18:30:00Z",
            Some((1796754600, 0, 0, "2026-12-08T18:30:00Z")),
        ),
        (
            "2026-12-08T18:30:00+00:00",
            Some((1796754600, 0, 0, "2026-12-08T18:30:00Z")),
        ),
        (
            "2026-12-08T18:30:00-00:00",
            Some((1796754600, 0, 0, "2026-12-08T18:30:00Z")),
        ),
        (
            "2026-12-08T18:30:00.123456789Z",
            Some((1796754600, 123456789, 0, "2026-12-08T18:30:00Z")),
        ),
        (
            "2026-12-08T18:30:00.1234567891234Z",
            Some((1796754600, 123456789, 0, "2026-12-08T18:30:00Z")),
        ),
        (
            "2026-12-08T18:30:00,5Z",
            Some((1796754600, 500000000, 0, "2026-12-08T18:30:00Z")),
        ),
        (
            "2026-12-08T9:30:00Z",
            Some((1796722200, 0, 0, "2026-12-08T09:30:00Z")),
        ),
        ("2026-12-08T09:3:00Z", None),
        ("2026-12-08T09:30:0Z", None),
        ("2026-12-8T09:30:00Z", None),
        ("2026-1-08T09:30:00Z", None),
        ("2026-12-08t09:30:00Z", None),
        ("2026-12-08 09:30:00Z", None),
        ("2026-12-08T09:30:00z", None),
        ("2026-12-08T24:00:00Z", None),
        ("2026-12-08T23:60:00Z", None),
        ("2026-12-08T23:59:60Z", None),
        ("2026-02-29T00:00:00Z", None),
        (
            "2024-02-29T00:00:00Z",
            Some((1709164800, 0, 0, "2024-02-29T00:00:00Z")),
        ),
        ("2026-04-31T00:00:00Z", None),
        ("2026-00-10T00:00:00Z", None),
        ("2026-13-10T00:00:00Z", None),
        ("2026-12-00T00:00:00Z", None),
        (
            "2026-12-08T09:30:00+24:00",
            Some((1796635800, 0, 86400, "2026-12-08T09:30:00+24:00")),
        ),
        (
            "2026-12-08T09:30:00+24:60",
            Some((1796632200, 0, 90000, "2026-12-08T09:30:00+25:00")),
        ),
        ("2026-12-08T09:30:00+25:00", None),
        ("2026-12-08T09:30:00+05:61", None),
        ("2026-12-08T09:30:00+0530", None),
        (
            "2026-12-08T09:30:00+05:30",
            Some((1796702400, 0, 19800, "2026-12-08T09:30:00+05:30")),
        ),
        ("2026-12-08T09:30:00+5:30", None),
        ("2026-12-08T09:30:00 +05:30", None),
        ("2026-12-08T09:30:00", None),
        ("2026-12-08", None),
        ("2026-12-08T09:30:00Zx", None),
        ("2026-12-08T09:30:00-03:00 ", None),
        (" 2026-12-08T09:30:00Z", None),
        (
            "0000-01-01T00:00:00Z",
            Some((-62167219200, 0, 0, "0000-01-01T00:00:00Z")),
        ),
        (
            "9999-12-30T21:59:59Z",
            Some((253402207199, 0, 0, "9999-12-30T21:59:59Z")),
        ),
        (
            "9999-12-30T22:00:00Z",
            Some((253402207200, 0, 0, "9999-12-30T22:00:00Z")),
        ),
        ("+2026-12-08T09:30:00Z", None),
        ("20261-12-08T09:30:00Z", None),
        ("2026-12-08T09:30:00.Z", None),
        ("2026-12-08T09:30:00.5", None),
        ("2026-12-08T09:30:00.", None),
        (
            "2026-12-08T09:30:00-03:06",
            Some((1796733360, 0, -11160, "2026-12-08T09:30:00-03:06")),
        ),
        (
            "2026-12-08T09:30:00.000Z",
            Some((1796722200, 0, 0, "2026-12-08T09:30:00Z")),
        ),
        ("", None),
        ("x", None),
        ("2026-12-08T09:30Z", None),
        ("2026-12-08T1:2:03Z", None),
        ("2026-12-08T001:02:03Z", None),
    ];

    /// Times as Unix seconds, nanoseconds and offset seconds, and what Go's `json.Marshal` gives
    /// for them (Go 1.27.5). 9999-12-31T23:59:59.999999999Z is left out: jiff cannot hold it.
    const TIMES: &[(i64, i32, i32, &str)] = &[
        (1796765400, 0, -10800, "\"2026-12-08T18:30:00-03:00\""),
        (
            1796765400,
            500000000,
            -10800,
            "\"2026-12-08T18:30:00.5-03:00\"",
        ),
        (
            1796765400,
            123456789,
            0,
            "\"2026-12-08T21:30:00.123456789Z\"",
        ),
        (
            1796765400,
            1,
            3600,
            "\"2026-12-08T22:30:00.000000001+01:00\"",
        ),
        (
            1796765400,
            100,
            20700,
            "\"2026-12-09T03:15:00.0000001+05:45\"",
        ),
        (1796765400, 0, 30, "\"2026-12-08T21:30:30+00:00\""),
        (1796765400, 0, -30, "\"2026-12-08T21:29:30+00:00\""),
        (1796765400, 0, -86340, "\"2026-12-07T21:31:00-23:59\""),
        (
            1796765400,
            0,
            86400,
            "error: json: error calling MarshalJSON for type *time.Time: timezone hour outside of range [0,23]",
        ),
        (
            1796765400,
            0,
            -86400,
            "error: json: error calling MarshalJSON for type *time.Time: timezone hour outside of range [0,23]",
        ),
        (-62135596800, 0, 0, "\"0001-01-01T00:00:00Z\""),
        (-62135596800, 0, -10800, "\"0000-12-31T21:00:00-03:00\""),
        (-62167219200, 0, 0, "\"0000-01-01T00:00:00Z\""),
        (
            -62167219201,
            0,
            0,
            "error: json: error calling MarshalJSON for type *time.Time: year outside of range [0,9999]",
        ),
        (0, 0, 0, "\"1970-01-01T00:00:00Z\""),
    ];

    #[test]
    fn json_times_match_go() {
        for (sec, nanos, offset, want) in TIMES {
            let t = Timestamp::new(*sec, *nanos)
                .unwrap()
                .to_zoned_datetime(TimeZone::fixed(Offset::from_seconds(*offset).unwrap()));
            let got = match format_json(Some(&t)) {
                Ok(s) => format!("\"{s}\""),
                Err(reason) => {
                    format!("error: json: error calling MarshalJSON for type *time.Time: {reason}")
                }
            };
            assert_eq!(got, *want, "({sec}, {nanos}, {offset})");
        }
    }

    #[test]
    fn json_zero_time_is_none() {
        assert_eq!(format_json(None).unwrap(), "0001-01-01T00:00:00Z");
        assert_eq!(parse_json("0001-01-01T00:00:00Z"), Ok(None));
        assert_eq!(parse_json("0001-01-01T00:00:00+00:00"), Ok(None));
        let t = parse_json("0000-12-31T21:00:00-03:00").unwrap().unwrap();
        assert_eq!(format_json(Some(&t)).unwrap(), "0000-12-31T21:00:00-03:00");
        assert!(parse_json("bad").is_err());
    }

    #[test]
    fn times_past_jiffs_range_read_as_none() {
        // Go reads this as 253402300799 seconds.
        assert_eq!(parse_rfc3339("9999-12-31T23:59:59Z"), None);
    }

    #[test]
    fn parse_and_format_match_go() {
        for (input, want) in PARSED {
            let got = parse_rfc3339(input).map(|t| {
                (
                    t.timestamp().as_second(),
                    t.timestamp().subsec_nanosecond(),
                    t.offset().seconds(),
                    format_rfc3339(&t),
                )
            });
            let want = want.map(|(s, n, o, f)| (s, n, o, f.to_owned()));
            assert_eq!(got, want, "parse_rfc3339({input:?})");
        }
    }
}

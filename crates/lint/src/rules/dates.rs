//! Dates of the front matter as `YYYY-MM-DD`, the one form every program
//! reads the same. A preference, like those of `preferences.rs`.

use mdi_markdown::front_matter::{self, Quotes, Value};

use crate::{Detail, Fix, Insert, Sink, doc::Doc};

/// Keys whose value is a date. In the others, only what looks like one is
/// told.
const KEYS: [&str; 8] = [
    "date",
    "created",
    "updated",
    "modified",
    "published",
    "lastmod",
    "due",
    "deadline",
];

/// What a value that is no `YYYY-MM-DD` should be.
#[derive(Debug, PartialEq)]
enum Found {
    /// This, in place of its first `len` bytes.
    Date { len: usize, new: String },
    /// `01/02/2027`: the day or the month first?
    Unclear,
    /// `2027-02-30`.
    NoSuchDay,
}

/// `None`: good, or not a date. A time may follow, and is left alone.
fn check(value: &str) -> Option<Found> {
    let len = value
        .find(|c: char| !c.is_ascii_digit() && !"-/.".contains(c))
        .unwrap_or(value.len());
    let (date, time) = value.split_at(len);
    if !time.is_empty() && !is_time(time) {
        return None;
    }
    let sign = date.find(['-', '/', '.'])?;
    let mut parts = date.split(&date[sign..sign + 1]);
    let (a, b, c) = (parts.next()?, parts.next()?, parts.next()?);
    let number = |s: &str| s.parse::<u32>().ok().filter(|_| s.len() <= 4);
    let (x, month, z) = (number(a)?, number(b)?, number(c)?);
    // Without a year of 4 digits: a version, or anything.
    let year_first = a.len() == 4;
    if parts.next().is_some() || b.len() > 2 || year_first == (c.len() == 4) {
        return None;
    }
    let (year, month, day) = match (year_first, x > 12, month > 12) {
        (true, ..) => (x, month, z),
        (false, true, _) => (z, month, x),
        (false, false, true) => (z, x, month),
        // The same both ways.
        (false, false, false) if x == month => (z, month, x),
        (false, false, false) => return Some(Found::Unclear),
    };
    if !(1..=12).contains(&month) || !(1..=days(year, month)).contains(&day) {
        return Some(Found::NoSuchDay);
    }
    let new = format!("{year:04}-{month:02}-{day:02}");
    (new != date).then_some(Found::Date { len, new })
}

/// `T10:30:00+01:00`, ` 10:30`.
fn is_time(s: &str) -> bool {
    let rest = s.trim_start_matches(['T', 't', ' ']);
    rest.len() < s.len()
        && rest.starts_with(|c: char| c.is_ascii_digit())
        && rest
            .chars()
            .all(|c| c.is_ascii_digit() || ":.+-Zz ".contains(c))
}

fn days(year: u32, month: u32) -> u32 {
    let leap = year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Starts with four digits, two and two: [`check`] has nothing against it.
fn is_date(value: &str) -> bool {
    let b = value.as_bytes();
    let digits = |range| b.get::<std::ops::Range<usize>>(range);
    let all = |range| digits(range).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let signs = b.get(4) == Some(&b'-') && b.get(7) == Some(&b'-');
    let end = value.get(10..).is_some_and(|t| t.is_empty() || is_time(t));
    signs && end && all(0..4) && all(5..7) && all(8..10)
}

pub(super) fn mdi006(doc: &Doc, sink: &mut Sink) {
    for field in front_matter::fields(doc.text).unwrap_or_default() {
        // Lists are seldom dates, and tags never.
        let Value::Text(scalar) = &field.value else {
            continue;
        };
        let key = &doc.text[field.key.clone()];
        if front_matter::is_tags(key) {
            continue;
        }
        let value = scalar.text(doc.text);
        let range = scalar.range.clone();
        let dated = KEYS.iter().any(|k| key.eq_ignore_ascii_case(k));
        // `2024.12.1`: a version, or an address.
        if !dated && value.contains('.') && !value.contains(['-', '/']) {
            continue;
        }
        match check(&value) {
            Some(Found::Date { len, new }) => {
                // The date only: its quotes and time stay. Escapes in it: told.
                let start = range.start + usize::from(scalar.quotes != Quotes::None);
                let fix = (doc.text.get(start..start + len) == value.get(..len))
                    .then(|| Fix::new(start..start + len, Insert::Text(new.as_str().into())));
                sink.report(range, Detail::Expected(new.into()), fix);
            }
            Some(Found::Unclear) => {
                let note = Detail::Note("day or month first? Write YYYY-MM-DD");
                sink.report(range, note, None);
            }
            Some(Found::NoSuchDay) => sink.report(range, Detail::Note("no such day"), None),
            None => {
                let nothing = matches!(&*value, "" | "~" | "null") || value.contains("{{");
                if dated && !nothing && !is_date(&value) {
                    sink.report(range, Detail::Note("not a date"), None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Config, fix_all, lint};

    /// `yaml` fixed, and how many are told.
    fn fixed(yaml: &str) -> (String, usize) {
        let config = Config::from_keys([("default", false), ("MDI006", true)]);
        let text = format!("---\n{yaml}\n---\n");
        let found = lint(&text, &config);
        let out = match fix_all(&found).compose(&text) {
            Some((span, new)) => format!("{}{new}{}", &text[..span.start], &text[span.end..]),
            None => text,
        };
        let out = out["---\n".len()..out.len() - "\n---\n".len()].to_string();
        (out, found.len())
    }

    #[test]
    fn dates() {
        for (yaml, out) in [
            ("date: 2027/1/5 # c", "date: 2027-01-05 # c"),
            ("any: 2027/01/05", "any: 2027-01-05"),
            ("due: 2027.01.05", "due: 2027-01-05"),
            ("date: '2027-1-5'", "date: '2027-01-05'"),
            ("date: 25/12/2027", "date: 2027-12-25"),
            ("date: 12/25/2027", "date: 2027-12-25"),
            ("date: 03.03.2027", "date: 2027-03-03"),
            ("date: 2027/1/5 10:30", "date: 2027-01-05 10:30"),
        ] {
            assert_eq!(fixed(yaml), (out.to_string(), 1), "{yaml}");
        }
    }

    #[test]
    fn told_only() {
        for yaml in [
            "any: 01/02/2027",
            "any: 2027-02-29",
            "any: 2027-13-01",
            "date: 5 January 2027",
            "Created: 01/02/27",
            "date: 2027-01",
            "date: 20270105",
        ] {
            assert_eq!(fixed(yaml), (yaml.to_string(), 1), "{yaml}");
        }
    }

    #[test]
    fn good() {
        for yaml in [
            "date: 2027-01-05",
            "date: \"2028-02-29\"",
            "date: 2027-01-05T10:30:00+01:00",
            "date: 2027-01-05 10:30:00",
            "date:",
            "date: ''",
            "date: null",
            "date: \"{{date}}\"",
            "version: 1.2.3",
            "version: 2024.12.1",
            "version: 2024.1.0",
            "ip: 10.10.2024",
            "phone: 01.02.03.04.05",
            "years: 2026-2027",
            "path: 2027/01/notes",
            "title: 2027/1/5 a day",
            "tags: 2027/1/5",
            "n: é",
        ] {
            assert_eq!(fixed(yaml), (yaml.to_string(), 0), "{yaml}");
        }
    }
}

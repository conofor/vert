//! The dictionary: entries, the on-disk format, and the memory-mapped index.
//!
//! A dictionary component of a language pair holds the entries of both
//! languages in one index. Entries of the first language (`from`) carry
//! translations into the second; entries of the second language have glosses
//! in the first language and their inflected forms, and the translations of
//! the first-language entries double as an index from the second language
//! back to them.
//!
//! [`format`] describes the files, [`index::write`] produces them and
//! [`Index`] reads them.

pub mod format;
pub mod index;

pub use format::{
    Entry, Example, FORMAT, Form, Meta, Pos, Sense, Translation, files, keys, normalize, unaccented,
};
pub use index::{DictError, Index, write};

/// Today's date as `YYYY-MM-DD`, from the system clock.
pub fn today() -> Option<String> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// The civil date `days` after 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(20_810), (2026, 12, 23));
    }
}

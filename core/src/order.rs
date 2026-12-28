//! What files can be sorted by.

use serde::{Deserialize, Serialize};
use std::fs::Metadata;
use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    #[default]
    Name,
    Modified,
    Created,
    Size,
}

/// Names go from A to Z, dates from new to old, and sizes from large to small. Or the other way round.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    pub by: By,
    pub reversed: bool,
}

impl Order {
    /// What to sort a file by before its name. What is not known comes last in both directions.
    pub fn key(self, about: &Details) -> u64 {
        let key = match self.by {
            By::Name => return 0,
            By::Modified => about.modified,
            By::Created => about.created,
            By::Size => about.size,
        };
        if key == UNKNOWN || self.reversed {
            key
        } else {
            UNKNOWN - 1 - key
        }
    }
}

const UNKNOWN: u64 = u64::MAX;

/// As numbers that sort like what they stand for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Details {
    size: u64,
    modified: u64,
    created: u64,
}

impl Default for Details {
    fn default() -> Self {
        Details { size: UNKNOWN, modified: UNKNOWN, created: UNKNOWN }
    }
}

impl Details {
    pub fn of(file: &Metadata) -> Self {
        // Times before 1970 come before all others.
        let sortable = |micros: i64| (micros as u64 ^ (1 << 63)).min(UNKNOWN - 1);
        let key = |time: io::Result<SystemTime>| time.ok().and_then(micros).map_or(UNKNOWN, sortable);
        Details { size: file.len().min(UNKNOWN - 1), modified: key(file.modified()), created: key(file.created()) }
    }

    pub fn is_known(&self) -> bool {
        self.size != UNKNOWN
    }
}

/// Microseconds since 1970, or before it. `None` if the time is not known, or so far away that it cannot be real.
pub fn micros(time: SystemTime) -> Option<i64> {
    /// Zero on Windows, the beginning of 1601.
    const NONE: i64 = -11_644_473_600_000_000;
    let micros = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_micros()).ok()?,
        Err(before) => -i64::try_from(before.duration().as_micros()).ok()?,
    };
    (micros != NONE).then_some(micros)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn times_are_known_or_not() {
        let at = |seconds: i64| match u64::try_from(seconds) {
            Ok(after) => UNIX_EPOCH + Duration::from_secs(after),
            Err(_) => UNIX_EPOCH - Duration::from_secs(seconds.unsigned_abs()),
        };
        assert_eq!(micros(at(0)), Some(0));
        assert_eq!(micros(at(-1)), Some(-1_000_000));
        // Zero on Windows. A second later is a real date.
        assert_eq!(micros(at(-11_644_473_600)), None);
        assert_eq!(micros(at(-11_644_473_599)), Some(-11_644_473_599_000_000));
        assert_eq!(micros(at(253_402_300_800)), Some(253_402_300_800_000_000));
        #[cfg(unix)]
        assert_eq!((micros(at(i64::MAX)), micros(at(-i64::MAX))), (None, None));
    }

    #[test]
    fn what_is_not_known_is_last_in_both_directions() {
        for by in [By::Modified, By::Created, By::Size] {
            for reversed in [false, true] {
                let order = Order { by, reversed };
                let [small, large] = [0, UNKNOWN - 1].map(|n| order.key(&Details { size: n, modified: n, created: n }));
                assert_eq!(small < large, reversed);
                assert!(small.max(large) < order.key(&Details::default()));
            }
        }
        assert!(!Details::default().is_known());
    }

    #[test]
    fn an_order_is_written_as_text() {
        let read = |text| serde_json::from_str::<Order>(text).unwrap();
        assert_eq!(read("{}"), Order::default());
        let order = Order { by: By::Created, reversed: true };
        assert_eq!(serde_json::to_string(&order).unwrap(), r#"{"by":"created","reversed":true}"#);
        assert_eq!(read(r#"{"by":"created","reversed":true}"#), order);
    }
}

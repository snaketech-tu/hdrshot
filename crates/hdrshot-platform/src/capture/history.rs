//! The last screenshots taken and how each went, kept in memory for bug
//! reports: a problem such as a black capture can then be reported with
//! what happened, without turning on logging first. Nothing is written to
//! disk; the list empties when the app or command closes.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use super::Taken;

/// How many screenshots are remembered.
pub const MAX: usize = 20;

/// One screenshot attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub when: SystemTime,
    /// "shortcut" (also the camera button and the tray) or "region".
    pub how: &'static str,
    /// What happened: where it went and what it shows, or why not.
    pub outcome: String,
    /// How often the capture came back only black and was taken again.
    pub black_retries: u32,
}

static RECORDS: Mutex<VecDeque<Record>> = Mutex::new(VecDeque::new());
static BLACK_RETRIES: AtomicU32 = AtomicU32::new(0);

/// Notes that a capture came back only black and is taken again.
#[cfg_attr(not(windows), allow(dead_code, reason = "used by the Windows capture"))]
pub(crate) fn black_retry() {
    BLACK_RETRIES.fetch_add(1, Ordering::Relaxed);
}

/// Forgets the black captures of a screenshot that was cancelled, as a
/// region not picked, so the next one doesn't count them.
pub(crate) fn cancelled() {
    BLACK_RETRIES.store(0, Ordering::Relaxed);
}

/// Remembers how the screenshot `taken` went.
pub(crate) fn add(how: &'static str, taken: &Taken) {
    let outcome = match taken {
        // Its file is deleted once copied.
        Ok(shot) if shot.clipboard_only => format!(
            "took {:?} of {} to copy, HDR {}",
            shot.area,
            shot.game,
            if shot.hdr { "on" } else { "off" }
        ),
        Ok(shot) => format!(
            "saved {:?} of {}, HDR {}, {}",
            shot.area,
            shot.game,
            if shot.hdr { "on" } else { "off" },
            shot.path.file_name().unwrap_or_default().to_string_lossy()
        ),
        Err(e) => format!("not saved: {e}"),
    };
    let record = Record {
        when: SystemTime::now(),
        how,
        outcome,
        black_retries: BLACK_RETRIES.swap(0, Ordering::Relaxed),
    };
    let mut records = RECORDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if records.len() == MAX {
        records.pop_front();
    }
    records.push_back(record);
}

/// The screenshots remembered, oldest first.
pub fn records() -> Vec<Record> {
    let records = RECORDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    records.iter().cloned().collect()
}

/// The records as lines for a bug report, newest last, with the time as
/// seconds ago.
pub fn lines() -> Vec<String> {
    let now = SystemTime::now();
    records()
        .into_iter()
        .map(|r| {
            let ago = now.duration_since(r.when).map_or(0, |d| d.as_secs());
            let retries = match r.black_retries {
                0 => String::new(),
                n => format!(" (black, taken again {n}×)"),
            };
            format!("{ago} s ago, {}: {}{retries}", r.how, r.outcome)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests share the records.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    #[test]
    fn a_cancelled_screenshot_leaves_no_retries() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        black_retry();
        cancelled();
        add("region", &Err("next".into()));
        assert_eq!(records().last().unwrap().black_retries, 0);
    }

    #[test]
    fn keeps_the_last_screenshots() {
        let _one = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for i in 0..MAX + 3 {
            if i == MAX + 2 {
                black_retry();
            }
            add("shortcut", &Err(format!("try {i}")));
        }
        let records = records();
        assert_eq!(records.len(), MAX);
        assert_eq!(records[0].outcome, "not saved: try 3");
        assert_eq!(records[MAX - 1].black_retries, 1);
        let lines = lines();
        assert!(
            lines[MAX - 1].ends_with("not saved: try 22 (black, taken again 1×)"),
            "{}",
            lines[MAX - 1]
        );
    }
}

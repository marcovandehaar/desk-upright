//! Statistics (spec §9): time Upright vs Slouching and buzzes, per local calendar day, kept forever.

use std::collections::BTreeMap;

use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DayRecord {
    pub date: NaiveDate,
    pub upright_s: f64,
    pub slouch_s: f64,
    pub buzzes: u32,
}

impl DayRecord {
    pub fn empty(date: NaiveDate) -> Self {
        Self { date, upright_s: 0.0, slouch_s: 0.0, buzzes: 0 }
    }

    /// The day's counted time, Upright and Slouching together.
    pub fn total_s(&self) -> f64 {
        self.upright_s + self.slouch_s
    }

    /// How the counted time splits into Upright and Slouching, as fractions; none for an empty day.
    pub fn shares(&self) -> (f64, f64) {
        match self.total_s() {
            t if t > 0.0 => (self.upright_s / t, self.slouch_s / t),
            _ => (0.0, 0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted {
    Upright,
    Slouching,
}

#[derive(Clone, Debug, Default)]
pub struct Statistics {
    days: BTreeMap<NaiveDate, DayRecord>,
}

impl Statistics {
    pub fn day(&self, date: NaiveDate) -> DayRecord {
        self.days.get(&date).copied().unwrap_or(DayRecord::empty(date))
    }

    /// Credit `secs` of `kind` ending at `end`, split at local midnight.
    pub fn credit(&mut self, kind: Counted, end: NaiveDateTime, secs: f64) {
        let mut start = end - chrono::Duration::microseconds((secs * 1e6).round() as i64);
        while start < end {
            let next_midnight = (start.date() + chrono::Days::new(1)).and_hms_opt(0, 0, 0).expect("midnight");
            let stop = end.min(next_midnight);
            let here = (stop - start).num_microseconds().unwrap_or(0) as f64 / 1e6;
            let rec = self.record(start.date());
            match kind {
                Counted::Upright => rec.upright_s += here,
                Counted::Slouching => rec.slouch_s += here,
            }
            start = stop;
        }
    }

    /// The seven days ending with `today`, oldest first.
    pub fn week(&self, today: NaiveDate) -> Vec<DayRecord> {
        (0..7u64).rev().map(|back| self.day(today - chrono::Days::new(back))).collect()
    }

    pub fn from_records(records: Vec<DayRecord>) -> Self {
        Self { days: records.into_iter().map(|r| (r.date, r)).collect() }
    }

    /// Every day on record, oldest first.
    pub fn records(&self) -> Vec<DayRecord> {
        self.days.values().copied().collect()
    }

    pub fn add_buzz(&mut self, date: NaiveDate) {
        self.record(date).buzzes += 1;
    }

    fn record(&mut self, date: NaiveDate) -> &mut DayRecord {
        self.days.entry(date).or_insert_with(|| DayRecord::empty(date))
    }
}

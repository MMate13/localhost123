//! Attendance and pay: what was worked, and what it is worth.
use crate::error::{fail, Res};
use crate::schedule::{planned_minutes, shifts_between, span};
use crate::store::*;
use crate::util::*;
use serde::{Deserialize, Serialize};

const MAX_WAGE: u64 = 100_000_000_000;
const MAX_WEEK: u32 = 7 * 24 * 60;

#[derive(Deserialize)]
pub struct RateInput {
    /// The first day it applies to; from the very start if missing.
    pub from: Option<String>,
    /// In hundredths of the currency. None falls back to the default wage.
    pub wage: Option<u64>,
}

/// Makes `input` the wage from its first day on, replacing any later changes.
pub fn set_rate(history: &mut Vec<Rate>, input: RateInput) -> Res<()> {
    let from = input.from.unwrap_or_else(|| "1970-01-01".into());
    day_number(&from)?;
    if input.wage.is_some_and(|w| w > MAX_WAGE) {
        return Err(fail(400, "That wage is too high."));
    }
    history.retain(|r| r.from < from);
    if history.last().and_then(|r| r.wage) != input.wage {
        history.push(Rate { from, wage: input.wage });
    }
    Ok(())
}

fn in_force(history: &[Rate], date: &str) -> Option<u64> {
    history.iter().rev().find(|r| r.from.as_str() <= date)?.wage
}

/// The hourly wage for a shift on `date`: the person's own, else the default.
pub fn wage_on(u: &User, s: &Settings, date: &str) -> Option<u64> {
    in_force(&u.wages, date).or_else(|| in_force(&s.wages, date))
}

pub fn valid_max(minutes: Option<u32>) -> Res<Option<u32>> {
    if minutes.is_some_and(|m| m > MAX_WEEK) {
        return Err(fail(400, "A week has only 168 hours."));
    }
    Ok(minutes)
}

pub fn worked_minutes(s: &Shift) -> Res<i64> {
    Ok(match s.outcome {
        Outcome::Completed => planned_minutes(s)?,
        Outcome::Unfinished => s.worked as i64,
        Outcome::Absent => 0,
    })
}

#[derive(Deserialize)]
pub struct Mark {
    pub outcome: Outcome,
    /// Minutes worked, for an unfinished shift.
    #[serde(default)]
    pub worked: u32,
}

/// Records how a shift went. `now` is local time in minutes since 1970.
pub fn mark(tx: &impl WriteTx, id: u64, m: Mark, now: i64) -> Res<()> {
    let mut s: Shift = tx.get(SHIFTS, id)?.ok_or_else(|| fail(404, "That shift no longer exists."))?;
    let (start, end) = span(&s.date, &s.start, &s.end)?;
    if start > now {
        return Err(fail(409, "This shift hasn’t started yet."));
    }
    if m.outcome == Outcome::Unfinished && m.worked as i64 >= end - start {
        return Err(fail(400, format!("The whole shift is {}. Enter fewer hours, or mark it as completed.", hours_text(end - start))));
    }
    s.outcome = m.outcome;
    s.worked = if m.outcome == Outcome::Unfinished { m.worked } else { 0 };
    tx.put(SHIFTS, id, &s)
}

#[derive(Serialize)]
pub struct PaidShift {
    #[serde(flatten)]
    pub shift: Shift,
    pub minutes: i64,
    pub wage: Option<u64>,
    pub pay: Option<u64>,
}

#[derive(Serialize)]
pub struct PersonPay {
    pub id: u64,
    pub name: String,
    pub position: String,
    pub color: u8,
    pub minutes: i64,
    /// Without the shifts that have no wage.
    pub pay: u64,
    pub shifts: Vec<PaidShift>,
}

#[derive(Serialize)]
pub struct Report {
    pub people: Vec<PersonPay>,
    /// Shifts in the period that haven't ended, and so aren't counted.
    pub ahead: usize,
}

/// Hours and pay for the shifts that start in the period and ended before `now`.
pub fn report(tx: &impl Tx, from: &str, to: &str, now: i64) -> Res<Report> {
    let (a, b) = (day_number(from)?, day_number(to)?);
    if b < a {
        return Err(fail(400, "The last day is before the first day."));
    }
    if b - a > 366 {
        return Err(fail(400, "Pick a period of at most a year."));
    }
    let settings = tx.settings()?;
    let shifts = shifts_between(tx, a, b)?;
    let mut out = Report { people: vec![], ahead: 0 };
    for u in tx.all::<User>(USERS)? {
        let mut p = PersonPay { id: u.id, name: u.name.clone(), position: u.position.clone(), color: u.color, minutes: 0, pay: 0, shifts: vec![] };
        for s in shifts.iter().filter(|s| s.user == u.id) {
            if span(&s.date, &s.start, &s.end)?.1 > now {
                out.ahead += 1;
                continue;
            }
            let minutes = worked_minutes(s)?;
            let wage = wage_on(&u, &settings, &s.date);
            // Rounded per shift, so the lines always add up to the total.
            let pay = wage.map(|w| (w * minutes as u64 + 30) / 60);
            p.minutes += minutes;
            p.pay += pay.unwrap_or(0);
            p.shifts.push(PaidShift { shift: s.clone(), minutes, wage, pay });
        }
        p.shifts.sort_by(|x, y| (&x.shift.date, &x.shift.start).cmp(&(&y.shift.date, &y.shift.start)));
        if !p.shifts.is_empty() || (u.active && u.scheduled) {
            out.people.push(p);
        }
    }
    out.people.sort_by_key(|p| p.name.to_lowercase());
    Ok(out)
}

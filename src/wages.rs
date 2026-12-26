//! Attendance and pay: what was worked, and what it is worth.
use crate::bonuses::{self, BonusLine};
use crate::error::{fail, Res};
use crate::schedule::{max_minutes, monday, planned_minutes, shifts_between, span};
use crate::store::*;
use crate::taxes::{self, TakeHome};
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_WAGE: u64 = 100_000_000_000;
const MAX_WEEK: u32 = 7 * 24 * 60;
/// Minutes of unpaid break in every shift worked.
pub const BREAK: i64 = 30;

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

/// Time at work, breaks included.
fn worked_minutes(s: &Shift) -> Res<i64> {
    Ok(match s.outcome {
        Outcome::Completed => planned_minutes(s)?,
        Outcome::Unfinished => s.worked as i64,
        Outcome::Absent => 0,
    })
}

/// Paid time, and the unpaid break that was taken off.
pub fn paid_minutes(s: &Shift) -> Res<(i64, i64)> {
    let worked = worked_minutes(s)?;
    let off = BREAK.min(worked);
    Ok((worked - off, off))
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
    /// Paid time: what was worked, less the break.
    pub minutes: i64,
    pub break_minutes: i64,
    pub wage: Option<u64>,
    pub pay: Option<u64>,
}

#[derive(Serialize)]
pub struct PersonPay {
    pub id: u64,
    pub name: String,
    pub position: String,
    pub color: u8,
    /// Paid time, less the breaks.
    pub minutes: i64,
    pub break_minutes: i64,
    /// Bonuses included, but without the shifts that have no wage.
    pub pay: u64,
    pub bonus: u64,
    pub bonuses: Vec<BonusLine>,
    /// The times without bonuses that touch the period.
    pub denials: Vec<Denial>,
    /// None if no taxes are worked out for this person.
    pub take_home: Option<TakeHome>,
    /// The weeks in the period with more hours than the maximum.
    pub over: Vec<LongWeek>,
    pub shifts: Vec<PaidShift>,
}

/// Like on the schedule, this is the whole week with everything planned in it.
#[derive(Debug, PartialEq, Serialize)]
pub struct LongWeek {
    pub from: String,
    pub minutes: i64,
    pub max: i64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct OldRates {
    pub year: i64,
    pub used: i64,
}

#[derive(Serialize)]
pub struct Report {
    pub people: Vec<PersonPay>,
    /// Shifts in the period that haven't ended, and so aren't counted.
    pub ahead: usize,
    /// Years without tax rates, and the year whose rates were used.
    pub old_rates: Vec<OldRates>,
    pub notes: Vec<&'static str>,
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
    let years = taxes::years(&settings);
    // Whole weeks, for the maximum hours, and everything that counts for a bonus.
    let mut first = monday(a);
    for r in &settings.bonus.rules {
        first = first.min(day_number(&r.from)?);
    }
    let shifts = shifts_between(tx, first, monday(b) + 6)?;
    let given: Vec<Bonus> = tx.all::<Bonus>(BONUSES)?.into_iter().filter(|x| x.date.as_str() >= from && x.date.as_str() <= to).collect();
    let mut out = Report { people: vec![], ahead: 0, old_rates: vec![], notes: vec![] };
    for u in tx.all::<User>(USERS)? {
        let mut p = PersonPay { id: u.id, name: u.name.clone(), position: u.position.clone(), color: u.color, minutes: 0, break_minutes: 0, pay: 0, bonus: 0, bonuses: vec![], denials: vec![], take_home: None, over: vec![], shifts: vec![] };
        let mut weeks: BTreeMap<i64, i64> = BTreeMap::new();
        let mut months: BTreeMap<&str, u64> = BTreeMap::new();
        let mut worked: Vec<(&str, i64)> = vec![];
        for s in shifts.iter().filter(|s| s.user == u.id) {
            let (minutes, break_minutes) = paid_minutes(s)?;
            let (day, ended) = (day_number(&s.date)?, span(&s.date, &s.start, &s.end)?.1 <= now);
            if day >= monday(a) {
                *weeks.entry(monday(day)).or_default() += minutes;
            }
            if ended && day <= b {
                worked.push((&s.date, minutes));
            }
            if s.date.as_str() < from || s.date.as_str() > to {
                continue;
            }
            if !ended {
                out.ahead += 1;
                continue;
            }
            let wage = wage_on(&u, &settings, &s.date);
            // Rounded per shift, so the lines always add up to the total.
            let pay = wage.map(|w| (w * minutes as u64 + 30) / 60);
            p.minutes += minutes;
            p.break_minutes += break_minutes;
            p.pay += pay.unwrap_or(0);
            *months.entry(&s.date[..7]).or_default() += pay.unwrap_or(0);
            p.shifts.push(PaidShift { shift: s.clone(), minutes, break_minutes, wage, pay });
        }
        let denials = bonuses::denials_of(tx, u.id)?;
        p.bonuses = bonuses::lines(&settings.bonus.rules, from, &worked, given.iter().filter(|x| x.user == u.id), &denials, |date, amount| {
            p.bonus += amount;
            *months.entry(&date[..7]).or_default() += amount;
        });
        p.pay += p.bonus;
        p.denials = denials.into_iter().filter(|d| d.from.as_str() <= to && d.to.as_deref().is_none_or(|t| t >= from)).collect();
        if let Some(max) = max_minutes(tx, &u)? {
            p.over = weeks.into_iter().filter(|w| w.1 > max).map(|(m, minutes)| LongWeek { from: date_string(m), minutes, max }).collect();
        }
        if taxes::country_of(&u, &settings) == Country::Hungary {
            let mut sum = TakeHome::default();
            for (month, gross) in months {
                let year = month[..4].parse().unwrap_or(0);
                let rules = taxes::rules(&years, year);
                let t = taxes::take_home(gross, &u.tax, month, rules);
                sum.income_tax += t.income_tax;
                sum.contribution += t.contribution;
                sum.net += t.net;
                let old = OldRates { year, used: rules.year };
                if old.year != old.used && !out.old_rates.contains(&old) {
                    out.old_rates.push(old);
                }
                if let Some(n) = taxes::note_for(&settings, rules.year).filter(|n| !out.notes.contains(n)) {
                    out.notes.push(n);
                }
            }
            p.take_home = Some(sum);
        }
        p.shifts.sort_by(|x, y| (&x.shift.date, &x.shift.start).cmp(&(&y.shift.date, &y.shift.start)));
        if !p.shifts.is_empty() || !p.bonuses.is_empty() || (u.active && u.scheduled) {
            out.people.push(p);
        }
    }
    out.people.sort_by_key(|p| p.name.to_lowercase());
    Ok(out)
}

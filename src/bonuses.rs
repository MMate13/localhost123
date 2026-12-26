//! Bonuses: automatic ones after a number of hours, ones given by hand, and the
//! times in which a person gets none.
use crate::error::{fail, Res};
use crate::store::*;
use crate::util::*;
use crate::wages::MAX_WAGE;
use serde::{Deserialize, Serialize};

const COMMENT: usize = 200;

fn valid_amount(amount: u64) -> Res<()> {
    match amount {
        0 => Err(fail(400, "Enter the amount of the bonus.")),
        a if a > MAX_WAGE => Err(fail(400, "That bonus is too high.")),
        _ => Ok(()),
    }
}

fn valid_period(from: &str, to: Option<&str>) -> Res<()> {
    let first = day_number(from)?;
    if to.map(day_number).transpose()?.is_some_and(|last| last < first) {
        return Err(fail(400, "The last day is before the first day."));
    }
    Ok(())
}

fn within(date: &str, from: &str, to: Option<&str>) -> bool {
    from <= date && to.is_none_or(|t| date <= t)
}

/// Saves the automatic bonuses and the ready-made comments.
pub fn save_settings(tx: &impl WriteTx, mut b: BonusSettings) -> Res<()> {
    if b.rules.len() > 20 {
        return Err(fail(400, "Set up at most 20 automatic bonuses."));
    }
    for r in &b.rules {
        valid_amount(r.amount)?;
        valid_period(&r.from, r.to.as_deref())?;
        if !(60..=600_000).contains(&r.minutes) {
            return Err(fail(400, "A bonus can come after every 1 to 10,000 hours."));
        }
    }
    for list in [&mut b.comments, &mut b.denials] {
        let mut kept: Vec<String> = vec![];
        for c in list.iter().map(|c| line(c, COMMENT)).filter(|c| !c.is_empty()) {
            if !kept.contains(&c) {
                kept.push(c);
            }
        }
        if kept.len() > 50 {
            return Err(fail(400, "Keep at most 50 ready-made comments."));
        }
        *list = kept;
    }
    let mut s = tx.settings()?;
    s.bonus = b;
    tx.put_named("settings", &s)
}

#[derive(Deserialize)]
pub struct BonusInput {
    pub user: u64,
    pub date: String,
    pub amount: u64,
    pub comment: String,
}

/// Gives a bonus by hand, or changes bonus `edit`.
pub fn save(tx: &impl WriteTx, by: &User, i: BonusInput, edit: Option<u64>) -> Res<()> {
    let u = tx.user(i.user)?;
    day_number(&i.date)?;
    valid_amount(i.amount)?;
    let comment = required(&i.comment, COMMENT, "The comment")?;
    if let Some(d) = denial_on(&denials_of(tx, u.id)?, &i.date) {
        return Err(fail(409, format!("{} gets no bonuses on {}: {}", u.name, i.date, d.comment)));
    }
    let id = match edit {
        Some(id) => tx.get::<Bonus>(BONUSES, id)?.ok_or_else(|| fail(404, "That bonus no longer exists."))?.id,
        None => tx.next_id()?,
    };
    tx.put(BONUSES, id, &Bonus { id, user: u.id, date: i.date, amount: i.amount, comment, by: by.name.clone() })
}

#[derive(Deserialize)]
pub struct DenialInput {
    pub user: u64,
    pub from: String,
    /// The last day; until further notice if missing.
    pub to: Option<String>,
    pub comment: String,
}

/// Denies a person bonuses for a time, or changes denial `edit`.
pub fn deny(tx: &impl WriteTx, by: &User, i: DenialInput, edit: Option<u64>) -> Res<()> {
    let u = tx.user(i.user)?;
    valid_period(&i.from, i.to.as_deref())?;
    let comment = required(&i.comment, COMMENT, "The comment")?;
    let id = match edit {
        Some(id) => tx.get::<Denial>(DENIALS, id)?.ok_or_else(|| fail(404, "That entry no longer exists."))?.id,
        None => tx.next_id()?,
    };
    let apart = |d: &Denial| i.to.as_deref().is_some_and(|t| t < d.from.as_str()) || d.to.as_ref().is_some_and(|t| *t < i.from);
    if let Some(d) = denials_of(tx, u.id)?.iter().find(|d| d.id != id && !apart(d)) {
        return Err(fail(409, format!("{} already gets no bonuses from {}: {}", u.name, d.from, d.comment)));
    }
    tx.put(DENIALS, id, &Denial { id, user: u.id, from: i.from, to: i.to, comment, by: by.name.clone() })
}

pub fn denials_of(tx: &impl Tx, user: u64) -> Res<Vec<Denial>> {
    Ok(tx.all::<Denial>(DENIALS)?.into_iter().filter(|d| d.user == user).collect())
}

fn denial_on<'a>(denials: &'a [Denial], date: &str) -> Option<&'a Denial> {
    denials.iter().find(|d| within(date, &d.from, d.to.as_deref()))
}

/// Deletes everything about a person, with their account.
pub fn forget(tx: &impl WriteTx, user: u64) -> Res<()> {
    for b in tx.all::<Bonus>(BONUSES)?.iter().filter(|b| b.user == user) {
        tx.del(BONUSES, b.id)?;
    }
    for d in denials_of(tx, user)? {
        tx.del(DENIALS, d.id)?;
    }
    Ok(())
}

/// The days on which an automatic bonus was reached, and how many times. `worked`
/// holds the date and paid minutes of each shift, in order.
fn reached<'a>(rule: &BonusRule, worked: &[(&'a str, i64)]) -> Vec<(&'a str, u64)> {
    let (every, mut month, mut sum) = (rule.minutes as i64, "", 0);
    let mut out = vec![];
    for (date, minutes) in worked.iter().filter(|w| within(w.0, &rule.from, rule.to.as_deref())) {
        if rule.monthly && date[..7] != *month {
            (month, sum) = (&date[..7], 0);
        }
        let before = sum / every;
        sum += minutes;
        if sum / every > before {
            out.push((*date, (sum / every - before) as u64));
        }
    }
    out
}

#[derive(Debug, PartialEq, Serialize)]
pub struct BonusLine {
    /// Only bonuses given by hand have one.
    pub id: Option<u64>,
    /// For an automatic bonus, the last day it was reached in the period.
    pub date: String,
    pub times: u64,
    pub amount: u64,
    pub comment: String,
    pub by: String,
    /// Why it isn't paid, if so.
    pub denied: Option<String>,
}

/// A person's bonuses from day `from` on. `worked` and `given` end with the period.
/// Those that are paid also go to `pay`, with their date.
pub fn lines<'a>(rules: &[BonusRule], from: &str, worked: &[(&'a str, i64)], given: impl Iterator<Item = &'a Bonus>, denials: &[Denial], mut pay: impl FnMut(&'a str, u64)) -> Vec<BonusLine> {
    let mut out: Vec<BonusLine> = vec![];
    for rule in rules {
        let mut own: Vec<BonusLine> = vec![];
        for (date, times) in reached(rule, worked).into_iter().filter(|r| r.0 >= from) {
            let (amount, denied) = (rule.amount * times, denial_on(denials, date).map(|d| d.comment.clone()));
            if denied.is_none() {
                pay(date, amount);
            }
            match own.iter_mut().find(|l| l.denied == denied) {
                Some(l) => (l.date, l.times, l.amount) = (date.into(), l.times + times, l.amount + amount),
                None => own.push(BonusLine { id: None, date: date.into(), times, amount, comment: format!("After every {} of work", hours_text(rule.minutes as i64)), by: String::new(), denied }),
            }
        }
        out.extend(own);
    }
    for b in given {
        let denied = denial_on(denials, &b.date).map(|d| d.comment.clone());
        if denied.is_none() {
            pay(&b.date, b.amount);
        }
        out.push(BonusLine { id: Some(b.id), date: b.date.clone(), times: 1, amount: b.amount, comment: b.comment.clone(), by: b.by.clone(), denied });
    }
    out.sort_by(|x, y| x.date.cmp(&y.date));
    out
}

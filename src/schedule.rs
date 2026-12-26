//! Shifts and holiday requests.
use crate::error::{ask, fail, Res};
use crate::mail::notify;
use crate::store::*;
use crate::util::*;
use crate::wages::paid_minutes;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MAX_RANGE: i64 = 62;

fn days(from: &str, to: &str) -> Res<(i64, i64)> {
    let (a, b) = (day_number(from)?, day_number(to)?);
    if b < a {
        return Err(fail(400, "The last day is before the first day."));
    }
    Ok((a, b))
}

pub fn shifts_between(tx: &impl Tx, first: i64, last: i64) -> Res<Vec<Shift>> {
    tx.list(SHIFTS, ((first.max(0) as u64) << 32, ((last + 1).max(0) as u64) << 32))
}

/// Start and end in minutes since 1970; an end at or before the start is the next day.
pub fn span(date: &str, start: &str, end: &str) -> Res<(i64, i64)> {
    let (day, s, e) = (day_number(date)? * 1440, minutes(start)?, minutes(end)?);
    if s == e {
        return Err(fail(400, "The shift starts and ends at the same time."));
    }
    Ok((day + s, day + if e > s { e } else { e + 1440 }))
}

pub fn planned_minutes(s: &Shift) -> Res<i64> {
    span(&s.date, &s.start, &s.end).map(|(a, b)| b - a)
}

/// The Monday of a day's week.
pub fn monday(day: i64) -> i64 {
    day - (day + 3).rem_euclid(7)
}

/// Minutes one person works in the week starting on `monday`, without the breaks.
fn week_minutes(tx: &impl Tx, user: u64, monday: i64) -> Res<i64> {
    shifts_between(tx, monday, monday + 6)?.iter().filter(|s| s.user == user).map(|s| Ok(paid_minutes(s)?.0)).sum()
}

pub fn max_minutes(tx: &impl Tx, u: &User) -> Res<Option<i64>> {
    Ok(match u.max_minutes {
        Some(m) => Some(m),
        None => tx.settings()?.max_minutes,
    }
    .map(i64::from))
}

#[derive(Deserialize)]
pub struct ShiftInput {
    pub user: u64,
    /// One shift is created on each date.
    pub dates: Vec<String>,
    pub start: String,
    pub end: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub color: u8,
    /// Agree to go over the person's maximum weekly hours.
    #[serde(default)]
    pub over_max: bool,
}

/// Why this shift can't be planned, if so.
fn clash(tx: &impl Tx, u: &User, date: &str, start: &str, end: &str, ignore: Option<u64>) -> Res<Option<String>> {
    let (s, e) = span(date, start, end)?;
    let day = day_number(date)?;
    for h in tx.all::<Holiday>(HOLIDAYS)? {
        if h.user == u.id && h.status == Status::Approved && (day_number(&h.from)?..=day_number(&h.to)?).contains(&day) {
            return Ok(Some(format!("{} is on holiday on {date}.", u.name)));
        }
    }
    for x in shifts_between(tx, day - 1, day + 1)? {
        if x.user == u.id && Some(x.id) != ignore {
            let (xs, xe) = span(&x.date, &x.start, &x.end)?;
            if s < xe && xs < e {
                return Ok(Some(format!("{} already works {}–{} on {}.", u.name, x.start, x.end, x.date)));
            }
        }
    }
    Ok(None)
}

fn insert_shift(tx: &impl WriteTx, mut s: Shift) -> Res<()> {
    // The id doubles as the storage key, so it starts with the day.
    s.id = (day_number(&s.date)? as u64) << 32 | (tx.next_id()? & 0xffff_ffff);
    tx.put(SHIFTS, s.id, &s)
}

/// Creates shifts, or replaces shift `edit`. All dates are planned or none.
pub fn save_shift(tx: &impl WriteTx, input: ShiftInput, edit: Option<u64>) -> Res<()> {
    let u = tx.user(input.user)?;
    if !u.active || !u.scheduled {
        return Err(fail(400, format!("{} is not on the schedule.", u.name)));
    }
    if input.dates.is_empty() || input.dates.len() > MAX_RANGE as usize {
        return Err(fail(400, "Pick at least one day."));
    }
    let mut weeks = HashMap::new();
    for date in &input.dates {
        let m = monday(day_number(date)?);
        weeks.insert(m, week_minutes(tx, u.id, m)?);
    }
    let old: Option<Shift> = match edit {
        Some(id) => Some(tx.get(SHIFTS, id)?.ok_or_else(|| fail(404, "That shift no longer exists."))?),
        None => None,
    };
    if let Some(s) = &old {
        tx.del(SHIFTS, s.id)?;
    }
    for date in input.dates {
        if let Some(why) = clash(tx, &u, &date, &input.start, &input.end, None)? {
            return Err(fail(409, why));
        }
        // An edit keeps the attendance, unless that no longer makes sense.
        let (start, end) = span(&date, &input.start, &input.end)?;
        let (outcome, worked) = match &old {
            Some(s) if s.user == u.id && start <= local_now()? && (s.worked as i64) < end - start => (s.outcome, s.worked),
            _ => Default::default(),
        };
        insert_shift(tx, Shift {
            id: 0,
            user: u.id,
            date,
            start: input.start.clone(),
            end: input.end.clone(),
            label: line(&input.label, 40),
            note: line(&input.note, 200),
            color: input.color % 8,
            outcome,
            worked,
        })?;
    }
    if let Some(max) = max_minutes(tx, &u)?.filter(|_| !input.over_max) {
        for (m, before) in weeks {
            let after = week_minutes(tx, u.id, m)?;
            if after > max && after > before {
                return Err(ask(format!("This brings {} to {} in the week of {}, without breaks. The maximum is {}.", u.name, hours_text(after), date_string(m), hours_text(max))));
            }
        }
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Copied {
    pub copied: usize,
    pub skipped: Vec<String>,
}

/// Copies the seven days from `from` to the seven days from `to`.
pub fn copy_week(tx: &impl WriteTx, from: &str, to: &str) -> Res<Copied> {
    let (a, b) = (day_number(from)?, day_number(to)?);
    if a == b {
        return Err(fail(400, "Pick two different weeks."));
    }
    let mut out = Copied { copied: 0, skipped: vec![] };
    for mut s in shifts_between(tx, a, a + 6)? {
        let u = tx.user(s.user)?;
        let day = day_number(&s.date)? - a + b;
        s.date = date_string(day);
        (s.outcome, s.worked) = Default::default();
        let why = if !u.active || !u.scheduled {
            Some(format!("{} is no longer on the schedule.", u.name))
        } else if let Some(why) = clash(tx, &u, &s.date, &s.start, &s.end, None)? {
            Some(why)
        } else {
            let total = week_minutes(tx, u.id, monday(day))? + paid_minutes(&s)?.0;
            max_minutes(tx, &u)?.filter(|max| total > *max).map(|max| format!("{} would work more than {} with the shift on {}.", u.name, hours_text(max), s.date))
        };
        match why {
            Some(why) => out.skipped.push(why),
            None => {
                insert_shift(tx, s)?;
                out.copied += 1;
            }
        }
    }
    Ok(out)
}

pub fn clear_week(tx: &impl WriteTx, from: &str) -> Res<()> {
    let a = day_number(from)?;
    for s in shifts_between(tx, a, a + 6)? {
        tx.del(SHIFTS, s.id)?;
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Person {
    pub id: u64,
    pub username: String,
    pub name: String,
    pub position: String,
    pub color: u8,
    pub active: bool,
    pub scheduled: bool,
    /// In the schedule, for administrators and the person themselves.
    pub max_minutes: Option<i64>,
}

pub fn person(u: User) -> Person {
    Person { id: u.id, username: u.username, name: u.name, position: u.position, color: u.color, active: u.active, scheduled: u.scheduled, max_minutes: None }
}

#[derive(Serialize)]
pub struct Away {
    pub user: u64,
    pub from: String,
    pub to: String,
    pub status: Status,
    /// Only for administrators and the person themselves; may be health data.
    pub kind: Option<String>,
}

#[derive(Serialize)]
pub struct Plan {
    pub people: Vec<Person>,
    pub groups: Vec<Group>,
    pub shifts: Vec<Shift>,
    pub away: Vec<Away>,
}

pub fn plan(tx: &impl Tx, viewer: &User, from: &str, to: &str) -> Res<Plan> {
    let (a, b) = days(from, to)?;
    if b - a > MAX_RANGE {
        return Err(fail(400, "That range is too long."));
    }
    let mut shifts = shifts_between(tx, a, b)?;
    // Attendance is between the administrators and the person.
    for s in shifts.iter_mut().filter(|s| !viewer.admin && s.user != viewer.id) {
        (s.outcome, s.worked) = Default::default();
    }
    let mut away = vec![];
    for h in tx.all::<Holiday>(HOLIDAYS)? {
        let may_see_all = viewer.admin || h.user == viewer.id;
        let visible = h.status == Status::Approved || (h.status == Status::Pending && may_see_all);
        if visible && day_number(&h.from)? <= b && day_number(&h.to)? >= a {
            away.push(Away { user: h.user, from: h.from, to: h.to, status: h.status, kind: may_see_all.then_some(h.kind) });
        }
    }
    let mut people: Vec<Person> = tx
        .all::<User>(USERS)?
        .into_iter()
        .filter(|u| (u.active && u.scheduled) || shifts.iter().any(|s| s.user == u.id))
        .map(|u| {
            let max = if viewer.admin || u.id == viewer.id { max_minutes(tx, &u)? } else { None };
            Ok(Person { max_minutes: max, ..person(u) })
        })
        .collect::<Res<_>>()?;
    people.sort_by_key(|p| p.name.to_lowercase());
    Ok(Plan { people, groups: crate::groups::list(tx)?, shifts, away })
}

pub const KINDS: [&str; 4] = ["Holiday", "Sick leave", "Unpaid leave", "Other"];

#[derive(Deserialize)]
pub struct HolidayInput {
    /// Administrators can enter a request for someone else.
    pub user: Option<u64>,
    pub from: String,
    pub to: String,
    pub kind: String,
    #[serde(default)]
    pub note: String,
}

fn period(from: &str, to: &str) -> String {
    if from == to { from.to_string() } else { format!("{from} to {to}") }
}

pub fn request_holiday(tx: &impl WriteTx, by: &User, input: HolidayInput) -> Res<()> {
    let who = match input.user {
        Some(id) if id != by.id && !by.admin => return Err(fail(403, "You can only request holidays for yourself.")),
        Some(id) => tx.user(id)?,
        None => by.clone(),
    };
    let (a, b) = days(&input.from, &input.to)?;
    if b - a > 366 {
        return Err(fail(400, "A request can cover at most a year."));
    }
    if !KINDS.contains(&input.kind.as_str()) {
        return Err(fail(400, "Pick a type of leave."));
    }
    for h in tx.all::<Holiday>(HOLIDAYS)? {
        let live = matches!(h.status, Status::Pending | Status::Approved);
        if live && h.user == who.id && day_number(&h.from)? <= b && day_number(&h.to)? >= a {
            return Err(fail(409, format!("There is already a request for {}.", period(&h.from, &h.to))));
        }
    }
    let h = Holiday {
        id: tx.next_id()?,
        user: who.id,
        from: input.from,
        to: input.to,
        kind: input.kind,
        note: line(&input.note, 500),
        status: Status::Pending,
        comment: String::new(),
        decided_by: String::new(),
        created: now(),
    };
    tx.put(HOLIDAYS, h.id, &h)?;
    let when = period(&h.from, &h.to);
    let note = if h.note.is_empty() { String::new() } else { format!("\nNote: {}\n", h.note) };
    let text = format!("{} has requested time off.\n\nType: {}\nDates: {when}\n{note}\nOpen Holidays to approve or decline it.\n", who.name, h.kind);
    for admin in tx.all::<User>(USERS)?.iter().filter(|u| u.admin && u.active && u.id != by.id) {
        notify(tx, admin, &format!("Holiday request: {}, {when}", who.name), &text)?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct Decision {
    pub approve: bool,
    #[serde(default)]
    pub comment: String,
    /// Agree to delete shifts already planned in the period.
    #[serde(default)]
    pub remove_shifts: bool,
}

fn shifts_during(tx: &impl Tx, h: &Holiday) -> Res<Vec<Shift>> {
    let mut v = shifts_between(tx, day_number(&h.from)?, day_number(&h.to)?)?;
    v.retain(|s| s.user == h.user);
    Ok(v)
}

/// Approves or declines. An approved request can still be declined later.
pub fn decide(tx: &impl WriteTx, by: &User, id: u64, d: Decision) -> Res<()> {
    let mut h: Holiday = tx.get(HOLIDAYS, id)?.ok_or_else(|| fail(404, "That request no longer exists."))?;
    let open = h.status == Status::Pending || (h.status == Status::Approved && !d.approve);
    if !open {
        return Err(fail(409, "This request has already been settled."));
    }
    if d.approve {
        let planned = shifts_during(tx, &h)?;
        if !planned.is_empty() && !d.remove_shifts {
            return Err(fail(409, format!("{} shifts are planned in this period. Confirm that they should be removed.", planned.len())));
        }
        for s in planned {
            tx.del(SHIFTS, s.id)?;
        }
    }
    h.status = if d.approve { Status::Approved } else { Status::Declined };
    h.comment = line(&d.comment, 500);
    h.decided_by = by.name.clone();
    tx.put(HOLIDAYS, id, &h)?;
    if h.user != by.id {
        let who = tx.user(h.user)?;
        if who.active {
            let word = if d.approve { "approved" } else { "declined" };
            let when = period(&h.from, &h.to);
            let comment = if h.comment.is_empty() { String::new() } else { format!("\nComment: {}\n", h.comment) };
            let text = format!("Your request for time off was {word} by {}.\n\nType: {}\nDates: {when}\n{comment}", by.name, h.kind);
            notify(tx, &who, &format!("Holiday {word}: {when}"), &text)?;
        }
    }
    Ok(())
}

/// Withdraws one's own request while it is still pending.
pub fn cancel(tx: &impl WriteTx, by: &User, id: u64) -> Res<()> {
    let mut h: Holiday = tx.get(HOLIDAYS, id)?.filter(|h: &Holiday| h.user == by.id).ok_or_else(|| fail(404, "That request no longer exists."))?;
    if h.status != Status::Pending {
        return Err(fail(409, "Only a pending request can be withdrawn. Ask an administrator to change it."));
    }
    h.status = Status::Cancelled;
    tx.put(HOLIDAYS, id, &h)
}

#[derive(Serialize)]
pub struct HolidayRow {
    #[serde(flatten)]
    pub holiday: Holiday,
    pub name: String,
    pub color: u8,
    /// Shifts already planned in a pending request's period.
    pub shifts: usize,
}

/// Newest first: everyone's for administrators, one's own otherwise.
pub fn holidays(tx: &impl Tx, viewer: &User) -> Res<Vec<HolidayRow>> {
    let mut out = vec![];
    for h in tx.all::<Holiday>(HOLIDAYS)?.into_iter().rev() {
        if viewer.admin || h.user == viewer.id {
            let u = tx.user(h.user)?;
            let shifts = if viewer.admin && h.status == Status::Pending { shifts_during(tx, &h)?.len() } else { 0 };
            out.push(HolidayRow { name: u.name, color: u.color, shifts, holiday: h });
        }
    }
    Ok(out)
}

pub fn pending(tx: &impl Tx) -> Res<usize> {
    Ok(tx.all::<Holiday>(HOLIDAYS)?.iter().filter(|h| h.status == Status::Pending).count())
}

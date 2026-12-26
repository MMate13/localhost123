//! Tests of the rules that matter most, against a real database file.
use crate::auth::*;
use crate::error::Res;
use crate::groups::{self, GroupInput};
use crate::mail::{self, Action, Draft};
use crate::schedule::*;
use crate::store::*;
use crate::util::{day_number, minutes};
use crate::wages::{self, Mark, RateInput, Report};
use std::sync::atomic::{AtomicU32, Ordering};

struct Site {
    store: Store,
    dir: std::path::PathBuf,
}
impl Drop for Site {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn input(username: &str, admin: bool) -> UserInput {
    UserInput {
        username: username.into(),
        name: username.to_uppercase(),
        position: String::new(),
        color: 1,
        admin,
        scheduled: true,
        active: true,
        quota: None,
        max_minutes: None,
        wage: None,
        groups: None,
    }
}

/// A site with one administrator (boss) and two workers (anna, ben).
fn site() -> (Site, User, User, User) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("localhost123-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("t.redb")).unwrap();
    let (a, b, c) = store
        .write(|tx| {
            tx.put_named("settings", &Settings { org: "Test".into(), domain: "test.lan".into(), old_domains: vec!["old.lan".into()], templates: vec![], max_minutes: None, wages: vec![], currency: "HUF".into() })?;
            Ok((
                create_user(tx, input("boss", true), String::new(), false)?,
                create_user(tx, input("anna", false), String::new(), false)?,
                create_user(tx, input("ben", false), String::new(), false)?,
            ))
        })
        .unwrap();
    (Site { store, dir }, a, b, c)
}

fn draft(to: &[&str], subject: &str, text: &str) -> Draft {
    Draft { to: to.iter().map(|s| s.to_string()).collect(), subject: subject.into(), text: text.into(), ..Default::default() }
}

fn inbox(s: &Site, u: &User) -> Vec<Msg> {
    s.store.read(|tx| mail::list(tx, u.id, Folder::Inbox, "", None)).unwrap().messages
}
fn status<T>(r: Res<T>) -> u16 {
    r.err().map_or(200, |e| e.status)
}

fn shift(user: u64, dates: &[&str], start: &str, end: &str) -> ShiftInput {
    ShiftInput { user, dates: dates.iter().map(|s| s.to_string()).collect(), start: start.into(), end: end.into(), label: String::new(), note: String::new(), color: 0, over_max: false }
}

#[test]
fn new_accounts_get_five_gigabytes() {
    let (_s, boss, anna, _) = site();
    assert_eq!(anna.quota, 5 * 1024 * 1024 * 1024);
    assert_eq!(boss.quota, anna.quota);
}

#[test]
fn passwords_are_hashed_and_guessing_is_throttled() {
    let (s, _, anna, _) = site();
    let hash = hash_password("correct horse").unwrap();
    assert!(hash.starts_with("$argon2id$") && !hash.contains("correct"));
    s.store.write(|tx| tx.put(USERS, anna.id, &User { hash, ..anna.clone() })).unwrap();
    let t = Throttle::default();
    assert_eq!(status(authenticate(&s.store, &t, "1.1.1.1", "Anna@test.lan", "correct horse")), 200);
    for _ in 0..8 {
        assert_eq!(status(authenticate(&s.store, &t, "1.1.1.1", "anna", "wrong")), 401);
    }
    assert_eq!(status(authenticate(&s.store, &t, "1.1.1.1", "anna", "correct horse")), 429);
    assert_eq!(status(authenticate(&s.store, &t, "2.2.2.2", "anna", "correct horse")), 200);
    assert_eq!(status(authenticate(&s.store, &t, "2.2.2.2", "nobody", "x")), 401);
}

#[test]
fn sessions_end_when_an_account_is_deactivated() {
    let (s, _, anna, _) = site();
    let token = s.store.write(|tx| start_session(tx, anna.id)).unwrap();
    assert!(s.store.read(|tx| session_user(tx, &token)).unwrap().is_some());
    s.store.write(|tx| update_user(tx, anna.id, UserInput { active: false, ..input("anna", false) })).unwrap();
    assert!(s.store.read(|tx| session_user(tx, &token)).unwrap().is_none());
    s.store.write(|tx| update_user(tx, anna.id, input("anna", false))).unwrap();
    assert!(s.store.read(|tx| session_user(tx, &token)).unwrap().is_none(), "old sessions must not come back");
}

#[test]
fn one_administrator_always_remains() {
    let (s, boss, anna, _) = site();
    assert_eq!(status(s.store.write(|tx| update_user(tx, boss.id, input("boss", false)))), 409);
    assert_eq!(status(s.store.write(|tx| delete_user(tx, boss.id))), 409);
    s.store.write(|tx| update_user(tx, anna.id, input("anna", true))).unwrap();
    assert_eq!(status(s.store.write(|tx| delete_user(tx, boss.id))), 200);
}

#[test]
fn usernames_are_unique_and_plain() {
    let (s, ..) = site();
    for bad in ["anna", "ANNA", "a b", "x", "scheduler", "postmaster", "é.é", "a@b", ".ab", "a..b"] {
        assert_ne!(status(s.store.write(|tx| create_user(tx, input(bad, false), String::new(), true))), 200, "{bad}");
    }
}

#[test]
fn mail_arrives_and_bcc_stays_hidden() {
    let (s, boss, anna, ben) = site();
    let mut d = draft(&["anna"], "Árvíztűrő", "Hello\n.\nthere");
    d.bcc = vec!["ben@old.lan".into()];
    d.files = vec![("rota é.txt".into(), "text/plain".into(), b"1,2,3".to_vec())];
    s.store.write(|tx| mail::send(tx, &boss, &d, None)).unwrap();
    for u in [&anna, &ben] {
        let m = &inbox(&s, u)[0];
        assert_eq!((m.subject.as_str(), m.attachments, m.read), ("Árvíztűrő", 1, false));
        assert_eq!(m.from.email, "boss@test.lan");
        let (m, raw) = s.store.read(|tx| mail::load(tx, u.id, m.id)).unwrap();
        let v = mail::view(m, &raw);
        assert!(v.bcc.is_empty() && !String::from_utf8_lossy(&raw).to_lowercase().contains("bcc"));
        assert_eq!(v.text.replace("\r\n", "\n").trim_end(), "Hello\n.\nthere");
        assert!(!v.has_html);
        assert_eq!(mail::attachment(&raw, 0).unwrap(), ("rota é.txt".to_string(), b"1,2,3".to_vec()));
    }
    let sent = s.store.read(|tx| mail::list(tx, boss.id, Folder::Sent, "", None)).unwrap().messages;
    let (m, raw) = s.store.read(|tx| mail::load(tx, boss.id, sent[0].id)).unwrap();
    assert_eq!(mail::view(m, &raw).bcc[0].email, "ben@test.lan");
}

#[test]
fn nobody_can_open_someone_elses_message() {
    let (s, boss, anna, ben) = site();
    s.store.write(|tx| mail::send(tx, &boss, &draft(&["anna"], "Private", "x"), None)).unwrap();
    let id = inbox(&s, &anna)[0].id;
    for id in [id, msg_key(anna.id, id), id | anna.id << 40] {
        assert_eq!(status(s.store.read(|tx| mail::load(tx, ben.id, id))), 404);
    }
}

#[test]
fn a_full_mailbox_stops_delivery_to_everyone() {
    let (s, boss, anna, ben) = site();
    s.store.write(|tx| update_user(tx, ben.id, UserInput { quota: Some(10), ..input("ben", false) })).unwrap();
    assert_eq!(status(s.store.write(|tx| mail::send(tx, &boss, &draft(&["anna", "ben"], "Hi", "x"), None))), 507);
    assert!(inbox(&s, &anna).is_empty() && inbox(&s, &ben).is_empty());
    assert_eq!(s.store.read(|tx| tx.usage(boss.id)).unwrap(), 0);
}

#[test]
fn outside_and_unknown_addresses_are_refused() {
    let (s, boss, ..) = site();
    for to in ["someone@example.com", "nobody", "scheduler", ""] {
        assert_eq!(status(s.store.write(|tx| mail::send(tx, &boss, &draft(&[to], "Hi", "x"), None))), 400, "{to}");
    }
}

#[test]
fn deleting_mail_frees_space_and_shared_copies_survive() {
    let (s, boss, anna, ben) = site();
    s.store.write(|tx| mail::send(tx, &boss, &draft(&["anna", "ben"], "Hi", "x"), None)).unwrap();
    let id = inbox(&s, &anna)[0].id;
    let act = |a| s.store.write(|tx| mail::act(tx, anna.id, &[id], a)).unwrap();
    act(Action::Trash);
    assert!(inbox(&s, &anna).is_empty());
    act(Action::Trash);
    act(Action::Restore);
    assert_eq!(inbox(&s, &anna).len(), 1);
    act(Action::Delete);
    assert_eq!(s.store.read(|tx| tx.usage(anna.id)).unwrap(), 0);
    let left = inbox(&s, &ben)[0].id;
    s.store.read(|tx| mail::load(tx, ben.id, left)).unwrap();
    s.store.write(|tx| delete_user(tx, ben.id)).unwrap();
    s.store.write(|tx| delete_user(tx, boss.id)).unwrap_err();
    s.store.write(|tx| mail::act(tx, boss.id, &[left - 1, left, left + 1, left + 2, left + 3], Action::Delete)).unwrap();
    let blobs = s.store.read(|tx| {
        let mut n = 0;
        tx.scan(BLOBS, (0, u64::MAX), false, &mut |_, _| { n += 1; Ok(true) })?;
        Ok(n)
    });
    assert_eq!(blobs.unwrap(), 0, "the last copy takes the stored message with it");
}

#[test]
fn drafts_are_replaced_and_then_sent() {
    let (s, boss, anna, _) = site();
    let id = s.store.write(|tx| mail::save_draft(tx, &boss, &draft(&["not finished"], "One", ""), None)).unwrap();
    let id = s.store.write(|tx| mail::save_draft(tx, &boss, &draft(&["anna"], "Two", "x"), Some(id))).unwrap();
    let drafts = || s.store.read(|tx| mail::list(tx, boss.id, Folder::Drafts, "", None)).unwrap().messages;
    assert_eq!(drafts().len(), 1);
    s.store.write(|tx| mail::send(tx, &boss, &draft(&["anna"], "Two", "x"), Some(id))).unwrap();
    assert!(drafts().is_empty());
    assert_eq!(inbox(&s, &anna).len(), 1);
}

#[test]
fn long_folders_come_in_pages() {
    let (s, boss, anna, _) = site();
    s.store
        .write(|tx| (0..60).try_for_each(|i| mail::send(tx, &boss, &draft(&["anna"], &format!("No {i}"), "x"), None)))
        .unwrap();
    let page = |before| s.store.read(|tx| mail::list(tx, anna.id, Folder::Inbox, "", before)).unwrap();
    let first = page(None);
    let second = page(first.next);
    assert_eq!((first.messages.len(), second.messages.len(), second.next), (50, 10, None));
    assert_eq!((first.messages[0].subject.as_str(), second.messages[9].subject.as_str()), ("No 59", "No 0"));
    assert_eq!(s.store.read(|tx| mail::list(tx, anna.id, Folder::Inbox, "NO 42", None)).unwrap().messages.len(), 1);
}

#[test]
fn everything_sent_is_logged() {
    let (s, boss, anna, _) = site();
    s.store.write(|tx| mail::send(tx, &boss, &draft(&["anna", "ben"], "Logged", "x"), None)).unwrap();
    let id = inbox(&s, &anna)[0].id;
    s.store.write(|tx| mail::act(tx, anna.id, &[id], Action::Delete)).unwrap();
    let log: Vec<LogEntry> = s.store.read(|tx| tx.all(MAILLOG)).unwrap();
    assert_eq!(log.iter().map(|e| e.to.as_str()).collect::<Vec<_>>(), ["anna@test.lan", "ben@test.lan"]);
}

#[test]
fn shifts_cannot_overlap_even_past_midnight() {
    let (s, _, anna, ben) = site();
    let add = |i| s.store.write(|tx| save_shift(tx, i, None));
    add(shift(anna.id, &["2026-06-01"], "22:00", "06:00")).unwrap();
    assert_eq!(status(add(shift(anna.id, &["2026-06-02"], "05:00", "13:00"))), 409);
    assert_eq!(status(add(shift(anna.id, &["2026-06-01"], "14:00", "22:30"))), 409);
    add(shift(anna.id, &["2026-06-02"], "06:00", "14:00")).unwrap();
    add(shift(ben.id, &["2026-06-01"], "22:00", "06:00")).unwrap();
    // One clash means none of the days are planned.
    assert_eq!(status(add(shift(anna.id, &["2026-06-05", "2026-06-02"], "08:00", "10:00"))), 409);
    let n = s.store.read(|tx| tx.all::<Shift>(SHIFTS)).unwrap().len();
    assert_eq!(n, 3);
}

#[test]
fn a_shift_can_be_edited_in_place() {
    let (s, _, anna, _) = site();
    s.store.write(|tx| save_shift(tx, shift(anna.id, &["2026-06-01"], "08:00", "16:00"), None)).unwrap();
    let id = s.store.read(|tx| tx.all::<Shift>(SHIFTS)).unwrap()[0].id;
    s.store.write(|tx| save_shift(tx, shift(anna.id, &["2026-06-01"], "09:00", "17:00"), Some(id))).unwrap();
    let all = s.store.read(|tx| tx.all::<Shift>(SHIFTS)).unwrap();
    assert_eq!((all.len(), all[0].start.as_str()), (1, "09:00"));
}

fn ask(user: Option<u64>, from: &str, to: &str) -> HolidayInput {
    HolidayInput { user, from: from.into(), to: to.into(), kind: "Sick leave".into(), note: String::new() }
}
fn yes(remove_shifts: bool) -> Decision {
    Decision { approve: true, comment: String::new(), remove_shifts }
}

#[test]
fn holiday_request_from_start_to_finish() {
    let (s, boss, anna, ben) = site();
    let all = || s.store.read(|tx| tx.all::<Holiday>(HOLIDAYS)).unwrap();
    s.store.write(|tx| save_shift(tx, shift(anna.id, &["2026-06-03"], "08:00", "16:00"), None)).unwrap();
    s.store.write(|tx| request_holiday(tx, &anna, ask(None, "2026-06-01", "2026-06-05"))).unwrap();
    assert_eq!(inbox(&s, &boss).len(), 1, "administrators are told");
    assert_eq!(status(s.store.write(|tx| request_holiday(tx, &anna, ask(None, "2026-06-05", "2026-06-06")))), 409);
    assert_eq!(status(s.store.write(|tx| request_holiday(tx, &ben, ask(Some(anna.id), "2026-07-05", "2026-07-06")))), 403);
    assert_eq!(status(s.store.write(|tx| request_holiday(tx, &ben, ask(None, "2026-07-05", "2026-07-01")))), 400);

    let id = all()[0].id;
    assert_eq!(status(s.store.write(|tx| cancel(tx, &ben, id))), 404);
    assert_eq!(status(s.store.write(|tx| decide(tx, &boss, id, yes(false)))), 409, "planned shifts need confirmation");
    s.store.write(|tx| decide(tx, &boss, id, yes(true))).unwrap();
    assert!(s.store.read(|tx| tx.all::<Shift>(SHIFTS)).unwrap().is_empty());
    assert_eq!(inbox(&s, &anna).len(), 1, "the worker is told");
    assert_eq!(status(s.store.write(|tx| save_shift(tx, shift(anna.id, &["2026-06-05"], "08:00", "16:00"), None))), 409);
    assert_eq!(status(s.store.write(|tx| cancel(tx, &anna, id))), 409);

    // Colleagues see that someone is away, not why.
    let kind = |u: &User| s.store.read(|tx| plan(tx, u, "2026-06-01", "2026-06-07")).unwrap().away[0].kind.clone();
    assert_eq!((kind(&ben), kind(&anna), kind(&boss)), (None, Some("Sick leave".into()), Some("Sick leave".into())));
}

#[test]
fn a_full_mailbox_does_not_block_a_decision() {
    let (s, boss, anna, _) = site();
    s.store.write(|tx| update_user(tx, anna.id, UserInput { quota: Some(0), ..input("anna", false) })).unwrap();
    s.store.write(|tx| request_holiday(tx, &anna, ask(None, "2026-06-01", "2026-06-01"))).unwrap();
    let id = s.store.read(|tx| tx.all::<Holiday>(HOLIDAYS)).unwrap()[0].id;
    s.store.write(|tx| decide(tx, &boss, id, yes(false))).unwrap();
    assert!(s.store.read(|tx| tx.all::<LogEntry>(MAILLOG)).unwrap().iter().any(|e| !e.delivered));
}

#[test]
fn copying_a_week_skips_what_does_not_fit() {
    let (s, boss, anna, ben) = site();
    s.store
        .write(|tx| {
            save_shift(tx, shift(anna.id, &["2026-06-01", "2026-06-07"], "08:00", "16:00"), None)?;
            save_shift(tx, shift(ben.id, &["2026-06-02"], "08:00", "16:00"), None)?;
            request_holiday(tx, &boss, ask(Some(ben.id), "2026-06-09", "2026-06-09"))
        })
        .unwrap();
    let id = s.store.read(|tx| tx.all::<Holiday>(HOLIDAYS)).unwrap()[0].id;
    s.store.write(|tx| decide(tx, &boss, id, yes(false))).unwrap();
    let r = s.store.write(|tx| copy_week(tx, "2026-06-01", "2026-06-08")).unwrap();
    assert_eq!((r.copied, r.skipped.len()), (2, 1));
    let again = s.store.write(|tx| copy_week(tx, "2026-06-01", "2026-06-08")).unwrap();
    assert_eq!((again.copied, again.skipped.len()), (0, 3));
}

#[test]
fn a_smuggled_header_stays_in_the_subject() {
    let (s, boss, anna, _) = site();
    s.store.write(|tx| mail::send(tx, &boss, &draft(&["anna"], "Hi\r\nBcc: ben@test.lan\r\n\r\nbody", "x"), None)).unwrap();
    let m = &inbox(&s, &anna)[0];
    assert!(m.subject.contains("Bcc: ben@test.lan"));
}

fn at(date: &str, time: &str) -> i64 {
    day_number(date).unwrap() * 1440 + minutes(time).unwrap()
}
fn plan_shift(s: &Site, user: &User, date: &str, start: &str, end: &str) -> u64 {
    s.store.write(|tx| save_shift(tx, shift(user.id, &[date], start, end), None)).unwrap();
    let all = s.store.read(|tx| tx.all::<Shift>(SHIFTS)).unwrap();
    all.iter().filter(|x| x.user == user.id && x.date == date).map(|x| x.id).max().unwrap()
}
fn wage(from: Option<&str>, wage: Option<u64>) -> Option<RateInput> {
    Some(RateInput { from: from.map(str::to_string), wage })
}
fn june(s: &Site, now: i64) -> Report {
    s.store.read(|tx| wages::report(tx, "2026-06-01", "2026-06-30", now)).unwrap()
}
/// Minutes and pay for one person.
fn paid(r: &Report, u: &User) -> (i64, u64) {
    r.people.iter().find(|p| p.id == u.id).map(|p| (p.minutes, p.pay)).unwrap()
}

#[test]
fn records_from_before_wages_still_open() {
    let u: User = serde_json::from_str(r#"{"id":1,"username":"a","name":"A","position":"","color":0,"admin":true,"scheduled":true,"active":true,"must_change":false,"quota":1,"hash":"","created":0}"#).unwrap();
    assert!(u.max_minutes.is_none() && u.wages.is_empty());
    let s: Shift = serde_json::from_str(r#"{"id":1,"user":1,"date":"2026-06-01","start":"08:00","end":"16:00","label":"","note":"","color":0}"#).unwrap();
    assert_eq!((s.outcome, s.worked), (Outcome::Completed, 0));
    let s: Settings = serde_json::from_str(r#"{"org":"A","domain":"a.lan","old_domains":[],"templates":[]}"#).unwrap();
    assert_eq!((s.max_minutes, s.wages.len(), s.currency.as_str()), (None, 0, "HUF"));
}

#[test]
fn only_ended_shifts_are_paid_according_to_attendance() {
    let (s, _, anna, ben) = site();
    s.store.write(|tx| update_user(tx, anna.id, UserInput { wage: wage(None, Some(150_000)), ..input("anna", false) })).unwrap();
    let done = plan_shift(&s, &anna, "2026-06-01", "08:00", "16:00");
    let part = plan_shift(&s, &anna, "2026-06-02", "08:00", "16:00");
    let missed = plan_shift(&s, &anna, "2026-06-03", "08:00", "16:00");
    plan_shift(&s, &anna, "2026-06-04", "22:00", "06:00");
    plan_shift(&s, &ben, "2026-06-01", "08:00", "16:00");
    let now = at("2026-06-05", "05:59");
    let mark = |id, outcome, worked, now| s.store.write(|tx| wages::mark(tx, id, Mark { outcome, worked }, now));
    mark(part, Outcome::Unfinished, 150, now).unwrap();
    mark(missed, Outcome::Absent, 0, now).unwrap();
    assert_eq!(status(mark(done, Outcome::Unfinished, 480, now)), 400, "that would be the whole shift");
    assert_eq!(status(mark(done, Outcome::Absent, 0, at("2026-06-01", "07:59"))), 409, "it hasn't started");
    assert_eq!(status(mark(1, Outcome::Absent, 0, now)), 404);

    let r = june(&s, now);
    assert_eq!((paid(&r, &anna), r.ahead), ((480 + 150, 1_200_000 + 375_000), 1), "the night shift has a minute to go");
    assert_eq!(paid(&june(&s, now + 1), &anna).0, 480 + 150 + 480);
    assert_eq!((paid(&r, &ben), r.people.iter().find(|p| p.id == ben.id).unwrap().shifts[0].pay), ((480, 0), None), "no wage is not a wage of zero");
    mark(missed, Outcome::Completed, 0, now).unwrap();
    assert_eq!(paid(&june(&s, now), &anna).0, 480 + 150 + 480);
}

#[test]
fn a_raise_leaves_earlier_pay_alone() {
    let (s, _, anna, ben) = site();
    for u in [&anna, &ben] {
        plan_shift(&s, u, "2026-06-01", "08:00", "09:00");
        plan_shift(&s, u, "2026-06-10", "08:00", "09:00");
    }
    let base = |w| s.store.write(|tx| { let mut x = tx.settings()?; wages::set_rate(&mut x.wages, w)?; tx.put_named("settings", &x) }).unwrap();
    let own = |w| s.store.write(|tx| update_user(tx, anna.id, UserInput { wage: w, ..input("anna", false) })).unwrap();
    let pay = || { let r = june(&s, at("2026-07-01", "00:00")); (paid(&r, &anna).1, paid(&r, &ben).1) };
    base(wage(None, Some(100)).unwrap());
    assert_eq!(pay(), (200, 200), "a first wage covers everything");
    own(wage(Some("2026-06-10"), Some(500)));
    assert_eq!(pay(), (600, 200));
    base(wage(Some("2026-06-05"), Some(110)).unwrap());
    assert_eq!(pay(), (600, 210));
    own(None);
    assert_eq!(pay(), (600, 210), "saving other details keeps the wage");
    own(wage(Some("2026-06-01"), Some(50)));
    assert_eq!(pay(), (100, 210), "a correction replaces later wages");
    own(wage(Some("2026-06-02"), None));
    assert_eq!(pay(), (160, 210), "back to the default");
    assert_eq!(status(s.store.write(|tx| update_user(tx, anna.id, UserInput { wage: wage(Some("2026-02-30"), Some(1)), ..input("anna", false) }))), 400);
}

#[test]
fn going_over_the_maximum_needs_confirmation() {
    let (s, _, anna, ben) = site();
    s.store.write(|tx| { let mut x = tx.settings()?; x.max_minutes = Some(40 * 60); tx.put_named("settings", &x) }).unwrap();
    s.store.write(|tx| update_user(tx, ben.id, UserInput { max_minutes: Some(8 * 60), ..input("ben", false) })).unwrap();
    let add = |i, edit| s.store.write(|tx| save_shift(tx, i, edit));
    let week = ["2026-06-01", "2026-06-02", "2026-06-03", "2026-06-04", "2026-06-05"];
    add(shift(anna.id, &week, "08:00", "16:00"), None).unwrap();
    let e = add(shift(anna.id, &["2026-06-07"], "08:00", "09:00"), None).unwrap_err();
    assert!(e.confirm && e.msg.contains("41 h") && e.msg.contains("40 h"), "{}", e.msg);
    add(shift(anna.id, &["2026-06-08"], "08:00", "16:00"), None).expect("Monday starts a new week");
    assert!(add(shift(ben.id, &["2026-06-01"], "08:00", "16:30"), None).unwrap_err().confirm, "one's own maximum comes first");
    add(ShiftInput { over_max: true, ..shift(anna.id, &["2026-06-07"], "08:00", "10:00") }, None).unwrap();
    let id = s.store.read(|tx| tx.all::<Shift>(SHIFTS)).unwrap().iter().find(|x| x.date == "2026-06-07").unwrap().id;
    add(shift(anna.id, &["2026-06-07"], "08:00", "09:00"), Some(id)).expect("shortening a shift is no reason to ask");
    assert_eq!(status(s.store.write(|tx| update_user(tx, ben.id, UserInput { max_minutes: Some(10_081), ..input("ben", false) }))), 400);
    // Copying keeps to the maximum: 41 hours don't fit, so the last shift stays behind.
    let r = s.store.write(|tx| copy_week(tx, "2026-06-01", "2026-06-15")).unwrap();
    assert_eq!((r.copied, r.skipped.len()), (5, 1));
}

#[test]
fn attendance_survives_an_edit_but_is_not_copied_or_shown_to_colleagues() {
    let (s, boss, anna, ben) = site();
    let id = plan_shift(&s, &anna, "2026-06-01", "08:00", "16:00");
    s.store.write(|tx| wages::mark(tx, id, Mark { outcome: Outcome::Unfinished, worked: 120 }, at("2026-06-02", "00:00"))).unwrap();
    s.store.write(|tx| save_shift(tx, ShiftInput { note: "x".into(), ..shift(anna.id, &["2026-06-01"], "08:00", "15:00") }, Some(id))).unwrap();
    let seen = |u: &User, from: &str, to: &str| s.store.read(|tx| plan(tx, u, from, to)).unwrap().shifts[0].outcome;
    let first = |u| seen(u, "2026-06-01", "2026-06-07");
    assert_eq!((first(&boss), first(&anna), first(&ben)), (Outcome::Unfinished, Outcome::Unfinished, Outcome::Completed));
    s.store.write(|tx| copy_week(tx, "2026-06-01", "2026-06-08")).unwrap();
    assert_eq!(seen(&boss, "2026-06-08", "2026-06-14"), Outcome::Completed);
    let id = s.store.read(|tx| tx.all::<Shift>(SHIFTS)).unwrap()[0].id;
    s.store.write(|tx| save_shift(tx, shift(anna.id, &["2999-06-03"], "08:00", "15:00"), Some(id))).unwrap();
    assert_eq!(seen(&boss, "2999-06-01", "2999-06-07"), Outcome::Completed, "a shift moved to the future has no attendance yet");
}

fn group(s: &Site, name: &str, members: &[&User], edit: Option<u64>) -> Res<()> {
    let input = GroupInput { name: name.into(), address: name.to_lowercase(), color: 0, members: members.iter().map(|u| u.id).collect() };
    s.store.write(|tx| groups::save(tx, input, edit))
}
fn group_list(s: &Site) -> Vec<Group> {
    s.store.read(|tx| groups::list(tx)).unwrap()
}

#[test]
fn mail_to_a_group_reaches_each_member_once() {
    let (s, boss, anna, ben) = site();
    group(&s, "Kitchen", &[&boss, &anna, &ben], None).unwrap();
    group(&s, "Night", &[&anna], None).unwrap();
    s.store.write(|tx| mail::send(tx, &boss, &draft(&["Kitchen@old.lan", "night", "anna"], "Hi", "x"), None)).unwrap();
    assert_eq!((inbox(&s, &anna).len(), inbox(&s, &ben).len(), inbox(&s, &boss).len()), (1, 1, 0), "the sender has a copy in Sent");
    let to: Vec<_> = inbox(&s, &ben)[0].to.iter().map(|a| (a.name.clone(), a.email.clone())).collect();
    assert_eq!(to[0], ("Kitchen".to_string(), "kitchen@test.lan".to_string()), "a reply to all goes to the group");
    assert_eq!(to.len(), 3);

    s.store.write(|tx| update_user(tx, ben.id, UserInput { active: false, ..input("ben", false) })).unwrap();
    s.store.write(|tx| mail::send(tx, &anna, &draft(&["kitchen"], "Again", "x"), None)).unwrap();
    assert_eq!((inbox(&s, &boss).len(), inbox(&s, &ben).len()), (1, 1), "deactivated members are left out");
    assert_eq!(status(s.store.write(|tx| mail::send(tx, &anna, &draft(&["night"], "Me", "x"), None))), 400, "nobody else is in it");
    group(&s, "Empty", &[], None).unwrap();
    assert_eq!(status(s.store.write(|tx| mail::send(tx, &boss, &draft(&["empty"], "Hi", "x"), None))), 400);
}

#[test]
fn groups_and_people_share_one_set_of_addresses() {
    let (s, _, anna, _) = site();
    assert_eq!(status(group(&s, "Anna", &[], None)), 409);
    assert_eq!(status(group(&s, "postmaster", &[], None)), 400);
    group(&s, "Kitchen", &[&anna], None).unwrap();
    assert_eq!(status(group(&s, "KITCHEN", &[], None)), 409);
    assert_eq!(status(s.store.write(|tx| create_user(tx, input("kitchen", false), String::new(), true))), 409);
    assert_eq!(status(s.store.write(|tx| update_user(tx, anna.id, input("kitchen", false)))), 409);
    let id = group_list(&s)[0].id;
    group(&s, "Kitchen", &[], Some(id)).expect("saving a group under its own name");
    assert_eq!(status(group(&s, "Other", &[], Some(id + 1000))), 404);
}

#[test]
fn membership_follows_the_person() {
    let (s, _, anna, ben) = site();
    group(&s, "Kitchen", &[&anna, &ben, &anna], None).unwrap();
    group(&s, "Night", &[], None).unwrap();
    let ids: Vec<u64> = group_list(&s).iter().map(|g| g.id).collect();
    let members = || group_list(&s).into_iter().map(|g| g.members).collect::<Vec<_>>();
    assert_eq!(members(), [vec![anna.id, ben.id], vec![]]);
    let edit = |groups| s.store.write(|tx| update_user(tx, anna.id, UserInput { groups, ..input("anna", false) }));
    edit(None).unwrap();
    assert_eq!(members()[0].len(), 2, "other edits leave the groups alone");
    edit(Some(vec![ids[1]])).unwrap();
    assert_eq!(members(), [vec![ben.id], vec![anna.id]]);
    assert_eq!(status(edit(Some(vec![12345]))), 404);
    let new = s.store.write(|tx| create_user(tx, UserInput { groups: Some(ids.clone()), ..input("cleo", false) }, String::new(), true)).unwrap();
    assert_eq!(members(), [vec![ben.id, new.id], vec![anna.id, new.id]]);
    s.store.write(|tx| delete_user(tx, ben.id)).unwrap();
    assert_eq!(members()[0], [new.id]);
}

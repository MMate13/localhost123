//! Tests of the rules that matter most, against a real database file.
use crate::auth::*;
use crate::error::Res;
use crate::mail::{self, Action, Draft};
use crate::schedule::*;
use crate::store::*;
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
            tx.put_named("settings", &Settings { org: "Test".into(), domain: "test.lan".into(), old_domains: vec!["old.lan".into()], templates: vec![] })?;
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
    ShiftInput { user, dates: dates.iter().map(|s| s.to_string()).collect(), start: start.into(), end: end.into(), label: String::new(), note: String::new(), color: 0 }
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

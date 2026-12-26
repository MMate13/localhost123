//! Passwords, sessions and accounts.
use crate::error::{fail, Res};
use crate::groups;
use crate::store::*;
use crate::taxes::valid_profile;
use crate::util::{line, now, required};
use crate::wages::{set_rate, valid_max, RateInput};
use argon2::password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier};
use argon2::Argon2;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const SESSION_DAYS: i64 = 7;
const DAY_MS: i64 = 86_400_000;
const MIN_PASSWORD: usize = 8;
/// Names the server itself uses.
pub const RESERVED: [&str; 2] = ["scheduler", "postmaster"];

pub fn hash_password(password: &str) -> Res<String> {
    let n = password.chars().count();
    if n < MIN_PASSWORD {
        return Err(fail(400, format!("The password needs at least {MIN_PASSWORD} characters.")));
    }
    if password.len() > 512 {
        return Err(fail(400, "That password is too long."));
    }
    let hash = Argon2::default().hash_password(password.as_bytes());
    hash.map(|h| h.to_string()).map_err(|e| {
        eprintln!("password hashing failed: {e}");
        fail(500, "The password could not be stored.")
    })
}

pub fn verify(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

/// Slows down password guessing: after 8 wrong attempts for one account from one
/// address, further attempts are refused for five minutes.
#[derive(Default)]
pub struct Throttle(Mutex<HashMap<String, (u32, i64)>>);

impl Throttle {
    const LIMIT: u32 = 8;
    const WINDOW: i64 = 5 * 60_000;

    fn check(&self, key: &str) -> Res<()> {
        let map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match map.get(key) {
            Some((n, last)) if *n >= Self::LIMIT && now() - last < Self::WINDOW => {
                Err(fail(429, "Too many wrong attempts. Try again in five minutes."))
            }
            _ => Ok(()),
        }
    }
    fn record(&self, key: String, ok: bool) {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (_, last)| now() - *last < Self::WINDOW);
        if ok {
            map.remove(&key);
        } else {
            let e = map.entry(key).or_insert((0, 0));
            *e = (e.0 + 1, now());
        }
    }
}

/// Checks a username (or full address) and password.
pub fn authenticate(store: &Store, throttle: &Throttle, ip: &str, login: &str, password: &str) -> Res<User> {
    let login = login.trim().to_lowercase();
    let username: String = login.split('@').next().unwrap_or("").chars().take(64).collect();
    let key = format!("{ip}|{username}");
    throttle.check(&key)?;
    let user = store.read(|tx| tx.user_by_name(&username))?;
    // Verify against a dummy hash for unknown names, so timing doesn't reveal them.
    static DUMMY: OnceLock<String> = OnceLock::new();
    let hash = match &user {
        Some(u) => u.hash.as_str(),
        None => DUMMY.get_or_init(|| hash_password("no such user").unwrap_or_default()),
    };
    let ok = verify(password, hash) && user.is_some();
    throttle.record(key, ok);
    match user {
        Some(u) if ok && u.active => Ok(u),
        Some(_) if ok => Err(fail(403, "This account has been deactivated. Ask an administrator.")),
        _ => Err(fail(401, "Wrong username or password.")),
    }
}

fn session_key(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("session:{hex}")
}

/// Starts a session and returns its token. Only a hash of the token is stored.
pub fn start_session(tx: &impl WriteTx, user: u64) -> Res<String> {
    for (key, value) in tx.named_with_prefix("session:")? {
        if serde_json::from_slice::<Session>(&value)?.expires < now() {
            tx.del_named(&key)?;
        }
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| fail(500, "No random numbers available."))?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    tx.put_named(&session_key(&token), &Session { user, expires: now() + SESSION_DAYS * DAY_MS })?;
    Ok(token)
}

pub fn session_user(tx: &impl Tx, token: &str) -> Res<Option<User>> {
    let Some(s) = tx.named::<Session>(&session_key(token))? else { return Ok(None) };
    if s.expires < now() {
        return Ok(None);
    }
    Ok(tx.get::<User>(USERS, s.user)?.filter(|u| u.active))
}

pub fn end_session(tx: &impl WriteTx, token: &str) -> Res<()> {
    tx.del_named(&session_key(token))
}

/// Signs a user out everywhere, except in the session `keep`.
pub fn end_sessions(tx: &impl WriteTx, user: u64, keep: Option<&str>) -> Res<()> {
    let keep = keep.map(session_key);
    for (key, value) in tx.named_with_prefix("session:")? {
        if serde_json::from_slice::<Session>(&value)?.user == user && Some(&key) != keep.as_ref() {
            tx.del_named(&key)?;
        }
    }
    Ok(())
}

/// Checks a username, or a group's address: both share one set of names.
pub fn valid_username(s: &str) -> Res<String> {
    let s = s.trim().to_lowercase();
    let ok = (2..=32).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        && !s.starts_with(['.', '-', '_'])
        && !s.ends_with('.')
        && !s.contains("..");
    if !ok {
        return Err(fail(400, "Usernames and group addresses are 2 to 32 characters: letters a–z, digits, dots, dashes and underscores."));
    }
    if RESERVED.contains(&s.as_str()) {
        return Err(fail(400, format!("“{s}” is used by the server itself. Pick another name.")));
    }
    Ok(s)
}

pub fn valid_domain(s: &str) -> Res<String> {
    let s = s.trim().trim_start_matches('@').to_lowercase();
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    if s.len() > 200 || !s.split('.').all(label) {
        return Err(fail(400, "The mail domain should look like “company.lan”."));
    }
    Ok(s)
}

fn free_username(tx: &impl Tx, username: &str) -> Res<()> {
    if tx.named_raw(&format!("name:{username}"))?.is_some() {
        return Err(fail(409, format!("The username “{username}” is already taken.")));
    }
    match groups::by_address(tx, username)? {
        Some(g) => Err(fail(409, format!("“{username}” is already the address of the group {}.", g.name))),
        None => Ok(()),
    }
}

#[derive(Deserialize)]
pub struct UserInput {
    pub username: String,
    pub name: String,
    #[serde(default)]
    pub position: String,
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub scheduled: bool,
    #[serde(default = "yes")]
    pub active: bool,
    pub quota: Option<u64>,
    #[serde(default)]
    pub max_minutes: Option<u32>,
    /// A new hourly wage; None leaves it as it is.
    #[serde(default)]
    pub wage: Option<RateInput>,
    /// The groups to be in; None leaves them as they are.
    #[serde(default)]
    pub groups: Option<Vec<u64>>,
    /// None leaves it as it is.
    #[serde(default)]
    pub tax: Option<TaxProfile>,
}
fn yes() -> bool {
    true
}

pub fn create_user(tx: &impl WriteTx, input: UserInput, hash: String, must_change: bool) -> Res<User> {
    let username = valid_username(&input.username)?;
    free_username(tx, &username)?;
    let mut wages = vec![];
    if let Some(w) = input.wage {
        set_rate(&mut wages, w)?;
    }
    let user = User {
        id: tx.next_id()?,
        name: required(&input.name, 80, "The name")?,
        position: line(&input.position, 60),
        color: input.color % 8,
        admin: input.admin,
        scheduled: input.scheduled,
        active: true,
        must_change,
        quota: input.quota.unwrap_or(DEFAULT_QUOTA),
        hash,
        created: now(),
        max_minutes: valid_max(input.max_minutes)?,
        wages,
        tax: valid_profile(input.tax.unwrap_or_default())?,
        username,
    };
    if user.id >= 1 << 23 {
        return Err(fail(500, "No more account numbers are available."));
    }
    tx.put(USERS, user.id, &user)?;
    tx.put_named(&format!("name:{}", user.username), &user.id)?;
    if let Some(g) = input.groups {
        groups::set_groups(tx, user.id, &g)?;
    }
    Ok(user)
}

fn keep_an_admin(tx: &impl Tx, except: u64) -> Res<()> {
    if tx.all::<User>(USERS)?.iter().any(|u| u.id != except && u.admin && u.active) {
        return Ok(());
    }
    Err(fail(409, "This is the only active administrator, so it has to stay one."))
}

pub fn update_user(tx: &impl WriteTx, id: u64, input: UserInput) -> Res<User> {
    let mut u = tx.user(id)?;
    if u.admin && u.active && !(input.admin && input.active) {
        keep_an_admin(tx, id)?;
    }
    let username = valid_username(&input.username)?;
    if username != u.username {
        free_username(tx, &username)?;
        tx.del_named(&format!("name:{}", u.username))?;
        tx.put_named(&format!("name:{username}"), &id)?;
        u.username = username;
    }
    u.name = required(&input.name, 80, "The name")?;
    u.position = line(&input.position, 60);
    u.color = input.color % 8;
    u.admin = input.admin;
    u.scheduled = input.scheduled;
    u.active = input.active;
    u.quota = input.quota.unwrap_or(u.quota);
    u.max_minutes = valid_max(input.max_minutes)?;
    if let Some(w) = input.wage {
        set_rate(&mut u.wages, w)?;
    }
    if let Some(t) = input.tax {
        u.tax = valid_profile(t)?;
    }
    tx.put(USERS, id, &u)?;
    if let Some(g) = input.groups {
        groups::set_groups(tx, id, &g)?;
    }
    if !u.active {
        end_sessions(tx, id, None)?;
    }
    Ok(u)
}

/// Removes an account with its mailbox, shifts and holiday requests.
pub fn delete_user(tx: &impl WriteTx, id: u64) -> Res<()> {
    let u = tx.user(id)?;
    if u.admin && u.active {
        keep_an_admin(tx, id)?;
    }
    for m in tx.list::<Msg>(MSGS, msg_range(id))? {
        crate::mail::purge(tx, id, &m)?;
    }
    for s in tx.all::<Shift>(SHIFTS)?.iter().filter(|s| s.user == id) {
        tx.del(SHIFTS, s.id)?;
    }
    for h in tx.all::<Holiday>(HOLIDAYS)?.iter().filter(|h| h.user == id) {
        tx.del(HOLIDAYS, h.id)?;
    }
    groups::set_groups(tx, id, &[])?;
    crate::bonuses::forget(tx, id)?;
    end_sessions(tx, id, None)?;
    tx.del(USAGE, id)?;
    tx.del_named(&format!("name:{}", u.username))?;
    tx.del(USERS, id)
}

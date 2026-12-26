//! Persistence: one redb file holding every record, plus the record types.
use crate::error::{fail, Res};
use redb::{Database, ReadTransaction, ReadableDatabase, ReadableTable, TableDefinition, WriteTransaction};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::Path;

pub type Table = TableDefinition<'static, u64, &'static [u8]>;
pub const USERS: Table = TableDefinition::new("users");
/// Message metadata, keyed by `msg_key(user, message id)`.
pub const MSGS: Table = TableDefinition::new("messages");
/// Raw RFC 5322 messages. One blob can be shared by several mailboxes.
pub const BLOBS: Table = TableDefinition::new("blobs");
pub const BLOB_REFS: Table = TableDefinition::new("blob_refs");
/// Bytes used, per user.
pub const USAGE: Table = TableDefinition::new("usage");
/// Shifts, keyed by `day number << 32 | id` so a date range is a key range.
pub const SHIFTS: Table = TableDefinition::new("shifts");
pub const HOLIDAYS: Table = TableDefinition::new("holidays");
pub const MAILLOG: Table = TableDefinition::new("mail_log");
pub const GROUPS: Table = TableDefinition::new("groups");
pub const BONUSES: Table = TableDefinition::new("bonuses");
pub const DENIALS: Table = TableDefinition::new("bonus_denials");
/// Settings, sessions ("session:…") and usernames ("name:…").
const NAMED: TableDefinition<&str, &[u8]> = TableDefinition::new("named");

pub const GIB: u64 = 1024 * 1024 * 1024;
pub const DEFAULT_QUOTA: u64 = 5 * GIB;

#[derive(Clone, Serialize, Deserialize)]
pub struct User {
    pub id: u64,
    pub username: String,
    pub name: String,
    pub position: String,
    pub color: u8,
    pub admin: bool,
    /// Appears as a row in the schedule.
    pub scheduled: bool,
    pub active: bool,
    pub must_change: bool,
    pub quota: u64,
    /// Argon2id hash; the password itself is never stored.
    pub hash: String,
    pub created: i64,
    /// Longest working week in minutes; None uses the default from the settings.
    #[serde(default)]
    pub max_minutes: Option<u32>,
    #[serde(default)]
    pub wages: Vec<Rate>,
    #[serde(default)]
    pub tax: TaxProfile,
}

/// An hourly wage that applies from a day on, in hundredths of the currency.
/// Kept as a history, oldest first, so a raise doesn't change earlier pay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub from: String,
    pub wage: Option<u64>,
}

/// Whose taxes take-home pay is worked out with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Country {
    #[default]
    None,
    Hungary,
}

/// What decides how much tax a person pays.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaxProfile {
    /// None uses the company's.
    pub country: Option<Country>,
    /// Children this person claims the family credit for.
    pub children: u8,
    /// The month of the 25th birthday, as `YYYY-MM`.
    pub turns_25: Option<String>,
    /// Has the income tax exemption for mothers.
    pub mother: bool,
}

/// One year's tax rules. Rates are in hundredths of a percent, amounts are per
/// month and in hundredths of the currency.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaxYear {
    pub year: i64,
    pub income_tax: u64,
    pub contribution: u64,
    /// Taken off the tax on pay up to the minimum wage; fades out at twice that.
    pub wage_credit: u64,
    pub minimum_wage: u64,
    /// Pay that is free of income tax under 25, and for mothers. None has no limit.
    pub under_25: u64,
    pub mothers: Option<u64>,
    /// Off the tax for each child, with one, two, and three or more children.
    pub children: [u64; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BonusSettings {
    pub rules: Vec<BonusRule>,
    /// Ready-made comments for giving and for denying a bonus.
    pub comments: Vec<String>,
    pub denials: Vec<String>,
}

/// A bonus that everyone gets each time they have worked for so long.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BonusRule {
    pub minutes: u32,
    pub amount: u64,
    /// Work from this day on counts, up to and including `to`.
    pub from: String,
    pub to: Option<String>,
    /// Start counting again each month, instead of carrying hours over.
    #[serde(default)]
    pub monthly: bool,
}

/// A bonus given by hand.
#[derive(Clone, Serialize, Deserialize)]
pub struct Bonus {
    pub id: u64,
    pub user: u64,
    pub date: String,
    pub amount: u64,
    pub comment: String,
    pub by: String,
}

/// A time in which a person gets no bonuses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Denial {
    pub id: u64,
    pub user: u64,
    pub from: String,
    pub to: Option<String>,
    pub comment: String,
    pub by: String,
}

/// People who share a mail address and a section in the schedule. A person can be
/// in several groups, or in none.
#[derive(Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: u64,
    pub name: String,
    /// The part before the @. Never the same as a username.
    pub address: String,
    pub color: u8,
    pub members: Vec<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub start: String,
    pub end: String,
    pub color: u8,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub org: String,
    pub domain: String,
    /// Earlier domains still accepted for delivery, so old addresses keep working.
    pub old_domains: Vec<String>,
    pub templates: Vec<Template>,
    /// Defaults for people without their own.
    #[serde(default)]
    pub max_minutes: Option<u32>,
    #[serde(default)]
    pub wages: Vec<Rate>,
    /// ISO 4217 code.
    #[serde(default = "default_currency")]
    pub currency: String,
    #[serde(default)]
    pub country: Country,
    /// Entered or changed by an administrator; the rest is built in.
    #[serde(default)]
    pub tax_years: Vec<TaxYear>,
    #[serde(default)]
    pub bonus: BonusSettings,
}
pub fn default_currency() -> String {
    "HUF".into()
}

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub user: u64,
    pub expires: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Addr {
    pub name: String,
    pub email: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Folder {
    Inbox,
    Sent,
    Drafts,
    Trash,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Msg {
    pub id: u64,
    pub blob: u64,
    pub folder: Folder,
    /// Where "restore" puts a trashed message back.
    pub home: Folder,
    pub from: Addr,
    pub to: Vec<Addr>,
    pub cc: Vec<Addr>,
    pub subject: String,
    pub preview: String,
    pub date: i64,
    pub size: u64,
    pub read: bool,
    pub attachments: usize,
}

/// How a shift went. Until an administrator says otherwise, it was completed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    #[default]
    Completed,
    Unfinished,
    Absent,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Shift {
    pub id: u64,
    pub user: u64,
    pub date: String,
    pub start: String,
    pub end: String,
    pub label: String,
    pub note: String,
    pub color: u8,
    #[serde(default)]
    pub outcome: Outcome,
    /// Minutes worked in an unfinished shift.
    #[serde(default)]
    pub worked: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pending,
    Approved,
    Declined,
    Cancelled,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Holiday {
    pub id: u64,
    pub user: u64,
    pub from: String,
    pub to: String,
    pub kind: String,
    pub note: String,
    pub status: Status,
    pub comment: String,
    pub decided_by: String,
    pub created: i64,
}

#[derive(Serialize, Deserialize)]
pub struct LogEntry {
    pub id: u64,
    pub time: i64,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub size: u64,
    pub via: String,
    pub delivered: bool,
    pub detail: String,
}

pub fn msg_key(user: u64, id: u64) -> u64 {
    user << 40 | id
}
pub fn msg_range(user: u64) -> (u64, u64) {
    (user << 40, (user + 1) << 40)
}

pub struct Store {
    db: Database,
}

impl Store {
    pub fn open(path: &Path) -> Res<Store> {
        let db = Database::builder().set_cache_size(64 << 20).create(path)?;
        let tx = db.begin_write()?;
        for t in [USERS, MSGS, BLOBS, BLOB_REFS, USAGE, SHIFTS, HOLIDAYS, MAILLOG, GROUPS, BONUSES, DENIALS] {
            tx.open_table(t)?;
        }
        tx.open_table(NAMED)?;
        tx.commit()?;
        Ok(Store { db })
    }

    pub fn read<T>(&self, f: impl FnOnce(&ReadTransaction) -> Res<T>) -> Res<T> {
        f(&self.db.begin_read()?)
    }

    /// Runs `f` in a transaction: everything it wrote is kept if it returns Ok,
    /// nothing is if it returns Err.
    pub fn write<T>(&self, f: impl FnOnce(&WriteTransaction) -> Res<T>) -> Res<T> {
        let tx = self.db.begin_write()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }
}

/// Reads that work in both kinds of transaction.
pub trait Tx {
    fn raw(&self, t: Table, key: u64) -> Res<Option<Vec<u8>>>;
    fn named_raw(&self, key: &str) -> Res<Option<Vec<u8>>>;
    fn named_with_prefix(&self, prefix: &str) -> Res<Vec<(String, Vec<u8>)>>;
    /// Visits keys in `lo..hi`, newest first if `rev`, until `f` returns false.
    fn scan(&self, t: Table, range: (u64, u64), rev: bool, f: &mut dyn FnMut(u64, &[u8]) -> Res<bool>) -> Res<()>;

    fn get<T: DeserializeOwned>(&self, t: Table, key: u64) -> Res<Option<T>> {
        self.raw(t, key)?.map(|b| Ok(serde_json::from_slice(&b)?)).transpose()
    }
    fn named<T: DeserializeOwned>(&self, key: &str) -> Res<Option<T>> {
        self.named_raw(key)?.map(|b| Ok(serde_json::from_slice(&b)?)).transpose()
    }
    fn list<T: DeserializeOwned>(&self, t: Table, range: (u64, u64)) -> Res<Vec<T>> {
        let mut out = Vec::new();
        self.scan(t, range, false, &mut |_, b| {
            out.push(serde_json::from_slice(b)?);
            Ok(true)
        })?;
        Ok(out)
    }
    fn all<T: DeserializeOwned>(&self, t: Table) -> Res<Vec<T>> {
        self.list(t, (0, u64::MAX))
    }
    fn user(&self, id: u64) -> Res<User> {
        self.get(USERS, id)?.ok_or_else(|| fail(404, "That person no longer exists."))
    }
    fn user_by_name(&self, username: &str) -> Res<Option<User>> {
        match self.named::<u64>(&format!("name:{username}"))? {
            Some(id) => self.get(USERS, id),
            None => Ok(None),
        }
    }
    fn settings(&self) -> Res<Settings> {
        self.named("settings")?.ok_or_else(|| fail(409, "Setup has not been completed yet."))
    }
    fn usage(&self, user: u64) -> Res<u64> {
        Ok(self.get(USAGE, user)?.unwrap_or(0))
    }
}

macro_rules! impl_tx {
    ($t:ty) => {
        impl Tx for $t {
            fn raw(&self, t: Table, key: u64) -> Res<Option<Vec<u8>>> {
                Ok(self.open_table(t)?.get(key)?.map(|v| v.value().to_vec()))
            }
            fn named_raw(&self, key: &str) -> Res<Option<Vec<u8>>> {
                Ok(self.open_table(NAMED)?.get(key)?.map(|v| v.value().to_vec()))
            }
            fn named_with_prefix(&self, prefix: &str) -> Res<Vec<(String, Vec<u8>)>> {
                let mut out = Vec::new();
                for row in self.open_table(NAMED)?.range(prefix..)? {
                    let (k, v) = row?;
                    if !k.value().starts_with(prefix) {
                        break;
                    }
                    out.push((k.value().to_string(), v.value().to_vec()));
                }
                Ok(out)
            }
            fn scan(&self, t: Table, range: (u64, u64), rev: bool, f: &mut dyn FnMut(u64, &[u8]) -> Res<bool>) -> Res<()> {
                let table = self.open_table(t)?;
                let mut rows = table.range(range.0..range.1)?;
                while let Some(row) = if rev { rows.next_back() } else { rows.next() } {
                    let (k, v) = row?;
                    if !f(k.value(), v.value())? {
                        break;
                    }
                }
                Ok(())
            }
        }
    };
}
impl_tx!(ReadTransaction);
impl_tx!(WriteTransaction);

pub trait WriteTx: Tx {
    fn put_raw(&self, t: Table, key: u64, value: &[u8]) -> Res<()>;
    fn del(&self, t: Table, key: u64) -> Res<()>;
    fn put_named_raw(&self, key: &str, value: &[u8]) -> Res<()>;
    fn del_named(&self, key: &str) -> Res<()>;

    fn put<T: Serialize>(&self, t: Table, key: u64, value: &T) -> Res<()> {
        self.put_raw(t, key, &serde_json::to_vec(value)?)
    }
    fn put_named<T: Serialize>(&self, key: &str, value: &T) -> Res<()> {
        self.put_named_raw(key, &serde_json::to_vec(value)?)
    }
    fn next_id(&self) -> Res<u64> {
        let id = self.named::<u64>("seq")?.unwrap_or(0) + 1;
        self.put_named("seq", &id)?;
        Ok(id)
    }
}

impl WriteTx for WriteTransaction {
    fn put_raw(&self, t: Table, key: u64, value: &[u8]) -> Res<()> {
        self.open_table(t)?.insert(key, value)?;
        Ok(())
    }
    fn del(&self, t: Table, key: u64) -> Res<()> {
        self.open_table(t)?.remove(key)?;
        Ok(())
    }
    fn put_named_raw(&self, key: &str, value: &[u8]) -> Res<()> {
        self.open_table(NAMED)?.insert(key, value)?;
        Ok(())
    }
    fn del_named(&self, key: &str) -> Res<()> {
        self.open_table(NAMED)?.remove(key)?;
        Ok(())
    }
}

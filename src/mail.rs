//! Mailboxes: composing, delivering, listing and removing messages.
use crate::error::{fail, Res};
use crate::groups;
use crate::store::*;
use crate::util::{line, now};
use mail_builder::{headers::address::Address, MessageBuilder};
use mail_parser::MessageParser;
use serde::{Deserialize, Serialize};

/// Largest message accepted, as encoded for transport.
pub const MAX_RAW: usize = 36 * 1024 * 1024;
/// Largest total of attachments in the web composer; encoding adds a third.
pub const MAX_UPLOAD: usize = 25 * 1024 * 1024;
const MAX_RECIPIENTS: usize = 500;
const PAGE: usize = 50;

pub fn address_of(u: &User, s: &Settings) -> Addr {
    Addr { name: u.name.clone(), email: format!("{}@{}", u.username, s.domain) }
}

pub fn is_local(domain: &str, s: &Settings) -> bool {
    domain.eq_ignore_ascii_case(&s.domain) || s.old_domains.iter().any(|d| d.eq_ignore_ascii_case(domain))
}

/// What an address stands for.
pub struct Target {
    pub addr: Addr,
    pub users: Vec<User>,
    pub group: bool,
}

/// Finds the mailboxes behind an address; a bare username counts as local.
pub fn resolve(tx: &impl Tx, s: &Settings, address: &str) -> Res<Target> {
    let address = address.trim().trim_start_matches('<').trim_end_matches('>').to_lowercase();
    let (name, domain) = address.rsplit_once('@').unwrap_or((&address, &s.domain));
    if !is_local(domain, s) {
        return Err(fail(400, format!("“{address}” is outside {}. This server only delivers mail locally.", s.domain)));
    }
    if name == "postmaster" {
        let users = tx.all::<User>(USERS)?.into_iter().filter(|u| u.admin && u.active).collect();
        return Ok(Target { addr: Addr { name: "Administrators".into(), email: format!("postmaster@{}", s.domain) }, users, group: false });
    }
    if name == "scheduler" {
        return Err(fail(400, "The scheduler sends automatic messages and can't receive replies."));
    }
    if let Some(g) = groups::by_address(tx, name)? {
        let mut users = vec![];
        for id in &g.members {
            users.push(tx.user(*id)?);
        }
        users.retain(|u| u.active);
        if users.is_empty() {
            return Err(fail(400, format!("Nobody in the group {} can receive mail.", g.name)));
        }
        return Ok(Target { addr: Addr { email: format!("{}@{}", g.address, s.domain), name: g.name }, users, group: true });
    }
    match tx.user_by_name(name)? {
        Some(u) if u.active => Ok(Target { addr: address_of(&u, s), users: vec![u], group: false }),
        Some(u) => Err(fail(400, format!("{}'s account is deactivated, so it can't receive mail.", u.name))),
        None => Err(fail(400, format!("There is no mailbox “{address}”."))),
    }
}

#[derive(Default)]
pub struct Draft {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    pub in_reply_to: String,
    pub references: Vec<String>,
    /// (file name, content type, data)
    pub files: Vec<(String, String, Vec<u8>)>,
}

fn random_id() -> Res<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| fail(500, "No random numbers available."))?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

/// Builds the RFC 5322 message. `with_bcc` is for the sender's own copy only.
fn build(d: &Draft, from: &Addr, domain: &str, to: &[Addr], cc: &[Addr], bcc: &[Addr], id: &str) -> Res<Vec<u8>> {
    fn list(v: &[Addr]) -> Address<'_> {
        Address::new_list(
            v.iter()
                .map(|a| Address::new_address((!a.name.is_empty()).then_some(a.name.as_str()), a.email.as_str()))
                .collect(),
        )
    }
    let mut m = MessageBuilder::new()
        .message_id(format!("{id}@{domain}"))
        .date(now() / 1000)
        .from((from.name.as_str(), from.email.as_str()))
        .subject(line(&d.subject, 300))
        .text_body(d.text.as_str());
    if !to.is_empty() {
        m = m.to(list(to));
    }
    if !cc.is_empty() {
        m = m.cc(list(cc));
    }
    if !bcc.is_empty() {
        m = m.bcc(list(bcc));
    }
    let msg_id = |s: &str| -> Option<String> {
        let s = s.trim().trim_matches(['<', '>']);
        let ok = !s.is_empty() && s.len() < 300 && s.bytes().all(|b| b.is_ascii_graphic() && b != b'<' && b != b'>');
        ok.then(|| s.to_string())
    };
    if let Some(r) = msg_id(&d.in_reply_to) {
        let mut refs: Vec<String> = d.references.iter().filter_map(|s| msg_id(s)).collect();
        if !refs.contains(&r) {
            refs.push(r.clone());
        }
        let skip = refs.len().saturating_sub(20);
        m = m.in_reply_to(r).references(refs.split_off(skip));
    }
    for (name, kind, data) in &d.files {
        let ok = kind.len() < 100 && kind.split('/').count() == 2 && kind.bytes().all(|b| b.is_ascii_alphanumeric() || b"/.+-_".contains(&b));
        let kind = if ok && !kind.starts_with("multipart/") && !kind.starts_with("message/") { kind.as_str() } else { "application/octet-stream" };
        let name = line(&name.replace(['/', '\\'], "_"), 200);
        m = m.attachment(kind, if name.is_empty() { "file".to_string() } else { name }, data.as_slice());
    }
    let raw = m.write_to_vec()?;
    if raw.len() > MAX_RAW {
        return Err(fail(413, "The message is too large."));
    }
    Ok(raw)
}

fn addresses(list: Option<mail_parser::AddressList<'_>>) -> Vec<Addr> {
    let Some(list) = list else { return vec![] };
    list.mailboxes()
        .map(|m| Addr { name: line(m.name().unwrap_or(""), 200), email: line(m.address().unwrap_or(""), 320) })
        .filter(|a| !a.email.is_empty() || !a.name.is_empty())
        .take(MAX_RECIPIENTS)
        .collect()
}

pub fn put_blob(tx: &impl WriteTx, raw: &[u8]) -> Res<u64> {
    let id = tx.next_id()?;
    tx.put_raw(BLOBS, id, raw)?;
    tx.put(BLOB_REFS, id, &0u64)?;
    Ok(id)
}

/// Files a stored blob into one mailbox. Quotas are the caller's business.
fn file(tx: &impl WriteTx, user: u64, blob: u64, raw: &[u8], folder: Folder, read: bool) -> Res<u64> {
    let parsed = MessageParser::default().parse(raw);
    let m = parsed.as_ref();
    let preview = m.and_then(|m| m.body_preview(200)).unwrap_or_default();
    let msg = Msg {
        id: tx.next_id()?,
        blob,
        folder,
        home: folder,
        from: addresses(m.and_then(|m| m.from())).into_iter().next().unwrap_or_default(),
        to: addresses(m.and_then(|m| m.to())),
        cc: addresses(m.and_then(|m| m.cc())),
        subject: line(m.and_then(|m| m.subject()).unwrap_or(""), 300),
        preview: line(&preview.split_whitespace().collect::<Vec<_>>().join(" "), 200),
        date: now(),
        size: raw.len() as u64,
        read,
        attachments: m.map_or(0, |m| m.attachments().count()),
    };
    tx.put(MSGS, msg_key(user, msg.id), &msg)?;
    tx.put(BLOB_REFS, blob, &(tx.get::<u64>(BLOB_REFS, blob)?.unwrap_or(0) + 1))?;
    tx.put(USAGE, user, &(tx.usage(user)? + msg.size))?;
    Ok(msg.id)
}

/// Removes a message for good and frees its space.
pub fn purge(tx: &impl WriteTx, user: u64, m: &Msg) -> Res<()> {
    tx.del(MSGS, msg_key(user, m.id))?;
    tx.put(USAGE, user, &tx.usage(user)?.saturating_sub(m.size))?;
    match tx.get::<u64>(BLOB_REFS, m.blob)?.unwrap_or(0) {
        0 | 1 => {
            tx.del(BLOBS, m.blob)?;
            tx.del(BLOB_REFS, m.blob)
        }
        n => tx.put(BLOB_REFS, m.blob, &(n - 1)),
    }
}

pub struct Envelope<'a> {
    pub from: &'a str,
    pub via: &'a str,
}

fn log(tx: &impl WriteTx, env: &Envelope, to: &str, subject: &str, size: u64, problem: Option<&str>) -> Res<()> {
    let id = tx.next_id()?;
    let entry = LogEntry {
        id,
        time: now(),
        from: line(env.from, 320),
        to: to.to_string(),
        subject: line(subject, 300),
        size,
        via: env.via.to_string(),
        delivered: problem.is_none(),
        detail: problem.unwrap_or("").to_string(),
    };
    tx.put(MAILLOG, id, &entry)
}

/// The name of the first recipient whose mailbox can't take `size` more bytes.
pub fn first_full(tx: &impl Tx, rcpts: &[User], size: u64) -> Res<Option<String>> {
    for u in rcpts {
        if tx.usage(u.id)? + size > u.quota {
            return Ok(Some(u.name.clone()));
        }
    }
    Ok(None)
}

fn too_full(name: &str) -> crate::error::Error {
    fail(507, format!("{name}'s mailbox is full, so the message was not delivered to anyone."))
}

/// Delivers to every recipient or, if any mailbox is full, to none.
pub fn deliver(tx: &impl WriteTx, env: &Envelope, rcpts: &[User], raw: &[u8]) -> Res<u64> {
    let size = raw.len() as u64;
    if let Some(name) = first_full(tx, rcpts, size)? {
        return Err(too_full(&name));
    }
    let s = tx.settings()?;
    let subject = MessageParser::default().parse(raw).and_then(|m| m.subject().map(str::to_string)).unwrap_or_default();
    let blob = put_blob(tx, raw)?;
    for u in rcpts {
        file(tx, u.id, blob, raw, Folder::Inbox, false)?;
        log(tx, env, &address_of(u, &s).email, &subject, size, None)?;
    }
    Ok(blob)
}

/// Notes a refused message in the mail log, in its own transaction.
pub fn log_refusal(store: &Store, env: &Envelope, to: &str, size: u64, reason: &str) {
    let _ = store.write(|tx| log(tx, env, &line(to, 500), "", size, Some(reason)));
}

/// What the sender's addresses resolve to: header addresses and unique mailboxes.
fn recipients(tx: &impl Tx, s: &Settings, sender: &User, list: &[String], boxes: &mut Vec<User>) -> Res<Vec<Addr>> {
    let mut out: Vec<Addr> = Vec::new();
    for a in list.iter().map(|a| a.trim()).filter(|a| !a.is_empty()) {
        let Target { addr, mut users, group } = resolve(tx, s, a)?;
        if group {
            // Senders have their copy in Sent already.
            users.retain(|u| u.id != sender.id);
            if users.is_empty() {
                return Err(fail(400, format!("There is nobody else in the group {}.", addr.name)));
            }
        }
        if !out.contains(&addr) {
            out.push(addr);
        }
        for u in users {
            if !boxes.iter().any(|b| b.id == u.id) {
                boxes.push(u);
            }
        }
    }
    Ok(out)
}

/// Sends from the web interface: delivers, keeps a copy in Sent, drops the draft.
pub fn send(tx: &impl WriteTx, sender: &User, d: &Draft, draft_id: Option<u64>) -> Res<()> {
    let s = tx.settings()?;
    let mut boxes = Vec::new();
    let to = recipients(tx, &s, sender, &d.to, &mut boxes)?;
    let cc = recipients(tx, &s, sender, &d.cc, &mut boxes)?;
    let bcc = recipients(tx, &s, sender, &d.bcc, &mut boxes)?;
    if boxes.is_empty() {
        return Err(fail(400, "Add at least one recipient."));
    }
    if boxes.len() > MAX_RECIPIENTS {
        return Err(fail(400, format!("A message can go to at most {MAX_RECIPIENTS} people.")));
    }
    if let Some(id) = draft_id {
        drop_draft(tx, sender.id, id)?;
    }
    let from = address_of(sender, &s);
    let id = random_id()?;
    let raw = build(d, &from, &s.domain, &to, &cc, &[], &id)?;
    let blob = deliver(tx, &Envelope { from: &from.email, via: "web" }, &boxes, &raw)?;
    // Recipients never see Bcc, so the sender's copy differs when there is one.
    let (own, own_blob) = if bcc.is_empty() {
        (raw, blob)
    } else {
        let own = build(d, &from, &s.domain, &to, &cc, &bcc, &id)?;
        let blob = put_blob(tx, &own)?;
        (own, blob)
    };
    if first_full(tx, std::slice::from_ref(sender), own.len() as u64)?.is_some() {
        return Err(fail(507, "Your mailbox is full, so the message was not sent. Empty the trash or delete old mail first."));
    }
    file(tx, sender.id, own_blob, &own, Folder::Sent, true)?;
    Ok(())
}

fn drop_draft(tx: &impl WriteTx, user: u64, id: u64) -> Res<()> {
    match tx.get::<Msg>(MSGS, msg_key(user, id))? {
        Some(m) if m.folder == Folder::Drafts => purge(tx, user, &m),
        _ => Ok(()),
    }
}

/// Stores a draft (replacing `draft_id`) without checking its recipients.
pub fn save_draft(tx: &impl WriteTx, user: &User, d: &Draft, draft_id: Option<u64>) -> Res<u64> {
    let s = tx.settings()?;
    let loose = |v: &[String]| -> Vec<Addr> {
        v.iter()
            .map(|a| line(a, 320))
            .filter(|a| !a.is_empty())
            .map(|a| Addr { name: String::new(), email: if a.contains('@') { a } else { format!("{a}@{}", s.domain) } })
            .take(MAX_RECIPIENTS)
            .collect()
    };
    if let Some(id) = draft_id {
        drop_draft(tx, user.id, id)?;
    }
    let raw = build(d, &address_of(user, &s), &s.domain, &loose(&d.to), &loose(&d.cc), &loose(&d.bcc), &random_id()?)?;
    if first_full(tx, std::slice::from_ref(user), raw.len() as u64)?.is_some() {
        return Err(fail(507, "Your mailbox is full, so the draft was not saved."));
    }
    let blob = put_blob(tx, &raw)?;
    file(tx, user.id, blob, &raw, Folder::Drafts, true)
}

/// Sends an automatic message. A full mailbox is logged, never an error, so it
/// can't block the action that caused the message.
pub fn notify(tx: &impl WriteTx, to: &User, subject: &str, text: &str) -> Res<()> {
    let s = tx.settings()?;
    let from = Addr { name: format!("{} schedule", s.org), email: format!("scheduler@{}", s.domain) };
    let d = Draft { subject: subject.into(), text: text.into(), ..Default::default() };
    let addr = address_of(to, &s);
    let raw = build(&d, &from, &s.domain, std::slice::from_ref(&addr), &[], &[], &random_id()?)?;
    let env = Envelope { from: &from.email, via: "schedule" };
    match deliver(tx, &env, std::slice::from_ref(to), &raw) {
        Err(e) if e.status == 507 => log(tx, &env, &addr.email, subject, raw.len() as u64, Some("Mailbox full")),
        other => other.map(|_| ()),
    }
}

#[derive(Serialize)]
pub struct Page {
    pub messages: Vec<Msg>,
    /// Pass as `before` to get the next page.
    pub next: Option<u64>,
}

pub fn list(tx: &impl Tx, user: u64, folder: Folder, query: &str, before: Option<u64>) -> Res<Page> {
    let q = query.trim().to_lowercase();
    let (lo, hi) = msg_range(user);
    let hi = before.map_or(hi, |b| msg_key(user, b.min((1 << 40) - 1)));
    let mut page = Page { messages: vec![], next: None };
    tx.scan(MSGS, (lo, hi), true, &mut |_, b| {
        let m: Msg = serde_json::from_slice(b)?;
        let hit = |s: &str| s.to_lowercase().contains(&q);
        let who = |a: &Addr| hit(&a.name) || hit(&a.email);
        let matches = q.is_empty()
            || hit(&m.subject)
            || hit(&m.preview)
            || who(&m.from)
            || m.to.iter().chain(&m.cc).any(who);
        if m.folder == folder && matches {
            if page.messages.len() == PAGE {
                page.next = page.messages.last().map(|m| m.id);
                return Ok(false);
            }
            page.messages.push(m);
        }
        Ok(true)
    })?;
    Ok(page)
}

pub fn unread(tx: &impl Tx, user: u64) -> Res<usize> {
    let mut n = 0;
    tx.scan(MSGS, msg_range(user), false, &mut |_, b| {
        let m: Msg = serde_json::from_slice(b)?;
        n += (m.folder == Folder::Inbox && !m.read) as usize;
        Ok(true)
    })?;
    Ok(n)
}

pub fn load(tx: &impl Tx, user: u64, id: u64) -> Res<(Msg, Vec<u8>)> {
    let gone = || fail(404, "That message no longer exists.");
    if id >= 1 << 40 {
        return Err(gone());
    }
    let m: Msg = tx.get(MSGS, msg_key(user, id))?.ok_or_else(gone)?;
    let raw = tx.raw(BLOBS, m.blob)?.ok_or_else(gone)?;
    Ok((m, raw))
}

#[derive(Serialize)]
pub struct Attachment {
    pub name: String,
    pub size: usize,
}

#[derive(Serialize)]
pub struct View {
    #[serde(flatten)]
    pub msg: Msg,
    pub bcc: Vec<Addr>,
    pub reply_to: Vec<Addr>,
    pub text: String,
    pub has_html: bool,
    pub files: Vec<Attachment>,
    pub message_id: String,
    pub in_reply_to: String,
    pub references: Vec<String>,
}

pub fn view(msg: Msg, raw: &[u8]) -> View {
    let parsed = MessageParser::default().parse(raw);
    let m = parsed.as_ref();
    let ids = |l: Option<mail_parser::TextList<'_>>| l.map(|l| l.iter().map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
    View {
        bcc: addresses(m.and_then(|m| m.bcc())),
        reply_to: addresses(m.and_then(|m| m.reply_to())),
        text: m.and_then(|m| m.body_text(0)).unwrap_or_default().into_owned(),
        has_html: m.is_some_and(|m| m.parts().any(|p| p.in_html_body() && p.is_content_type("text", "html"))),
        files: m.map_or(vec![], |m| m.attachments().map(|p| Attachment { name: file_name(&p), size: p.decoded_len() }).collect()),
        message_id: m.and_then(|m| m.message_id()).unwrap_or("").to_string(),
        in_reply_to: ids(m.and_then(|m| m.in_reply_to())).pop().unwrap_or_default(),
        references: ids(m.and_then(|m| m.references())),
        msg,
    }
}

fn file_name(p: &mail_parser::MessagePart<'_>) -> String {
    let name = line(&p.attachment_name().unwrap_or("").replace(['/', '\\'], "_"), 200);
    if !name.is_empty() {
        name
    } else if p.is_message() {
        "message.eml".into()
    } else {
        "attachment".into()
    }
}

pub fn attachment(raw: &[u8], index: usize) -> Res<(String, Vec<u8>)> {
    let parsed = MessageParser::default().parse(raw);
    let part = parsed.as_ref().and_then(|m| m.attachments().nth(index));
    let part = part.ok_or_else(|| fail(404, "That attachment does not exist."))?;
    Ok((file_name(&part), part.decoded().into_owned()))
}

pub fn html(raw: &[u8]) -> String {
    let parsed = MessageParser::default().parse(raw);
    parsed.as_ref().and_then(|m| m.body_html(0)).unwrap_or_default().into_owned()
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Read,
    Unread,
    Trash,
    Restore,
    /// For good.
    Delete,
}

pub fn act(tx: &impl WriteTx, user: u64, ids: &[u64], action: Action) -> Res<()> {
    for id in ids.iter().filter(|id| **id < 1 << 40) {
        let key = msg_key(user, *id);
        let Some(mut m) = tx.get::<Msg>(MSGS, key)? else { continue };
        match action {
            Action::Read => m.read = true,
            Action::Unread => m.read = false,
            Action::Trash => {
                if m.folder != Folder::Trash {
                    m.home = m.folder;
                }
                m.folder = Folder::Trash;
            }
            Action::Restore => m.folder = m.home,
            Action::Delete => {
                purge(tx, user, &m)?;
                continue;
            }
        }
        tx.put(MSGS, key, &m)?;
    }
    Ok(())
}

pub fn empty_trash(tx: &impl WriteTx, user: u64) -> Res<()> {
    for m in tx.list::<Msg>(MSGS, msg_range(user))? {
        if m.folder == Folder::Trash {
            purge(tx, user, &m)?;
        }
    }
    Ok(())
}

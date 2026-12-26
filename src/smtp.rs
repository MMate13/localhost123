//! SMTP listener, so devices, scripts and mail programs can send to local
//! mailboxes. It never relays: recipients outside the local domain are refused.
use crate::auth::authenticate;
use crate::error::{fail, Res};
use crate::mail::{self, Envelope, MAX_RAW};
use crate::store::*;
use crate::util::{line, now};
use crate::App;
use base64::{engine::general_purpose::STANDARD, Engine};
use mail_parser::MessageParser;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

const MAX_LINE: usize = 2048;
const MAX_RCPT: usize = 100;
const MAX_ERRORS: u32 = 20;
const IDLE: Duration = Duration::from_secs(120);

pub async fn serve(listener: TcpListener, app: App) {
    static SLOTS: Semaphore = Semaphore::const_new(64);
    loop {
        // Waiting for a slot first leaves extra connections in the OS queue.
        let Ok(slot) = SLOTS.acquire().await else { return };
        match listener.accept().await {
            Ok((stream, peer)) => {
                let app = app.clone();
                tokio::spawn(async move {
                    let _slot = slot;
                    let _ = session(stream, peer, app).await;
                });
            }
            Err(e) => {
                eprintln!("SMTP accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

/// One line without its line ending. None at end of input.
async fn read_line(r: &mut (impl AsyncBufRead + Unpin), max: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    let n = tokio::time::timeout(IDLE, r.take(max as u64).read_until(b'\n', &mut buf)).await??;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() != Some(&b'\n') {
        return Err(std::io::Error::other("line too long or cut off"));
    }
    buf.pop();
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    Ok(Some(buf))
}

/// Reads the message up to the final dot. Only CRLF.CRLF ends it; accepting other
/// line endings there would allow a second message to be smuggled in.
/// None means it was larger than allowed (and was read to its end anyway).
async fn read_data(r: &mut (impl AsyncBufRead + Unpin)) -> std::io::Result<Option<Vec<u8>>> {
    let mut out: Vec<u8> = Vec::new();
    let mut total = 0usize;
    let mut at_line_start = true;
    loop {
        let mut chunk = Vec::new();
        let n = tokio::time::timeout(IDLE, (&mut *r).take(64 * 1024).read_until(b'\n', &mut chunk)).await??;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        if at_line_start && chunk == b".\r\n" {
            return Ok((total <= MAX_RAW).then_some(out));
        }
        let stuffed = at_line_start && chunk[0] == b'.';
        at_line_start = chunk.ends_with(b"\r\n");
        total += n;
        if total > MAX_RAW * 2 {
            return Err(std::io::Error::other("message far too large"));
        }
        if total <= MAX_RAW {
            out.extend_from_slice(&chunk[stuffed as usize..]);
        } else {
            out = Vec::new();
        }
    }
}

async fn say(w: &mut (impl AsyncWrite + Unpin), text: &str) -> std::io::Result<()> {
    w.write_all(format!("{text}\r\n").as_bytes()).await
}

/// The address in `FROM:<a@b> SIZE=123` and the announced size.
fn path(arg: &str, keyword: &str) -> Option<(String, u64)> {
    let head = arg.get(..keyword.len())?;
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    let rest = arg[keyword.len()..].trim_start().strip_prefix('<')?;
    let (addr, params) = rest.split_once('>')?;
    let size = params.split_whitespace().find_map(|p| p.to_ascii_uppercase().strip_prefix("SIZE=")?.parse().ok());
    (addr.len() <= 320).then(|| (line(addr, 320), size.unwrap_or(0)))
}

fn local_user(address: &str, s: &Settings) -> Option<String> {
    let (name, domain) = address.rsplit_once('@')?;
    mail::is_local(domain, s).then(|| name.to_lowercase())
}

/// Nobody may pose as a local user: local senders have to be signed in as that user.
fn check_sender(address: &str, user: Option<&User>, s: &Settings) -> Res<()> {
    match (user, local_user(address, s)) {
        (Some(u), Some(name)) if name == u.username => Ok(()),
        (Some(u), _) => Err(fail(553, format!("You are signed in as {} and can only send from that address", u.username))),
        (None, Some(_)) => Err(fail(530, "Sign in to send from a local address")),
        (None, None) => Ok(()),
    }
}

fn accept(store: &Store, user: Option<&User>, from: &str, rcpts: &[User], helo: &str, peer: SocketAddr, body: &[u8]) -> Res<()> {
    let s = store.read(|tx| tx.settings())?;
    let parsed = MessageParser::default().parse(body);
    let senders: Vec<String> = parsed
        .as_ref()
        .and_then(|m| m.from())
        .map(|l| l.mailboxes().map(|m| m.address().unwrap_or("").to_string()).collect())
        .unwrap_or_default();
    if senders.is_empty() {
        return Err(fail(554, "The message has no From header"));
    }
    for a in &senders {
        check_sender(a, user, &s)?;
    }
    let received = format!(
        "Return-Path: <{from}>\r\nReceived: from {helo} ([{}])\r\n\tby {} with ESMTP{};\r\n\t{}\r\n",
        peer.ip(),
        s.domain,
        if user.is_some() { "A" } else { "" },
        mail_builder::headers::date::Date::new(now() / 1000).to_rfc822(),
    );
    let raw = [received.as_bytes(), body].concat();
    let shown = if from.is_empty() { &senders[0] } else { from };
    let env = Envelope { from: shown, via: "smtp" };
    let done = store.write(|tx| mail::deliver(tx, &env, rcpts, &raw).map(|_| ()));
    if let Err(e) = &done {
        let to: Vec<&str> = rcpts.iter().map(|u| u.username.as_str()).collect();
        mail::log_refusal(store, &env, &to.join(", "), raw.len() as u64, &e.msg);
    }
    done
}

/// Maps an application error onto an SMTP reply.
fn reply(e: &crate::error::Error) -> String {
    let code = match e.status {
        530 | 553 | 554 => e.status,
        507 => 552,
        500 => 451,
        429 => 454,
        _ => 550,
    };
    format!("{code} {}", line(&e.msg, 400))
}

async fn session(stream: TcpStream, peer: SocketAddr, app: App) -> Res<()> {
    let (r, mut w) = stream.into_split();
    let mut r = BufReader::new(r);
    let settings = {
        let app = app.clone();
        tokio::task::spawn_blocking(move || app.store.read(|tx| tx.settings())).await?
    };
    let Ok(settings) = settings else {
        say(&mut w, "421 Setup has not been completed yet").await?;
        return Ok(());
    };
    say(&mut w, &format!("220 {} localhost123 ESMTP", settings.domain)).await?;
    let mut helo = String::new();
    let mut user: Option<User> = None;
    let mut from: Option<(String, u64)> = None;
    let mut rcpts: Vec<User> = Vec::new();
    let mut errors = 0;
    while let Some(l) = read_line(&mut r, MAX_LINE).await? {
        let l = String::from_utf8_lossy(&l).trim().to_string();
        let (verb, arg) = l.split_once(' ').unwrap_or((&l, ""));
        let arg = arg.trim();
        let answer = match verb.to_ascii_uppercase().as_str() {
            v @ ("EHLO" | "HELO") => {
                helo = arg.chars().filter(|c| c.is_ascii_alphanumeric() || ".-[]:".contains(*c)).take(100).collect();
                if helo.is_empty() {
                    helo = "unknown".into();
                }
                (from, rcpts) = (None, vec![]);
                if v == "HELO" {
                    format!("250 {}", settings.domain)
                } else {
                    format!("250-{}\r\n250-SIZE {MAX_RAW}\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN", settings.domain)
                }
            }
            "NOOP" => "250 OK".into(),
            "RSET" => {
                (from, rcpts) = (None, vec![]);
                "250 OK".into()
            }
            "VRFY" => "252 Send a message to find out".into(),
            "QUIT" => {
                say(&mut w, "221 Bye").await?;
                return Ok(());
            }
            "AUTH" if user.is_some() || from.is_some() => "503 Not now".into(),
            "AUTH" => match credentials(&mut r, &mut w, arg).await? {
                None => "501 Could not read the credentials".into(),
                Some((name, password)) => {
                    let app = app.clone();
                    let _permit = crate::HASHING.acquire().await;
                    let found = tokio::task::spawn_blocking(move || {
                        authenticate(&app.store, &app.throttle, &peer.ip().to_string(), &name, &password)
                    })
                    .await?;
                    match found {
                        Ok(u) if u.must_change => "535 Sign in to the web interface and set your own password first".into(),
                        Ok(u) => {
                            user = Some(u);
                            "235 Signed in".into()
                        }
                        Err(e) if e.status == 429 => reply(&e),
                        Err(e) => format!("535 {}", e.msg),
                    }
                }
            },
            _ if helo.is_empty() => "503 Say EHLO first".into(),
            "MAIL" => match path(arg, "FROM:") {
                _ if from.is_some() => "503 A message is already in progress".into(),
                None => "501 Use MAIL FROM:<address>".into(),
                Some((_, size)) if size > MAX_RAW as u64 => "552 The message is too large".into(),
                Some((a, size)) => match if a.is_empty() { Ok(()) } else { check_sender(&a, user.as_ref(), &settings) } {
                    Ok(()) => {
                        from = Some((a, size));
                        "250 OK".into()
                    }
                    Err(e) => reply(&e),
                },
            },
            "RCPT" => match (&from, path(arg, "TO:")) {
                (None, _) => "503 Say MAIL FROM first".into(),
                (_, None) => "501 Use RCPT TO:<address>".into(),
                _ if rcpts.len() >= MAX_RCPT => "452 Too many recipients".into(),
                (Some((_, size)), Some((a, _))) => {
                    let (app, size) = (app.clone(), *size);
                    let found = tokio::task::spawn_blocking(move || {
                        app.store.read(|tx| {
                            let users = mail::resolve(tx, &tx.settings()?, &a)?.users;
                            match mail::first_full(tx, &users, size.max(1))? {
                                Some(name) => Err(fail(507, format!("{name}'s mailbox is full"))),
                                None => Ok(users),
                            }
                        })
                    })
                    .await?;
                    match found {
                        Ok(users) => {
                            for u in users {
                                if !rcpts.iter().any(|x| x.id == u.id) {
                                    rcpts.push(u);
                                }
                            }
                            "250 OK".into()
                        }
                        Err(e) => reply(&e),
                    }
                }
            },
            "DATA" if rcpts.is_empty() => "503 Say RCPT TO first".into(),
            "DATA" => {
                say(&mut w, "354 End with a dot on its own line").await?;
                let body = read_data(&mut r).await?;
                let (sender, to) = (from.take().unwrap_or_default().0, std::mem::take(&mut rcpts));
                match body {
                    None => "552 The message is too large".into(),
                    Some(body) => {
                        let (app, user, helo) = (app.clone(), user.clone(), helo.clone());
                        let done = tokio::task::spawn_blocking(move || {
                            accept(&app.store, user.as_ref(), &sender, &to, &helo, peer, &body)
                        });
                        match done.await? {
                            Ok(()) => "250 Delivered".into(),
                            Err(e) => reply(&e),
                        }
                    }
                }
            }
            "STARTTLS" => "502 Encryption is not available".into(),
            _ => "500 Unknown command".into(),
        };
        if answer.starts_with('5') {
            errors += 1;
            if errors > MAX_ERRORS {
                say(&mut w, "421 Too many errors").await?;
                return Ok(());
            }
        }
        say(&mut w, &answer).await?;
    }
    Ok(())
}

async fn credentials(r: &mut (impl AsyncBufRead + Unpin), w: &mut (impl AsyncWrite + Unpin), arg: &str) -> std::io::Result<Option<(String, String)>> {
    let decode = |b: &[u8]| STANDARD.decode(b.trim_ascii()).ok().and_then(|v| String::from_utf8(v).ok());
    let (method, initial) = arg.split_once(' ').unwrap_or((arg, ""));
    match method.to_ascii_uppercase().as_str() {
        "PLAIN" => {
            let blob = if initial.is_empty() {
                say(w, "334 ").await?;
                read_line(r, MAX_LINE).await?.unwrap_or_default()
            } else {
                initial.as_bytes().to_vec()
            };
            Ok(decode(&blob).and_then(|s| {
                let mut parts = s.split('\0').skip(1);
                Some((parts.next()?.to_string(), parts.next()?.to_string()))
            }))
        }
        "LOGIN" => {
            let name = if initial.is_empty() {
                say(w, "334 VXNlcm5hbWU6").await?;
                read_line(r, MAX_LINE).await?.unwrap_or_default()
            } else {
                initial.as_bytes().to_vec()
            };
            say(w, "334 UGFzc3dvcmQ6").await?;
            let password = read_line(r, MAX_LINE).await?.unwrap_or_default();
            Ok(decode(&name).zip(decode(&password)))
        }
        _ => Ok(None),
    }
}

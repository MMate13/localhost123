//! The web interface: static files and the JSON API behind them.
use crate::auth::{self, UserInput, SESSION_DAYS};
use crate::bonuses::{self, BonusInput, DenialInput};
use crate::error::{fail, Error, Res};
use crate::groups::{self, GroupInput};
use crate::mail::{self, Action, Draft, Envelope};
use crate::schedule::{self, Decision, HolidayInput, ShiftInput};
use crate::store::*;
use crate::taxes;
use crate::util::{local_now, minutes, required};
use crate::wages::{self, Mark, RateInput};
use crate::App;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Multipart, Path, Query, Request, State};
use axum::http::{header, request::Parts, HeaderMap, HeaderValue, Method};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::SocketAddr;

const COOKIE: &str = "localhost123";

pub fn router(app: App) -> Router {
    Router::new()
        .route("/api/state", get(state))
        .route("/api/setup", post(setup))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/password", post(change_password))
        .route("/api/pulse", get(pulse))
        .route("/api/people", get(people))
        .route("/api/users", get(users).post(add_user))
        .route("/api/users/bulk", post(add_users))
        .route("/api/users/{id}", put(edit_user).delete(remove_user))
        .route("/api/users/{id}/password", post(reset_password))
        .route("/api/groups", get(group_list).post(add_group))
        .route("/api/groups/{id}", put(edit_group).delete(remove_group))
        .route("/api/mail", get(mail_list))
        .route("/api/mail/act", post(mail_act))
        .route("/api/mail/empty-trash", post(mail_empty))
        .route("/api/mail/send", post(mail_send))
        .route("/api/mail/draft", post(mail_draft))
        .route("/api/mail/{id}", get(mail_view))
        .route("/api/mail/{id}/raw", get(mail_raw))
        .route("/api/mail/{id}/html", get(mail_html))
        .route("/api/mail/{id}/file/{index}", get(mail_file))
        .route("/api/plan", get(plan))
        .route("/api/shifts", post(add_shift))
        .route("/api/shifts/{id}", put(edit_shift).delete(remove_shift))
        .route("/api/shifts/{id}/mark", post(mark_shift))
        .route("/api/shifts/copy-week", post(copy_week))
        .route("/api/shifts/clear-week", post(clear_week))
        .route("/api/holidays", get(holidays).post(add_holiday))
        .route("/api/holidays/{id}/decide", post(decide_holiday))
        .route("/api/holidays/{id}", delete(cancel_holiday))
        .route("/api/wages", get(pay))
        .route("/api/settings", put(save_settings))
        .route("/api/bonus-settings", put(save_bonus_settings))
        .route("/api/bonuses", post(add_bonus))
        .route("/api/bonuses/{id}", put(edit_bonus).delete(remove_bonus))
        .route("/api/denials", post(add_denial))
        .route("/api/denials/{id}", put(edit_denial).delete(remove_denial))
        .route("/api/taxes", get(tax_years).put(save_tax_year))
        .route("/api/taxes/{year}", delete(reset_tax_year))
        .route("/api/mail-log", get(mail_log))
        .route("/api/{*rest}", get(|| async { fail(404, "Not found.") }))
        .route("/app.js", get(|| async { asset("text/javascript; charset=utf-8", include_bytes!("../web/app.js")) }))
        .route("/dino.js", get(|| async { asset("text/javascript; charset=utf-8", include_bytes!("../web/dino.js")) }))
        .route("/style.css", get(|| async { asset("text/css; charset=utf-8", include_bytes!("../web/style.css")) }))
        .route("/icon.svg", get(|| async { asset("image/svg+xml", include_bytes!("../web/icon.svg")) }))
        .route("/icon.png", get(|| async { asset("image/png", include_bytes!("../web/icon.png")) }))
        .route("/favicon.ico", get(|| async { asset("image/x-icon", include_bytes!("../web/icon.ico")) }))
        .route("/manifest.json", get(|| async { asset("application/manifest+json", include_bytes!("../web/manifest.json")) }))
        .fallback(get(|| async { asset("text/html; charset=utf-8", include_bytes!("../web/index.html")) }))
        .layer(DefaultBodyLimit::max(mail::MAX_UPLOAD + 1024 * 1024))
        .layer(middleware::from_fn(guard))
        .with_state(app)
}

fn asset(kind: &'static str, body: &'static [u8]) -> Response {
    ([(header::CONTENT_TYPE, kind)], body).into_response()
}

/// Refuses cross-site writes and sets security headers. Browsers can't add the
/// custom header from another origin without permission, which is never given.
async fn guard(req: Request, next: Next) -> Response {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD);
    if !safe && !req.headers().contains_key("x-localhost123") {
        return fail(403, "This request did not come from the localhost123 website.").into_response();
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    let mut set = |k: header::HeaderName, v: &'static str| {
        h.entry(k).or_insert(HeaderValue::from_static(v));
    };
    set(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
    );
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "no-referrer");
    set(header::CACHE_CONTROL, "no-store");
    res
}

/// Runs database work off the async threads.
async fn run<T: Send + 'static>(app: App, f: impl FnOnce(&App) -> Res<T> + Send + 'static) -> Res<T> {
    tokio::task::spawn_blocking(move || f(&app)).await?
}
async fn reply<T: Serialize + Send + 'static>(app: App, f: impl FnOnce(&App) -> Res<T> + Send + 'static) -> Res<Json<T>> {
    run(app, f).await.map(Json)
}
/// Like [`run`], for work that hashes passwords: each hash needs 19 MB of memory,
/// so only a few run at once.
async fn run_hashing<T: Send + 'static>(app: App, f: impl FnOnce(&App) -> Res<T> + Send + 'static) -> Res<T> {
    let _permit = crate::HASHING.acquire().await;
    run(app, f).await
}

fn token(headers: &HeaderMap) -> Option<String> {
    let all = headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok());
    all.flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.to_string())
}

fn cookie(token: &str, max_age: i64) -> [(header::HeaderName, String); 1] {
    [(header::SET_COOKIE, format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}"))]
}
fn session_cookie(token: &str) -> [(header::HeaderName, String); 1] {
    cookie(token, SESSION_DAYS * 86_400)
}

/// A signed-in user, even one who still has to replace a temporary password.
struct SignedIn {
    user: User,
    token: String,
}
/// A signed-in user who may use the software.
struct Me(User);
struct Admin(User);

impl FromRequestParts<App> for SignedIn {
    type Rejection = crate::error::Error;
    async fn from_request_parts(parts: &mut Parts, app: &App) -> Res<Self> {
        let expired = || fail(401, "Please sign in.");
        let token = token(&parts.headers).ok_or_else(expired)?;
        let t = token.clone();
        let user = run(app.clone(), move |a| a.store.read(|tx| auth::session_user(tx, &t))).await?;
        Ok(SignedIn { user: user.ok_or_else(expired)?, token })
    }
}
impl FromRequestParts<App> for Me {
    type Rejection = crate::error::Error;
    async fn from_request_parts(parts: &mut Parts, app: &App) -> Res<Self> {
        let s = SignedIn::from_request_parts(parts, app).await?;
        if s.user.must_change {
            return Err(fail(403, "Set your own password first."));
        }
        Ok(Me(s.user))
    }
}
impl FromRequestParts<App> for Admin {
    type Rejection = crate::error::Error;
    async fn from_request_parts(parts: &mut Parts, app: &App) -> Res<Self> {
        let Me(user) = Me::from_request_parts(parts, app).await?;
        if !user.admin {
            return Err(fail(403, "Only administrators can do this."));
        }
        Ok(Admin(user))
    }
}

type Done = Res<Json<Value>>;
fn done() -> Value {
    json!({})
}

// ---- Setup, sign-in, own account ----

fn me_json(tx: &impl Tx, u: &User) -> Res<Value> {
    Ok(json!({
        "id": u.id, "username": u.username, "name": u.name, "position": u.position, "color": u.color,
        "admin": u.admin, "scheduled": u.scheduled, "must_change": u.must_change,
        "quota": u.quota, "used": tx.usage(u.id)?,
    }))
}

async fn state(State(app): State<App>, headers: HeaderMap) -> Res<Json<Value>> {
    let token = token(&headers);
    reply(app, move |a| {
        a.store.read(|tx| {
            let Some(mut s) = tx.named::<Settings>("settings")? else {
                return Ok(json!({ "setup": true }));
            };
            let user = match &token {
                Some(t) => auth::session_user(tx, t)?,
                None => None,
            };
            if !user.as_ref().is_some_and(|u| u.admin) {
                s.wages.clear();
                s.bonus = Default::default();
            }
            Ok(match user {
                Some(u) => json!({
                    "me": me_json(tx, &u)?, "settings": s, "smtp": a.smtp.to_string(),
                    "kinds": schedule::KINDS, "break_minutes": wages::BREAK, "max_upload": mail::MAX_UPLOAD,
                }),
                None => json!({ "settings": { "org": s.org } }),
            })
        })
    })
    .await
}

#[derive(Deserialize)]
struct Setup {
    org: String,
    domain: String,
    name: String,
    username: String,
    password: String,
}

async fn setup(State(app): State<App>, Json(b): Json<Setup>) -> Res<Response> {
    let token = run_hashing(app, move |a| {
        let taken = |tx: &dyn Fn() -> Res<Option<Vec<u8>>>| -> Res<()> {
            match tx()? {
                Some(_) => Err(fail(409, "Setup has already been completed. Sign in instead.")),
                None => Ok(()),
            }
        };
        a.store.read(|tx| taken(&|| tx.named_raw("settings")))?;
        let hash = auth::hash_password(&b.password)?;
        a.store.write(|tx| {
            // Checked again inside the transaction, so only one visitor can win.
            taken(&|| tx.named_raw("settings"))?;
            let t = |name: &str, start: &str, end: &str, color| Template { name: name.into(), start: start.into(), end: end.into(), color };
            let settings = Settings {
                org: required(&b.org, 60, "The company name")?,
                domain: auth::valid_domain(&b.domain)?,
                old_domains: vec![],
                templates: vec![t("Morning", "06:00", "14:00", 1), t("Afternoon", "14:00", "22:00", 4), t("Night", "22:00", "06:00", 6)],
                max_minutes: None,
                wages: vec![],
                currency: default_currency(),
                country: Country::None,
                tax_years: vec![],
                bonus: Default::default(),
            };
            tx.put_named("settings", &settings)?;
            let admin = UserInput {
                username: b.username,
                name: b.name,
                position: "Administrator".into(),
                color: 0,
                admin: true,
                scheduled: false,
                active: true,
                quota: None,
                max_minutes: None,
                wage: None,
                groups: None,
                tax: None,
            };
            let u = auth::create_user(tx, admin, hash, false)?;
            println!("Setup completed; administrator “{}” created.", u.username);
            auth::start_session(tx, u.id)
        })
    })
    .await?;
    Ok((session_cookie(&token), Json(done())).into_response())
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: String,
}

async fn login(State(app): State<App>, ConnectInfo(peer): ConnectInfo<SocketAddr>, Json(b): Json<Login>) -> Res<Response> {
    let token = run_hashing(app, move |a| {
        let u = auth::authenticate(&a.store, &a.throttle, &peer.ip().to_string(), &b.username, &b.password)?;
        a.store.write(|tx| auth::start_session(tx, u.id))
    })
    .await?;
    Ok((session_cookie(&token), Json(done())).into_response())
}

async fn logout(State(app): State<App>, s: SignedIn) -> Res<Response> {
    run(app, move |a| a.store.write(|tx| auth::end_session(tx, &s.token))).await?;
    Ok((cookie("", 0), Json(done())).into_response())
}

#[derive(Deserialize)]
struct NewPassword {
    current: String,
    new: String,
}

async fn change_password(State(app): State<App>, ConnectInfo(peer): ConnectInfo<SocketAddr>, s: SignedIn, Json(b): Json<NewPassword>) -> Done {
    run_hashing(app, move |a| {
        auth::authenticate(&a.store, &a.throttle, &peer.ip().to_string(), &s.user.username, &b.current)
            .map_err(|e| if e.status == 401 { fail(400, "The current password is wrong.") } else { e })?;
        if b.new == b.current {
            return Err(fail(400, "The new password has to be different."));
        }
        let hash = auth::hash_password(&b.new)?;
        a.store.write(|tx| {
            let mut u = tx.user(s.user.id)?;
            u.hash = hash;
            u.must_change = false;
            tx.put(USERS, u.id, &u)?;
            auth::end_sessions(tx, u.id, Some(&s.token))
        })?;
        Ok(Json(done()))
    })
    .await
}

/// Polled by the page for its badges.
async fn pulse(State(app): State<App>, Me(u): Me) -> Res<Json<Value>> {
    reply(app, move |a| {
        a.store.read(|tx| {
            Ok(json!({
                "unread": mail::unread(tx, u.id)?,
                "pending": if u.admin { schedule::pending(tx)? } else { 0 },
                "used": tx.usage(u.id)?, "quota": u.quota,
            }))
        })
    })
    .await
}

// ---- People ----

async fn people(State(app): State<App>, _: Me) -> Res<Json<Vec<schedule::Person>>> {
    reply(app, |a| {
        let mut v = a.store.read(|tx| tx.all::<User>(USERS))?;
        v.retain(|u| u.active);
        v.sort_by_key(|u| u.name.to_lowercase());
        Ok(v.into_iter().map(schedule::person).collect())
    })
    .await
}

async fn users(State(app): State<App>, _: Admin) -> Res<Json<Vec<Value>>> {
    reply(app, |a| {
        a.store.read(|tx| {
            let mut v = tx.all::<User>(USERS)?;
            v.sort_by_key(|u| (!u.active, u.name.to_lowercase()));
            v.iter()
                .map(|u| {
                    let mut j = me_json(tx, u)?;
                    j["active"] = u.active.into();
                    j["created"] = u.created.into();
                    j["max_minutes"] = json!(u.max_minutes);
                    j["wages"] = json!(u.wages);
                    j["tax"] = json!(u.tax);
                    Ok(j)
                })
                .collect()
        })
    })
    .await
}

#[derive(Deserialize)]
struct NewUser {
    #[serde(flatten)]
    user: UserInput,
    password: String,
}

async fn add_user(State(app): State<App>, _: Admin, Json(b): Json<NewUser>) -> Done {
    run_hashing(app, move |a| {
        let hash = auth::hash_password(&b.password)?;
        a.store.write(|tx| auth::create_user(tx, b.user, hash, true))?;
        Ok(Json(done()))
    })
    .await
}

/// Adds everyone in the list, or nobody if one of them can't be added.
async fn add_users(State(app): State<App>, _: Admin, Json(b): Json<Vec<NewUser>>) -> Done {
    if b.is_empty() || b.len() > 200 {
        return Err(fail(400, "Add between 1 and 200 people at a time."));
    }
    run_hashing(app, move |a| {
        let about = |name: &str, e: Error| Error { msg: format!("{name}: {}", e.msg), ..e };
        let hash = |n: &NewUser| auth::hash_password(&n.password).map_err(|e| about(&n.user.name, e));
        // Hashing is slow on purpose, so a long list is shared between four threads.
        let hashes = std::thread::scope(|s| {
            let parts: Vec<_> = b.chunks(b.len().div_ceil(4)).map(|part| s.spawn(move || part.iter().map(hash).collect::<Res<Vec<_>>>())).collect();
            parts.into_iter().map(|p| p.join().expect("hashing doesn't panic")).collect::<Res<Vec<_>>>()
        })?;
        a.store.write(|tx| {
            for (NewUser { user, .. }, hash) in b.into_iter().zip(hashes.into_iter().flatten()) {
                let name = user.name.clone();
                auth::create_user(tx, user, hash, true).map_err(|e| about(&name, e))?;
            }
            Ok(())
        })?;
        Ok(Json(done()))
    })
    .await
}

async fn edit_user(State(app): State<App>, _: Admin, Path(id): Path<u64>, Json(b): Json<UserInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| auth::update_user(tx, id, b)).map(|_| done())).await
}

async fn remove_user(State(app): State<App>, Admin(me): Admin, Path(id): Path<u64>) -> Done {
    if me.id == id {
        return Err(fail(409, "You can't delete your own account."));
    }
    reply(app, move |a| a.store.write(|tx| auth::delete_user(tx, id)).map(|_| done())).await
}

#[derive(Deserialize)]
struct Reset {
    password: String,
}

async fn reset_password(State(app): State<App>, Admin(me): Admin, Path(id): Path<u64>, Json(b): Json<Reset>) -> Done {
    if me.id == id {
        return Err(fail(409, "Change your own password from the account menu."));
    }
    run_hashing(app, move |a| {
        let hash = auth::hash_password(&b.password)?;
        a.store.write(|tx| {
            let mut u = tx.user(id)?;
            u.hash = hash;
            u.must_change = true;
            tx.put(USERS, id, &u)?;
            auth::end_sessions(tx, id, None)
        })?;
        Ok(Json(done()))
    })
    .await
}

async fn group_list(State(app): State<App>, _: Me) -> Res<Json<Vec<Group>>> {
    reply(app, |a| a.store.read(|tx| groups::list(tx))).await
}
async fn add_group(State(app): State<App>, _: Admin, Json(b): Json<GroupInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| groups::save(tx, b, None)).map(|_| done())).await
}
async fn edit_group(State(app): State<App>, _: Admin, Path(id): Path<u64>, Json(b): Json<GroupInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| groups::save(tx, b, Some(id))).map(|_| done())).await
}
async fn remove_group(State(app): State<App>, _: Admin, Path(id): Path<u64>) -> Done {
    reply(app, move |a| a.store.write(|tx| tx.del(GROUPS, id)).map(|_| done())).await
}

// ---- Mail ----

#[derive(Deserialize)]
struct ListQuery {
    folder: Folder,
    #[serde(default)]
    q: String,
    before: Option<u64>,
}

async fn mail_list(State(app): State<App>, Me(u): Me, Query(q): Query<ListQuery>) -> Res<Json<mail::Page>> {
    reply(app, move |a| a.store.read(|tx| mail::list(tx, u.id, q.folder, &q.q, q.before))).await
}

async fn mail_view(State(app): State<App>, Me(u): Me, Path(id): Path<u64>) -> Res<Json<mail::View>> {
    reply(app, move |a| {
        let (mut m, raw) = a.store.read(|tx| mail::load(tx, u.id, id))?;
        if !m.read {
            a.store.write(|tx| mail::act(tx, u.id, &[id], Action::Read))?;
            m.read = true;
        }
        Ok(mail::view(m, &raw))
    })
    .await
}

fn download(name: &str, data: Vec<u8>) -> Response {
    // RFC 5987, so any file name survives. Never shown inline: it could be HTML.
    let enc: String = name
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"._-".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{enc}")),
    ];
    (headers, data).into_response()
}

async fn mail_raw(State(app): State<App>, Me(u): Me, Path(id): Path<u64>) -> Res<Response> {
    let (_, raw) = run(app, move |a| a.store.read(|tx| mail::load(tx, u.id, id))).await?;
    Ok(download(&format!("message-{id}.eml"), raw))
}

async fn mail_file(State(app): State<App>, Me(u): Me, Path((id, index)): Path<(u64, usize)>) -> Res<Response> {
    let (name, data) = run(app, move |a| {
        let (_, raw) = a.store.read(|tx| mail::load(tx, u.id, id))?;
        mail::attachment(&raw, index)
    })
    .await?;
    Ok(download(&name, data))
}

/// HTML mail for a sandboxed frame: no scripts, no forms, nothing loaded remotely.
async fn mail_html(State(app): State<App>, Me(u): Me, Path(id): Path<u64>) -> Res<Response> {
    let html = run(app, move |a| a.store.read(|tx| mail::load(tx, u.id, id)).map(|(_, raw)| mail::html(&raw))).await?;
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; frame-ancestors 'self'"),
    ];
    Ok((headers, html).into_response())
}

#[derive(Deserialize)]
struct ActBody {
    ids: Vec<u64>,
    action: Action,
}

async fn mail_act(State(app): State<App>, Me(u): Me, Json(b): Json<ActBody>) -> Done {
    reply(app, move |a| a.store.write(|tx| mail::act(tx, u.id, &b.ids, b.action)).map(|_| done())).await
}

async fn mail_empty(State(app): State<App>, Me(u): Me) -> Done {
    reply(app, move |a| a.store.write(|tx| mail::empty_trash(tx, u.id)).map(|_| done())).await
}

/// Reads the composer's form into a draft and the id of the draft it replaces.
async fn read_form(mut form: Multipart) -> Res<(Draft, Option<u64>)> {
    let bad = |e: axum::extract::multipart::MultipartError| match e.status().as_u16() {
        413 => fail(413, "The attachments are too large. A message can carry up to 25 MB."),
        _ => fail(400, "The message could not be read. Please try again."),
    };
    let mut d = Draft::default();
    let mut draft_id = None;
    while let Some(f) = form.next_field().await.map_err(bad)? {
        let name = f.name().unwrap_or("").to_string();
        if name == "file" {
            let file_name = f.file_name().unwrap_or("file").to_string();
            let kind = f.content_type().unwrap_or("application/octet-stream").to_string();
            d.files.push((file_name, kind, f.bytes().await.map_err(bad)?.to_vec()));
            continue;
        }
        let v = f.text().await.map_err(bad)?;
        let split = |v: &str| v.split([',', ';']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        match name.as_str() {
            "to" => d.to = split(&v),
            "cc" => d.cc = split(&v),
            "bcc" => d.bcc = split(&v),
            "subject" => d.subject = v,
            "text" => d.text = v,
            "in_reply_to" => d.in_reply_to = v,
            "references" => d.references = v.split_whitespace().map(str::to_string).collect(),
            "draft" => draft_id = v.parse().ok(),
            _ => {}
        }
    }
    if d.files.iter().map(|f| f.2.len()).sum::<usize>() > mail::MAX_UPLOAD {
        return Err(fail(413, "The attachments are too large. A message can carry up to 25 MB."));
    }
    Ok((d, draft_id))
}

async fn mail_send(State(app): State<App>, Me(u): Me, form: Multipart) -> Done {
    let (d, draft) = read_form(form).await?;
    reply(app, move |a| {
        let sent = a.store.write(|tx| mail::send(tx, &u, &d, draft));
        if let Some(e) = sent.as_ref().err().filter(|e| e.status == 507) {
            let from = a.store.read(|tx| Ok(mail::address_of(&u, &tx.settings()?).email))?;
            let to = [&d.to[..], &d.cc, &d.bcc].concat().join(", ");
            let size = d.text.len() + d.files.iter().map(|f| f.2.len()).sum::<usize>();
            mail::log_refusal(&a.store, &Envelope { from: &from, via: "web" }, &to, size as u64, &e.msg);
        }
        sent.map(|_| done())
    })
    .await
}

async fn mail_draft(State(app): State<App>, Me(u): Me, form: Multipart) -> Done {
    let (d, draft) = read_form(form).await?;
    reply(app, move |a| Ok(json!({ "id": a.store.write(|tx| mail::save_draft(tx, &u, &d, draft))? }))).await
}

// ---- Schedule ----

#[derive(Deserialize)]
struct Range {
    from: String,
    to: String,
}

async fn plan(State(app): State<App>, Me(u): Me, Query(q): Query<Range>) -> Res<Json<schedule::Plan>> {
    reply(app, move |a| a.store.read(|tx| schedule::plan(tx, &u, &q.from, &q.to))).await
}
async fn add_shift(State(app): State<App>, _: Admin, Json(b): Json<ShiftInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| schedule::save_shift(tx, b, None)).map(|_| done())).await
}
async fn edit_shift(State(app): State<App>, _: Admin, Path(id): Path<u64>, Json(b): Json<ShiftInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| schedule::save_shift(tx, b, Some(id))).map(|_| done())).await
}
async fn remove_shift(State(app): State<App>, _: Admin, Path(id): Path<u64>) -> Done {
    reply(app, move |a| a.store.write(|tx| tx.del(SHIFTS, id)).map(|_| done())).await
}
async fn mark_shift(State(app): State<App>, _: Admin, Path(id): Path<u64>, Json(b): Json<Mark>) -> Done {
    reply(app, move |a| a.store.write(|tx| wages::mark(tx, id, b, local_now()?)).map(|_| done())).await
}
async fn pay(State(app): State<App>, _: Admin, Query(q): Query<Range>) -> Res<Json<wages::Report>> {
    reply(app, move |a| a.store.read(|tx| wages::report(tx, &q.from, &q.to, local_now()?))).await
}
async fn copy_week(State(app): State<App>, _: Admin, Json(b): Json<Range>) -> Res<Json<schedule::Copied>> {
    reply(app, move |a| a.store.write(|tx| schedule::copy_week(tx, &b.from, &b.to))).await
}
#[derive(Deserialize)]
struct Week {
    from: String,
}
async fn clear_week(State(app): State<App>, _: Admin, Json(b): Json<Week>) -> Done {
    reply(app, move |a| a.store.write(|tx| schedule::clear_week(tx, &b.from)).map(|_| done())).await
}

async fn holidays(State(app): State<App>, Me(u): Me) -> Res<Json<Vec<schedule::HolidayRow>>> {
    reply(app, move |a| a.store.read(|tx| schedule::holidays(tx, &u))).await
}
async fn add_holiday(State(app): State<App>, Me(u): Me, Json(b): Json<HolidayInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| schedule::request_holiday(tx, &u, b)).map(|_| done())).await
}
async fn decide_holiday(State(app): State<App>, Admin(u): Admin, Path(id): Path<u64>, Json(b): Json<Decision>) -> Done {
    reply(app, move |a| a.store.write(|tx| schedule::decide(tx, &u, id, b)).map(|_| done())).await
}
async fn cancel_holiday(State(app): State<App>, Me(u): Me, Path(id): Path<u64>) -> Done {
    reply(app, move |a| a.store.write(|tx| schedule::cancel(tx, &u, id)).map(|_| done())).await
}

// ---- Settings and log ----

#[derive(Deserialize)]
struct SettingsInput {
    org: String,
    domain: String,
    templates: Vec<Template>,
    max_minutes: Option<u32>,
    /// A new default hourly wage; None leaves it as it is.
    wage: Option<RateInput>,
    currency: String,
    #[serde(default)]
    country: Country,
}

async fn save_settings(State(app): State<App>, _: Admin, Json(b): Json<SettingsInput>) -> Done {
    reply(app, move |a| {
        a.store.write(|tx| {
            let mut s = tx.settings()?;
            let domain = auth::valid_domain(&b.domain)?;
            if domain != s.domain {
                let old = std::mem::replace(&mut s.domain, domain);
                s.old_domains.push(old);
                s.old_domains.retain(|d| *d != s.domain);
            }
            s.org = required(&b.org, 60, "The company name")?;
            s.max_minutes = wages::valid_max(b.max_minutes)?;
            if let Some(w) = b.wage {
                wages::set_rate(&mut s.wages, w)?;
            }
            if b.currency.len() != 3 || !b.currency.bytes().all(|c| c.is_ascii_uppercase()) {
                return Err(fail(400, "The currency is a three-letter code such as HUF or EUR."));
            }
            if b.country == Country::Hungary && b.currency != "HUF" {
                return Err(fail(400, "Hungarian taxes are worked out in forints. Set the currency to HUF, or turn off take-home pay."));
            }
            s.currency = b.currency;
            s.country = b.country;
            s.templates = b.templates;
            s.templates.truncate(20);
            for t in &mut s.templates {
                t.name = required(&t.name, 40, "A shift type's name")?;
                t.color %= 8;
                if minutes(&t.start)? == minutes(&t.end)? {
                    return Err(fail(400, format!("“{}” starts and ends at the same time.", t.name)));
                }
            }
            tx.put_named("settings", &s)
        })?;
        Ok(done())
    })
    .await
}

async fn save_bonus_settings(State(app): State<App>, _: Admin, Json(b): Json<BonusSettings>) -> Done {
    reply(app, move |a| a.store.write(|tx| bonuses::save_settings(tx, b)).map(|_| done())).await
}
async fn add_bonus(State(app): State<App>, Admin(u): Admin, Json(b): Json<BonusInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| bonuses::save(tx, &u, b, None)).map(|_| done())).await
}
async fn edit_bonus(State(app): State<App>, Admin(u): Admin, Path(id): Path<u64>, Json(b): Json<BonusInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| bonuses::save(tx, &u, b, Some(id))).map(|_| done())).await
}
async fn remove_bonus(State(app): State<App>, _: Admin, Path(id): Path<u64>) -> Done {
    reply(app, move |a| a.store.write(|tx| tx.del(BONUSES, id)).map(|_| done())).await
}
async fn add_denial(State(app): State<App>, Admin(u): Admin, Json(b): Json<DenialInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| bonuses::deny(tx, &u, b, None)).map(|_| done())).await
}
async fn edit_denial(State(app): State<App>, Admin(u): Admin, Path(id): Path<u64>, Json(b): Json<DenialInput>) -> Done {
    reply(app, move |a| a.store.write(|tx| bonuses::deny(tx, &u, b, Some(id))).map(|_| done())).await
}
async fn remove_denial(State(app): State<App>, _: Admin, Path(id): Path<u64>) -> Done {
    reply(app, move |a| a.store.write(|tx| tx.del(DENIALS, id)).map(|_| done())).await
}

async fn tax_years(State(app): State<App>, _: Admin) -> Res<Json<taxes::Overview>> {
    reply(app, |a| a.store.read(|tx| taxes::overview(tx))).await
}
async fn save_tax_year(State(app): State<App>, _: Admin, Json(b): Json<TaxYear>) -> Done {
    reply(app, move |a| a.store.write(|tx| taxes::save_year(tx, b)).map(|_| done())).await
}
async fn reset_tax_year(State(app): State<App>, _: Admin, Path(year): Path<i64>) -> Done {
    reply(app, move |a| a.store.write(|tx| taxes::reset_year(tx, year)).map(|_| done())).await
}

#[derive(Deserialize)]
struct Before {
    before: Option<u64>,
}

async fn mail_log(State(app): State<App>, _: Admin, Query(q): Query<Before>) -> Res<Json<Vec<LogEntry>>> {
    reply(app, move |a| {
        a.store.read(|tx| {
            let mut out = vec![];
            tx.scan(MAILLOG, (0, q.before.unwrap_or(u64::MAX)), true, &mut |_, b| {
                out.push(serde_json::from_slice(b)?);
                Ok(out.len() < 100)
            })?;
            Ok(out)
        })
    })
    .await
}

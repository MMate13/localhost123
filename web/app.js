'use strict';

// ---- Small helpers ----

const $app = document.getElementById('app');
const S = { me: null, settings: null, unread: 0, pending: 0, week: null };

/** Builds an element. Text always goes in as text, never as HTML. */
function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (v == null || v === false) continue;
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'class') el.className = v;
    else if (k === 'value' || k === 'checked' || k === 'disabled') el[k] = v;
    else el.setAttribute(k, v === true ? '' : v);
  }
  el.append(...kids.flat(9).filter(k => k != null && k !== false));
  return el;
}

const ICONS = {
  schedule: 'M4 6h16v14H4zM4 10h16M8 3v4M16 3v4M8 14h4M8 17h7',
  holidays: 'M12 21V10M4 12a8 8 0 0 1 16 0zM12 4V2M12 21a2.500 2.500 0 0 0 5 0',
  mail: 'M3 6h18v13H3zM3 7l9 7 9-7',
  people: 'M9 11a3.500 3.500 0 1 0 0-7 3.500 3.500 0 0 0 0 7zM2.500 20c0-4 3-6 6.500-6s6.500 2 6.500 6M16 4.500a3.500 3.500 0 0 1 0 6M18 14.500c2.300.8 3.500 2.700 3.500 5.500',
  wages: 'M3 6.5h18v11H3zM12 14.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM6.5 12h.01M17.5 12h.01',
  game: 'M7.5 7.5h9a4.5 4.5 0 0 1 4.5 4.5c0 5-3.5 6.5-5.5 3h-7C6.5 18.5 3 17 3 12a4.5 4.5 0 0 1 4.5-4.5zM8.5 10v3M7 11.5h3M15.5 11.5h.01',
  settings: 'M4 7h9M19 7h1M4 17h1M11 17h9M16 4.500v5M8 14.500v5',
  account: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21c0-4.500 3.500-7 8-7s8 2.500 8 7',
  inbox: 'M4 13l3-8h10l3 8v6H4zM4 13h5l1 3h4l1-3h5',
  sent: 'M21 3L10 14M21 3l-7 18-4-7-7-4z',
  drafts: 'M4 20l1-5L16 4l4 4L9 19z',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13',
  left: 'M15 5l-7 7 7 7', right: 'M9 5l7 7-7 7', plus: 'M12 5v14M5 12h14',
  clip: 'M20 11l-8.500 8.500a5 5 0 0 1-7-7L13 4a3.300 3.300 0 0 1 4.700 4.700L9.500 17a1.600 1.600 0 0 1-2.300-2.300L15 7',
};
function icon(name) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class', 'icon');
  svg.setAttribute('aria-hidden', 'true');
  const p = document.createElementNS(ns, 'path');
  p.setAttribute('d', ICONS[name]);
  svg.append(p);
  return svg;
}

async function api(method, path, body) {
  const opt = { method, headers: { 'X-Localhost123': '1' } };
  if (body instanceof FormData) opt.body = body;
  else if (body !== undefined) {
    opt.headers['Content-Type'] = 'application/json';
    opt.body = JSON.stringify(body);
  }
  let res;
  try {
    res = await fetch('/api/' + path, opt);
  } catch {
    throw new Error('The server can’t be reached. Check that localhost123 is running.');
  }
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    if (res.status === 401 && S.me) start();
    const e = new Error(data.error || (res.status === 422 || res.status === 400 ? 'Some of the values are missing or invalid.' : `The server answered with error ${res.status}.`));
    e.confirm = data.confirm; // the same request goes through once confirmed
    throw e;
  }
  return data;
}

function toast(text, bad) {
  const t = h('div', { class: 'toast' + (bad ? ' bad' : '') }, text);
  const box = document.getElementById('toasts');
  box.append(t);
  // Shown again each time, which puts it above any dialog opened since.
  if (box.matches(':popover-open')) box.hidePopover();
  box.showPopover();
  setTimeout(() => { t.remove(); if (!box.children.length) box.hidePopover(); }, bad ? 7000 : 3500);
}
/** Runs an action from a button; failures become a toast. */
const attempt = fn => async (...a) => {
  try { await fn(...a); } catch (e) { toast(e.message, true); }
};

const btn = (label, onclick, cls = '', ico) =>
  h('button', { type: 'button', class: 'btn ' + cls, onclick }, ico && icon(ico), label);
const iconBtn = (label, ico, onclick) =>
  h('button', { type: 'button', class: 'btn square', 'aria-label': label, title: label, onclick }, icon(ico));

function field(label, input, hint) {
  return h('label', { class: 'field' }, h('span', null, label), input, hint && h('small', null, hint));
}
const text = (name, value = '', props = {}) => h('input', { name, value, autocomplete: 'off', ...props });
const check = (name, label, checked) =>
  h('label', { class: 'check' }, h('input', { type: 'checkbox', name, checked }), label);
function colorPick(name, value) {
  return h('div', { class: 'pick colors', role: 'radiogroup', 'aria-label': 'Colour' },
    [...Array(8).keys()].map(i => h('label', { class: 'c' + i, title: 'Colour ' + (i + 1) },
      h('input', { type: 'radio', name, value: String(i), checked: i === value, 'aria-label': 'Colour ' + (i + 1) }), h('span'))));
}

/**
 * Opens a dialog. `submit(form values, form)` saves; the dialog closes when it
 * succeeds and shows the message when it throws.
 */
function dialog({ title, body, action, submit, extra, wide, onclose, danger }) {
  const err = h('div', { class: 'error', role: 'alert', hidden: true });
  const ok = action && h('button', { class: 'btn main' }, action);
  const d = h('dialog', { class: wide ? 'wide' : '' });
  const close = () => { d.close(); d.remove(); };
  const form = h('form', {
    onsubmit: async e => {
      e.preventDefault();
      err.hidden = true;
      if (ok) ok.disabled = true;
      try {
        await submit(new FormData(form), form);
        close();
      } catch (x) {
        err.textContent = x.message;
        err.hidden = false;
        err.scrollIntoView({ block: 'nearest' });
      }
      if (ok) ok.disabled = false;
    },
  }, h('h2', null, title), body, err,
  h('footer', null, extra && h('div', { class: 'left row' }, extra(close)),
    btn(action ? 'Cancel' : 'Close', () => (onclose ? onclose(close) : close())), ok));
  if (danger && ok) { ok.classList.remove('main'); ok.classList.add('bad'); }
  d.append(form);
  d.addEventListener('cancel', e => { e.preventDefault(); onclose ? onclose(close) : close(); });
  document.body.append(d);
  d.showModal();
  return { close, form, ok, el: d };
}
const confirmBox = (title, message, action, submit) =>
  dialog({ title, body: h('p', null, message), action, submit, danger: true });

// ---- Dates ----

const pad = n => String(n).padStart(2, '0');
const iso = d => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const parse = s => { const [y, m, d] = s.split('-').map(Number); return new Date(y, m - 1, d); };
const addDays = (s, n) => { const d = parse(s); d.setDate(d.getDate() + n); return iso(d); };
const today = () => iso(new Date());
const monday = s => addDays(s, -((parse(s).getDay() + 6) % 7));
const fmt = (s, o) => parse(s).toLocaleDateString('en-GB', o);
const daysBetween = (a, b) => Math.round((parse(b) - parse(a)) / 864e5) + 1;
function weekNo(mon) {
  const thu = parse(addDays(mon, 3));
  const first = parse(monday(`${thu.getFullYear()}-01-04`));
  return 1 + Math.round((parse(mon) - first) / 6048e5);
}
function period(a, b) {
  const full = { day: 'numeric', month: 'short', year: 'numeric' };
  if (a === b) return fmt(a, full);
  const same = a.slice(0, 7) === b.slice(0, 7);
  return `${fmt(a, same ? { day: 'numeric' } : a.slice(0, 4) === b.slice(0, 4) ? { day: 'numeric', month: 'short' } : full)} – ${fmt(b, full)}`;
}
function when(ms, long) {
  const d = new Date(ms);
  const time = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  if (long) return `${d.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' })}, ${time}`;
  if (iso(d) === today()) return time;
  return d.toLocaleDateString('en-GB', d.getFullYear() === new Date().getFullYear() ? { day: 'numeric', month: 'short' } : { day: 'numeric', month: 'short', year: 'numeric' });
}
function hours(s) {
  const m = t => Number(t.slice(0, 2)) * 60 + Number(t.slice(3));
  const n = m(s.end) - m(s.start);
  return (n > 0 ? n : n + 1440) / 60;
}
/** Time at work: attendance may say less than what was planned. */
const present = s => (s.outcome === 'absent' ? 0 : s.outcome === 'unfinished' ? s.worked / 60 : hours(s));
const breakOf = s => Math.min(S.breakMinutes / 60, present(s));
/** Hours that count, for pay as well as for the weekly maximum: without the break. */
const worked = s => present(s) - breakOf(s);
const breakText = s => (breakOf(s) > 0 ? `${Math.round(breakOf(s) * 60)} min break` : null);
const started = s => parse(s.date).setHours(...s.start.split(':')) <= Date.now();
const hrs = n => `${Math.round(n * 100) / 100} h`;
function bytes(n) {
  for (const [u, s] of [['GB', 2 ** 30], ['MB', 2 ** 20], ['KB', 1024]]) if (n >= s) return `${(n / s).toFixed(n / s < 10 ? 1 : 0)} ${u}`;
  return `${n} B`;
}
const money = cents => new Intl.NumberFormat('en-GB', { style: 'currency', currency: S.settings.currency, trailingZeroDisplay: 'stripIfInteger' }).format(cents / 100);
const plural = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`;

const face = p => h('span', { class: `face c${p.color}` + (p.group ? ' group' : ''), 'aria-hidden': 'true' },
  p.name.split(/\s+/).map(w => [...w][0]).filter(Boolean).slice(0, 2).join('').toUpperCase());
const who = (p, sub) => h('div', { class: 'who' }, face(p), h('div', null, h('b', null, p.name), sub && h('small', null, sub)));
function meter(used, quota) {
  const pct = quota ? Math.min(100, used / quota * 100) : 100;
  const bar = h('i');
  bar.style.width = pct + '%';
  return h('div', { class: 'meter' + (pct > 90 ? ' high' : '') }, bar);
}

// ---- Groups ----

/**
 * Splits people into sections, one per group. Someone in two groups is in both
 * sections, and people without a group come last.
 */
function byGroup(people, groups) {
  const rest = people.filter(p => !groups.some(g => g.members.includes(p.id)));
  return [...groups.map(g => ({ group: g, people: people.filter(p => g.members.includes(p.id)) })), ...(rest.length ? [{ group: null, people: rest }] : [])];
}

/** How a page splits up people: 'groups', 'all', or the id of the only group shown. */
function viewOf(page, groups) {
  const v = localStorage.getItem('view-' + page) || 'groups';
  if (!groups.length) return 'all';
  return v === 'all' || groups.some(g => String(g.id) === v) ? v : 'groups';
}
function viewPick(page, groups) {
  if (!groups.length) return null;
  const sel = h('select', { class: 'view', 'aria-label': 'Show', onchange: () => { localStorage.setItem('view-' + page, sel.value); go(); } },
    h('option', { value: 'groups' }, 'Group by group'), h('option', { value: 'all' }, 'Everyone together'),
    h('optgroup', { label: 'Only one group' }, groups.map(g => h('option', { value: g.id }, g.name))));
  sel.value = viewOf(page, groups);
  return sel;
}
function sectionsOf(page, people, groups) {
  const view = viewOf(page, groups);
  if (view === 'all') return [{ group: null, plain: true, people }];
  const all = byGroup(people, groups);
  return view === 'groups' ? all : all.filter(s => s.group && String(s.group.id) === view);
}
const sectionClass = s => 'group' + (s.group ? ` tinted c${s.group.color}` : '');
const sectionName = s => (s.group ? s.group.name : 'No group');
const groupMail = g => `${g.address}@${S.settings.domain}`;
const groupPick = (groups, on) => groups.length > 0 && h('div', { class: 'field' }, h('span', null, 'Groups'),
  h('div', { class: 'pick' }, groups.map(g => h('label', null, h('input', { type: 'checkbox', name: 'groups', value: String(g.id), checked: on(g) }), h('span', null, g.name)))));

// ---- Setup and sign-in ----

function gate(title, intro, fields, action, submit, after) {
  const err = h('div', { class: 'error', role: 'alert', hidden: true });
  const ok = h('button', { class: 'btn main' }, action);
  const form = h('form', {
    onsubmit: async e => {
      e.preventDefault();
      err.hidden = true;
      ok.disabled = true;
      try {
        await submit(Object.fromEntries(new FormData(form)));
        await start();
      } catch (x) {
        err.textContent = x.message;
        err.hidden = false;
        ok.disabled = false;
      }
    },
  }, h('header', null, h('img', { src: '/icon.svg', alt: '' }), h('h1', null, title), h('p', { class: 'soft' }, intro)), fields, err, ok, after);
  $app.replaceChildren(h('main', { class: 'gate' }, form));
  form.querySelector('input').focus();
}

const pass = (name, auto = 'new-password') => h('input', { name, type: 'password', required: true, autocomplete: auto, minlength: auto === 'new-password' ? 8 : null });
function samePassword(v) {
  if (v.password !== v.repeat) throw new Error('The two passwords are not the same.');
}

function setupScreen() {
  gate('Set up localhost123', 'Create the administrator account. You can add everyone else afterwards.', [
    field('Company name', text('org', '', { required: true, maxlength: 60 })),
    field('Mail domain', text('domain', 'company.lan', { required: true }), 'Addresses will look like anna@company.lan. Mail stays on this server.'),
    h('div', { class: 'pair' },
      field('Your name', text('name', '', { required: true, autocomplete: 'name' })),
      field('Username', text('username', 'admin', { required: true, autocomplete: 'username', autocapitalize: 'none' }))),
    h('div', { class: 'pair' }, field('Password', pass('password'), 'At least 8 characters'), field('Repeat password', pass('repeat'))),
  ], 'Create administrator', async v => { samePassword(v); await api('POST', 'setup', v); });
}

function loginScreen(org) {
  gate(org, 'Sign in to see your shifts and mail.', [
    field('Username', text('username', '', { required: true, autocomplete: 'username', autocapitalize: 'none' })),
    field('Password', pass('password', 'current-password')),
  ], 'Sign in', v => api('POST', 'login', v));
}

function firstPasswordScreen() {
  gate('Choose your password', `Welcome, ${S.me.name}. Replace the temporary password before you start.`, [
    field('Temporary password', pass('current', 'current-password')),
    field('New password', pass('password'), 'At least 8 characters'),
    field('Repeat new password', pass('repeat')),
  ], 'Save password', async v => { samePassword(v); await api('POST', 'password', { current: v.current, new: v.password }); },
  btn('Sign out', signOut, 'bare'));
}

const signOut = attempt(async () => { await api('POST', 'logout'); location.hash = ''; await start(); });

function accountBox() {
  dialog({
    title: S.me.name,
    body: [
      h('p', { class: 'soft' }, `${S.me.username}@${S.settings.domain}`),
      h('h2', null, 'Change password'),
      field('Current password', pass('current', 'current-password')),
      h('div', { class: 'pair' }, field('New password', pass('password'), 'At least 8 characters'), field('Repeat', pass('repeat'))),
    ],
    action: 'Save password',
    extra: close => btn('Sign out', () => { close(); signOut(); }),
    submit: async f => {
      const v = Object.fromEntries(f);
      samePassword(v);
      await api('POST', 'password', { current: v.current, new: v.password });
      toast('Password changed. Other devices were signed out.');
    },
  });
}

// ---- Shell and routing ----

const PAGES = {
  schedule: { label: 'Schedule', draw: schedulePage },
  holidays: { label: 'Holidays', draw: holidaysPage, badge: 'pending' },
  mail: { label: 'Mail', draw: mailPage, badge: 'unread' },
  people: { label: 'People', draw: peoplePage, admin: true },
  wages: { label: 'Wages', draw: wagesPage, admin: true },
  settings: { label: 'Settings', draw: settingsPage, admin: true },
  game: { label: 'Dino', draw: gamePage },
};
let $main, turn = 0;

function shell() {
  $main = h('main', { class: 'page' });
  $app.replaceChildren(h('div', { class: 'shell' },
    h('nav', { class: 'side', 'aria-label': 'Main' },
      h('div', { class: 'brand' }, h('img', { src: '/icon.svg', alt: '' }), h('span', null, S.settings.org)),
      Object.entries(PAGES).filter(([, p]) => !p.admin || S.me.admin).map(([id, p]) =>
        h('a', { class: 'nav', href: '#/' + id, 'data-page': id }, icon(id), h('span', null, p.label),
          p.badge && h('span', { class: 'badge', 'data-badge': p.badge, hidden: true }))),
      h('button', { type: 'button', class: 'nav account', onclick: accountBox }, icon('account'), h('span', null, S.me.name))),
    $main));
  badges();
}
function badges() {
  for (const b of document.querySelectorAll('[data-badge]')) {
    const n = S[b.dataset.badge];
    b.textContent = n > 99 ? '99+' : n;
    b.hidden = !n;
  }
  document.title = (S.unread ? `(${S.unread}) ` : '') + S.settings.org;
}
const route = () => location.hash.replace(/^#\//, '').split('/');

async function go() {
  if (!S.me || S.me.must_change) return;
  let [id, ...args] = route();
  if (!PAGES[id] || (PAGES[id].admin && !S.me.admin)) id = 'schedule';
  for (const a of document.querySelectorAll('.side [data-page]')) {
    if (a.dataset.page === id) a.setAttribute('aria-current', 'page');
    else a.removeAttribute('aria-current');
  }
  const mine = ++turn;
  try {
    // Pages fetch first and return their content, so a slow answer can't
    // overwrite a page opened after it.
    const content = await PAGES[id].draw(args);
    if (mine === turn && content) $main.replaceChildren(...content);
  } catch (e) {
    if (mine === turn && S.me) $main.replaceChildren(h('div', { class: 'empty' }, h('p', null, e.message), btn('Try again', go)));
  }
}
const pageHead = (title, ...end) => h('header', { class: 'top' }, typeof title === 'string' ? h('h1', null, title) : title, h('div', { class: 'end' }, end));

async function pulse() {
  if (!S.me || S.me.must_change || document.hidden) return;
  try {
    const before = `${S.unread} ${S.pending}`;
    const p = await api('GET', 'pulse');
    Object.assign(S, { unread: p.unread, pending: p.pending });
    Object.assign(S.me, { used: p.used, quota: p.quota });
    badges();
    const [page, folder] = route();
    if (`${S.unread} ${S.pending}` !== before && !document.querySelector('dialog')) {
      if (page === 'holidays') go();
      if (page === 'mail' && (folder || 'inbox') === 'inbox') Mail.refresh?.();
    }
  } catch { /* the next poll tries again */ }
}

async function start() {
  S.me = null;
  document.querySelectorAll('dialog').forEach(d => d.remove());
  try {
    const s = await api('GET', 'state');
    if (s.setup) return setupScreen();
    if (!s.me) return loginScreen(s.settings.org);
    Object.assign(S, { me: s.me, settings: s.settings, smtp: s.smtp, kinds: s.kinds, breakMinutes: s.break_minutes, maxUpload: s.max_upload, unread: 0, pending: 0 });
    if (s.me.must_change) return firstPasswordScreen();
    shell();
    await Promise.all([go(), pulse()]);
  } catch (e) {
    $app.replaceChildren(h('div', { class: 'empty' }, h('p', null, e.message), btn('Try again', start)));
  }
}

// ---- Schedule ----

const narrow = matchMedia('(max-width: 760px)');

async function schedulePage() {
  const mon = S.week ??= monday(today());
  const dates = [...Array(7).keys()].map(i => addDays(mon, i));
  const plan = await api('GET', `plan?from=${mon}&to=${dates[6]}`);
  const move = n => { S.week = addDays(mon, n); go(); };
  // One's own row comes first.
  plan.people.sort((a, b) => (b.id === S.me.id) - (a.id === S.me.id));
  plan.shifts.sort((a, b) => a.start.localeCompare(b.start));
  const sections = sectionsOf('schedule', plan.people, plan.groups).filter(s => s.people.length || !s.group || viewOf('schedule', plan.groups) !== 'groups');
  // One's own group comes first too.
  const mine = s => !!s.group && s.group.members.includes(S.me.id);
  sections.sort((a, b) => mine(b) - mine(a));

  const head = pageHead(h('div', { class: 'row' },
    iconBtn('Previous week', 'left', () => move(-7)),
    iconBtn('Next week', 'right', () => move(7)),
    mon !== monday(today()) && btn('This week', () => { S.week = null; go(); }),
    h('h1', null, period(mon, dates[6])), h('span', { class: 'soft' }, `Week ${weekNo(mon)}`)),
  viewPick('schedule', plan.groups),
  S.me.admin && plan.people.length > 0 && [
    btn('Copy last week', attempt(async () => {
      const r = await api('POST', 'shifts/copy-week', { from: addDays(mon, -7), to: mon });
      go();
      if (r.skipped.length) {
        dialog({ title: `${plural(r.copied, 'shift')} copied, ${r.skipped.length} skipped`, body: h('ul', null, r.skipped.map(s => h('li', null, s))) });
      } else toast(r.copied ? `${plural(r.copied, 'shift')} copied from last week.` : 'Last week has no shifts to copy.');
    })),
    plan.shifts.length > 0 && btn('Clear week', () => confirmBox('Clear this week?', `This removes ${plural(plan.shifts.length, 'shift')} of all groups from ${period(mon, dates[6])}.${plan.shifts.some(started) ? ' Those already worked also disappear from the wages.' : ''}`, 'Remove shifts',
      async () => { await api('POST', 'shifts/clear-week', { from: mon }); go(); })),
    btn('Add shift', () => shiftBox(plan, { user: sections[0]?.people[0]?.id, date: dates.includes(today()) ? today() : mon }), 'main', 'plus'),
  ]);

  if (!plan.people.length) {
    return [head, h('div', { class: 'empty' }, h('p', null, 'Nobody is on the schedule yet.'),
      S.me.admin && h('a', { class: 'btn main', href: '#/people' }, 'Add people'))];
  }
  if (!sections.some(s => s.people.length)) return [head, h('div', { class: 'empty' }, 'Nobody in this group is on the schedule.')];
  const awayOn = (u, d) => plan.away.filter(a => (!u || a.user === u) && a.from <= d && a.to >= d);
  return [head, h('div', { class: 'body' }, narrow.matches ? dayList(plan, dates, awayOn, sections) : weekTable(plan, dates, awayOn, sections))];
}

const OUTCOMES = { completed: 'Completed', unfinished: 'Unfinished', absent: 'No attendance' };
const outcomeText = s => (s.outcome === 'unfinished' ? `Unfinished, after ${hrs(present(s))}` : s.outcome === 'absent' ? OUTCOMES.absent : null);
const awayText = a => (a.kind || 'Away') + (a.status === 'pending' ? ' (requested)' : '');
const awayTag = a => h('div', { class: 'away' + (a.status === 'pending' ? ' pending' : '') }, awayText(a));

function weekTable(plan, dates, awayOn, sections) {
  const mark = d => (d === today() ? 'today' : parse(d).getDay() % 6 === 0 ? 'we' : '');
  const chip = s => h(S.me.admin ? 'button' : 'div', {
    class: `shift c${s.color} ${s.outcome}`, title: s.note || null, type: S.me.admin ? 'button' : null,
    onclick: S.me.admin ? () => shiftBox(plan, s) : null,
  }, h('b', null, `${s.start}–${s.end}`), outcomeText(s) && h('span', { class: 'mark' }, outcomeText(s)), s.label && h('span', null, s.label), breakText(s) && h('span', { class: 'pause' }, breakText(s)), s.note && h('span', { class: 'soft' }, s.note));
  /** Hours, and how many people work on each day. Nobody counts twice. */
  const sums = people => {
    const ids = new Set(people.map(p => p.id));
    const own = plan.shifts.filter(s => ids.has(s.user));
    return [hrs(own.reduce((n, s) => n + worked(s), 0)), dates.map(d => h('td', { class: mark(d) + ' num' },
      String(new Set(own.filter(s => s.date === d && s.outcome !== 'absent').map(s => s.user)).size)))];
  };
  const heading = s => {
    const [total, days] = sums(s.people);
    return h('tr', { class: sectionClass(s) }, h('th', { scope: 'rowgroup' }, sectionName(s), h('small', null, ` ${total}`)), days);
  };
  const [total, days] = sums(sections.flatMap(s => s.people));
  return h('div', { class: 'scroll' }, h('table', { class: 'week' },
    h('colgroup', null, h('col', { class: 'name' }), dates.map(() => h('col'))),
    h('thead', null, h('tr', null, h('th', null, 'Name'), dates.map(d =>
      h('th', { class: mark(d) }, fmt(d, { weekday: 'short' }), h('b', null, String(parse(d).getDate())))))),
    sections.map(s => h('tbody', null, !s.plain && heading(s), s.people.map(p => {
      const own = plan.shifts.filter(s => s.user === p.id);
      const sum = own.reduce((n, s) => n + worked(s), 0);
      const max = p.max_minutes == null ? null : p.max_minutes / 60;
      const load = max == null ? sum > 0 && hrs(sum) : h('span', { class: sum > max ? 'over' : '' }, `${hrs(sum).slice(0, -2)} of ${hrs(max)}`);
      return h('tr', { class: p.id === S.me.id ? 'mine' : '' },
        h('th', { scope: 'row' }, who(p, load ? [load, p.position && ` · ${p.position}`] : p.position)),
        dates.map(d => h('td', { class: mark(d) }, h('div', { class: 'cell' },
          awayOn(p.id, d).map(awayTag), own.filter(s => s.date === d).map(chip),
          S.me.admin && p.active && p.scheduled && !awayOn(p.id, d).some(a => a.status === 'approved') &&
            h('button', { type: 'button', class: 'plus', 'aria-label': `Add a shift for ${p.name} on ${d}`, onclick: () => shiftBox(plan, { user: p.id, date: d }) }, '+')))));
    }))),
    sections.length !== 1 || sections[0].plain ? h('tbody', { class: 'count' }, h('tr', { class: 'count' }, h('th', { scope: 'row' }, `Working · ${total}`), days)) : null));
}

function dayList(plan, dates, awayOn, sections) {
  const name = id => plan.people.find(p => p.id === id)?.name;
  const part = (section, d) => {
    const here = id => section.people.some(p => p.id === id);
    const shifts = plan.shifts.filter(s => s.date === d && here(s.user));
    const away = awayOn(null, d).filter(a => here(a.user));
    if (!shifts.length && !away.length) return null;
    return [!section.plain && h('h3', { class: sectionClass(section) }, sectionName(section)),
      shifts.map(s => h(S.me.admin ? 'button' : 'div', {
        class: `shift c${s.color} ${s.outcome}` + (s.user === S.me.id ? ' me' : ''), type: S.me.admin ? 'button' : null,
        onclick: S.me.admin ? () => shiftBox(plan, s) : null,
      }, h('b', null, `${s.start}–${s.end}`), h('span', null, name(s.user)), h('i', null, [outcomeText(s), s.label, breakText(s), s.note].filter(Boolean).join(' · ')))),
      away.map(a => h('div', { class: 'away' + (a.status === 'pending' ? ' pending' : '') }, `${name(a.user)}: ${awayText(a)}`))];
  };
  return dates.map(d => {
    const parts = sections.map(s => part(s, d)).filter(Boolean);
    return h('section', { class: 'day' + (d === today() ? ' today' : '') },
      h('h2', null, fmt(d, { weekday: 'long', day: 'numeric', month: 'long' })),
      parts.length ? parts : h('p', { class: 'soft' }, 'No shifts'));
  });
}

function shiftBox(plan, s) {
  const mon = monday(s.date);
  const people = plan.people.filter(p => p.active && p.scheduled);
  const tpl = S.settings.templates;
  const first = tpl[0] || { start: '08:00', end: '16:00', name: '', color: 0 };
  const cur = s.id ? s : { label: first.name, start: first.start, end: first.end, color: first.color, note: '', ...s };
  const start = h('input', { type: 'time', name: 'start', value: cur.start, required: true });
  const end = h('input', { type: 'time', name: 'end', value: cur.end, required: true });
  const label = text('label', cur.label, { maxlength: 40, placeholder: 'Optional' });
  const colors = colorPick('color', cur.color);
  const length = h('p', { class: 'soft', 'aria-live': 'polite' });
  const measure = () => {
    const t = { start: start.value, end: end.value };
    length.textContent = t.start && t.end && t.start !== t.end ? `${hrs(worked(t))} of work, plus a ${S.breakMinutes}-minute break` : '';
  };
  start.addEventListener('input', measure);
  end.addEventListener('input', measure);
  measure();
  const use = t => {
    start.value = t.start; end.value = t.end; label.value = t.name;
    measure();
    colors.querySelectorAll('input')[t.color].checked = true;
  };
  const action = s.id ? 'Save shift' : 'Add shift';
  let overMax = false;
  const box = dialog({
    title: s.id ? 'Edit shift' : 'Add shift',
    body: [
      field('Person', h('select', { name: 'user', required: true }, people.map(p => {
        const o = h('option', { value: p.id }, p.name);
        o.selected = p.id === s.user;
        return o;
      }))),
      tpl.length > 0 && h('div', { class: 'pick', role: 'radiogroup', 'aria-label': 'Shift type' }, tpl.map(t =>
        h('label', null, h('input', { type: 'radio', name: 'type', onchange: () => use(t), checked: t.name === cur.label && t.start === cur.start && t.end === cur.end }),
          h('span', null, t.name)))),
      h('div', { class: 'pair' }, field('Start', start), field('End', end, 'Earlier than the start means the next day')),
      length,
      s.id
        ? field('Date', h('input', { type: 'date', name: 'date', value: s.date, required: true }))
        : h('div', { class: 'field' }, h('span', null, 'Days'), h('div', { class: 'pick' }, [...Array(7).keys()].map(i => {
          const d = addDays(mon, i);
          return h('label', null, h('input', { type: 'checkbox', name: 'date', value: d, checked: d === s.date }), h('span', null, fmt(d, { weekday: 'short', day: 'numeric' })));
        }))),
      field('Label', label),
      field('Note', text('note', cur.note, { maxlength: 200, placeholder: 'Optional, visible to everyone' })),
      colors,
    ],
    action,
    extra: close => s.id && [btn('Delete', attempt(async () => { await api('DELETE', 'shifts/' + s.id); close(); go(); }), 'bad'),
      started(s) && btn('Attendance', () => { close(); attendanceBox(s, plan.people.find(p => p.id === s.user).name); })],
    submit: async f => {
      const body = { user: Number(f.get('user')), dates: f.getAll('date'), start: f.get('start'), end: f.get('end'), label: f.get('label'), note: f.get('note'), color: Number(f.get('color')), over_max: overMax };
      try {
        await api(s.id ? 'PUT' : 'POST', s.id ? 'shifts/' + s.id : 'shifts', body);
      } catch (e) {
        if (e.confirm) { overMax = true; box.ok.textContent = 'Plan it anyway'; }
        throw e;
      }
      go();
    },
  });
  // The agreement was to what the form said then.
  box.form.addEventListener('input', () => { overMax = false; box.ok.textContent = action; });
}

function attendanceBox(s, name) {
  const full = hours(s);
  const time = h('input', { type: 'number', name: 'worked', min: 0, max: full, step: 'any', value: s.outcome === 'unfinished' ? String(Math.round(s.worked / 60 * 100) / 100) : '' });
  const part = h('div', null, field('Hours worked', time, `Out of ${hrs(full)}, counted from the start of the shift. These are paid, less the ${S.breakMinutes}-minute break.`));
  const show = v => { part.hidden = v !== 'unfinished'; time.required = !part.hidden; };
  show(s.outcome);
  dialog({
    title: `Attendance of ${name}`,
    body: [
      h('p', { class: 'soft' }, `${fmt(s.date, { weekday: 'long', day: 'numeric', month: 'long' })}, ${s.start}–${s.end}${s.label ? `, ${s.label}` : ''}`),
      h('div', { class: 'pick', role: 'radiogroup', 'aria-label': 'Attendance' }, Object.entries(OUTCOMES).map(([k, v]) =>
        h('label', null, h('input', { type: 'radio', name: 'outcome', value: k, checked: k === s.outcome, onchange: () => { show(k); if (k === 'unfinished') time.focus(); } }), h('span', null, v)))),
      part,
    ],
    action: 'Save attendance',
    submit: async f => {
      await api('POST', `shifts/${s.id}/mark`, { outcome: f.get('outcome'), worked: f.get('outcome') === 'unfinished' ? Math.round(Number(f.get('worked')) * 60) : 0 });
      go();
    },
  });
}

// ---- Holidays ----

const STATUS = { pending: 'Waiting', approved: 'Approved', declined: 'Declined', cancelled: 'Withdrawn' };

async function holidaysPage() {
  const all = await api('GET', 'holidays');
  const people = S.me.admin ? await api('GET', 'people') : [];
  const waiting = all.filter(r => r.status === 'pending');
  const settled = all.filter(r => r.status !== 'pending');
  const line = r => h('div', { class: 'req' },
    S.me.admin && who(r),
    h('div', { class: 'when' }, h('b', null, period(r.from, r.to)), h('span', { class: 'soft' }, `${r.kind}, ${plural(daysBetween(r.from, r.to), 'day')}`)),
    h('div', { class: 'grow' }, r.note && h('p', null, r.note),
      r.status !== 'pending' && r.decided_by && h('p', { class: 'soft' }, `Decided by ${r.decided_by}${r.comment ? ': ' + r.comment : ''}`)),
    r.status === 'pending' && S.me.admin
      ? [btn('Decline', () => decideBox(r, false)), btn('Approve', () => decideBox(r, true), 'main')]
      : h('span', { class: 'tag ' + r.status }, STATUS[r.status]),
    r.status === 'pending' && r.user === S.me.id && btn('Withdraw', attempt(async () => { await api('DELETE', 'holidays/' + r.id); go(); pulse(); }), 'bare'),
    r.status === 'approved' && S.me.admin && btn('Revoke', () => decideBox(r, false), 'bare'));
  const block = (title, rows) => rows.length > 0 && [h('h2', null, title), h('div', { class: 'scroll' }, rows.map(line))];
  return [
    pageHead('Holidays', btn(S.me.admin ? 'Add request' : 'Request holiday', () => requestBox(people), 'main', 'plus')),
    h('div', { class: 'body' }, block(S.me.admin ? 'Waiting for a decision' : 'Waiting for approval', waiting), block('Earlier requests', settled),
      !all.length && h('div', { class: 'empty' }, S.me.admin ? 'No requests yet. Requests from your team will appear here.' : 'You haven’t requested any time off yet.')),
  ];
}

function requestBox(people) {
  const to = h('input', { type: 'date', name: 'to', required: true });
  const from = h('input', { type: 'date', name: 'from', required: true, onchange: () => { to.min = from.value; if (!to.value || to.value < from.value) to.value = from.value; } });
  dialog({
    title: S.me.admin ? 'Add a holiday request' : 'Request holiday',
    body: [
      S.me.admin && field('For', h('select', { name: 'user' }, people.map(p => h('option', { value: p.id }, p.name)))),
      h('div', { class: 'pair' }, field('First day', from), field('Last day', to)),
      field('Type', h('select', { name: 'kind' }, S.kinds.map(k => h('option', null, k)))),
      field('Note', h('textarea', { name: 'note', rows: 2, maxlength: 500 }), S.me.admin ? null : 'Only you and the administrators can read this.'),
    ],
    action: S.me.admin ? 'Add request' : 'Send request',
    submit: async f => {
      const b = Object.fromEntries(f);
      b.user = b.user ? Number(b.user) : null;
      await api('POST', 'holidays', b);
      toast(S.me.admin ? 'Request added.' : 'Request sent. You’ll get a mail when it’s decided.');
      go(); pulse();
    },
  });
}

function decideBox(r, approve) {
  const verb = approve ? 'Approve' : r.status === 'approved' ? 'Revoke' : 'Decline';
  dialog({
    title: `${verb} ${r.name}’s request?`,
    body: [
      h('p', null, `${r.kind}, ${period(r.from, r.to)}`),
      approve && r.shifts > 0 && h('p', { class: 'note' }, `${plural(r.shifts, 'shift')} planned in this period will be removed from the schedule.`),
      field('Comment', text('comment', '', { maxlength: 500, placeholder: 'Optional' }), `${r.name} gets this by mail.`),
    ],
    action: approve && r.shifts > 0 ? 'Approve and remove shifts' : verb,
    submit: async f => {
      await api('POST', `holidays/${r.id}/decide`, { approve, comment: f.get('comment'), remove_shifts: r.shifts > 0 });
      go(); pulse();
    },
  });
}

// ---- Mail ----

const Mail = {};
const FOLDERS = { inbox: 'Inbox', sent: 'Sent', drafts: 'Drafts', trash: 'Trash' };
const label = a => a.name || a.email;

async function mailPage([folder, id]) {
  if (!FOLDERS[folder]) folder = 'inbox';
  // Moving between messages of one folder keeps the list and its position.
  if (Mail.folder === folder && Mail.root?.isConnected) {
    await Mail.show(id);
    return null;
  }
  const list = h('div', { class: 'msgs' });
  const pane = h('article', { class: 'read' });
  const space = h('div', { class: 'space' });
  const search = h('input', { type: 'search', placeholder: 'Search this folder', 'aria-label': 'Search this folder', oninput: () => { clearTimeout(Mail.timer); Mail.timer = setTimeout(attempt(load), 250); } });
  const root = h('div', { class: 'mail' }, h('nav', { class: 'folders', 'aria-label': 'Folders' },
    Object.entries(FOLDERS).map(([k, v]) => h('a', { class: 'nav', href: '#/mail/' + k, 'aria-current': k === folder ? 'page' : null }, icon(k), h('span', null, v),
      k === 'inbox' && h('span', { class: 'badge', 'data-badge': 'unread', hidden: true }))), space), list, pane);
  let open = null, shown = [], run = 0;

  const mark = () => list.querySelectorAll('.msg').forEach(m => m.setAttribute('aria-current', String(m.dataset.id === open)));
  const line = m => {
    const people = folder === 'inbox' || (folder === 'trash' && m.home === 'inbox') ? [m.from] : [...m.to, ...m.cc];
    return h('a', { class: 'msg' + (m.read ? '' : ' new'), href: `#/mail/${folder}/${m.id}`, 'data-id': m.id },
      h('b', null, people.map(label).join(', ') || '(no recipient)'), h('time', null, when(m.date)),
      h('span', { class: 'subj' }, m.subject || '(no subject)'), m.attachments ? icon('clip') : h('span'),
      h('span', { class: 'prev' }, m.preview || ' '));
  };
  async function load(before) {
    const mine = ++run;
    const more = typeof before === 'number';
    const page = await api('GET', `mail?folder=${folder}&q=${encodeURIComponent(search.value)}${more ? '&before=' + before : ''}`);
    if (mine !== run) return;
    shown = more ? [...shown, ...page.messages] : page.messages;
    list.replaceChildren(...shown.map(line));
    if (page.next) list.append(btn('Show older', attempt(() => load(page.next)), 'bare'));
    if (!shown.length) list.append(h('div', { class: 'empty' }, search.value ? 'Nothing matches your search.' : folder === 'inbox' ? 'No mail yet.' : `${FOLDERS[folder]} is empty.`));
    space.replaceChildren(meter(S.me.used, S.me.quota), h('span', null, `${bytes(S.me.used)} of ${bytes(S.me.quota)} used`));
    mark();
  }
  Mail.refresh = attempt(async () => { await load(); });
  Mail.show = async id => {
    open = id || null;
    root.classList.toggle('open', !!open);
    mark();
    if (!open) return pane.replaceChildren(h('div', { class: 'empty' }, 'Pick a message to read it.'));
    try {
      const m = await api('GET', 'mail/' + encodeURIComponent(open));
      if (open !== id) return;
      if (m.folder === 'drafts') { location.hash = '#/mail/drafts'; return compose(await fromDraft(m)); }
      pane.replaceChildren(...reader(m, folder));
      pane.scrollTop = 0;
      const row = shown.find(x => x.id === m.id);
      if (row && !row.read) {
        row.read = true;
        list.querySelector(`[data-id="${m.id}"]`)?.classList.remove('new');
        pulse();
      }
    } catch (e) {
      if (open === id) pane.replaceChildren(h('div', { class: 'empty' }, e.message));
    }
  };
  Object.assign(Mail, { folder, root });
  await pulse();
  await load();
  setTimeout(badges);
  Mail.show(id);
  return [pageHead('Mail', h('div', null, search),
    folder === 'trash' && btn('Empty trash', () => confirmBox('Empty the trash?', 'The messages in it will be deleted for good.', 'Delete for good', async () => {
      await api('POST', 'mail/empty-trash'); location.hash = '#/mail/trash'; Mail.show(null); await pulse(); Mail.refresh();
    })),
    btn('New message', () => compose({}), 'main', 'drafts')), root];
}

function reader(m, folder) {
  const back = () => { location.hash = '#/mail/' + folder; };
  const act = (action, say) => attempt(async () => {
    await api('POST', 'mail/act', { ids: [m.id], action });
    if (say) toast(say);
    back();
    await pulse();
    Mail.refresh();
  });
  const people = (title, v) => v.length > 0 && h('span', { class: 'soft' }, `${title}: ${v.map(a => (a.name ? `${a.name} <${a.email}>` : a.email)).join(', ')}`);
  const body = h('pre', null, m.text);
  const frame = () => h('iframe', { sandbox: '', src: `/api/mail/${m.id}/html`, title: 'Formatted message' });
  let rich = false;
  const swap = m.has_html && btn('Show formatting', () => {
    rich = !rich;
    swap.textContent = rich ? 'Show plain text' : 'Show formatting';
    (rich ? body : swap.view).replaceWith(rich ? (swap.view = frame()) : body);
  }, 'bare');
  return [
    h('div', { class: 'row' },
      h('button', { type: 'button', class: 'btn square back', 'aria-label': 'Back to the list', onclick: back }, icon('left')),
      btn('Reply', () => compose(replyTo(m, false))),
      m.to.length + m.cc.length > 1 && btn('Reply all', () => compose(replyTo(m, true))),
      btn('Forward', attempt(async () => compose(await forward(m)))),
      m.folder === 'trash'
        ? [btn('Restore', act('restore', 'Message restored.')), btn('Delete for good', act('delete'), 'bad')]
        : btn('Move to trash', act('trash', 'Moved to the trash.')),
      m.folder === 'inbox' && btn('Mark unread', act('unread')),
      swap),
    h('h2', null, m.subject || '(no subject)'),
    h('div', { class: 'row' }, face({ name: label(m.from) || '?', color: [...m.from.email].reduce((n, c) => n + c.charCodeAt(0), 0) % 8 }),
      h('div', { class: 'meta grow' }, h('b', null, m.from.name ? `${m.from.name} <${m.from.email}>` : m.from.email),
        people('To', m.to), people('Cc', m.cc), people('Bcc', m.bcc), h('span', { class: 'soft' }, when(m.date, true))),
      h('a', { class: 'btn bare', href: `/api/mail/${m.id}/raw` }, 'Download')),
    m.files.length > 0 && h('div', { class: 'files' }, m.files.map((f, i) =>
      h('a', { class: 'file', href: `/api/mail/${m.id}/file/${i}` }, icon('clip'), f.name, h('span', { class: 'soft' }, bytes(f.size))))),
    body,
  ].filter(Boolean);
}

const own = email => email.toLowerCase().split('@')[0] === S.me.username && [S.settings.domain, ...S.settings.old_domains].includes(email.toLowerCase().split('@')[1]);
function replyTo(m, all) {
  const back = m.reply_to.length ? m.reply_to : [m.from];
  // Replying to one's own sent message goes to its recipients again.
  const to = own(m.from.email) ? m.to : all ? [...back, ...m.to.filter(a => !own(a.email))] : back;
  const seen = new Set(to.map(a => a.email));
  return {
    to: to.map(a => a.email).filter((e, i, v) => v.indexOf(e) === i),
    cc: all ? m.cc.map(a => a.email).filter(e => !own(e) && !seen.has(e)) : [],
    subject: /^re:/i.test(m.subject) ? m.subject : 'Re: ' + m.subject,
    text: `\n\n${when(m.date, true)}, ${label(m.from)} wrote:\n${m.text.trimEnd().split('\n').map(l => '> ' + l).join('\n')}\n`,
    in_reply_to: m.message_id, references: m.references.join(' '),
  };
}
async function filesOf(m) {
  return Promise.all(m.files.map(async (f, i) => {
    const r = await fetch(`/api/mail/${m.id}/file/${i}`);
    if (!r.ok) throw new Error(`The attachment ${f.name} could not be loaded.`);
    return new File([await r.blob()], f.name);
  }));
}
const forward = async m => ({
  subject: /^fwd?:/i.test(m.subject) ? m.subject : 'Fwd: ' + m.subject, files: await filesOf(m),
  text: `\n\n---- Forwarded message ----\nFrom: ${m.from.name} <${m.from.email}>\nDate: ${when(m.date, true)}\nSubject: ${m.subject}\nTo: ${m.to.map(label).join(', ')}\n\n${m.text}`,
});
const fromDraft = async m => ({
  draft: m.id, to: m.to.map(a => a.email), cc: m.cc.map(a => a.email), bcc: m.bcc.map(a => a.email),
  subject: m.subject, text: m.text, in_reply_to: m.in_reply_to, references: m.references.join(' '), files: await filesOf(m),
});

/** A recipient box: chips, plus suggestions from the staff list. */
function recipients(title, people, values, changed) {
  let on = 0, hits = [];
  const input = h('input', { 'aria-label': title, autocomplete: 'off', autocapitalize: 'none' });
  const menu = h('div', { class: 'menu', hidden: true });
  const box = h('div', { class: 'rcpt', onclick: e => e.target === box && input.focus() }, input, menu);
  const address = p => `${p.username}@${S.settings.domain}`;
  const draw = () => {
    box.querySelectorAll('.chip').forEach(c => c.remove());
    input.before(...values.map(v => h('span', { class: 'chip', title: v }, people.find(p => address(p) === v)?.name || v,
      h('button', { type: 'button', 'aria-label': 'Remove ' + v, onclick: () => { values.splice(values.indexOf(v), 1); draw(); changed(); } }, '×'))));
  };
  const add = v => {
    v = v.trim().toLowerCase();
    if (v && !v.includes('@')) v += '@' + S.settings.domain;
    if (v && !values.includes(v)) { values.push(v); changed(); }
    input.value = '';
    menu.hidden = true;
    draw();
  };
  const suggest = () => {
    const q = input.value.trim().toLowerCase();
    // Names that start with the text come before those that merely contain it.
    const rank = p => (p.name.toLowerCase().startsWith(q) || p.username.startsWith(q) ? 0
      : p.name.toLowerCase().includes(' ' + q) ? 1 : [p.name, p.username, p.position].some(s => s.toLowerCase().includes(q)) ? 2 : 3);
    hits = people.filter(p => !values.includes(address(p)) && rank(p) < 3).sort((a, b) => rank(a) - rank(b)).slice(0, 8);
    on = 0;
    menu.replaceChildren(...hits.map((p, i) => h('button', { type: 'button', tabindex: -1, class: i === 0 && q ? 'on' : '', onmousedown: e => { e.preventDefault(); add(address(p)); } }, who(p, address(p) + (p.group ? ` · ${plural(p.size, 'person', 'people')}` : '')))));
    menu.hidden = !hits.length;
  };
  input.addEventListener('input', () => { if (/[,;]/.test(input.value)) input.value.split(/[,;]/).forEach(add); else suggest(); });
  input.addEventListener('focus', suggest);
  input.addEventListener('blur', () => { add(input.value); menu.hidden = true; });
  input.addEventListener('keydown', e => {
    if (e.key === 'Enter') {
      e.preventDefault();
      if (input.value.trim()) add(!input.value.includes('@') && !menu.hidden && hits[on] ? address(hits[on]) : input.value);
    } else if (e.key === 'Backspace' && !input.value && values.length) {
      values.pop(); draw(); changed();
    } else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && !menu.hidden) {
      e.preventDefault();
      on = (on + (e.key === 'ArrowDown' ? 1 : hits.length - 1)) % hits.length;
      [...menu.children].forEach((b, i) => b.classList.toggle('on', i === on));
      menu.children[on].scrollIntoView({ block: 'nearest' });
    } else if (e.key === 'Escape' && !menu.hidden) {
      e.preventDefault(); e.stopPropagation(); menu.hidden = true;
    }
  });
  draw();
  return h('div', { class: 'field' }, h('span', null, title), box);
}

const compose = attempt(async m => {
  const [staff, groups] = await Promise.all([api('GET', 'people'), api('GET', 'groups')]);
  const people = [...groups.map(g => ({ group: true, name: g.name, username: g.address, position: 'group', color: g.color, size: staff.filter(p => g.members.includes(p.id)).length })), ...staff];
  const v = { to: m.to || [], cc: m.cc || [], bcc: m.bcc || [] };
  const files = m.files || [];
  let dirty = false;
  const touch = () => { dirty = true; };
  const list = h('div', { class: 'files' });
  const drawFiles = () => list.replaceChildren(...files.map(f => h('span', { class: 'file' }, icon('clip'), f.name, h('span', { class: 'soft' }, bytes(f.size)),
    h('button', { type: 'button', 'aria-label': 'Remove ' + f.name, onclick: () => { files.splice(files.indexOf(f), 1); touch(); drawFiles(); } }, '×'))));
  const picker = h('input', { type: 'file', multiple: true, hidden: true, onchange: () => {
    files.push(...picker.files);
    picker.value = '';
    touch();
    drawFiles();
    if (files.reduce((n, f) => n + f.size, 0) > S.maxUpload) toast(`Attachments can be ${bytes(S.maxUpload)} in total. Remove some before sending.`, true);
  } });
  const more = h('div', { class: 'field', hidden: !v.cc.length && !v.bcc.length }, recipients('Cc', people, v.cc, touch), recipients('Bcc', people, v.bcc, touch));
  const body = h('textarea', { name: 'text', rows: 12, 'aria-label': 'Message', value: m.text || '', oninput: touch });
  const send = async path => {
    const f = new FormData();
    for (const k of ['to', 'cc', 'bcc']) f.append(k, v[k].join(','));
    f.append('subject', box.form.elements.subject.value);
    f.append('text', body.value);
    f.append('in_reply_to', m.in_reply_to || '');
    f.append('references', m.references || '');
    if (m.draft) f.append('draft', m.draft);
    files.forEach(x => f.append('file', x, x.name));
    await api('POST', path, f);
    pulse();
    if (Mail.root?.isConnected) Mail.refresh();
  };
  const save = async close => { await send('mail/draft'); toast('Draft saved.'); close(); };
  const box = dialog({
    title: 'New message', wide: true, action: 'Send',
    body: [
      recipients('To', people, v.to, touch),
      more.hidden && btn('Add Cc or Bcc', e => { more.hidden = false; e.currentTarget.remove(); }, 'bare'),
      more,
      field('Subject', text('subject', m.subject, { maxlength: 300, oninput: touch })),
      body, list, picker,
    ],
    extra: close => [btn('Attach files', () => picker.click(), '', 'clip'), btn('Save draft', attempt(() => save(close)))],
    submit: async () => { await send('mail/send'); toast('Message sent.'); },
    onclose: close => {
      if (!dirty) return close();
      const ask = dialog({
        title: 'Save this message as a draft?', body: h('p', null, 'You haven’t sent it yet.'), action: 'Save draft',
        extra: shut => btn('Discard changes', () => { shut(); close(); }, 'bad'),
        submit: () => save(close),
      });
      return ask;
    },
  });
  drawFiles();
  if (v.to.length) { body.focus(); body.setSelectionRange(0, 0); body.scrollTop = 0; } else box.form.querySelector('.rcpt input').focus();
});

// ---- People ----

async function peoplePage() {
  const [users, groups] = await Promise.all([api('GET', 'users'), api('GET', 'groups')]);
  const sections = sectionsOf('people', users, groups);
  const heading = s => h('tr', { class: sectionClass(s) }, h('th', { colspan: 6, scope: 'rowgroup' }, h('div', { class: 'row' },
    h('b', null, sectionName(s)), h('span', { class: 'soft' }, [s.group && groupMail(s.group), plural(s.people.length, 'person', 'people')].filter(Boolean).join(' · ')),
    s.group && h('div', { class: 'end row' }, s.people.length > 0 && btn('Write', () => compose({ to: [groupMail(s.group)] })), btn('Edit group', () => groupBox(s.group, users, groups.length))))));
  // In one list, the groups are written next to the position instead.
  const about = u => [u.position, ...(sections[0]?.plain ? groups.filter(g => g.members.includes(u.id)).map(g => g.name) : [])].filter(Boolean).join(' · ');
  return [
    pageHead('People', viewPick('people', groups), btn('New group', () => groupBox(null, users, groups.length)), btn('Add several', () => bulkBox(users, groups)),
      btn('Add person', () => personBox(null, users.length, groups), 'main', 'plus')),
    h('div', { class: 'body' }, h('div', { class: 'scroll' }, h('table', { class: 'list' },
      h('thead', null, h('tr', null, ['Name', 'Address', 'Access', 'Hours and wage', 'Mail storage', ''].map(t => h('th', null, t)))),
      sections.map(s => h('tbody', null, !s.plain && heading(s), !s.people.length && h('tr', null, h('td', { colspan: 6, class: 'soft' }, 'Nobody is in this group yet.')), s.people.map(u => h('tr', { class: u.active ? '' : 'off' },
        h('td', null, who(u, about(u))),
        h('td', { class: 'wrap' }, `${u.username}@${S.settings.domain}`),
        h('td', null, h('div', { class: 'row' }, u.active ? h('span', { class: 'tag' + (u.admin ? ' ok' : '') }, u.admin ? 'Administrator' : 'Worker') : h('span', { class: 'tag no' }, 'Deactivated'),
          u.active && u.must_change && h('span', { class: 'soft' }, 'Temporary password'))),
        h('td', { class: 'num' }, limits(u)),
        h('td', { class: 'num' }, `${bytes(u.used)} of ${bytes(u.quota)}`, meter(u.used, u.quota)),
        h('td', null, btn('Edit', () => personBox(u, 0, groups))))))))))];
}

function groupBox(g, users, count = 0) {
  const name = text('name', g?.name, { required: true, maxlength: 60, placeholder: 'Kitchen' });
  const address = text('address', g?.address, { required: true, maxlength: 32, autocapitalize: 'none' });
  let typed = !!g;
  address.addEventListener('input', () => { typed = true; });
  name.addEventListener('input', () => { if (!typed) address.value = usernameFrom(name.value); });
  const rows = users.filter(u => u.active || g?.members.includes(u.id)).map(u => [u, h('label', { class: 'check' },
    h('input', { type: 'checkbox', name: 'members', value: String(u.id), checked: !!g?.members.includes(u.id) }), who(u, u.active ? u.position : 'Deactivated'))]);
  const search = h('input', { type: 'search', placeholder: 'Find someone', 'aria-label': 'Find someone', oninput: () => {
    const q = search.value.trim().toLowerCase();
    for (const [u, row] of rows) row.hidden = ![u.name, u.username, u.position].some(s => s.toLowerCase().includes(q));
  }, onkeydown: e => { if (e.key === 'Enter') e.preventDefault(); } });
  dialog({
    title: g ? `Edit ${g.name}` : 'New group',
    body: [
      h('div', { class: 'pair' }, field('Name', name), field('Mail address', address, `…@${S.settings.domain} reaches everyone in the group`)),
      h('div', { class: 'field' }, h('span', null, 'People'), rows.length > 8 && search, h('div', { class: 'scroll short members' }, rows.map(r => r[1]))),
      colorPick('color', g ? g.color : (count + 4) % 8),
    ],
    action: g ? 'Save group' : 'Create group',
    extra: close => g && btn('Delete', () => { close(); confirmBox(`Delete the group ${g.name}?`, `Its people and their shifts stay. Mail to ${groupMail(g)} will no longer be delivered.`, 'Delete group',
      async () => { await api('DELETE', 'groups/' + g.id); go(); }); }, 'bad'),
    submit: async f => {
      await api(g ? 'PUT' : 'POST', g ? 'groups/' + g.id : 'groups', { name: f.get('name'), address: f.get('address'), color: Number(f.get('color')), members: f.getAll('members').map(Number) });
      go();
    },
  });
}

const rateNow = history => history.filter(r => r.from <= today()).pop()?.wage ?? null;
function limits(u) {
  const max = u.max_minutes ?? S.settings.max_minutes, wage = rateNow(u.wages) ?? rateNow(S.settings.wages);
  return [h('div', null, max == null ? h('span', { class: 'soft' }, 'No maximum') : `Up to ${hrs(max / 60)} a week`),
    h('div', null, wage == null ? h('span', { class: 'soft' }, 'No wage') : `${money(wage)} per hour`)];
}

const maxField = (minutes, hint) => field('Maximum hours a week', h('input', { type: 'number', name: 'max', min: 0, max: 168, step: 'any', value: minutes == null ? '' : String(Math.round(minutes / 60 * 100) / 100), placeholder: 'No maximum' }), hint);
const readMax = f => (f.get('max') === '' ? null : Math.round(Number(f.get('max')) * 60));

/**
 * An hourly wage. Changing one that is already in use also asks from which day,
 * so that earlier shifts keep the wage they were worked for. `read()` is null
 * if nothing was changed.
 */
function wageField(label, history, fallback, hint) {
  const cur = rateNow(history), inUse = cur ?? fallback;
  const later = history.filter(r => r.from > today());
  let cancelled = false;
  const from = h('input', { type: 'date', name: 'wage_from', value: today() });
  const input = h('input', { type: 'number', name: 'wage', min: 0, max: 1e9, step: 'any', value: cur == null ? '' : String(cur / 100), placeholder: fallback == null ? 'Not set' : String(fallback / 100) });
  const value = () => (input.value === '' ? null : Math.round(Number(input.value) * 100));
  const since = h('div', { hidden: true }, field('New wage applies from', from, 'Shifts before this day keep the earlier wage. To correct a mistake, pick an earlier day.'));
  input.addEventListener('input', () => { since.hidden = inUse == null || value() === cur; from.required = !since.hidden; });
  const planned = later.length > 0 && h('p', { class: 'note' }, `Already planned: ${later.map(r => `${r.wage == null ? 'the default' : money(r.wage)} from ${period(r.from, r.from)}`).join(', ')}. `,
    btn('Cancel this', () => { cancelled = true; planned.remove(); }));
  return {
    input: field(`${label} (${S.settings.currency})`, input, hint), more: [since, planned],
    read: () => (value() !== cur ? { wage: value(), from: inUse == null ? null : from.value } : cancelled ? { wage: cur, from: later[0].from } : null),
  };
}

function newPassword() {
  const letters = 'abcdefghjkmnpqrstuvwxyz23456789';
  const r = crypto.getRandomValues(new Uint32Array(12));
  return [...r].map((n, i) => (i && i % 4 === 0 ? '-' : '') + letters[n % letters.length]).join('');
}
function handOver(name, username, password) {
  dialog({
    title: `Sign-in details for ${name}`,
    body: [h('p', null, 'Pass these on now. The password is not shown again, and has to be replaced at the first sign-in.'),
      h('div', { class: 'pair' }, field('Username', text('u', username, { readonly: true })), field('Temporary password', text('p', password, { readonly: true })))],
  });
}

/** A username made from a name: “Anna Kovács” becomes anna.kovacs. */
const usernameFrom = name => name.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().trim().replace(/[^a-z0-9]+/g, '.').slice(0, 32).replace(/^\.|\.$/g, '');

/** Reads “name; position; username” lines, also as pasted from a spreadsheet. */
function readPeople(source, taken) {
  const names = new Set(taken);
  const rows = source.split(/\r?\n/).filter(l => l.trim()).map(l => l.split(l.includes('\t') ? '\t' : l.includes(';') ? ';' : ',').map(c => c.trim().replace(/^"(.*)"$/, '$1')));
  if (rows[0]?.[0].toLowerCase() === 'name') rows.shift();
  return rows.map(([name, position = '', given = '']) => {
    let username = given.toLowerCase();
    if (!username) {
      const base = usernameFrom(name).padEnd(2, '1');
      username = base;
      for (let i = 2; names.has(username); i++) username = base.slice(0, 32 - String(i).length) + i;
    }
    const problem = !name ? 'Name is missing' : names.has(username) ? 'Username is taken' : null;
    names.add(username);
    return { name, position, username, problem };
  });
}

function bulkBox(users, groups) {
  let people = [];
  const preview = h('div');
  const area = h('textarea', { rows: 7, required: true, spellcheck: 'false', placeholder: 'Anna Kovács; Nurse\nBen Carter; Driver; ben', oninput: () => draw() });
  const draw = () => {
    people = readPeople(area.value, [...users.map(u => u.username), ...groups.map(g => g.address)]);
    preview.replaceChildren(...(people.length ? [h('div', { class: 'scroll short' }, h('table', { class: 'list' },
      h('thead', null, h('tr', null, ['Name', 'Position', 'Username'].map(t => h('th', null, t)))),
      h('tbody', null, people.map(p => h('tr', null, h('td', null, p.name), h('td', null, p.position), h('td', null, p.username, p.problem && [' ', h('span', { class: 'tag no' }, p.problem)]))))))] : []));
    box.ok.textContent = people.length ? `Add ${plural(people.length, 'person', 'people')}` : 'Add people';
  };
  const box = dialog({
    title: 'Add several people', wide: true, action: 'Add people',
    body: [
      field('One person per line: name; position; username', area, 'You can paste rows from Excel. Position and username are optional: a missing username is made from the name.'),
      preview,
      groupPick(groups, () => false),
      check('scheduled', 'Show on the schedule', true),
      h('p', { class: 'soft' }, 'Everyone starts as a worker with 5 GB of mail storage, the default hours and wage, and a temporary password.'),
    ],
    submit: async f => {
      if (!people.length) throw new Error('Enter at least one person.');
      const bad = people.find(p => p.problem);
      if (bad) throw new Error(`${bad.name || bad.username || 'One line'}: ${bad.problem.toLowerCase()}.`);
      const list = people.map((p, i) => ({ name: p.name, position: p.position, username: p.username, color: (users.length + i) % 8, scheduled: f.has('scheduled'), groups: f.getAll('groups').map(Number), password: newPassword() }));
      await api('POST', 'users/bulk', list);
      handOverAll(list);
      go();
    },
  });
}

/** Shows the temporary passwords of new people, and makes sure they are not lost. */
function handOverAll(list) {
  let kept = false;
  const cell = s => (/[;"\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s);
  const area = h('textarea', { rows: Math.min(14, list.length + 1), readonly: true, 'aria-label': 'Sign-in details', class: 'mono',
    value: list.map(p => `${p.name}\t${p.username}\t${p.password}`).join('\n') });
  dialog({
    title: `${plural(list.length, 'person', 'people')} added`, wide: true,
    body: [h('p', null, 'Pass these sign-in details on. The passwords are not shown again, and everyone replaces theirs at the first sign-in.'), area],
    extra: () => [
      btn('Copy', () => {
        area.select();
        // The clipboard API needs HTTPS, which a local server doesn't have.
        kept = document.execCommand('copy');
        toast(kept ? 'Copied.' : 'Copying didn’t work. Select the text and copy it yourself.', !kept);
      }),
      btn('Save as a file', () => {
        const csv = '\ufeff' + [['Name', 'Username', 'Temporary password'], ...list.map(p => [p.name, p.username, p.password])].map(r => r.map(cell).join(';')).join('\r\n');
        const url = URL.createObjectURL(new Blob([csv], { type: 'text/csv' }));
        h('a', { href: url, download: 'sign-in-details.csv' }).click();
        setTimeout(() => URL.revokeObjectURL(url), 10000);
        kept = true;
      }),
    ],
    onclose: close => (kept ? close() : confirmBox('Close without keeping the passwords?', 'They can’t be shown again. You would have to reset each password yourself.', 'Close', async () => close())),
  });
}

const COUNTRIES = { none: 'Don’t work it out', hungary: 'With Hungarian taxes' };
const select = (name, options, value) => {
  const e = h('select', { name }, Object.entries(options).map(([k, v]) => h('option', { value: k }, v)));
  e.value = value;
  return e;
};
function taxFields(t) {
  return h('details', { class: 'more' }, h('summary', null, 'Take-home pay and tax reliefs'),
    field('Take-home pay', select('country', { '': `Same as in Settings: ${COUNTRIES[S.settings.country]}`, ...COUNTRIES }, t.country || '')),
    h('div', { class: 'pair' },
      field('Children for the family credit', h('input', { type: 'number', name: 'children', min: 0, max: 20, step: 1, value: String(t.children) }), 'Only those this person claims it for'),
      field('Month of the 25th birthday', h('input', { type: 'month', name: 'turns_25', value: t.turns_25 || '', pattern: '[0-9]{4}-[0-9]{2}', placeholder: 'YYYY-MM' }), 'For the under-25 exemption. Empty if already older.')),
    check('mother', 'Has the income tax exemption for mothers', t.mother));
}
const readTax = f => ({ country: f.get('country') || null, children: Number(f.get('children')), turns_25: f.get('turns_25') || null, mother: f.has('mother') });

function personBox(u, count = 0, groups = []) {
  const GB = 2 ** 30;
  const name = text('name', u?.name, { required: true, maxlength: 80 });
  const username = text('username', u?.username, { required: true, maxlength: 32, autocapitalize: 'none' });
  let typed = !!u;
  username.addEventListener('input', () => { typed = true; });
  name.addEventListener('input', () => {
    if (!typed) username.value = usernameFrom(name.value);
  });
  const self = u?.id === S.me.id;
  const base = S.settings.max_minutes, wage = wageField('Hourly wage', u?.wages || [], rateNow(S.settings.wages), 'Empty uses the default');
  dialog({
    title: u ? `Edit ${u.name}` : 'Add person',
    body: [
      field('Name', name),
      h('div', { class: 'pair' }, field('Username', username, `Also the address: …@${S.settings.domain}`), field('Position', text('position', u?.position, { maxlength: 60, placeholder: 'Optional' }))),
      h('div', { class: 'pair' },
        field('Mail storage (GB)', h('input', { type: 'number', name: 'quota', min: 0, max: 100000, step: 'any', required: true, value: u ? String(Math.round(u.quota / GB * 1000) / 1000) : '5' }), u && `${bytes(u.used)} in use`),
        !u && field('Temporary password', text('password', newPassword(), { required: true, minlength: 8 }))),
      h('div', { class: 'pair' }, maxField(u?.max_minutes, base == null ? 'Empty means no maximum' : `Empty uses the default, ${hrs(base / 60)}`), wage.input),
      wage.more,
      taxFields(u?.tax || { country: null, children: 0, turns_25: null, mother: false }),
      groupPick(groups, g => !!u && g.members.includes(u.id)),
      check('scheduled', 'Show on the schedule', u ? u.scheduled : true),
      check('admin', 'Administrator: manages people, shifts, holidays and settings', u?.admin),
      u && !self && check('active', 'Active: can sign in and receive mail', u.active),
      colorPick('color', u ? u.color : count % 8),
    ],
    action: u ? 'Save' : 'Add person',
    extra: close => u && !self && [
      btn('Reset password', () => { close(); resetBox(u); }),
      btn('Delete', () => { close(); confirmBox(`Delete ${u.name}?`, `This permanently deletes the account with its mailbox (${bytes(u.used)}), shifts and holiday requests. To keep them, deactivate the account instead.`, 'Delete everything',
        async () => { await api('DELETE', 'users/' + u.id); go(); }); }, 'bad')],
    submit: async f => {
      const body = {
        name: f.get('name'), username: f.get('username'), position: f.get('position'), color: Number(f.get('color')),
        admin: f.has('admin'), scheduled: f.has('scheduled'), active: !u || self || f.has('active'),
        quota: Math.round(Number(f.get('quota')) * GB), max_minutes: readMax(f), wage: wage.read(), tax: readTax(f),
        groups: groups.length ? f.getAll('groups').map(Number) : null,
      };
      if (u && Math.abs(body.quota - u.quota) < GB / 1000) body.quota = u.quota;
      if (u) await api('PUT', 'users/' + u.id, body);
      else {
        body.password = f.get('password');
        await api('POST', 'users', body);
        handOver(body.name, body.username.trim().toLowerCase(), body.password);
      }
      if (self) await start(); else go();
    },
  });
}
function resetBox(u) {
  const p = text('password', newPassword(), { required: true, minlength: 8 });
  dialog({
    title: `Reset ${u.name}’s password?`, body: [h('p', null, 'This signs them out everywhere.'), field('Temporary password', p)], action: 'Reset password',
    submit: async () => { await api('POST', `users/${u.id}/password`, { password: p.value }); go(); handOver(u.name, u.username, p.value); },
  });
}

// ---- Bonuses ----

const amountInput = cents => h('input', { type: 'number', name: 'amount', min: 0.01, max: 1e9, step: 'any', required: true, value: cents == null ? '' : String(cents / 100) });
const dateInput = (name, value, props) => h('input', { type: 'date', name, value: value || '', ...props });
const readAmount = f => Math.round(Number(f.get('amount')) * 100);

/** A required comment, typed or picked from the ready-made ones. */
function commentField(ready, value = '') {
  const input = text('comment', value, { required: true, maxlength: 200, placeholder: 'Required' });
  const picks = ready.map(c => h('input', { type: 'radio', name: 'ready', checked: c === value, onchange: () => { input.value = c; } }));
  input.addEventListener('input', () => picks.forEach((p, i) => { p.checked = ready[i] === input.value; }));
  return [field('Comment', input),
    ready.length > 0 && h('div', { class: 'pick', role: 'radiogroup', 'aria-label': 'Ready-made comments' }, ready.map((c, i) => h('label', null, picks[i], h('span', null, c))))];
}

/** Gives a bonus, or changes bonus `b`. */
function bonusBox(people, user, b) {
  const who = h('select', { name: 'user', required: true }, people.map(p => h('option', { value: p.id }, p.name)));
  if (user) who.value = String(user);
  const day = b ? b.date : Pay.from <= today() && today() <= Pay.to ? today() : Pay.to;
  dialog({
    title: b ? 'Edit bonus' : 'Give a bonus', action: b ? 'Save bonus' : 'Give bonus',
    body: [field('Person', who),
      h('div', { class: 'pair' }, field(`Amount (${S.settings.currency})`, amountInput(b?.amount), 'Gross, like the wage'), field('Date', dateInput('date', day, { required: true }), 'Decides which month it is paid in')),
      commentField(S.settings.bonus.comments, b?.comment)],
    extra: close => b && btn('Delete', attempt(async () => { await api('DELETE', 'bonuses/' + b.id); close(); go(); }), 'bad'),
    submit: async f => {
      await api(b ? 'PUT' : 'POST', b ? 'bonuses/' + b.id : 'bonuses', { user: Number(f.get('user')), date: f.get('date'), amount: readAmount(f), comment: f.get('comment') });
      go();
    },
  });
}

/** Denies a person bonuses, or changes denial `d`. */
function denialBox(p, d) {
  dialog({
    title: d ? `No bonuses for ${p.name}` : `Deny bonuses to ${p.name}?`, action: d ? 'Save' : 'Deny bonuses',
    body: [h('p', { class: 'soft' }, 'Bonuses in this time are not paid, neither automatic ones nor those given by hand.'),
      h('div', { class: 'pair' }, field('First day', dateInput('from', d ? d.from : today(), { required: true })), field('Last day', dateInput('to', d?.to), 'Empty means until further notice')),
      commentField(S.settings.bonus.denials, d?.comment)],
    extra: close => d && btn('Remove', () => { close(); confirmBox(`Allow all bonuses for ${p.name}?`, 'This removes the entry, so the bonuses denied so far are paid as well. To allow bonuses only from now on, enter a last day instead.', 'Remove',
      async () => { await api('DELETE', 'denials/' + d.id); go(); }); }, 'bad'),
    submit: async f => {
      await api(d ? 'PUT' : 'POST', d ? 'denials/' + d.id : 'denials', { user: p.id, from: f.get('from'), to: f.get('to') || null, comment: f.get('comment') });
      go();
    },
  });
}

/** The bonuses of one person in the period, and what can be done about them. */
function bonusList(p, people) {
  const line = b => h('div', { class: 'bonus' + (b.denied ? ' denied' : '') },
    h('span', { class: 'num' }, fmt(b.date, { day: 'numeric', month: 'short' })),
    h('div', null, h('div', null, (b.times > 1 ? `${b.times} × ` : '') + b.comment), b.denied ? h('small', { class: 'over' }, `Denied: ${b.denied}`) : b.by && h('small', { class: 'soft' }, `Given by ${b.by}`)),
    h('span', { class: 'num amount' }, money(b.amount)),
    b.id && btn('Edit', () => bonusBox(people, p.id, b)));
  return h('div', { class: 'bonuses' }, p.bonuses.length > 0 && h('h3', null, 'Bonuses'), p.bonuses.map(line),
    p.denials.map(d => h('div', { class: 'bonus' }, h('span', { class: 'tag no' }, 'No bonuses'),
      h('div', null, h('div', null, d.comment), h('small', { class: 'soft' }, `${d.to ? period(d.from, d.to) : `From ${period(d.from, d.from)} until further notice`}, by ${d.by}`)),
      btn('Change', () => denialBox(p, d)))),
    h('div', { class: 'row' }, btn('Give a bonus', () => bonusBox(people, p.id)), !p.denials.some(d => !d.to) && btn('Deny bonuses', () => denialBox(p))));
}

/** An automatic bonus; `i` is its place in the list, or -1 for a new one. */
function ruleBox(i) {
  const all = S.settings.bonus;
  const r = all.rules[i];
  const save = async rules => { await api('PUT', 'bonus-settings', { ...all, rules }); await start(); };
  dialog({
    title: r ? 'Edit automatic bonus' : 'Add automatic bonus', action: r ? 'Save' : 'Add bonus',
    body: [
      h('div', { class: 'pair' }, field('After every … hours of work', h('input', { type: 'number', name: 'hours', min: 1, max: 10000, step: 'any', required: true, value: r ? String(r.minutes / 60) : '' }), 'Breaks don’t count'), field(`Amount (${S.settings.currency})`, amountInput(r?.amount), 'Gross, like the wage')),
      field('Hours left at the end of a month', select('monthly', { '': 'Carry over to the next month', yes: 'Are dropped, and counting starts again' }, r?.monthly ? 'yes' : '')),
      h('div', { class: 'pair' }, field('First day', dateInput('from', r ? r.from : today(), { required: true }), 'Work from this day on counts'), field('Last day', dateInput('to', r?.to), 'Empty means it goes on')),
      r && h('p', { class: 'note' }, 'Changes also apply to bonuses already reached. To keep those, enter a last day here and add a new bonus.'),
    ],
    extra: close => r && btn('Delete', () => { close(); confirmBox('Delete this automatic bonus?', 'Bonuses already reached with it disappear from the wages too. To keep them, enter a last day instead.', 'Delete', () => save(all.rules.filter(x => x !== r))); }, 'bad'),
    submit: async f => {
      const next = { minutes: Math.round(Number(f.get('hours')) * 60), amount: readAmount(f), from: f.get('from'), to: f.get('to') || null, monthly: !!f.get('monthly') };
      await save(r ? all.rules.map(x => (x === r ? next : x)) : [...all.rules, next]);
    },
  });
}
function bonusCard() {
  const all = S.settings.bonus;
  const area = (name, list, placeholder) => h('textarea', { name, rows: 4, value: list.join('\n'), placeholder });
  const lines = v => v.split('\n').map(l => l.trim()).filter(Boolean);
  const comments = area('comments', all.comments, 'Covered a shift\nGreat customer feedback'), denials = area('denials', all.denials, 'Trial period\nMissed shifts');
  return h('form', { class: 'card', onsubmit: e => {
    e.preventDefault();
    attempt(async () => { await api('PUT', 'bonus-settings', { ...all, comments: lines(comments.value), denials: lines(denials.value) }); await start(); toast('Comments saved.'); })();
  } }, h('h2', null, 'Bonuses'),
  h('p', { class: 'soft' }, 'Everyone gets the automatic bonuses. On the Wages page you can also give a bonus to one person, or deny someone bonuses.'),
  all.rules.map((r, i) => h('div', { class: 'bonus' }, h('div', null, h('div', null, h('b', null, money(r.amount)), ` after every ${hrs(r.minutes / 60)} of work`),
    h('small', { class: 'soft' }, `${r.to ? period(r.from, r.to) : `From ${period(r.from, r.from)}`}, ${r.monthly ? 'counted anew each month' : 'hours carry over'}`)), btn('Edit', () => ruleBox(i)))),
  h('div', { class: 'row' }, btn('Add automatic bonus', () => ruleBox(-1))),
  h('div', { class: 'pair' }, field('Ready-made comments for giving a bonus', comments, 'One per line'), field('Ready-made comments for denying bonuses', denials, 'One per line')),
  h('div', { class: 'row' }, h('button', { class: 'btn' }, 'Save comments')));
}

// ---- Wages ----

const Pay = { from: null, to: null, open: new Set() };
const monthOf = (s, n = 0) => { const d = parse(s); return [iso(new Date(d.getFullYear(), d.getMonth() + n, 1)), iso(new Date(d.getFullYear(), d.getMonth() + n + 1, 0))]; };

async function wagesPage() {
  if (!Pay.from) [Pay.from, Pay.to] = monthOf(today());
  const { from, to } = Pay;
  const r = await api('GET', `wages?from=${from}&to=${to}`);
  const move = n => { [Pay.from, Pay.to] = monthOf(from, n); go(); };
  const whole = monthOf(from).join() === `${from},${to}`;
  const pick = (name, value, set) => h('input', { type: 'date', 'aria-label': name, title: name, value, required: true, onchange: e => { if (e.target.value) { set(e.target.value); go(); } } });
  const head = pageHead(h('div', { class: 'row' },
    iconBtn('Previous month', 'left', () => move(-1)), iconBtn('Next month', 'right', () => move(1)),
    monthOf(today())[0] !== from && btn('This month', () => { Pay.from = null; go(); }),
    h('h1', null, whole ? fmt(from, { month: 'long', year: 'numeric' }) : period(from, to))),
  h('div', { class: 'row dates' },
    pick('First day', from, v => { Pay.from = v; if (Pay.to < v) Pay.to = v; }), '–',
    pick('Last day', to, v => { Pay.to = v; if (Pay.from > v) Pay.from = v; }),
    r.people.length > 0 && btn('Give a bonus', () => bonusBox(r.people), 'main')));
  if (!r.people.length) return [head, h('div', { class: 'empty' }, h('p', null, 'Nobody is on the schedule yet.'), h('a', { class: 'btn main', href: '#/people' }, 'Add people'))];

  const rate = p => [...new Set(p.shifts.map(s => s.wage))].filter(w => w != null).map(money).join(', ');
  /** Paid hours, and below them how they come from the hours worked. */
  const paid = (minutes, off) => [h('div', null, hrs(minutes / 60)),
    off > 0 && h('small', { class: 'soft off-time' }, h('span', { class: 'wide' }, `${hrs((minutes + off) / 60)} `), `− ${hrs(off / 60)} break`)];
  const taxed = r.people.some(p => p.take_home);
  const sumNet = k => r.people.reduce((n, p) => n + (p.take_home?.[k] || 0), 0);
  /** Tax, contributions and what is left. Phones show it all in one cell. */
  const net = (t, gross) => taxed && [
    h('td', { class: 'num right wide' }, t ? `− ${money(t.income_tax)}` : '–'), h('td', { class: 'num right wide' }, t ? `− ${money(t.contribution)}` : '–'),
    h('td', { class: 'num right' }, t ? h('b', null, money(t.net)) : '–', h('div', { class: 'narrow soft end' }, `of ${money(gross)}`))];
  const count = (p, k) => p.shifts.filter(s => s.outcome === k).length;
  const marks = p => [
    count(p, 'unfinished') > 0 && h('span', { class: 'tag pending' }, `${count(p, 'unfinished')} unfinished`),
    count(p, 'absent') > 0 && h('span', { class: 'tag no' }, `${count(p, 'absent')} no attendance`),
    p.over.length > 0 && h('span', { class: 'tag no' }, `${plural(p.over.length, 'week')} over ${hrs(p.over[0].max / 60)}`),
    p.denials.length > 0 && h('span', { class: 'tag no' }, 'No bonuses')];
  /** Bonuses are part of the pay, so say how much of it they are. */
  const extra = bonus => bonus > 0 && h('small', { class: 'soft with-bonus' }, `with ${money(bonus)} bonus`);
  const detail = p => h('td', { colspan: taxed ? 9 : 6 },
    p.over.map(w => h('p', { class: 'over' }, `${period(w.from, addDays(w.from, 6))}: ${hrs(w.minutes / 60)} of work, ${hrs((w.minutes - w.max) / 60)} over the maximum of ${hrs(w.max / 60)}`)),
    p.take_home && h('p', { class: 'narrow soft' }, `${money(p.pay)}${p.bonus ? ` (with ${money(p.bonus)} bonus)` : ''} − ${money(p.take_home.income_tax)} income tax − ${money(p.take_home.contribution)} contributions = ${money(p.take_home.net)}`),
    h('table', { class: 'list' }, h('tbody', null, p.shifts.map(s => h('tr', null,
    h('td', { class: 'num' }, fmt(s.date, { weekday: 'short', day: 'numeric', month: 'short' })),
    h('td', { class: 'num' }, `${s.start}–${s.end}`), h('td', { class: 'wide' }, s.label),
    h('td', null, h('span', { class: 'tag ' + { completed: 'ok wide', unfinished: 'pending', absent: 'no' }[s.outcome] }, OUTCOMES[s.outcome])),
    h('td', { class: 'num right' }, paid(s.minutes, s.break_minutes)), h('td', { class: 'num right' }, s.pay == null ? '–' : money(s.pay)),
    h('td', { class: 'right' }, btn('Attendance', () => attendanceBox(s, p.name))))))),
    bonusList(p, r.people));
  const rows = p => {
    const more = h('tr', { class: 'detail', hidden: !Pay.open.has(p.id) }, detail(p));
    const toggle = btn('More', e => {
      more.hidden = !more.hidden;
      Pay.open[more.hidden ? 'delete' : 'add'](p.id);
      e.currentTarget.setAttribute('aria-expanded', String(!more.hidden));
    });
    toggle.setAttribute('aria-expanded', String(!more.hidden));
    return [h('tr', null,
      h('td', null, who(p, p.position), h('div', { class: 'narrow soft' }, plural(p.shifts.length, 'shift'), marks(p), taxed && p.shifts.some(s => s.wage == null) && h('span', { class: 'tag no' }, 'No wage set'))),
      h('td', { class: 'wide' }, h('div', { class: 'row' }, String(p.shifts.length), marks(p))),
      h('td', { class: 'num right' }, paid(p.minutes, p.break_minutes)), h('td', { class: 'num right wide' }, rate(p)),
      h('td', { class: 'num right' + (taxed ? ' wide' : '') }, p.shifts.some(s => s.wage == null) && [h('span', { class: 'tag no' }, 'No wage set'), ' '], h(taxed ? 'span' : 'b', null, money(p.pay)), extra(p.bonus)),
      net(p.take_home, p.pay),
      h('td', { class: 'right' }, toggle)), more];
  };
  const sum = k => r.people.reduce((n, p) => n + p[k], 0);
  const months = from === monthOf(from)[0] && to === monthOf(to)[1];
  const without = taxed && r.people.some(p => !p.take_home && p.shifts.length);
  return [head, h('div', { class: 'body' },
    r.old_rates.map(o => h('p', { class: 'note' }, `There are no tax rates for ${o.year} yet, so those of ${o.used} are used. `, h('a', { href: '#/settings' }, 'Enter the new rates'))),
    taxed && !months && h('p', { class: 'note' }, 'Taxes are worked out for each calendar month, so take-home pay is only right for whole months.'),
    h('div', { class: 'scroll' }, h('table', { class: 'list pay' + (taxed ? ' taxed' : '') },
      h('thead', null, h('tr', null, h('th', null, 'Name'), h('th', { class: 'wide' }, 'Shifts'), h('th', { class: 'right' }, 'Paid hours'), h('th', { class: 'right wide' }, 'Hourly wage'),
        h('th', { class: 'right' + (taxed ? ' wide' : '') }, taxed ? 'Gross pay' : 'Pay'), taxed && [h('th', { class: 'right wide' }, 'Income tax'), h('th', { class: 'right wide' }, 'Contributions'), h('th', { class: 'right' }, 'Take-home')], h('th'))),
      h('tbody', null, r.people.map(rows)),
      h('tfoot', null, h('tr', null, h('th', null, 'Total'), h('td', { class: 'wide' }, String(r.people.reduce((n, p) => n + p.shifts.length, 0))),
        h('td', { class: 'num right' }, paid(sum('minutes'), sum('break_minutes'))), h('td', { class: 'wide' }), h('td', { class: 'num right' + (taxed ? ' wide' : '') }, h('b', null, money(sum('pay'))), extra(sum('bonus'))),
        net({ income_tax: sumNet('income_tax'), contribution: sumNet('contribution'), net: sumNet('net') }, sum('pay')), h('td'))))),
    h('p', { class: 'soft' }, 'Shifts count as completed once they have ended, unless you mark them as unfinished or no attendance. ',
      r.ahead > 0 && `${plural(r.ahead, 'shift')} in this period ${r.ahead === 1 ? 'hasn’t' : 'haven’t'} ended yet and ${r.ahead === 1 ? 'isn’t' : 'aren’t'} included. `,
      `A ${S.breakMinutes}-minute unpaid break is taken off every shift worked. Pay is paid hours times the hourly wage plus bonuses, without overtime supplements${taxed ? '' : ' and before tax'}. The weekly maximum is checked against whole weeks, like on the schedule.`),
    taxed && h('p', { class: 'soft' }, 'Take-home pay is an estimate under the Hungarian rules of each year, with the reliefs entered for each person under People. It leaves out the allowances for disability and newlyweds, and the rules for working pensioners. ',
      without && 'People without taxes are missing from the last three totals. ', r.notes.join(' ')))];
}

// ---- Settings ----

/** The rules of one year; `t` holds the values to start from. */
function ratesBox(t, action) {
  const number = (name, value, props) => h('input', { type: 'number', name, min: 0, step: 'any', required: true, value: value == null ? '' : String(value / 100), ...props });
  const cents = (f, name) => Math.round(Number(f.get(name)) * 100);
  dialog({
    title: `Hungarian tax rates for ${t.year}`, wide: true, action,
    body: [
      h('div', { class: 'three' }, field('Income tax (%)', number('income_tax', t.income_tax, { max: 100 })), field('Contributions (%)', number('contribution', t.contribution, { max: 100 })),
        field('Wage tax credit (%)', number('wage_credit', t.wage_credit, { max: 100 }), '0 if there is none')),
      h('div', { class: 'three' }, field('Minimum wage a month', number('minimum_wage', t.minimum_wage), 'The wage credit is highest here and gone at twice this'),
        field('Tax-free under 25, up to', number('under_25', t.under_25), 'Gross pay a month'), field('Tax-free for mothers, up to', number('mothers', t.mothers, { required: false, placeholder: 'No limit' }), 'Gross pay a month')),
      h('div', { class: 'three' }, field('Family credit, one child', number('child_1', t.children[0]), 'Off the tax each month'), field('Two children, for each', number('child_2', t.children[1])), field('Three or more, for each', number('child_3', t.children[2]))),
      t.note && h('p', { class: 'note' }, t.note),
    ],
    extra: close => t.own && btn(t.built_in ? 'Back to the built-in rates' : 'Delete', attempt(async () => { await api('DELETE', 'taxes/' + t.year); close(); go(); }), t.built_in ? '' : 'bad'),
    submit: async f => {
      await api('PUT', 'taxes', { year: t.year, income_tax: cents(f, 'income_tax'), contribution: cents(f, 'contribution'), wage_credit: cents(f, 'wage_credit'), minimum_wage: cents(f, 'minimum_wage'),
        under_25: cents(f, 'under_25'), mothers: f.get('mothers') === '' ? null : cents(f, 'mothers'), children: [1, 2, 3].map(n => cents(f, 'child_' + n)) });
      go();
    },
  });
}
function ratesCard(years) {
  const last = years[years.length - 1], thisYear = Number(today().slice(0, 4));
  const share = n => `${n / 100}%`;
  return h('div', { class: 'card' }, h('h2', null, 'Hungarian tax rates'),
    h('p', { class: 'soft' }, 'The rates change about once a year. When a new year has none yet, the Wages page says so and uses the latest ones until you add them here.'),
    last.year < thisYear && h('p', { class: 'note' }, `There are no rates for ${thisYear} yet.`),
    h('div', { class: 'scroll' }, h('table', { class: 'list' },
      h('thead', null, h('tr', null, ['Year', 'Income tax', 'Contributions', 'Wage credit', 'Minimum wage', ''].map(t => h('th', null, t)))),
      h('tbody', null, years.map(t => h('tr', null, h('td', null, h('b', null, String(t.year)), ' ', h('span', { class: 'tag ' + (t.note ? 'pending' : 'ok') }, t.own ? 'Yours' : t.note ? 'To be checked' : 'Built in')),
        h('td', { class: 'num' }, share(t.income_tax)), h('td', { class: 'num' }, share(t.contribution)), h('td', { class: 'num' }, t.wage_credit ? share(t.wage_credit) : '–'), h('td', { class: 'num' }, money(t.minimum_wage)),
        h('td', { class: 'right' }, btn('View or change', () => ratesBox(t, 'Save rates')))))))),
    h('div', { class: 'row' }, btn(`Add ${last.year + 1}`, () => ratesBox({ ...last, year: last.year + 1, own: false, built_in: false, note: null }, 'Add rates'))));
}

async function settingsPage() {
  const [log, taxes] = await Promise.all([api('GET', 'mail-log'), api('GET', 'taxes')]);
  const s = S.settings;
  const types = h('div', { class: 'field' });
  const addType = t => types.append(h('div', { class: 'tpl' },
    text('', t.name, { 'aria-label': 'Name', maxlength: 40, required: true, placeholder: 'Name' }),
    h('input', { type: 'time', value: t.start, 'aria-label': 'Start', required: true }), h('input', { type: 'time', value: t.end, 'aria-label': 'End', required: true }),
    (() => {
      const names = ['Teal', 'Amber', 'Orange', 'Pink', 'Blue', 'Cyan', 'Purple', 'Green'];
      const sel = h('select', { 'aria-label': 'Colour' }, names.map((n, i) => h('option', { value: i }, n)));
      sel.value = String(t.color);
      return sel;
    })(),
    btn('Remove', e => e.currentTarget.parentElement.remove(), 'bare')));
  s.templates.forEach(addType);
  const wage = wageField('Default hourly wage', s.wages, null, 'For everyone without their own');
  const form = h('form', { class: 'card', onsubmit: e => {
    e.preventDefault();
    attempt(async () => {
      const templates = [...types.children].map(r => { const [name, start, end, color] = [...r.querySelectorAll('input, select')].map(i => i.value); return { name, start, end, color: Number(color) }; });
      await api('PUT', 'settings', { org: form.elements.org.value, domain: form.elements.domain.value, templates, max_minutes: readMax(new FormData(form)), wage: wage.read(), currency: form.elements.currency.value.trim().toUpperCase(), country: form.elements.country.value });
      await start();
      toast('Settings saved.');
    })();
  } },
  h('div', { class: 'pair' }, field('Company name', text('org', s.org, { required: true, maxlength: 60 })),
    field('Mail domain', text('domain', s.domain, { required: true }), 'After a change, addresses with the old domain keep working.')),
  h('div', { class: 'three' }, maxField(s.max_minutes, 'For everyone without their own. Breaks don’t count.'), wage.input,
    field('Currency', text('currency', s.currency, { required: true, maxlength: 3, pattern: '[A-Za-z]{3}', title: 'Three letters, such as HUF or EUR' }), 'Three letters, such as HUF or EUR')),
  wage.more,
  field('Take-home pay', select('country', COUNTRIES, s.country), 'Shows an estimate after income tax and contributions on the Wages page. You can choose differently for one person under People.'),
  h('div', { class: 'field' }, h('span', null, 'Shift types'), types),
  h('div', { class: 'row' }, btn('Add shift type', () => addType({ name: '', start: '08:00', end: '16:00', color: 0 })), h('button', { class: 'btn main' }, 'Save settings')));

  const rows = h('tbody');
  const more = h('div');
  const show = v => {
    rows.append(...v.map(e => h('tr', null, h('td', { class: 'num' }, when(e.time, true)), h('td', { class: 'wrap' }, e.from), h('td', { class: 'wrap' }, e.to),
      h('td', { class: 'wrap' }, e.subject || (e.delivered ? '(no subject)' : '')), h('td', { class: 'num' }, bytes(e.size)), h('td', null, { web: 'Website', smtp: 'SMTP', schedule: 'Schedule' }[e.via]),
      h('td', null, h('span', { class: 'tag ' + (e.delivered ? 'ok' : 'no'), title: e.detail }, e.delivered ? 'Delivered' : 'Refused')))));
    more.replaceChildren(...(v.length === 100 ? [btn('Show older', attempt(async () => show(await api('GET', 'mail-log?before=' + v[99].id))))] : []));
  };
  show(log);
  return [pageHead('Settings'), h('div', { class: 'body' }, form,
    bonusCard(),
    taxes.used && s.currency === 'HUF' && ratesCard(taxes.years),
    h('div', { class: 'card' }, h('h2', null, 'Sending from devices and mail programs'),
      S.smtp === 'off' ? h('p', null, 'SMTP is turned off.') : h('p', null, `Printers, scripts and mail programs can deliver to local addresses over SMTP. It listens on ${S.smtp}, without encryption. Sending from a local address needs that person’s username and password.`)),
    h('h2', null, 'Mail log'),
    log.length ? [h('div', { class: 'scroll' }, h('table', { class: 'list' }, h('thead', null, h('tr', null, ['Time', 'From', 'To', 'Subject', 'Size', 'Via', 'Result'].map(t => h('th', null, t)))), rows)), more]
      : h('p', { class: 'soft' }, 'Nothing has been sent yet.'))];
}

// ---- Start ----

addEventListener('hashchange', go);
narrow.addEventListener('change', () => { if ((route()[0] || 'schedule') === 'schedule') go(); });
addEventListener('visibilitychange', pulse);
setInterval(pulse, 15000);
start();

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
    throw new Error(data.error || (res.status === 422 || res.status === 400 ? 'Some of the values are missing or invalid.' : `The server answered with error ${res.status}.`));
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
  return { close, form, el: d };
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
const hrs = n => `${Math.round(n * 100) / 100} h`;
function bytes(n) {
  for (const [u, s] of [['GB', 2 ** 30], ['MB', 2 ** 20], ['KB', 1024]]) if (n >= s) return `${(n / s).toFixed(n / s < 10 ? 1 : 0)} ${u}`;
  return `${n} B`;
}
const plural = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`;

const face = p => h('span', { class: `face c${p.color}`, 'aria-hidden': 'true' },
  p.name.split(/\s+/).map(w => [...w][0]).filter(Boolean).slice(0, 2).join('').toUpperCase());
const who = (p, sub) => h('div', { class: 'who' }, face(p), h('div', null, h('b', null, p.name), sub && h('small', null, sub)));
function meter(used, quota) {
  const pct = quota ? Math.min(100, used / quota * 100) : 100;
  const bar = h('i');
  bar.style.width = pct + '%';
  return h('div', { class: 'meter' + (pct > 90 ? ' high' : '') }, bar);
}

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
  settings: { label: 'Settings', draw: settingsPage, admin: true },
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
    Object.assign(S, { me: s.me, settings: s.settings, smtp: s.smtp, kinds: s.kinds, maxUpload: s.max_upload, unread: 0, pending: 0 });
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

  const head = pageHead(h('div', { class: 'row' },
    iconBtn('Previous week', 'left', () => move(-7)),
    iconBtn('Next week', 'right', () => move(7)),
    mon !== monday(today()) && btn('This week', () => { S.week = null; go(); }),
    h('h1', null, period(mon, dates[6])), h('span', { class: 'soft' }, `Week ${weekNo(mon)}`)),
  S.me.admin && plan.people.length > 0 && [
    btn('Copy last week', attempt(async () => {
      const r = await api('POST', 'shifts/copy-week', { from: addDays(mon, -7), to: mon });
      go();
      if (r.skipped.length) {
        dialog({ title: `${plural(r.copied, 'shift')} copied, ${r.skipped.length} skipped`, body: h('ul', null, r.skipped.map(s => h('li', null, s))) });
      } else toast(r.copied ? `${plural(r.copied, 'shift')} copied from last week.` : 'Last week has no shifts to copy.');
    })),
    plan.shifts.length > 0 && btn('Clear week', () => confirmBox('Clear this week?', `This removes ${plural(plan.shifts.length, 'shift')} from ${period(mon, dates[6])}.`, 'Remove shifts',
      async () => { await api('POST', 'shifts/clear-week', { from: mon }); go(); })),
    btn('Add shift', () => shiftBox(plan, { date: dates.includes(today()) ? today() : mon }), 'main', 'plus'),
  ]);

  if (!plan.people.length) {
    return [head, h('div', { class: 'empty' }, h('p', null, 'Nobody is on the schedule yet.'),
      S.me.admin && h('a', { class: 'btn main', href: '#/people' }, 'Add people'))];
  }
  const awayOn = (u, d) => plan.away.filter(a => (!u || a.user === u) && a.from <= d && a.to >= d);
  return [head, h('div', { class: 'body' }, narrow.matches ? dayList(plan, dates, awayOn) : weekTable(plan, dates, awayOn))];
}

const awayText = a => (a.kind || 'Away') + (a.status === 'pending' ? ' (requested)' : '');
const awayTag = a => h('div', { class: 'away' + (a.status === 'pending' ? ' pending' : '') }, awayText(a));

function weekTable(plan, dates, awayOn) {
  const mark = d => (d === today() ? 'today' : parse(d).getDay() % 6 === 0 ? 'we' : '');
  const chip = s => h(S.me.admin ? 'button' : 'div', {
    class: `shift c${s.color}`, title: s.note || null, type: S.me.admin ? 'button' : null,
    onclick: S.me.admin ? () => shiftBox(plan, s) : null,
  }, h('b', null, `${s.start}–${s.end}`), s.label && h('span', null, s.label), s.note && h('span', { class: 'soft' }, s.note));
  const total = plan.shifts.reduce((n, s) => n + hours(s), 0);
  return h('div', { class: 'scroll' }, h('table', { class: 'week' },
    h('colgroup', null, h('col', { class: 'name' }), dates.map(() => h('col'))),
    h('thead', null, h('tr', null, h('th', null, 'Name'), dates.map(d =>
      h('th', { class: mark(d) }, fmt(d, { weekday: 'short' }), h('b', null, String(parse(d).getDate())))))),
    h('tbody', null, plan.people.map(p => {
      const own = plan.shifts.filter(s => s.user === p.id);
      const sum = own.reduce((n, s) => n + hours(s), 0);
      return h('tr', { class: p.id === S.me.id ? 'mine' : '' },
        h('th', { scope: 'row' }, who(p, [p.position, sum && hrs(sum)].filter(Boolean).join(' · '))),
        dates.map(d => h('td', { class: mark(d) }, h('div', { class: 'cell' },
          awayOn(p.id, d).map(awayTag), own.filter(s => s.date === d).map(chip),
          S.me.admin && p.active && p.scheduled && !awayOn(p.id, d).some(a => a.status === 'approved') &&
            h('button', { type: 'button', class: 'plus', 'aria-label': `Add a shift for ${p.name} on ${d}`, onclick: () => shiftBox(plan, { user: p.id, date: d }) }, '+')))));
    })),
    h('tbody', { class: 'count' }, h('tr', { class: 'count' }, h('th', { scope: 'row' }, `Working · ${hrs(total)}`),
      dates.map(d => h('td', { class: mark(d) + ' num' }, String(new Set(plan.shifts.filter(s => s.date === d).map(s => s.user)).size)))))));
}

function dayList(plan, dates, awayOn) {
  const name = id => plan.people.find(p => p.id === id)?.name;
  return dates.map(d => {
    const shifts = plan.shifts.filter(s => s.date === d);
    const away = awayOn(null, d).filter(a => name(a.user));
    return h('section', { class: 'day' + (d === today() ? ' today' : '') },
      h('h2', null, fmt(d, { weekday: 'long', day: 'numeric', month: 'long' })),
      shifts.map(s => h(S.me.admin ? 'button' : 'div', {
        class: `shift c${s.color}` + (s.user === S.me.id ? ' me' : ''), type: S.me.admin ? 'button' : null,
        onclick: S.me.admin ? () => shiftBox(plan, s) : null,
      }, h('b', null, `${s.start}–${s.end}`), h('span', null, name(s.user)), (s.label || s.note) && h('i', null, [s.label, s.note].filter(Boolean).join(' · ')))),
      away.map(a => h('div', { class: 'away' + (a.status === 'pending' ? ' pending' : '') }, `${name(a.user)}: ${awayText(a)}`)),
      !shifts.length && !away.length && h('p', { class: 'soft' }, 'No shifts'));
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
  const use = t => {
    start.value = t.start; end.value = t.end; label.value = t.name;
    colors.querySelectorAll('input')[t.color].checked = true;
  };
  dialog({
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
    action: s.id ? 'Save shift' : 'Add shift',
    extra: close => s.id && btn('Delete', attempt(async () => { await api('DELETE', 'shifts/' + s.id); close(); go(); }), 'bad'),
    submit: async f => {
      const body = { user: Number(f.get('user')), dates: f.getAll('date'), start: f.get('start'), end: f.get('end'), label: f.get('label'), note: f.get('note'), color: Number(f.get('color')) };
      await api(s.id ? 'PUT' : 'POST', s.id ? 'shifts/' + s.id : 'shifts', body);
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
    menu.replaceChildren(...hits.map((p, i) => h('button', { type: 'button', tabindex: -1, class: i === 0 && q ? 'on' : '', onmousedown: e => { e.preventDefault(); add(address(p)); } }, who(p, address(p)))));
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
  const people = await api('GET', 'people');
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
  const users = await api('GET', 'users');
  return [
    pageHead('People', btn('Add person', () => personBox(null, users.length), 'main', 'plus')),
    h('div', { class: 'body' }, h('div', { class: 'scroll' }, h('table', { class: 'list' },
      h('thead', null, h('tr', null, ['Name', 'Address', 'Access', 'Mail storage', ''].map(t => h('th', null, t)))),
      h('tbody', null, users.map(u => h('tr', { class: u.active ? '' : 'off' },
        h('td', null, who(u, u.position)),
        h('td', { class: 'wrap' }, `${u.username}@${S.settings.domain}`),
        h('td', null, h('div', { class: 'row' }, u.active ? h('span', { class: 'tag' + (u.admin ? ' ok' : '') }, u.admin ? 'Administrator' : 'Worker') : h('span', { class: 'tag no' }, 'Deactivated'),
          u.active && u.must_change && h('span', { class: 'soft' }, 'Temporary password'))),
        h('td', { class: 'num' }, `${bytes(u.used)} of ${bytes(u.quota)}`, meter(u.used, u.quota)),
        h('td', null, btn('Edit', () => personBox(u)))))))))];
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

function personBox(u, count = 0) {
  const GB = 2 ** 30;
  const name = text('name', u?.name, { required: true, maxlength: 80 });
  const username = text('username', u?.username, { required: true, maxlength: 32, autocapitalize: 'none' });
  let typed = !!u;
  username.addEventListener('input', () => { typed = true; });
  name.addEventListener('input', () => {
    if (!typed) username.value = name.value.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().trim().replace(/[^a-z0-9]+/g, '.').replace(/^\.|\.$/g, '').slice(0, 32);
  });
  const self = u?.id === S.me.id;
  dialog({
    title: u ? `Edit ${u.name}` : 'Add person',
    body: [
      field('Name', name),
      h('div', { class: 'pair' }, field('Username', username, `Also the address: …@${S.settings.domain}`), field('Position', text('position', u?.position, { maxlength: 60, placeholder: 'Optional' }))),
      h('div', { class: 'pair' },
        field('Mail storage (GB)', h('input', { type: 'number', name: 'quota', min: 0, max: 100000, step: 'any', required: true, value: u ? String(Math.round(u.quota / GB * 1000) / 1000) : '5' }), u && `${bytes(u.used)} in use`),
        !u && field('Temporary password', text('password', newPassword(), { required: true, minlength: 8 }))),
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
        quota: Math.round(Number(f.get('quota')) * GB),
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

// ---- Settings ----

async function settingsPage() {
  const log = await api('GET', 'mail-log');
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
  const form = h('form', { class: 'card', onsubmit: e => {
    e.preventDefault();
    attempt(async () => {
      const templates = [...types.children].map(r => { const [name, start, end, color] = [...r.querySelectorAll('input, select')].map(i => i.value); return { name, start, end, color: Number(color) }; });
      await api('PUT', 'settings', { org: form.elements.org.value, domain: form.elements.domain.value, templates });
      await start();
      toast('Settings saved.');
    })();
  } },
  h('div', { class: 'pair' }, field('Company name', text('org', s.org, { required: true, maxlength: 60 })),
    field('Mail domain', text('domain', s.domain, { required: true }), 'After a change, addresses with the old domain keep working.')),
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

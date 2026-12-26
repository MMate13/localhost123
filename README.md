<img src="web/icon.svg" width="72" alt="">

# localhost123

Mail and shift scheduling for a team, hosted on your own machine and used through a web browser.

- **Mail** on your own local domain (`anna@company.lan`): inbox, sent, drafts, trash, attachments, search. Mail never leaves the server; outside addresses are refused.
- **Schedule**: a week at a glance, with shift types, night shifts, notes, hours per person and copying of the previous week. Overlapping shifts are refused.
- **Holidays**: workers send requests, administrators approve or decline them, and the answer arrives by mail. Approved days are blocked in the schedule. Colleagues see that someone is away, but not why.
- **People**: administrators create accounts, one at a time or as a list pasted from a spreadsheet, and set each person's mail storage (5 GB to start with), maximum weekly hours and hourly wage. Settings holds the defaults.
- **Groups**: put people in groups such as Kitchen or Night crew. Each group has its own address (`kitchen@company.lan`) that reaches everyone in it, and the schedule and the list of people can be shown group by group or for one group. A person can be in several.
- **Wages**: hours and pay per person for a month or any other period, worked out from the schedule. A shift counts as completed once it has ended, unless an administrator marks it as unfinished (only the hours worked are paid) or no attendance (not paid). A 30-minute unpaid break is taken off every shift worked. Only administrators see wages.
- **Dino break**: the game from LAN Scout, for everyone.

![A week in the schedule, group by group](docs/images/schedule.png)

**New here? The [tutorial](docs/tutorial.md) goes through it step by step.**

## Run it

Download the [latest release](https://github.com/MMate13/localhost123/releases/latest) for Windows or Linux (64-bit Intel or AMD), unpack it and run `localhost123`. The tutorial shows how to [start it with the computer](docs/tutorial.md#8-keep-it-running).

To build it yourself, you need [Rust](https://rustup.rs):

```
cargo run --release
```

Open <http://localhost:8080>. The first visit asks you to create the administrator account; do this right after starting, because whoever opens the page first gets to do it. Others on your network use `http://<this computer's address>:8080`. Windows may ask you to allow this through the firewall.

| Option | Default | |
|---|---|---|
| `--http ADDRESS` | `0.0.0.0:8080` | Web interface. Use `127.0.0.1:8080` to keep it on this computer. |
| `--smtp ADDRESS` | `0.0.0.0:2525` | Incoming SMTP, or `off` |
| `--data FOLDER` | `%LOCALAPPDATA%\localhost123` or `~/.local/share/localhost123` | Where everything is stored |

## Good to know

- **Use it on a network you trust.** Neither the website nor SMTP is encrypted. To use it beyond that, put a reverse proxy with HTTPS (such as Caddy) in front and set `--http 127.0.0.1:8080 --smtp off`.
- **Everything is in one file**, `localhost123.redb` in the data folder. To back it up, stop the program and copy the file.
- **Passwords** are stored only as Argon2id hashes, so nobody can look them up. An administrator can reset one. Mail is not encrypted in the file.
- **Raises** apply from a day you pick, so earlier shifts keep the wage they were worked for. Pay is paid hours times wage, without overtime supplements.
- **Bonuses** are automatic after every so many hours of work (Settings), or given to one person with a comment (Wages). An administrator can deny a person bonuses for a time, also with a comment. Ready-made comments are kept in Settings. Bonuses are part of the gross pay, and only administrators see them.
- **Take-home pay** can be estimated with Hungarian income tax and contributions (Settings, Take-home pay). It is worked out per calendar month, with the family credit and the exemptions for people under 25 and mothers. The rates are kept per year: 2026 and 2027 are built in, later ones are entered in Settings, and the Wages page says when a year has none yet. It is an estimate, not payroll.
- **The maximum weekly hours** (Monday to Sunday, without breaks) are a reminder: an administrator can confirm a shift that goes over them.
- **Shift times** are in the time zone of the computer localhost123 runs on.
- **The mail log** in Settings lists the sender, recipient, subject and size of all mail, and stays when messages are deleted. The website does not let administrators read other people's messages.
- **Printers, scripts and mail programs** can send to local addresses over SMTP. Sending *from* a local address needs that person's username and password. There is no IMAP or POP3: mail is read on the website.
- A message can carry 25 MB of attachments.

## Development

`cargo test` runs the tests. The website is plain HTML, CSS and JavaScript in `web/`, built into the program.

To publish a release, set the version in `Cargo.toml`, push the commit, and then push a tag such as `v0.2.1`. GitHub runs the tests, builds the program for Windows and Linux and publishes both (`.github/workflows/release.yml`).

| File | |
|---|---|
| `src/store.rs` | Database and record types |
| `src/auth.rs` | Accounts, passwords, sessions |
| `src/groups.rs` | Groups of people |
| `src/mail.rs` | Mailboxes and delivery |
| `src/smtp.rs` | SMTP listener |
| `src/schedule.rs` | Shifts and holidays |
| `src/wages.rs` | Attendance, wages and pay |
| `src/bonuses.rs` | Automatic bonuses, bonuses given by hand, and who gets none |
| `src/taxes.rs` | Take-home pay and the tax rates of each year |
| `src/web.rs` | Web server and API |

# Getting started with localhost123

This takes you from nothing to a planned week in about 15 minutes. You need one computer that stays on while people use it. Everyone else only needs a web browser.

1. [Start it](#1-start-it)
2. [Create the administrator](#2-create-the-administrator)
3. [Add your team](#3-add-your-team)
4. [Plan a week](#4-plan-a-week)
5. [Answer holiday requests](#5-answer-holiday-requests)
6. [Send mail](#6-send-mail)
7. [Check the wages](#7-check-the-wages)
8. [Keep it running on Linux](#8-keep-it-running-on-linux)

## 1. Start it

**Linux** (64-bit Intel or AMD, any distribution). Download, unpack and run it:

```
curl -LO https://github.com/MMate13/localhost123/releases/latest/download/localhost123-linux-x86_64.tar.gz
tar xzf localhost123-linux-x86_64.tar.gz
cd localhost123
./localhost123
```

**Windows, or building it yourself.** Install [Rust](https://rustup.rs) and [Git](https://git-scm.com), then:

```
git clone https://github.com/MMate13/localhost123.git
cd localhost123
cargo run --release
```

It prints its address and the folder it keeps its data in. Leave the window open, and press Ctrl+C when you want to stop it.

## 2. Create the administrator

Open <http://localhost:8080> on the same computer. Do this right away, because whoever opens the page first gets to create the administrator.

![The setup page, filled in for a bakery](images/setup.png)

The mail domain is only used inside localhost123, so you don't have to own it. Something ending in `.lan` works well.

## 3. Add your team

1. Open **Settings** and set the currency, the default hourly wage and the maximum weekly hours. You can also change the shift types here. Press **Save settings**.
2. Open **People** and press **Add several**. Write one person per line, or paste rows from a spreadsheet.
3. Copy the sign-in details or save them as a file, and pass them on. The temporary passwords are shown only once.
4. If you like, press **New group** to put people in groups such as Kitchen or Drivers. Each group gets its own mail address.

![Adding six people at once](images/add-several.png)

Your team opens `http://<address of your computer>:8080` and signs in. On Linux, `hostname -I` shows the address; on Windows, `ipconfig` does. Everyone chooses their own password the first time.

If the page doesn't open on other computers, the firewall is probably blocking it. On Ubuntu, run `sudo ufw allow 8080/tcp`. On Windows, allow localhost123 when Windows asks.

## 4. Plan a week

Open **Schedule** and press **Add shift**, or the **+** that appears in a day. Pick a shift type, tick all the days it applies to, and save.

![Adding a shift](images/add-shift.png)

- An end time earlier than the start means the shift ends the next day.
- Click a shift to change or delete it.
- **Copy last week** repeats the previous week.

![A planned week, group by group](images/schedule.png)

## 5. Answer holiday requests

Workers open **Holidays** and press **Request holiday**. You see the request on the same page and press **Approve** or **Decline**. They get the answer by mail, and approved days are blocked in the schedule.

![One request waiting and one approved](images/holidays.png)

## 6. Send mail

Open **Mail** and write a message. Start typing a name or a group to pick who gets it. Mail works only between people in localhost123: nothing is sent to or received from the internet.

## 7. Check the wages

**Wages** shows hours and pay for a month, worked out from the schedule. Only administrators see this page.

![Hours and pay for December](images/wages.png)

A shift counts as worked once it has ended. If someone left early or didn't come, press **More** next to their name, then **Attendance**. A 30-minute unpaid break is taken off every shift.

## 8. Keep it running on Linux

So far localhost123 stops when you close the window. To start it with the computer instead, press Ctrl+C and install it as a service. Run this in the unpacked `localhost123` folder:

```
sudo install -m 755 localhost123 /usr/local/bin/
sudo cp localhost123.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now localhost123
```

The service keeps its data in `/var/lib/localhost123` and starts empty. To bring along what you have set up so far, run this once:

```
sudo systemctl stop localhost123
sudo cp ~/.local/share/localhost123/localhost123.redb /var/lib/localhost123/
sudo systemctl start localhost123
```

**Check on it:** `systemctl status localhost123`

**Check the time zone:** shift times follow the clock of this computer. `timedatectl` shows its time zone, and `sudo timedatectl set-timezone Europe/Budapest` changes it.

**Back up:** everything is in one file. Keep the copy somewhere safe, because the mail in it can be read.

```
sudo systemctl stop localhost123
sudo cp /var/lib/localhost123/localhost123.redb ~/localhost123-backup.redb
sudo systemctl start localhost123
```

**Update:** make a backup, download and unpack the new version as in step 1, then run this in its folder:

```
sudo install -m 755 localhost123 /usr/local/bin/
sudo systemctl restart localhost123
```

Before you open it to anything beyond a network you trust, read [Good to know](../README.md#good-to-know): the connection is not encrypted.

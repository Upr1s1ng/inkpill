# Send to phone: threat model

"Send to phone" opens a network port, which nothing else in Inkpill does. This page was written
before the code. If you change `src/modules/phone.rs`, check it against this list.

## What it does

You press **To phone** on the shelf. Inkpill makes a small page with those files, shows its address
as a QR code, and takes the page down again after 10 minutes, or as soon as you press Stop.
It is **off by default** (Settings > General).

## What could go wrong, and what stops it

| Threat | What Inkpill does |
| --- | --- |
| Someone on the internet reaches the page | It listens on one private IPv4 address only, never on all of them. No router port is opened. Callers from outside that subnet are dropped. |
| You are in a café | It refuses to start unless Windows calls the network private (or a work domain). New Wi-Fi networks start out public: at home, change that in Windows' own network settings. |
| Someone on the same network looks for it | The port is random and the address holds 128 random bits, new each time. Any other address gets no answer at all, so a scan cannot tell what is listening. |
| Someone photographs the code after you used it | The first device that opens the page is the only one served. |
| A web page you visit talks to it | The `Host` header must be the exact address. No cookies, nothing to write to, no cross-origin access. |
| Asking for a file you did not pick | Files are asked for by their number in a list fixed at the start. Paths from the network are never used. Folders are left out. |
| A file name that is really code | Names are escaped on the page and encoded in headers. Files are always downloads, and the page allows no scripts. |
| Someone ties it up | At most 8 connections, 8 KB per request, short time limits, and everything ends with the 10 minutes. |
| You forget about it | The closed island says so while it is on. It ends with Inkpill, with Stop and with the switch in Settings. |
| It is used to put something on the PC | It only answers GET and HEAD. There is no upload. |

## What is left

- **The transfer is not encrypted.** Phones only trust certificates for real domain names, which a PC
  at home does not have. Someone already able to listen in on your own network (a hostile router, or
  a guest with the right tools) could read the files and the address. Don't use it for secrets.
- **Whoever scans first wins.** If someone else opens the page before you, your phone gets nothing.
  Press Stop and start again.
- **Windows Firewall asks once.** Allowing needs a click in Windows' own window, sometimes with an
  administrator's password. Inkpill never changes firewall rules itself. Allow private networks only.
- **Phones and browsers may warn** that the page is not secure. They are right, see the first point.

# Security

## Reporting a problem

Please do not open a public issue for a security problem. Report it privately through
[GitHub's private reporting form](https://github.com/pq5a/nebula/security/advisories/new).

Say which version you use, what an attacker could do, and how to make it happen. Leave out real
passwords, tokens and account files. I will try to reply within a week.

## Supported versions

Only the [latest release](https://github.com/pq5a/nebula/releases/latest) gets fixes.

## What to report

- Saved accounts or exported backups that others can read.
- Ways around the checks on Nebula's updates or the Vencord download.
- Web pages that can reach Nebula's settings, accounts or files, or run programs.

Problems in Discord, Vencord or Microsoft Edge WebView2 themselves belong with those projects. If
Nebula makes one of them worse, report it here too.

## Known limits

- Anyone who can use your Windows account can get at your Nebula data. Saved accounts are encrypted,
  but only against other Windows users.
- The app lock keeps out people at your keyboard. It does not encrypt Nebula's files.
- Dock notes, Nebula's copy of Vencord's data and the settings in an exported backup are not encrypted. Accounts
  in a backup are encrypted with the password you choose.

The [README](README.md#privacy) describes what Nebula stores and where.

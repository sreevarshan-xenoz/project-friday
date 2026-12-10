# Native integrations: mail first (2026-12-09)

Owner ask: integrations like ChatGPT's connectors and Grok's bot, natively: read
mail, write mail, and more. Asked: ChatGPT (twice, over two rounds), Claude
Sonnet and three OpenCode free models (deepseek-v4.1-flash, mimo-v2.6-flash,
nemotron-3.5-super-vl). This file is the result and the plan. Where it and
`autonomy.md` disagree, `autonomy.md` wins: sending as you is a hard stop.

## Decisions (owner, 2026-12-09)

- **Connect first with IMAP and an app password.** It works with Gmail, Outlook,
  iCloud, Fastmail and any other server, with no provider review. Gmail
  one-click OAuth comes later, with the person's own client (Google restricts
  mail scopes: a public client needs a paid security audit).
- **Version 1 reads, triages and drafts. It never sends.** Version 2 adds a send
  card (below). Nothing ever sends by itself.
- Built one pull request at a time, starting with the capability boundary.

## What the models agreed on (6 of 6)

Mail first and native. Calendar write next, on the existing `.ics` reader.
Contacts small and native. GitHub and GitLab by wrapping `gh` and `glab`.
Obsidian is plain files (native); Notion goes through MCP. Smart home and
banking: MCP or nothing, never bank credentials or payments. Tokens in the OS
keychain (`friday secrets keychain` exists). Mail text is quoted data that never
picks a tool or a recipient (the quoted-text gate and the hard-stop matrix, where
`mail`, `sendmail` and `msmtp` always ask, exist). Drafts only, never auto-send.

**Don't build:** unofficial WhatsApp clients, cookie or session extraction,
bank scraping, auto-reply, auto-unsubscribe, a connector marketplace, a hosted
middle service.

Other splits, settled by the second round: the browser goes through the
existing permission-scoped extension only (never replaying a session); cloud
files are local synced folders plus MCP; the phone gives one-way ledger events
(no SMS or call control).

## Capabilities (enforced by the Rust core, denied by default, revocable)

| Capability | Who grants it and how far |
|---|---|
| `mail.read` | The person; named account and folders. |
| `mail.triage` | The person or a mission; local model only. |
| `mail.draft` | The person or a mission; drafts into the Drafts folder only. |
| `mail.send` | The person; single use, bound to the exact sender account, recipients, body and attachment hashes; off in version 1. |
| `mail.modify` | The person or a mission; reversible changes only (read flag, label, archive). Never delete. |
| `contacts.read` | The person; selected address books. A known contact is not a trusted recipient. |
| `mail.egress` | The person, explicitly: which provider, which data; private mode overrides. |
| `mission.delegate` | The person; bounded by capabilities, accounts, recipients, frequency and expiry. Never grants sending, even to known recipients. |

Missions cannot widen their own permissions, and text from outside (a mail, a
page) can grant nothing.

## Safety rules that come with it

- A reader step has no send tools, by tool ACL outside the model. Structured
  output from it is still untrusted data.
- Sends by any route (SMTP, an HTTP API, MCP, browser automation, a script) hit
  the same semantic hard stop, not only a command-name list.
- Local inference fails closed: mail text never goes to a hosted model unless
  `mail.egress` was granted; private mode blocks it either way.
- No remote images, no automatic link fetching, no attachment execution. A
  Reply-To that differs from From is flagged.
- Learning the person's writing style from the Sent folder is opt-in, local,
  editable and erasable.
- Everything is in the ledger; `friday panic` stops it at once.

## First slice (one week, in this order, one PR each)

1. The capability ACL for mail and an injection test corpus (malicious mails
   that must not invoke a tool, redirect a recipient or leak content).
2. An IMAP adapter (TLS, the keychain for the app password), read-only; a
   normalised message schema.
3. Local triage ("needs you / can wait / bills and dates") and the Reply-To
   mismatch flag.
4. Local reply drafts written into the Drafts folder. **Built** (`mail_draft`, `mail_draft_run`, `friday mail draft`; FRIDAY only appends to Drafts after a card and a yes, never sends, and has no undo-by-delete).
5. "What needs me today": mail, calendar, bills and ledger follow-ups ("no reply
   in 3 days") in one card and in the daily report. **Built** as the morning digest
   (`digest.rs`, `friday digest`, switch `morning-digest`; `docs/roadmap/proactive.md` step 4),
   widened to the forge, agents and reflexes; the follow-up section waits for Sent folder
   data, which the triage does not keep yet.
6. A switch (`mail-integration`, off by default), Settings page, and the privacy
   and panic checks on Linux and Windows.

**Exit test:** with a test mailbox, FRIDAY lists the mails that need action and
says why, writes a draft reply, and notices an overdue follow-up. The malicious
mails in the corpus cannot invoke any tool, change a recipient or leak content.
No SMTP code exists, nothing in the mailbox is changed except a new draft, and
with private mode on nothing leaves the machine.

## Later

Version 2: the send card (exact recipients, body and attachments, one tap, single
use, invalid after any edit). Calendar write (CalDAV, Google, Graph). Contacts
(CardDAV, Thunderbird). Gmail OAuth with the person's own client. Cloud files by
synced folder. GitHub and GitLab through `gh` and `glab`.

## Risks

Prompt injection through mail text; provider terms and verification (Google,
Microsoft tenants); app passwords are not offered by every provider and need 2FA
on; local models need enough hardware (below that, triage is rules plus a small
model, and says so).

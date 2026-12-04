# Ideas taken from BetterWispr (2026-12-04)

BetterWispr (<https://betterwispr.com>, Apache-2.0, about 550 stars) is a
macOS-only dictation app written in Swift: hold a key, talk, and clean text
lands in the app you were in; speech models run on the Mac. It cannot run on
FRIDAY's Linux or Windows, so nothing is ported. FRIDAY already has the basics
(`listen.rs`: fillers dropped, a personal dictionary, `dictation-cleanup`
switch; VOI-8 double-tap latch and VOI-12 dictation history are queued in
`after-0.8.2.md`). These are the parts it does that FRIDAY does not yet.

| # | Idea | FRIDAY version | Size |
|---|---|---|---|
| 1 | **Voice commands while dictating**: say "comma", "question mark", "new paragraph", and "scratch that" to delete the last sentence. | A small table in `listen.rs`, English only, behind the existing `dictation-cleanup` switch; "scratch that" removes only what this dictation typed. | S |
| 2 | **Cleanup you choose**: none keeps every word, light drops fillers and false starts, medium edits for clarity with a model. | Today it is fillers plus the dictionary. Add the three levels in Settings; medium uses the person's own model, never a public free tier. | S |
| 3 | **A tone per app**: casual in a chat app, formal in mail. | Reuse FRIDAY's focused-window context to pick a tone; off by default, set per app in Settings. | M |
| 4 | **Learns from your fixes**: correct a word right after typing and it becomes a dictionary entry. | Offer "add this to your dictionary?" after a dictation edit; never learn silently. | S |
| 5 | **Raw and corrected text both kept, with "Use original"**. | Fold into VOI-12: history stores the raw and the tidied text and one action puts the raw back. | S |
| 6 | **If pasting is blocked, copy instead** so nothing is lost. | Already close to FRIDAY's "Type it" and "Copy" buttons; make a failed type fall back to the clipboard and say so. | S |
| 7 | **Dictation insights**: words spoken, pace, words cleanup saved. | Counts only, kept locally, shown on a Settings page; no audio or text stored for it. | S |

Not taken: the Mac-only pieces (menu bar app, Apple speech and Apple
Intelligence, Sparkle updates), meeting notes with Me/Them tracks (FRIDAY's
meeting card already covers meetings), the cloud speech options (FRIDAY keeps
speech local by default), and the streak counter.

Order if built: 6, 1, 5, 4, 2, then 3 and 7.

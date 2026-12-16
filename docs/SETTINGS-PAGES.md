# FRIDAY Settings: the pages

One list for both apps, so a person who never opens a terminal can do everything
the `friday` commands do. The Linux window lives in `packaging/linux/shell/settings/`
(`friday app`); the Windows window is `windows-tray/FridayTray/Fluent/SettingsWindow.xaml.cs`
(Start menu, or the tray menu's Settings). Labels are plain words; each setting
says what it does in a line underneath. On Linux everything also works from the
keyboard: Tab moves between controls (a ring shows where you are), Enter or
Space presses, and the arrow keys move a slider.

| Page | What it does | Linux (command underneath) | Windows |
|---|---|---|---|
| Home | status, ask, "how is my computer doing?", tour or welcome | `ask`, `tour` | Home |
| AI | choose the AI and key (adds to saved keys), free models only (asks first), connect an account, private mode | `setup-ai`, `connect`, `private` | AI |
| Voice | read answers aloud, download the voice, hear it, stop, pick a voice | `voice speak`, `say` | Voice |
| Permissions | how much FRIDAY may do on its own (ask before every action / only risky ones / act, then tell me), control windows and apps, run things on a schedule, pair a phone, see face unlock and the system helper | `autonomy`, `desktop`, `tasks`, `phone`, `face`, `helper` | Desktop control |
| Agents | agent control (off by default: FRIDAY in your own agent sessions, hooks written only when you turn it on), the agent firewall, strict mode, and the steps the firewall held, each with a way to allow it once or for good | `agents held`, `agents allow`, `agents hooks`, `feature agent-control`, `feature agent-firewall` | Agents |
| Reflexes | the reflexes and goals switches, the morning digest and its time, each rule with pause, turn off, why and shadow report, sources, pauses and recent events; turning something on, removing a rule and adding a source open a terminal | `reflex`, `digest` | Reflexes (rules and narrowing; sources and the digest not on Windows yet) |
| Privacy | name the app, read a window's text, what left this computer, forget my data | `app-context`, `screen-text`, `sent`, `forget` | Privacy |
| Features | a switch for each feature that can be turned off on its own (instant answers, @-mentions, "what changed", machine facts, typed yes, suggestions…) | `feature list`, `feature <name> on\|off` | (Linux only for now) |
| Appearance | text size (four steps) and high contrast | `shell text-size`, `shell high-contrast` | (Linux only) |
| Accessibility | text size, high contrast, reduce transparency, reduce motion and performance in one place (they are the same settings as the installer and `shell` use) | `shell text-size`, `shell high-contrast`, `feature motion` | (Linux only) |
| Memory | each fact FRIDAY remembers about you, with Forget | `memory` | Privacy (open what FRIDAY remembers, import, tidy) |
| Activity | what FRIDAY did on its own, what failed lately, research reports and what it could use; the lists only read | `self`, `ledger`, `trust`, `incidents`, `why`, `research inbox`, `wishes` | (Linux only) |
| Health | health look, check FRIDAY, restart, save a report | `ask`, `doctor`, `daemon restart`, `report` | Health & updates |
| Shortcuts | the keys and what they do | (shown on Home) | Shortcuts |

Shown but changed in a terminal (they need a password or the camera): face unlock
(`face setup`) and the system helper (`helper enable`). Not in an app yet: the
shell look (`shell style|palette`, in the control drawer), voice typing (`voice`). Add each to a page, then to the list in
`iso/friday/test/checks/static.sh` ("FRIDAY Settings covers the commands").

Rules for a page: a switch reads its state from the command's own `status` (never a
second copy); nothing that deletes runs without a confirm; a pasted key goes to the
command on stdin, never on a command line; saving a key keeps the others.

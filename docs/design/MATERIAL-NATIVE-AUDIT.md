# FRIDAY Material: native-fit audit against FRIDAY Shell

Read-only audit. Nothing was built or run (no quickshell, no Hyprland), so every "works" below is
read from code, not observed. Tree: worktree `/mnt/data/friday-wt/material`, branch
`feat/friday-material` at 5313c791.

Path shorthand used in every cell:

| Short | Means |
|---|---|
| `F/` | `packaging/linux/shell/` (FRIDAY Shell) |
| `M/` | `packaging/linux/material/quickshell/` (vendored ii-p3drovfx, 3cf4bfe) |
| `CLI:n` | `packaging/linux/friday` line n |
| `KB:n` | `iso/friday/airootfs/etc/skel/.config/hypr/bindings.lua` line n |
| `HK:n` | `packaging/linux/hyprland/friday.lua` line n |
| `RS:` | `services/mobile/src/` |
| `T:` | `iso/friday/test/checks/shell.sh` |

Sizes: S = under a day and under about 150 lines; M = 1 to 3 days or one new component; L = a week or several components.

---

## 0. Headline findings (read these first)

1. **Most of FRIDAY's contract with a shell is not IPC.** FRIDAY Shell reads about 20 files
   (`state.json`, `panic`, `quiet`, `agents-live.json`, `actions.jsonl`, `standing.json`, `answers.md`,
   `features-off`, `shell.json`, ...). Only 15 IPC targets exist and the CLI calls only 6 of them in
   production (`answer`, `tour`, `settings`, `shell`, `notifications`, `ring`) plus `captions` from the daemon
   (via the CLI). The rest (`history`, `tasks`, `actions`, `commands`, `media`, `blademove`) exist for `T:`.
2. **Approval, decision and earned-trust cards are plain `notify-send --wait --action ...`** (RS:agent_runs.rs:819-823,
   RS:decision_cards.rs:546-553, RS:earned_trust.rs:392-399). So any shell with a notification server that
   supports actions already carries them. Material's server does (`M/services/Notifications.qml:532`
   `actionsSupported: true`, invoke at `:842-849`). There is no separate "approval card" or "mail draft card" in
   FRIDAY Shell to port. The mail draft card is a terminal confirm (RS:mail_draft_run.rs:59 `needs_the_person` wants a tty) and
   the reflex suggestion card is not built (docs/roadmap/proactive*.md only).
3. **Under Material today, six IPC calls the CLI makes fail silently** because Material has no such target:
   `answer *`, `ring point`, `tour begin`, `notifications setDnd/isDnd/dismiss*`, `shell open|toggle <drawer>`,
   and `settings open <Page>` (Material has a `settings` target but its `open()` takes no argument,
   `M/GlobalStates.qml:2385-2395`, so a call with an argument errors). Effects: Super+Y answers fall back to
   a notification (CLI:10191-10215, works), `friday settings` prints "isn't running here" (CLI:10657-10664), the tour falls back to a
   notification after 60 s (CLI:5403-5412), `friday shell friday|control|launcher|calendar|session|overview|wallpaper` do nothing,
   and every ISO key bound to those (KB:20-31, 41, 142-143) is dead.
4. **Two lock screens would appear.** `Session.lock()` runs `loginctl lock-session` and then sets Material's own
   `GlobalStates.screenLocked = true` unless `lock.useHyprlock` (`M/modules/common/functions/Session.qml:19-25`,
   `M/modules/common/Config.qml:7056`, default false). FRIDAY's hypridle answers `loginctl lock-session` with
   `friday lock` (`packaging/linux/hypr/hypridle.conf:5`), so hyprlock and Material's lock surface both come up. Face unlock
   (`pam_gaze`, CLI:3267-3307) exists only in `friday lock`.
5. **Two wallpaper layers.** The ISO autostart runs `friday wallpaper show` (swaybg) in every look
   (`iso/friday/airootfs/etc/skel/.config/hypr/autostart.lua:9`, CLI:538-556, which does not check the look), and Material draws its own
   (`M/modules/ii/background/DesktopWallpaper.qml`, `M/services/Wallpapers.qml`).
6. **Do-not-disturb and fullscreen hide approval cards in Material.** `popupInhibited = sidebarRightOpen || effectiveSilent`
   (`M/services/Notifications.qml:129`), `autoDndFullscreen` defaults true (`:122`), and there is no critical-urgency bypass
   (the only `Critical` use is a sound, `:419`). FRIDAY Shell lets critical through (`F/services/Notifs.qml:72` area). Agent approval cards are
   `normal` urgency today, so they would also be held by FRIDAY's DND; but a hard stop that can sit unseen behind a fullscreen
   window is worse in Material, because the fullscreen auto-DND is on by default.
7. **Hooks into Material are small and data-driven**, which makes a native fit cheap: panel list
   (`M/panelFamilies/IllogicalImpulseFamily.qml:256-259`), left sidebar tab list (`M/modules/ii/sidebarPolicies/SidebarPoliciesContent.qml:137-176`),
   settings page registry (`M/modules/common/SettingsPageRegistry.qml`, `pages` array), island activity registry + sources
   (`M/modules/ii/dynamicIsland/core/IslandRegistry.qml:31`, `.../sources/IslandSources.qml:31-35`, a source is 14 lines, e.g. `DictationSource.qml`),
   search panel registry (`M/modules/common/SearchPanelRegistry.qml:29`).
8. **FRIDAY's QML can move nearly verbatim if a theme shim exists.** FRIDAY Shell files import only `qs.common` (80 uses),
   `qs.components` (52) and `qs.services` (36). Its `Theme` has about 45 properties (`F/common/Theme.qml:273-404`: bg, surface, raised, overlay, outline, text,
   subtext, accent, error, radius*, font*, motion). A `FridayTheme` singleton that binds those names to Material's
   `Appearance.m3colors.*` (`M/modules/common/Appearance.qml:58-89`) lets ported surfaces take Material's wallpaper-derived colours.

---

## 1. How FRIDAY reaches a shell today

| Channel | Mechanism | Evidence |
|---|---|---|
| Shell choice | `friday look desktop [friday\|material]` writes one word to `~/.config/friday/look-desktop`; every `friday shell ...` then uses Material's dir | CLI:411-413, 435-489, 11266-11277 |
| IPC to the running shell | `quickshell -p "$dir" ipc call -- <target> <fn> args` | CLI:11515 (`friday shell ipc ...`), drawers CLI:11516-11519 |
| Files the shell watches | FileView on `~/.local/state/friday/*`, `~/.config/friday/*`, `$XDG_RUNTIME_DIR/friday-say.pid` | table 2.6 |
| Notifications | the shell is the `org.freedesktop.Notifications` server; FRIDAY sends with `notify-send -a FRIDAY` | CLI:9352, RS:notify.rs:18-20 |
| Shell runs FRIDAY | `Quickshell.execDetached(["friday", ...])`, `["friday-ctl", ...]` | F/services/Friday.qml:111-118, F/desktop/Pet.qml:139 |
| Keys (Hyprland) | `friday hold start/end`, `friday ask --selection/--screen`, `friday shell <drawer>`, `friday settings` | HK:5-14, KB:7-31 |
| Ask box | fuzzel dmenu, independent of any shell | CLI:9440-9475 |

The CLI detects the pill by calling `answer state` with an 8 s wait (CLI:9364-9387, `use_pill` set only on success).
So with no `answer` target the whole ask path is already safe: it falls back to a notification with actions
(Copy, Ask again, Open full answer, That was wrong; CLI:10194-10215). That is the zero-work baseline for Material.

---

## 2. Audit table

### 2.1 IPC targets (what the CLI and daemon call)

`Called by` lists the real callers; `T:` means only the shell check script calls it.

| # | Target.fn (file:line) | (b) Called by | (c) Closest in Material | (d) Gap and smallest native close | (e) |
|---|---|---|---|---|---|
| I1 | `answer present/dismiss/receipt/listening/dictating/dictatingLatched/state/body/...` (F/services/Answer.qml:399-415) | CLI:10191 present, CLI:9865 and 10361 receipt, CLI:4988-5042 listening/dictating/dismiss (hotkey Super+Y / Super+Shift+Y), CLI:9364 state; T:121-214 | None. Nearest: island notification activity (`M/modules/ii/dynamicIsland/widgets/FloatingNotchNotification.qml`), `ai` target `ask/lastAnswer` (`M/services/Ai.qml:2920`) which is Material's own chat, not FRIDAY's | Add the shared `answer` handler (section 4) and a Material renderer: pill window (port of AnswerPill with `FridayTheme`) plus an island activity for listening/working | M |
| I2 | `ring point/hide/visible` (F/services/Ring.qml:34-39) | CLI:3557 (`friday show`) | None | Port RingOverlay (72 lines) as one more `PanelUrlLoader` panel; pure Canvas/Rectangle | S |
| I3 | `captions put/clear` (F/services/Captions.qml:25-29) | daemon via CLI: RS:listen.rs:1262; CLI "Live captions" command (F/services/Commands.qml) | None (Material has `dictation` island but not captions) | Port CaptionOverlay (50 lines) as a panel | S |
| I4 | `tour begin/step/next/back/finish/count` (F/services/Tour.qml:122-130) | CLI:5403 (`friday welcome`, `friday tour`); T:257-300 | `modules/welcome/*` (a settings wizard, not key-press driven) | Port TourCard (160 lines) + Tour.qml steps; fallback notification already exists (CLI:5412+) | M |
| I5 | `settings open/close/page` (F/services/Settings.qml:20-25) | CLI:10657-10664 (`friday app`, `friday settings [Page]`, Super+I, Super+K via KB:19,33 / HK:19), launcher "FRIDAY Settings"; T:225-255 | **Name collision**: Material `settings` has `toggle/open/openPage(id)/openSection/openSubPage` (`M/GlobalStates.qml:2385-2420`) and no arg-taking `open` | Do not register a second `settings` target in Material. CLI maps `settings open <Page>` to `settings openPage <id>` when the look is Material (about 15 lines in the `shell ipc` case, CLI:11515). Pages added to the registry (2.4) | S |
| I6 | `shell toggle/open/close <drawer>` (F/services/Shell.qml:47-52): friday, control, calendar, launcher, session | CLI:11516-11517 (`friday shell friday|control|...`), CLI:4648 (`ask "wifi settings"` opens control), KB:20-31 (Super+A/B/O, Super+Super, Super+N/M, Ctrl+Alt+D, Ctrl+Alt+Del, XF86PowerOff; drawers use `friday shell <name>`) | Per drawer: friday: none; control: `sidebarRight` (`M/GlobalStates.qml:4024`); calendar: `calendar` (`M/services/CalendarService.qml:609`) or sidebarRight; launcher: `search toggle` (`M/modules/ii/overview/Overview.qml:878`); session: `session toggle` (`M/modules/ii/sessionScreen/SessionScreen.qml:404`) | Shared `shell` target that maps drawer name to Material's own IPC (call `GlobalStates` methods directly, no process hop): control -> `toggleRightSidebar`, launcher -> search open, session -> `GlobalStates.sessionOpen`, friday -> left sidebar on the FRIDAY tab | S (map) + M (FRIDAY tab, see 2.2 S3) |
| I7 | `overview toggle/close/isOpen` (F/overview/Overview.qml:77-83) | CLI:11518 (`friday shell overview`), KB:29 Super+Tab, gesture KB:142-143 and `ipc overview close` KB:143 | `search workspacesToggle` (`M/modules/ii/overview/Overview.qml:878-885`) | Map `overview toggle` to it; `overview close` to `search close` | S |
| I8 | `wallpaper toggle/close` (F/wallpaper/WallpaperPicker.qml:73-77) | CLI:11519, KB:41 Super+Ctrl+T | `wallpaperSelector toggle` (`M/modules/ii/wallpaperSelector/WallpaperSelector.qml:36-39`) | Map name; no UI work | S |
| I9 | `notifications dismissOne/dismissAll/invokeLast/toggleDnd/setDnd/isDnd` (F/services/Notifs.qml:42-57) | KB:34-37 (Super+, family), CLI:3490, 4603-4604 (`ask "dnd on"` and its undo) | Notifications singleton has `silent` (`M/services/Notifications.qml:112`), `discard*`, `attemptInvokeAction` (`:842`) but **no IpcHandler for DND or dismiss** | Shared `notifications` handler writing `Notifications.silent` and calling its dismiss/invoke functions. `isDnd` must return the string `"true"/"false"` (undo depends on it, CLI:4605) | S |
| I10 | `history count/find`, `tasks count/first`, `actions count/first`, `commands match`, `media state`, `blademove *` | `T:` only (T:306-362) | n/a | Not part of the production contract; keep in FRIDAY Shell, not in the shared module. Material check script (plan PR 8) tests the contract list only | none |

### 2.2 Surfaces and behaviours

| # | (a) What and where | (b) Who calls / feeds it | (c) Material equivalent | (d) Gap and smallest native close | (e) |
|---|---|---|---|---|---|
| S1 | **Answer pill**: streaming answer, goal, receipt line, meta, Copy / code-block Copy / Type it / Ask again / Try another / Earlier answer / Wrong / Memories used / follow-up box (F/answer/AnswerPill.qml:22-405, F/services/Answer.qml) | Daemon `state.json current.partial` for streaming (Answer.qml:119-133); `friday ask` IPC for the final card (I1); hotkeys Super+Y/Alt/Ctrl | none; closest the island notification activity and the AI chat bubble (`M/modules/ii/overview/AiChatPanel.qml`, `M/modules/ii/sidebarPolicies/AiChat.qml`) | Port Answer.qml unchanged (state machine) and AnswerPill with Material widgets: `RippleButton` for Chip, `StyledText` for Label, Material card colours via `FridayTheme`. Keep it a centred overlay panel (like `M/modules/ii/overview/Overview.qml` layer) rather than the sidebar: the pill must appear without taking the keyboard | M |
| S2 | **Answer in the bar island** (listening / working / done check / reply line) (F/bar/Island.qml, F/bar/Island.qml:81 reply-line) | `Answer.state`, `Friday.mode` | `M/modules/ii/dynamicIsland` with `IslandRegistry` descriptors and 14-line sources; `FloatingNotchDictation.qml` is the model for "listening" | New `FridaySource.qml` + descriptor + `FloatingNotchFriday.qml` (listening wave, working phase text, answer check). Optional; the pill alone already works | M |
| S3 | **FRIDAY drawer**: orb + status, ask box with history matches, jobs/approval card, first-hour card, earlier answers, standing tasks, actions log, Selection/Screen chips (F/drawers/FridayDrawer.qml:34-555) | I6; `Friday.ask*` runs `friday ask`; Jobs.answer runs `friday agents allow|deny <id>` (F/services/Jobs.qml:21-23) | Left sidebar "Policies": a plain `tabs` array (`M/modules/ii/sidebarPolicies/SidebarPoliciesContent.qml:137-176`) with "Intelligence" (AI chat) as tab 1 | Add a `FRIDAY` tab (about 8 lines) whose component is the ported drawer content (it is a FocusScope of ColumnLayout, 644 lines, with 6 independent cards). Open it from `shell friday` | L |
| S4 | **Control drawer**: tiles (Wi-Fi, Bluetooth, sound, brightness, DND), notification history, Look pickers (style/palette/presets) (F/drawers/ControlDrawer.qml:53-264) | I6 control | `M/modules/ii/sidebarDashboard/ControlCenter.qml` + `SidebarDashboard.qml` (quick toggles, sliders, notification list, `M/modules/common/quickToggles`) | Use Material's own. Drop the Look pickers (they write shell.json, which Material ignores). Nothing to port | none |
| S5 | **Calendar drawer** (month view) | I6 | `M/apps/calendar.qml`, `M/modules/ii/overview/CalendarPanel.qml`, sidebar calendar (`CalendarService`) | Use Material's | none |
| S6 | **Launcher drawer**: apps, FRIDAY quick commands, files, last row "Ask FRIDAY" (F/drawers/LauncherDrawer.qml, F/services/Commands.qml:15-30) | I6 launcher / Super tap (KB:25) | `M/modules/ii/overview/SearchWidget.qml` + `M/services/LauncherSearch.qml`, `SearchResultSectionRegistry.qml`, `SearchResultActions.qml` | Register one section/row "Ask FRIDAY: <query>" (runs `friday ask <query>`) and the 12 quick commands (Mute, DND, Battery, Timer, Captions, Watch an area, Settings, Take the tour...) as results. Typing must send nothing (rule in LauncherDrawer header); the row sends only on Enter | M |
| S7 | **Session drawer** (lock, sleep, logout, restart, power off) (F/drawers/SessionDrawer.qml:107 lines) | I6 session, KB:30-31 | `M/modules/ii/sessionScreen/SessionScreen.qml:404` (`session toggle`), `M/modules/common/functions/Session.qml` | Use Material's; change its lock action to `friday lock` (see O-lock) | S |
| S8 | **Notification popups**: FRIDAY gets orb strip, Copy button, 3x stay; critical stays; DND holds non-critical (F/notifications/Popups.qml:70-82, F/components/NotificationCard.qml:21,89, F/services/Notifs.qml:62-72) | every `notify-send -a FRIDAY` (CLI:60 sites, RS:notify.rs, decision/trust/agent cards) | `M/modules/ii/notificationPopup/NotificationPopup.qml`, `M/modules/common/widgets/NotificationItem.qml`, `NotificationActionButton.qml`, server `M/services/Notifications.qml:530-` | Works as is for text and actions. Gaps: (1) no critical bypass of DND/fullscreen (`:129`, `:485`); (2) FRIDAY gets no longer stay (`:449-455` uses 7 s unless the sender set `--expire-time`); (3) no Copy button for FRIDAY answers. Smallest: in `Notifications.qml` treat `appName === "FRIDAY"` with `urgency critical` as not inhibited, give `appName === "FRIDAY"` a 3x timeout, and make the three FRIDAY cards send `-u critical` for hard stops (agent approval) only. Edits tagged `FRIDAY` like the existing ones | M |
| S9 | **Decision card** ("Remember decision for X?") | RS:decision_cards.rs:546-553 (`--wait`, `--action accept/dismiss`, 20 s) | server above | Works as is; covered by S8 changes | none |
| S10 | **Earned-trust card** (Yes / Not now / Never for this) | RS:earned_trust.rs:392-399 | server above | Works as is | none |
| S11 | **Agent approval card** (Deny / Allow, hard stops) | RS:agent_runs.rs:819-823 (Deny first so a key never approves) | server above | Works; must be visible in DND/fullscreen (S8 point 1). Material also shows actions in `FloatingNotchNotification.qml` (island) which uses the same `attemptInvokeAction` | S (inside S8) |
| S12 | **Reflex suggestion card** | not built (docs/roadmap/proactive.md, proactive-ideas.md) | n/a | When built it should be `notify-send --action` like S9/S10, so it needs no shell work | none |
| S13 | **Mail draft card** | terminal confirm, RS:mail_draft_run.rs:50-59 | n/a | Nothing to do in a shell (needs a tty). If it moves to a card later, same `notify-send` route | none |
| S14 | **Polkit card** (password prompt), gated by `shell.json polkit` (F/desktop/PolkitDialog.qml:185, F/shell.qml:67-71) | polkit | `M/services/PolkitService.qml` + `M/modules/ii/polkit/PolkitContent.qml` (394 lines), loaded `startupEssential` (`IllogicalImpulseFamily.qml:256-259`); also `IslandAskpassCard.qml` | Material's is a real agent already (`Quickshell.Services.Polkit`). Use it. Check FRIDAY OS does not start a second agent when look = material (CLI only registers one: FRIDAY Shell's, only when `polkit: true`; the vendored one has no switch). Restyle? no | S (verify) |
| S15 | **OSD** (volume/brightness pill) (F/osd/Osd.qml:56) | property-driven from Pipewire/brightness, not IPC; keys call `wpctl`/`brightnessctl` directly (`packaging/linux/hyprland/media.lua:6-13`) | `M/modules/ii/onScreenDisplay/*`, `M/services/Audio.qml`, `Brightness.qml` | Use Material's. Zero work, but check only one OSD is loaded | none |
| S16 | **Workspace overview** (F/overview/Overview.qml) | I7 | `M/modules/ii/overview/Overview.qml` + `OverviewWidget.qml` | Use Material's | none |
| S17 | **Wallpaper picker + fade + swaybg** (F/wallpaper/WallpaperPicker.qml, F/desktop/WallpaperFade.qml, CLI:538-556) | I8; `friday wallpaper ...` | `M/modules/ii/wallpaperSelector`, `M/services/Wallpapers.qml:764-771` (`wallpapers apply <path>`), `M/modules/ii/background/DesktopWallpaper.qml`, matugen (`M/scripts/colors/switchwall.sh`) | Material look owns the wallpaper. In `friday_wallpaper_show` (CLI:538) return early when look = material; `friday wallpaper <img>` in Material calls `wallpapers apply`. Lock screen keeps FRIDAY's static wallpaper (CLI:536) | M |
| S17b | Accent follows wallpaper (`wallpaperAccent` in shell.json) | `friday wallpaper` | matugen -> `M/services/MaterialThemeLoader.qml:247` (`theme reapplyTheme`) | Material does this natively; nothing to port | none |
| S18 | **Bar** (aperture / ember / lean / island / dock / rail / keystone / orbit / statusline / glaze / blade / taskbar / neon / monolith; 14 styles) (F/bar/*, F/common/Config.qml:49-58) | `friday shell style|palette|preset` (CLI:11463-11510) | `M/modules/ii/bar/Bar.qml`, `verticalBar`, `dynamicIsland`, `waffle` family (`M/panelFamilies/*`) | Not ported. Material has its own bar families; in Material the `friday shell style|palette|preset|dock|shelf|system-widget|autohide|corners|background|text-size|high-contrast|performance|reduce-transparency` commands (CLI:11299-11510) only write shell.json and change nothing. Make them print "FRIDAY Material: use FRIDAY Settings > Appearance" and exit 2 | S |
| S19 | **FRIDAY mark in the bar** (orb, click opens FRIDAY) (F/components/Orb.qml, F/bar/Bar.qml) | `Friday.mode` | `bar.topLeftIcon = "friday.svg"` (FRIDAY-CHANGES.txt, `M/modules/common/Config.qml:6000`) opens the dashboard | Make its click run `shell friday`; later swap the static logo for the 6-state orb (`Orb.qml`, 196 lines, no `qs.` dependencies beyond Theme) | S then M |
| S20 | **Private mode and panic indicators** (F/bar/StatusCluster.qml:71,77; F/bar/ApertureRing.qml:167; Living.qml:50) | `state.json private`, file `panic` | `M/modules/ii/bar/widgets/*` privacy pill (`PrivacyConfig.qml`, `FloatingNotchPrivacy.qml`) is for camera/mic, not FRIDAY private mode | Add two small indicators (a lock-glyph chip for private, a red stop chip for panic) as a bar widget through `BarComponentRegistry.qml`, reading shared `FridayState`. Required: private/panic must be visible in the default desktop | M |
| S21 | **Voice / listening state**: pill "Listening... let go of Super+Y to ask", mic level bar (F/answer/AnswerPill.qml:140-210), orb listening, ring edge | `friday hold start/end` -> `answer listening/dictating/dictatingLatched/dismiss` (CLI:4988-5042) | island dictation activity (`DictationSource.qml`, `FloatingNotchDictation.qml`) bound to voxtype state (`M/services/DictationService.qml:29-44`) | Covered by S1/S2. Do not reuse voxtype; FRIDAY uses whisper (`CLI:5050-5060`) | in S1 |
| S22 | **Speaking state** (orb speaking while `friday say` runs) | `$XDG_RUNTIME_DIR/friday-say.pid` (F/services/Friday.qml:54-60) | none | Shared `FridayState.speaking` (a 6-line FileView); S2 and the orb read it | S |
| S23 | **Agents and missions status**: jobs card with Allow/Deny, files changed, last output (F/services/Jobs.qml, drawer F/drawers/FridayDrawer.qml:136-214); pet bubbles on `agents-waiting`/`agents-done` (F/desktop/Pet.qml:112-120) | daemon writes `agents-live.json` etc. | `M/services/AiStatusService.qml`, `AiAttentionService.qml`, `ai_status_monitor.py` (reads the process list), island `FloatingNotchAiStatus.qml` | Keep FRIDAY's source of truth. Show it in the FRIDAY sidebar tab (S3). Do not use Material's process-list monitor (see section 6) | in S3 |
| S24 | **Quick actions** on the answer (Copy, Copy code, Type it via wtype, Ask again, Look again, Try another, Wrong) (F/services/Answer.qml:300-416) | pill buttons run `friday ask ...`, `wl-copy`, `wtype` | none | Moves with S1 (logic lives in Answer.qml, no styling) | in S1 |
| S25 | **Desktop pets** (6 characters, life, den, eggs, drop-a-file-to-ask) (F/desktop/Pet.qml:563 lines, F/pets/*) | `friday-ctl pet ...`, `friday shell pet` (CLI:11338), `Etiquette.hidden` | none | Port Pet.qml as a `PanelUrlLoader` overlay (one window, bottom-right). It only needs `FridayState`, `Etiquette`, a `featureOn` helper and the PNG sheets (15 files). Keep the `desktop-pet` switch | M |
| S26 | **Desktop widgets** (time, FRIDAY ask/last answer/tasks, system, media, timers) (F/desktop/DesktopWidgets.qml:404, DeskCard.qml) | files `timers`, `standing.json` | `M/modules/ii/background/widgets/*` with `AbstractBackgroundWidget.qml`, `ExpressiveCardWidget.qml`, `WidgetDelegate.qml` (draggable, per-monitor placement, `Config.qml:1121`) | One "FRIDAY" background widget (ask field + last answer + standing tasks) as an `ExpressiveCardWidget`. Time/system/media already exist natively | M |
| S27 | **Dock and shelf** (F/desktop/Dock.qml, Shelf.qml: drop files, clips) | `shell.json dock/shelf`; `clips.jsonl` | `M/modules/ii/dock/Dock.qml`, island shelf `activities/shelf`, `M/services/FileShelf.qml` | Use Material's | none |
| S28 | **Screen corners, wallpaper fade** | switches | `M/modules/ii/screenCorners/ScreenCorners.qml` | Use Material's | none |
| S29 | **Etiquette** (hide extras during screen share, DND, `quiet` file) (F/services/Etiquette.qml:32-47) | `friday quiet` / Super+Alt+Z (KB:14) | `M/services/Privacy.qml`, `Notifications.autoSilent` | Port Etiquette (46 lines, Pipewire + one FileView) so Pet and the pill respect `quiet` | S |
| S30 | **Presence** (focused app class, 5 min idle, mic open -> `friday-ctl presence set`) (F/services/Presence.qml:46-52) | feeds the daemon | none (`M/services/Idle.qml` is inhibit logic) | Port Presence.qml as is: it needs only `Quickshell.Wayland` and Pipewire and the `presence` switch. **Without it the daemon loses presence data in Material** (a regression) | S |
| S31 | **Sounds** (Neon set for open/close/notify) (F/services/Sounds.qml) | `friday sounds` flag file | `M/services/SoundService.qml`, `SoundsConfig.qml` | Use Material's sound system; keep FRIDAY's answer cue (`friday_cue`, CLI) | none |
| S32 | **Text size and high contrast** (F/common/Theme.qml:273-341, F/settings/AccessibilityPage.qml) | `friday shell text-size|high-contrast|performance|reduce-transparency`, ISO installer | None found: no font-scale or contrast option (`grep` of `M/modules/common/Config.qml`); only `ai.reducedMotion` (`:8666`) and `Appearance.reducedMotion` (`Appearance.qml:804`) | A real gap for an accessibility promise made in the ISO installer. Smallest: Qt-level `QT_SCALE_FACTOR`/font env set by the CLI (the shell.qml header already has the pragma at `M/shell.qml:25`), plus a high-contrast matugen scheme. Needs a design call; mark as owed | M-L |
| S33 | **Panic / quiet / Super+Ctrl+Esc** keys | HK:16-18, KB:15-16 | none needed | They run `friday panic toggle` and `friday cancel` with no shell dependency. Indicator only (S20) | none |

### 2.3 Hotkey paths (traced end to end)

| Key | Path | Shell dependency | Works under Material today |
|---|---|---|---|
| Super+Y tap | HK:5 `friday hold start` -> (tap) `friday ask` -> fuzzel box (CLI:9440-9475) -> answer: `answer present` else notification (CLI:10191-10215) | pill only | Yes, with notification fallback; pill after I1 |
| Super+Y hold | `friday hold start` records, calls `answer listening` (CLI:4988-4989), on release whisper then `friday ask` | pill listening only | Yes without the "Listening" card; visual cue is `friday_cue listening` sound |
| Super+Shift+Y | same with `--type`, `answer dictating/dictatingLatched` (CLI:4988) | pill only | Typing works, no card |
| Super+Alt+Y | `friday ask --selection` (HK:10), menu in fuzzel (CLI:9470-) | pill only | Yes |
| Super+Ctrl+Y | `friday ask --screen` (HK:14) | pill only | Yes |
| Super+Ctrl+Esc / +Shift | `friday cancel`, `friday panic toggle` | none | Yes |
| Super+I, Super+K | `friday settings [Keys]` -> `settings open` | I5 | **No** (error) |
| Super tap, N, M, A, B, O, Tab, Ctrl+Alt+Del, Power, Super+Ctrl+T | `friday shell <drawer>` | I6-I8 | **No** (silent no-op) |
| Super+, family | `friday shell ipc notifications ...` | I9 | **No** |
| Super+V / Super+Ctrl+V / Super+Alt+V | `friday clips pick`, `friday paste-as` | none (fuzzel) | Yes |
| Super+Alt+Z | `friday quiet toggle` | indicator only | Yes (Pet is not there anyway) |

### 2.4 Settings pages (FRIDAY Settings window, F/settings/SettingsWindow.qml:20)

All 14 pages are thin front-ends that run `friday <args>` through `F/settings/Cmd.qml` (a Process wrapper) and show output; none needs IPC.
Material's registry takes a page as `{id, name, icon, component, families, hidden, aliases}` (`M/modules/common/SettingsPageRegistry.qml`), and its page widgets exist (`ContentPage`, `ContentSection`,
`ConfigSwitch`, `ConfigRow`, `ConfigSelectionArray`, `RippleButton`, `NoticeBox` in `M/modules/common/widgets/`).
The window title is already "FRIDAY Settings" (FRIDAY-CHANGES.txt), so FRIDAY's pages go in a new group at the top of that window.

| Page (lines) | What it drives | Material equivalent | Close | (e) |
|---|---|---|---|---|
| Home (41) | ask, tour, health ask | `AboutConfig.qml` | New FRIDAY Home page (status, Ask, tour) | S |
| AI (257) | `local-ai status/engines/use`, `providers` | `AiAssistantConfig.qml`, `ApisConfig.qml` (Material's own provider keys) | New page; **do not merge** with Material's AI config (see section 6) | M |
| Voice (82) | `voice speak setup/voices/voice N`, `say` | `DictationConfig.qml` (voxtype) | New page | S |
| Permissions (176) | `autonomy classes/status`, `face status`, `helper status`, `phone on/off` | none | New page (autonomy is FRIDAY-only) | M |
| Privacy (100) | `sent 20` (egress log) | `PrivacyConfig.qml` (camera/mic pill) | New page | S |
| Agents (167) | `agents allow --list`, `held --json` | none | New page | M |
| Appearance (104) | wallpaper pick, bar style, dock, shelf, pet (shell.json) | `ColorsThemesConfig.qml`, `BackgroundConfig.qml`, `BarConfig.qml` | Do not port; only keep "Desktop pet" and `friday look desktop` toggle (two switches) | S |
| Accessibility (119) | text size, contrast, transparency, motion, performance | none (S32) | After S32 decision | M |
| Memory (74) | `memory list/forget` | none | New page | S |
| Activity (94) | `ledger`, `trust`, `why`, `look-into`, `incidents`, `research inbox`, `self`, `wishes` | none | New page (one generic "run and show" component) | M |
| Features (78) | `feature list/on/off` | none (Material has its own switches in Config) | New page; this is the owner's "every feature has a switch" rule | S |
| Keys (23) | `keys list` | `CheatSheetConfig.qml` | New page; Super+K already routes here | S |
| Commands (22) | `help` | none | New page | S |
| Health (40) | `doctor`, `net`, `slow`, `report`, `panic drill`, daemon restart | `HealthApp.qml`/`HealthConfig` (Material's wellbeing, different) | New page | S |

Smallest native way: one `FridayCmd.qml` (copy of `F/settings/Cmd.qml`, 40 lines, no theme use), one `FridayOutput.qml`, and 14 page files built from `ContentPage`+`ConfigSwitch`+`RippleButton`. Add 14 registry entries in a block tagged FRIDAY. The page ids should be `friday-home`, `friday-ai`, ...; `friday settings AI` maps to `settings openPage friday-ai`.

### 2.5 CLI `friday shell` subcommands (CLI:11258-11522)

| Subcommand | Look = friday | Look = material | Needed change |
|---|---|---|---|
| start / restart / stop / close | supervise `quickshell -p $dir` | same, `$dir` = Material (CLI:11266-11277), env via `friday_material_env` (CLI:424-434) | none |
| friday, control, calendar, launcher, session, overview, wallpaper | IPC (I6-I8) | calls missing targets | shared `shell`/`overview`/`wallpaper` handlers (I6-I8) |
| ipc <target> <fn> | passthrough | passthrough | per-look target map for `settings` only |
| dock, shelf, system-widget, pet, autohide, corners, background | write shell.json | no effect | print a hint and exit 2 (S18); `pet` stays (S25) |
| text-size, high-contrast, performance, reduce-transparency | shell.json | no effect | after S32 |
| preset, style, palette | shell.json + `shell_window_look` | no effect (`hypr-look.lua` is the Material window look) | print a hint |
| `friday look desktop material` | n/a | writes `look-desktop`, restarts the shell (CLI:435-489) | flip default later (plan PR 8) |

### 2.6 Files FRIDAY Shell reads (the non-IPC contract)

Any look that wants the same presence must watch these. All paths under `${XDG_STATE_HOME:-~/.local/state}/friday/` unless noted.

| File | Reader (F/) | Meaning |
|---|---|---|
| `state.json` | services/Friday.qml:15 | daemon status, current goal and partial answer, `last_goal`, `private`, `needs_confirmation` |
| `panic` | Friday.qml:64-71 | panic switch on |
| `quiet` | Etiquette.qml:32 | quiet contract on |
| `$XDG_RUNTIME_DIR/friday-say.pid` | Friday.qml:54 | FRIDAY is speaking |
| `agents-live.json` | Jobs.qml:35 | running coding-agent jobs, waiting steps |
| `agents-waiting`, `agents-done` | Pet.qml:112,120 | pet bubbles |
| `actions.jsonl` | Actions.qml:14 | what FRIDAY did on the desktop |
| `standing.json` | Tasks.qml:14 | standing tasks |
| `answers.md` | History.qml:14 | answer history |
| `last-memories` | Answer.qml:52 | memories used by the last answer |
| `timers` | DesktopWidgets.qml:345 | running timers |
| `clips.jsonl`, `shelf.json` | Shelf.qml:85,93 | clips and kept files |
| `first-hour-done`, `command-use.log` | FridayDrawer.qml:28,37 | first-hour card |
| `~/.config/friday/features-off` | Config.qml:141 | every `friday feature ... off` switch |
| `~/.config/friday/shell.json` | Config.qml:46 | FRIDAY Shell's own settings |
| `~/.config/friday/sounds` | Sounds.qml:27 | sound set |
| `~/.local/share/friday/pets/` | Pet.qml:67 | custom pets |

Executed by the shell: `friday ask|cancel|agents|memory|tasks|timers|wrong|say|captions|wallpaper|tour|app|first-hour|voice|watch`, `friday-ctl pet|presence set` (F/services/Friday.qml:111-130, Presence.qml:46, Pet.qml:139,244).

---

## 3. The contract: what any shell must provide

Required for the product to be correct on any look (R) or to degrade gracefully with a documented fallback (G):

| Item | Kind | Class | Fallback when missing |
|---|---|---|---|
| Notification server with action buttons, `--wait` support, urgency honoured over DND/fullscreen | fdo bus | **R** | none: hard-stop cards would be unseen |
| `answer`: `present(ok,goal,body,meta,mode,served)`, `dismiss`, `receipt(goal,text)`, `listening`, `dictating`, `dictatingLatched`, `state` (CLI waits 8 s on `state`) | IPC | G | notification with actions (CLI:10194+); no listening card |
| `ring`: `point(x,y,w,h,label)`, `hide` | IPC | G | `friday show` prints the target (none) |
| `captions`: `put(text)`, `clear` | IPC | G | no captions |
| `tour`: `begin(name,free,phone)`, `next/back/finish`, `step`, `count` | IPC | G | first-login notification (CLI:5412+) |
| `settings`: `open(page)`, `close`, `page` | IPC | **R** for non-terminal users | error message only |
| `shell`: `toggle/open(drawer)`, `close` for friday, control, calendar, launcher, session | IPC | **R** (ISO keys) | none |
| `overview toggle/close`, `wallpaper toggle/close` | IPC | R (keys) | none |
| `notifications`: `dismissOne`, `dismissAll`, `invokeLast`, `toggleDnd`, `setDnd(bool)`, `isDnd()` returning `"true"/"false"` | IPC | R (keys + `ask "dnd on"` + undo) | the ask fails (CLI:4606 `|| return 1`) |
| Watch `state.json`, `panic`, `quiet`, `friday-say.pid`, `agents-live.json` and show private/panic/working | files | R for private+panic, G for the rest | none |
| Run `friday-ctl presence set ...` on focus/idle/mic change (switch `presence`) | exec | G | daemon has no presence |
| Polkit agent | wayland | R | none |
| One lock screen reachable by `loginctl lock-session` | system | R | two lock screens |
| Honour `features-off` for FRIDAY surfaces | file | R | features cannot be turned off |

---

## 4. Keeping the contract working on whichever look runs

### Options

**A. Shared "FRIDAY link" QML module included in both shells.** A directory of dependency-free QML singletons (only QtQuick, Quickshell, Quickshell.Io, Quickshell.Wayland, Pipewire):
`FridayState` (Friday.qml minus actions), `FridayFeatures.featureOn()` (from Config.qml:141, 20 lines), `AnswerBus` (Answer.qml state machine + the `answer` IpcHandler), `RingBus`, `CaptionBus`, `TourBus`, `ShellBus` (drawer names -> signals/functions), `NotificationsBus` (the `notifications` handler calling adapter functions), `Presence`, `Etiquette`.
Each look supplies renderers and adapters. FRIDAY Shell's current services become the module (move, not rewrite), so `T:` keeps passing against the same code.
- Pros: one definition of every IPC signature, so the two looks cannot drift; Material's patches stay tiny (a loader line per surface plus 3 registry rows); the shell check script (`T:`) can be run against both looks; FRIDAY Shell loses code instead of gaining it.
- Cons: the module must not import `qs.common` (so `Config.featureOn`, `Theme` and `Shell.focusedScreen` need small injected adapters); a copy must exist inside each tree (Qt resolves relative imports; a symlink does not survive a copied override dir like `~/.config/friday/shell`), so a sync script and a CI "copies identical" check are needed; touches FRIDAY Shell too (risk to the default look until Material is default).

**B. Material loads FRIDAY's own surfaces as a sub-module (copy FRIDAY Shell's `answer/`, `ring/`, `captions/`, `tour/`, services into `M/modules/friday/` with a `FridayTheme` shim).**
- Pros: no change to FRIDAY Shell; fastest first result; the shim gives native colours.
- Cons: two copies of the IPC definitions in two trees (drift is the main risk; AGENTS.md "contracts stay narrow" is easier to keep with one); each FRIDAY Shell fix must be repeated; `qs.common` collisions (Material also has a `qs.modules.common`, and a `Config`, `Appearance`, `Audio`, `Notifications`, `Brightness`, `Network`, `Media` singleton: FRIDAY's same-named singletons must be renamed or namespaced, since QML would otherwise resolve to the wrong one).

**C. A second small quickshell process ("companion") that runs only FRIDAY's surfaces next to Material.** The CLI picks the instance per target.
- Pros: Material stays byte-identical to upstream (cheap bumps); no QML merge; failure isolation.
- Cons: a second QtQuick/Wayland process (FRIDAY's own measurements say each always-on shell surface is about 60 MB in a VM, and a process has a base cost on top; not measured here); two processes cannot share the notification server, so decision cards and approvals still depend on Material's server; the companion cannot use Material's theme or widgets, so it cannot "feel native" (the owner's requirement); the CLI needs a two-instance router for every call (`quickshell -p` selects one instance); no way to place the pill in the island.

**D. CLI-side shim only** (translate target names per look in the `shell ipc` case) with no new QML.
- Pros: tiny; fixes I5-I8 immediately.
- Cons: cannot create `answer`/`ring`/`captions`/`tour` in Material, and DND has no Material IPC to call. Useful only as a layer on top of A or B.

### Recommendation

**A, built from B's first step**, plus **D for the two name collisions**:

1. Create `packaging/linux/friday-link/` (new, dependency-free) by *moving* the contract singletons out of FRIDAY Shell; FRIDAY Shell imports them by a relative path.
2. Material gets a committed copy under `M/modules/friday/link/` produced by `packaging/linux/friday-link/sync.sh`; CI fails if the two differ. All new Material code lives in `M/modules/friday/` (renderers, `FridayTheme` shim, pages, the pill, the pet) so a Material upstream bump only touches the one-line hooks listed in section 7.
3. Adapters differ per look: FRIDAY Shell's `featureOn` -> its Config; Material's -> a 5-line reader of `features-off`. `ShellBus.open("control")` calls `GlobalStates.toggleRightSidebar()` in Material and `Shell.toggle("control")` in FRIDAY Shell.
4. Do not register a `settings` target in Material's copy; the CLI maps `settings open <Page>` -> `settings openPage friday-<page>` (D). Same for `session` (Material has one, `shell toggle session` routes to it internally).
5. Keep `iso/friday/test/checks/shell.sh` as the contract test; add a Material run of the same IPC lines (answer, tour, settings, shell, notifications, ring, captions) in headless mode in CI.

Why not B alone: it is faster but doubles the IPC definitions and name clashes are real (Material has its own `Config`, `Notifications`, `Audio`, `Brightness`, `Media`). Why not C: it fails the "feels native" requirement and keeps two processes.

---

## 5. Build plan (one PR per group, in order)

Order rule from AGENTS.md: a safe default before a pretty one.

| PR | Group | Contents | Size | Exit test |
|---|---|---|---|---|
| 1 | **Contract module** | `friday-link/` singletons (`FridayState`, `FridayFeatures`, `AnswerBus`, `RingBus`, `CaptionBus`, `TourBus`, `ShellBus`, `NotificationsBus`, `Presence`, `Etiquette`) moved out of FRIDAY Shell; sync script + CI diff check; Material copy loaded (no UI yet); CLI per-look `settings` map; `shell` handler wired to Material IPC (control, launcher, session, overview, wallpaper). `T:` passes unchanged on FRIDAY Shell | M | `shell.sh` IPC lines pass on both looks; `friday shell control` opens Material's right sidebar |
| 2 | **Safe to be default** | `Session.lock()` -> `friday lock` (tag FRIDAY); `friday_wallpaper_show` skips swaybg under Material + `friday wallpaper <img>` -> `wallpapers apply`; critical/FRIDAY bypass of DND and fullscreen auto-DND and 3x stay in `Notifications.qml`; approval cards send `-u critical`; IdleDim left unused; Material first-run Welcome suppressed (config default) | M | one lock screen; one wallpaper; an approval card shows over a fullscreen window (VM) |
| 3 | **Answer, voice, ring, captions** | `FridayTheme` shim; pill panel; ring; captions; island `FridaySource` (optional second commit) | M-L | `answer present` shows a card; listening card on a held Super+Y in the VM |
| 4 | **FRIDAY sidebar + launcher row** | left-sidebar FRIDAY tab (header, ask, jobs/approvals, first-hour, history, tasks, actions); "Ask FRIDAY" row + 12 quick commands in the launcher; bar mark click opens it | L | Super+A opens the FRIDAY tab; typing in the launcher sends nothing until Enter |
| 5 | **Settings pages** | 14 FRIDAY pages in a new group, registry rows, `friday settings <Page>` mapping, Features page (switches) | L | `friday settings Voice` opens the Voice page; each page runs its command |
| 6 | **Status and presence** | private/panic bar chips; speaking/working state on the bar mark; Presence + Etiquette running; Orb on the bar mark | M | private mode shows a chip; `friday panic` shows red |
| 7 | **Pet, desktop widget, tour card** | Pet overlay, FRIDAY background widget, TourCard | M | tour completes on keys; pet reacts to a goal |
| 8 | **Overlap defaults + tests + flip** | defaults per section 6 (policies.ai, email, clipboard, phone, cheatsheet, dictation hidden/disabled); Material shell check in CI; Accessibility decision (S32); then `look-desktop` default flip in the ISO | M | VM first-hour checklist on Material (`docs/HANDOFF-2026-11-04.md`); idle budget (`tests/e2e/idle.sh` analogue for the shell, measured, not assumed) |

PRs 1 and 2 are the minimum before Material may be offered to anyone; 3 to 5 make it feel native; 6 and 7 are life; 8 is the switch.

---

## 6. Material features that overlap FRIDAY features

Recommendation key: **route** = send through FRIDAY (FRIDAY owns the behaviour, Material's UI may remain a thin surface), **keep** = keep Material's as it is, **hide** = ship disabled by default (config default, code stays, upstream bump stays small).

| Material feature (files) | FRIDAY counterpart | Rec | Reason and how |
|---|---|---|---|
| **AI chat**: `services/Ai.qml` (8108 lines), `services/ai/*`, sidebar tab "Intelligence" (`SidebarPoliciesContent.qml:138-143`), search panel `ai` (`SearchPanelRegistry.qml:29`), `AiChatWidget`, IPC `ai ask` (`Ai.qml:2920`) | `friday ask`, pill, FRIDAY drawer | **hide** now (`policies.ai = 0`, `Config.qml:2872`), later **route** | Two assistants with different privacy rules: FRIDAY has private mode, secret masking, egress log, hard stops; Material sends to any provider with the user's key. A later "FRIDAY" provider for its composer needs a CLI strategy beside `OpenAiCompatStrategy.qml` (FRIDAY has no OpenAI-compatible endpoint: grep of `core`, `services` for `chat/completions` finds only client code) |
| **Email / Gmail / Outlook**: `services/EmailService.qml`, `OutlookService.qml`, `apps/email.qml`, `GmailPanel.qml`, `scripts/email/oauth_server.py` | planned IMAP read + draft (docs/roadmap/integrations*.md), `mail_*.rs`; hard stop "sending as you" | **hide** | Tokens and OAuth in `~/.config/friday/material` (FRIDAY-CHANGES.txt); a second inbox would bypass the hard stop and the draft card. Revisit after FRIDAY mail ships |
| **Calendar**: `services/CalendarService.qml`, `CalendarIcsFileImport.qml`, `apps/calendar.qml`, `CalendarPanel.qml`, Google/Outlook imports | `friday calendar` reads `.ics` listed in `~/.config/friday/calendars`, read-only (`RS:calendar.rs:1-5`) | **keep** UI, point its ICS import at the same list | The UI is a real asset; no account needed for ICS. Holidays stay off (VENDORED.txt) |
| **Notes**: `services/NotesService.qml`, `modules/ii/notes`, `apps/notes.qml`, `scripts/notes/keep_api.py` | planned Obsidian read-only (docs/roadmap/integrations-2.md:60) | **keep** (Keep sync off) | No conflict: Material's notes are its own files; FRIDAY will read an Obsidian folder |
| **Clipboard**: `services/Cliphist.qml`, `ClipboardPanel.qml`, `FloatingNotchClipboard.qml` | `friday clips pick` (Super+V, KB:40 and HK:13), `friday clipguard` clears secrets after 2 min, shelf | **route** (hide Material's panel and bind) | Two clipboard watchers; only FRIDAY's masks secrets |
| **Todo / tasks**: `services/Todo.qml`, `TasksPanel.qml` (TickTick/Google off) | FRIDAY standing tasks (scheduled goals; different concept) | **keep** | Name clash only; FRIDAY's list is in the FRIDAY tab |
| **OSD**: `modules/ii/onScreenDisplay`, `OsdSource` | FRIDAY Osd (F/osd/Osd.qml) | **keep** | Property-driven; keys already call wpctl/brightnessctl |
| **Lock screen**: `modules/ii/lock`, `modules/common/panels/lock/LockScreen.qml:271` (`lock activate`), fingerprint (`LockContext.qml:284`) | `friday lock` = hyprlock in FRIDAY colours, face unlock (`pam_gaze`), "never two lock screens" (CLI:11220-11221) | **route** | Patch `Session.lock()` (`Session.qml:19-25`) to run `friday lock`; keep Material's lock code unloaded or unused. Leave `lock.useHyprlock` false-but-unused |
| **Idle dim**: `modules/common/idleDim/IdleDim.qml:10` (driven by hypridle `qs ipc -c ii call idleDim dim`) | `packaging/linux/hypr/hypridle.conf` (dim 150 s via brightnessctl, lock 300 s, off 330 s) | **route** | FRIDAY's hypridle stays; nothing calls `idleDim`, so it is inert. Do not ship Material's hypridle (already not shipped, VENDORED.txt) |
| **Session screen**: `modules/ii/sessionScreen/SessionScreen.qml` | session drawer | **keep** | Lock button -> `friday lock` (via `Session.lock()`) |
| **Wallpaper and colours**: `services/Wallpapers.qml`, matugen (`matugen/friday.toml`), `WallpaperSelector`, `DesktopWallpaper.qml` | swaybg, `friday wallpaper`, skwd option | **keep** Material's for the Material look; **route** CLI | The look's identity is wallpaper-derived Material You colour. CLI calls `wallpapers apply`; lock keeps FRIDAY's static image |
| **Dictation**: `services/DictationService.qml` (voxtype), island `DictationSource.qml`, `DictationConfig.qml` | `friday hold start --type` (whisper, CLI:4980-5060) | **route**, hide Material's | One voice stack; FRIDAY's models, preview, private-window check (`friday_dictation_keep`). Reuse the island visual later |
| **Phone stack**: `PhoneCallService`, `PhoneMirrorService`, `PhoneScrcpyService`, `KdeConnectService`, `LocalSend`, island phone sources (about 12 services) | FRIDAY Mobile (pairing, approvals, panic from the phone) | **hide** by default (`policies.phone`, `SidebarPoliciesContent.qml:171-176`) | FRIDAY's phone story is its own app; KDE Connect/LocalSend stay opt-in (LocalSend `autoStart` already off, VENDORED.txt) |
| **AI agent status**: `services/AiStatusService.qml`, `AiAttentionService.qml`, `ai_status_monitor.py` (reads the process list, VENDORED.txt), `FloatingNotchAiStatus.qml`, `AiPlanUsage.qml` (reads other tools' credentials, off by default) | FRIDAY agent supervisor: `agents-live.json`, approvals by fixed rules | **route**, hide Material's monitor | FRIDAY is the authority on its agents; Material's island widget could later read `agents-live.json` (M) |
| **Welcome**: `modules/welcome/*` | `friday welcome` / tour (key-press steps, free-model notice) | **route**: FRIDAY's tour first; Material's Welcome reachable from Settings | Avoid two first-run flows; `Config` first-run flag suppresses autostart |
| **Cheatsheet / keybinds**: `cheatsheet`, `KeybindsService.qml`, `KeybindsPanel.qml` | `friday keys list`, Super+K -> Settings > Keys (KB:33) | **route**, hide Material's bind | Material reads its own (unshipped) keybind files; FRIDAY's binds live in lua with descriptions |
| **Screenshot / region**: `regionSelector`, `screenshotOverlay`, `recordingToolbar` | `friday shot` (Super+Shift+S), `friday ask --region` | **keep** tools, unbound by default | Not an overlap of behaviour; avoid duplicate keys (Material binds are not shipped) |
| **Notification centre and DND**: `services/Notifications.qml`, `NotificationPopup`, sidebar list | FRIDAY Notifs + `notifications` IPC | **keep** UI, **route** DND via the shared handler (I9) | One server; FRIDAY's cards are its clients |
| **Update checks**: `ShellUpdates.qml`, `Updates.qml` | `friday update` channel | **hide** (already off, VENDORED.txt) | |
| **Media, lyrics, weather, sports, timers, world clock** | none (FRIDAY `timers` file and `ask timer`) | **keep**, all network features stay off | Timers: both can coexist; FRIDAY's `timers` shows in its widget |
| **Password manager / keyring** (`PasswordManager.qml`, `KeyringStorage.qml`) | none (FRIDAY never stores secrets in files) | **hide** | Out of FRIDAY's scope |

---

## 7. One-line hooks Material needs (so the vendored diff stays small)

All tagged `// FRIDAY:` like the existing changes in FRIDAY-CHANGES.txt.

| File | Hook |
|---|---|
| `M/panelFamilies/IllogicalImpulseFamily.qml` (near `:256`) | `PanelUrlLoader` for `modules/friday/FridayPanels.qml` (pill, ring, captions, tour, pet), `startupEssential: true` for the pill |
| `M/modules/ii/sidebarPolicies/SidebarPoliciesContent.qml:137` | one entry in `tabs` |
| `M/modules/common/SettingsPageRegistry.qml` `pages` | 14 entries |
| `M/modules/common/BarComponentRegistry.qml` | private/panic chips |
| `M/modules/ii/dynamicIsland/core/IslandRegistry.qml:31`, `.../sources/IslandSources.qml:31-35` | optional FRIDAY activity |
| `M/services/Notifications.qml:129,419,449,485` | critical and FRIDAY handling, silent facade |
| `M/modules/common/functions/Session.qml:19-25` | `friday lock` |
| `M/modules/common/Config.qml` | defaults: `policies.ai`, `policies.phone`, clipboard and email hidden, first-run flag |
| `M/services/LauncherSearch.qml` / `SearchResultSectionRegistry.qml` | "Ask FRIDAY" row |
| `packaging/linux/friday` (CLI) | per-look `settings` map, swaybg skip, shell.json hints (CLI:538, 11299-11510, 11515) |

---

## 8. Not verified

- Nothing was run: no check of how Material behaves with `notify-send --wait`, of the actual wallpaper stacking order, of the double lock, or of idle memory/CPU for Material against FRIDAY's budget (0.5% CPU, 10 wakeups/s apply to the daemon; the shell budget in `shell-resource-findings` is a VM measure not repeated here).
- Quickshell IPC function overloading/optional arguments were taken from how the existing code is written (fixed signatures everywhere); a call with the wrong argument count is assumed to fail.
- That FRIDAY Shell files can drop `qs.common` is read from imports only; `Config.featureOn` appears in the answer state machine (Answer.qml:44-47,139-142,411) and needs an adapter, which the plan covers.
- Material tree has 5187 files and many features with their own settings pages; this audit covered the areas FRIDAY overlaps, not Material's other 180 IPC targets.
- Windows is out of scope (Material is Linux/Hyprland only).

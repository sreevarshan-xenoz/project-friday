# Companion, system awareness and optimisation: the big brainstorm (2026-12-01)

Asked on the owner's brief of a trusted companion on the machine: knows what broke and why, fixes it and says so, researches in parallel, asks for gifts, has a sense of self, plus kernel and OS optimisation. 23 usable models answered (Fable x3 lenses, Sonnet, Haiku, agy, codex, kiro, cline, eight OpenCode free models, two ccode models, ChatGPT in the project and in a plain chat, Gemini, Grok, Qwen, DeepSeek, Mistral). Merged by a Sonnet agent and checked against the code. Vote counts are hand tallies, plus or minus two.

How to read: **VOTES = distinct models that proposed it, out of N = 23** (hand-tallied from the answers, so plus or minus 1 or 2). Effort S/M/L. Status from my code check: **BUILT**, **PARTLY**, **NEW**.

## 1. Sources

| Model | Ideas | Used? |
|---|---|---|
| Fable (3 lenses: companion, system/kernel, research/PA) | about 85 | Used, counted as ONE model. Did web search for kernel and research parts. |
| Sonnet generalist | 58 | Used. No web search. |
| Haiku quick wins | 23 | Used. |
| agy (Gemini) | 42 | Used. Cites real repo files. |
| codex | 50 | Used (answer found at the tail of a noisy log). |
| kiro-cli | 46 | Used. |
| cline | 52 | Used. |
| kilo | claimed 58 | SKIPPED. It wrote its plan to a file that was deleted; the log has no list. |
| OpenCode: beam, deepseek-v4.1-flash, flint-40b, iceman, mimo-v2.6-flash, nemotron-3.5-lightning | 58 / 67 / 40 / 45 / 58 / 48 | Used. Nemotron padded its list with already-built features (items 31-40) and has a wrong PSI path; low weight. |
| OpenCode seaglass-alpha | about 60 | Used, but it says it merged 12 other models, so not independent. |
| OpenCode hy4-flash, tidepool-alpha | 0 | SKIPPED. hy4 only ran other models (tool trace); tidepool: "Model is unavailable". |
| ccode kimi-k3.1-pro, qwen-3.8-max | 48 / 46 | Used. |
| ccode glm-5.3, qwen-4-max | 0 | SKIPPED: 5-hour free limit; "temporarily unavailable". |
| Web: chatgpt-plain, chatgpt-project, gemini, grok, qwen, deepseek, mistral | 160 / 156 / about 40 / about 40 / 50 / 65 / about 60 | Used. The two ChatGPT runs count as two. |
| Web: zai | 0 usable | SKIPPED: the page shows only a progress log; the content went into a .docx. |

Usable N = 23. Personal details that web models echoed back (names, hardware) are left out on purpose.

## 2. What already exists (so I do not mark it NEW)

- **Companion:** `pet_life.rs` (mood from care, bond, one egg gift every 14 days: `pet-eggs`), `pet-speech` (speak budget), `pet-reactions` (charger, network), `pet-agents`; `memory.md` with `memories-used`, `memory-changes`, `memory-tidy`, `forget-everywhere`, `propose-memories`; `lessons.rs`; `thoughts.rs`; ledger, daily report, morning brief ("what did I miss?"), `friday week`, `friday day`; presence, quiet delivery, etiquette, interruption budget; `friday always-allow`; risk table (`friday risks`); "never claims to be human" rule.
- **Awareness:** `diagnose.rs` (answers "why is my wifi dropping" by running only allowlisted read-only commands: `journalctl -b -p err`, `systemctl --failed`, `dmesg`, `/proc/pressure/memory`) is on-ask only. `what-changed` reads git and the package log on a question. `doctor --fix`, `health-page`, `friday guard`, `task-failure-alerts`, `watch-until`, `event-tasks` (including battery under N%).
- **FRIDAY OS (Omarchy base) ships:** zram-generator (zstd, size = RAM, swappiness 150, page-cluster 0, watermark tweaks, zswap off), systemd-oomd (50% for 20 s, `app.slice` kill), vm.dirty tuning, inotify limits, `omarchy-crash-watch` (follows coredumps by MESSAGE_ID, toast, AI diagnosis), (snapper and Limine are Omarchy upstream only: FRIDAY OS boots with systemd-boot on an ext4 root, no snapshot menu), power-profiles-daemon scripts. `friday-upgrade` takes a snapper pre/post snapshot. None of this reaches a plain Arch install or Windows.
- **Research and cost:** `friday research` (typed command: Hacker News + GitHub), web search and live-web, `monthly-limit`, `usage`, `free-tiers`, `egress.jsonl`; missions with plan preview; standing tasks and recipes (PR watcher).
- **Not found in the repo:** fanotify, BPF, io_uring, sched_ext, NRestarts. `pressure-watch`, `research-inbox`, `wish-list` and `disk-health` (which uses `smartctl`) now exist. The daemon unit (`friday-linux-daemon.service`) is `Type=notify` but has no `Slice`, `CPUWeight`, `MemoryHigh` or `WatchdogSec`.
- **Built (autonomy.md):** AW-5 rehearsal, AW-11 wait without blocking, AW-13 steer at a step boundary, AW-14 mission-scoped standing consent (per mission lease only), AW-15 resume capsule, AW-16 context card, AW-17 interruption budget, AW-18 mission card, AW-19 learned quiet hours. AW-12 earned trust and A6 spending allowance (opt-in) are being built; the confidence gate has a design only.

## 3. THE MASTER LIST

### (A) Companion, self, gifts and treats, trust

| # | Item | What (best detail) | Votes | Eff | Risk | Status |
|---|---|---|---|---|---|---|
| A1 | Self card (`friday self`) | One factual page: model, voice, skills, what it can and cannot see, what it got wrong this week; first person, regenerated from facts, never invented traits. | 22 | S | low | PARTLY (about/health pages exist, no self card) |
| A2 | Mood from real state only | Small named state from failed jobs, model down, pressure, clean week, long absence; always answers "why are you like that?"; changes tone and pet only; must not depend on your attention. | 21 | M | medium (reads as guilt) | PARTLY (pet mood from care; no machine-state mood) |
| A3 | Wish list ("gifts") | At most 3 wishes, each tied to counted failures ("a bigger local model would have answered 4 asks I failed"), with RAM/VRAM/disk/cost, a free option first, source+hash+licence; you open it, it never pushes. | 22 | M | medium (nagging) | PARTLY (only the egg gift) |
| A4 | Gift rules in code | Once a week at most (Fable says once a month), only in the brief, never during a call or after a failure, a "no" is remembered 30 days, never mentions a paid plan first. Ships WITH A3. | 9 | S | low | NEW |
| A5 | Gift receipt | A week after an upgrade: "answered 9 of 10 it used to miss", or "no real change, revert?". | 3 | M | low | NEW |
| A6 | "What I know about you" page | Every memory with source, date, confidence, expiry; edit, forget, "never remember this kind", "why do I remember this?". | 20 | M | medium (single file of a person: encrypt, no sync by default) | PARTLY (memory.md, memories-used, forget exist; no provenance or expiry) |
| A7 | Trust page and earned trust (AW-12) | Per action class: clean runs, undos, level; promote and demote buttons; suggest promotion, never auto-promote; one undo demotes. | 19 | M | low | PARTLY (always-allow built, AW-12 not) |
| A8 | Rituals | Opt-in morning brief (built) plus evening wrap-up (3 lines: done, pending, one question), Friday review; skipped on empty days; cadence cap. | 22 | S | low | PARTLY (brief, daily report, `friday week`; no evening wrap-up) |
| A9 | Promises register | Every "I'll do X" is tracked; the brief says kept, late or dropped. | 6 | S | low | PARTLY (A5 follow-through from ledger) |
| A10 | Owning mistakes | After an undo or correction: one first-person line plus the lesson saved ("I moved the wrong folder; I now check for X"); show the lesson again on a repeat failure. | 10 | S | low | PARTLY (lessons.rs saves lessons) |
| A11 | Character sheet, style only | 3 or 4 fixed temperaments (dry, warm, terse, playful) or a user card; changes wording, never facts, refusals or hard stops; guard it with golden transcripts in the core eval. | 14 | M | medium (drift on small models) | NEW |
| A12 | Boundaries command | "Don't touch X", quiet hours, no talk in calls, honoured above everything but panic; one "quiet until morning" switch. | 6 | S | low | PARTLY (quiet delivery, etiquette) |
| A13 | Pet reflects real health | Pet or orb colour follows the failure feed (calm, worried while a unit is failed, strained under pressure); counts only, never private text. | 7 | S | low | PARTLY |
| A14 | Milestones, not streaks | "100th ask", "first mission finished", said once; a yearly letter drawn from the ledger. | 7 | S | low | NEW |
| A15 | Continuity across upgrades | When model or voice changes it says what changed in itself and that memory is intact (silent persona change broke trust in Replika, 2023). Identity lives in code, not in the model. | 4 | S | low | NEW |
| A16 | First-week getting-to-know-you | 5 optional questions over days (name, tone, quiet hours, never-touch); preferences learned from explicit corrections only, shown as rules. | 6 | S | low | NEW |
| A17 | Honest "I can't" | Names the cause (model too small, no permission) and cheapest fix; feeds the wish list. | 5 | S | low | PARTLY (`what-works`, failures.rs) |
| A18 | Uncertainty from real signals | "I think" vs "I checked" only when a source was found or a test ran. | 3 | M | medium | PARTLY (`couldnt-check`) |
| A19 | Trust-first safety extras (ChatGPT) | Permission provenance (who approved it), expiring capabilities, no permission inheritance, no autonomous policy edits, panic switch implemented outside the LLM. | 3 | M | low | PARTLY |
| A20 | Goodbye is free; reliance check | Pause or uninstall gets one neutral line and a memory export; opt-in monthly counts line. | 1 | S | low | NEW (wildcard) |

### (B) Know what broke and why, and self-healing

Fix class: SAFE = FRIDAY may do it alone (user scope, reversible, in the undo journal); PROPOSE = shows evidence and exact command, you approve; ROOT = hits the install/sudo hard stop, goes through the narrow root helper (`org.friday.Helper1` in `services/os-helper`).

| # | Item | What (best detail) | Votes | Eff | Fix class | Status |
|---|---|---|---|---|---|---|
| B1 | Failed-unit and crash-loop watch | systemd D-Bus `PropertiesChanged` (system and user): `ActiveState`, `Result`, `ExecMainStatus`, `NRestarts`; flag 3+ restarts in 10 min; zero idle cost; dedupe into incidents with count and first-seen. | 23 | S | SAFE: restart a user unit. PROPOSE: system units | NEW |
| B2 | PSI watcher with triggers | Write `some 150000 2000000` to `/proc/pressure/{cpu,memory,io}` and `poll()` (wakes only on a stall). Name the culprit from cgroup `memory.current`, `memory.events`, `cpu.stat`, `io.stat`. | 23 | S | SAFE: pause its own jobs. PROPOSE: throttle or kill an app | PARTLY (read on ask only) |
| B3 | Causal timeline (`friday why`) | Merge `journalctl -o json -p warning`, `/var/log/pacman.log`, `coredumpctl --json`, failed units, PSI and FRIDAY's own actions into one time-ordered list, flag "first error after the last change"; mask secrets; wording "likely", never "proved". | 21 | M | read-only | PARTLY (diagnose.rs and what-changed do pieces on ask) |
| B4 | Package-change correlation | Parse `pacman.log` for linux, mesa, nvidia, hyprland, pipewire; "X failed 4 min after Y was upgraded"; optional PostTransaction hook in `/etc/pacman.d/hooks/` as a change marker. | 23 | S | read-only; downgrade is ROOT | PARTLY (`what-changed`) |
| B5 | Coredump digest | `coredumpctl info --json`: binary, signal, top frames, package, build-id vs last good; group repeats; never upload a core. | 23 | S | read-only | PARTLY (ISO crash-watch only) |
| B6 | Disk health | `smartctl -H -A --json` and `nvme smart-log` (`percentage_used`, `media_errors`, `critical_warning`) weekly, or udisks2 SMART over D-Bus; btrfs scrub status; "back up now". | 23 | S-M | group/root needed: one-time consent or polkit helper; never auto-repair | NEW |
| B7 | Kernel-log classifier | Journal `-k` patterns: OOM kill, `NVRM: Xid`, `amdgpu ring timeout`, `i915 GPU HANG`, `nvme I/O error`, `BTRFS error`, MCE, thermal throttle, USB resets. `dmesg_restrict` means use the journal group. | 21 | M | read-only | NEW (diagnose allows dmesg on ask) |
| B8 | OOM post-mortem | `memory.events oom_kill` plus journal: what died and the largest eater. Check unit `MemoryMax` and `OOMPolicy` before blaming host RAM (cgroup OOM vs global OOM). | 12 | S | read-only; limit change PROPOSE | NEW |
| B9 | "Why is my computer slow / hot / full?" | One answer from PSI, cgroups, thermals, disk, recent changes, with evidence links and one-tap fixes. | 12 | S | SAFE + PROPOSE | PARTLY (diagnose on ask) |
| B10 | Boot regression | Store `systemd-analyze time/blame/critical-chain` per boot; flag over 30% slower, name the unit. | 14 | S | read-only | NEW |
| B11 | Disk-full forecast and cleanup proposals | `statvfs`, `btrfs filesystem usage`, journal size, pacman cache; propose `paccache -rk2` or `journalctl --vacuum-size`; deleting is a hard stop. | 6 | S | PROPOSE | NEW |
| B12 | Safe-fix policy table | Auto: restart user unit (pipewire, wireplumber, xdg-desktop-portal, FRIDAY's own), clear its own cache or a dead-PID lock, `hyprctl reload`. Propose: system units, package ops, `/etc`, anything deleting. Never: fsck, mkfs, fstab, bootloader, kernel cmdline. Max 2 auto-restarts per hour per incident; stop after two failed fixes. | 23 | S | policy | PARTLY (act level, ledger, risk table; no OS-fix scope) |
| B13 | Verify after fix | Re-read the same signal for N minutes, report before/after, auto-revert if worse; never say "fixed" unverified. | 6 | S | SAFE | NEW |
| B14 | Snapshot before fix | Copy changed file to the undo journal; snapper `pre/post` around root fixes (Omarchy upstream has snapper+Limine; FRIDAY OS has neither, ext4 root, so snapshots only exist where Btrfs+snapper is present; `/home` usually not snapshotted). | 9 | M | ROOT | PARTLY (friday-upgrade does it for upgrades) |
| B15 | Repair rehearsal | Evidence, proposed command or diff, expected effect and rollback shown first; evidence preserved before any repair. | 5 | M | PROPOSE | NEW (AW-5 planned) |
| B16 | Network and DNS ladder | Link state (netlink), gateway ping, raw IP, DNS, captive portal; "Wi-Fi fine, DNS down"; reconnect user Wi-Fi. | 7 | S | SAFE reconnect | PARTLY (diagnose on ask) |
| B17 | Config-break revert | Keep last-good `hyprland.conf` and shell config; offer one-tap revert after config errors. | 3 | S | SAFE (own copy) | NEW |
| B18 | Config and package drift | inotify on `~/.config`, `/etc` read-only, `/var/lib/pacman/local`; fanotify only with CAP_SYS_ADMIN. | 14 | S-M | read-only | NEW |
| B19 | On-demand eBPF deep trace | `bpftrace` or aya, 10-30 s, only on request or an incident: `execsnoop`, `opensnoop` (ENOENT/EACCES), `oomkill`, `biolatency`, `tcpconnect`, `sched_process_exit`; fixed signed program set; aggregates not payloads. Needs CAP_BPF/CAP_PERFMON, so ROOT each time. | 22 | L | ROOT | NEW |
| B20 | Windows twin | `Get-WinEvent` System/Application, WER reports, Reliability Monitor (`Win32_ReliabilityRecords`), Windows Update history, SCM events 7031/7034; ETW only as admin deep trace; System Restore points. | 7 | M-L | same classes | NEW |
| B21 | Incident memory | Each incident becomes a postmortem note (what, why, fix, prevention) feeding lessons; failure fingerprints. | 5 | S | n/a | PARTLY (lessons.rs) |
| B22 | Typed fix verbs | The model returns a diagnosis and a typed action (`RestartUnit`, `ResetFailedUnit`, config diff), a policy engine runs only whitelisted D-Bus verbs; no shell for the model. | 4 | M | policy | PARTLY (agent_policy, risk_table) |
| B23 | Runaway tamer | `systemctl --user set-property --runtime <scope> CPUQuota=50% MemoryHigh=...` on the offending app scope; reverts at logout; a kill still asks. | 1 | M | SAFE | NEW (wildcard) |
| B24 | Quick explain | "Explain this error" on selection or clipboard stack trace, plain language, one repair button. | 12 | S | n/a | BUILT in part (ask on selection, machine-facts) |

### (C) Proactive and parallel research

| # | Item | What (best detail) | Votes | Eff | Risk | Status |
|---|---|---|---|---|---|---|
| C1 | Research inbox | `friday research` card, finite, expires in 7 days unless saved, never pops up, phone ping optional, ChatGPT Pulse's best-liked trait. | 22 | M | low | NEW (typed `friday research` exists, lists HN/GitHub only) |
| C2 | "Look into this" job | From the ask box: background job in the hidden workspace, report lands in the inbox. The explicit trigger needs no guessing. | 6 | S | low | NEW |
| C3 | Browsing or repeated-question trigger | Option 1 (safest): 3 asks on one topic to FRIDAY prompts one offer. Option 2: opt-in browser-extension tab titles and domains only, per-site allow-list, off in private windows, RAM only. Offer once per topic. | 22 | M | HIGH (privacy; autonomy.md lists "I noticed you" suggestions under don't-build) | PARTLY (browser_host exists) |
| C4 | Report contract | 5-line answer first; claims with quoted snippet, URL and date; "couldn't confirm"; "sources disagree" shown side by side; one screen by default; fact vs inference. | 13 | S | low | NEW |
| C5 | Citation verifier | Re-fetch every cited URL, check the quote is on the page, drop or flag misses. Deterministic. Studies found 3-13% invented URLs, 40-80% citation accuracy. | 2 | M | low | NEW (wildcard) |
| C6 | Source-quality tiers | Primary, official, reputable, forum labelled per claim; user-editable allow/block lists; recency; no single trust score. | 21 | S-M | low | NEW |
| C7 | Research budget | Per-job and per-day caps on pages, tokens, minutes and bytes, free and local models first, shown in the ledger, partial report with "gaps" at the cap, pause on battery or PSI. | 21 | S | low | PARTLY (monthly-limit, usage) |
| C8 | Fetched pages are data | Research runs in a no-tools reader, no cookies or logins; web text can never trigger shell or desktop tools (PRV-1); Comet showed hidden page text can exfiltrate Gmail. | 8 | M | HIGH if skipped | PARTLY (PRV-1 partly; agent firewall) |
| C9 | Watchers, one engine | "Tell me when X changes": ETag/If-Modified-Since, back-off, diff only; presets: price (notify only), release/CVE for installed packages (pacman list, Arch advisories, OSV), repo changelog digest, deadline pages. | 8 | M | low-medium | PARTLY (standing tasks, recipes, watch-until) |
| C10 | Dedupe and topic memory | Hash question and sources; second request returns "what's new since last time"; staleness recheck with date. | 8 | S | low | NEW |
| C11 | Research mission preset | Multi-day mission: reads, notes, one steering question a day, report plus source archive; plan preview first. | 5 | M | medium (cost) | PARTLY (missions) |
| C12 | Local source archive | Cited pages saved as text snapshots (disk cap) so reports survive link rot. | 2 | S | low | NEW |
| C13 | Thumbs on inbox items | A down vote lowers that trigger's rate; three in a row turns it off and says so. | 3 | S | low | NEW |
| C14 | Two-tier models | Cheap local pass filters and dedupes, a better model only synthesises; cloud escalation opt-in and budgeted. | 4 | M | low | NEW |
| C15 | Pre-meeting and pre-task dossier | 10-15 min ahead: last notes with those people, open actions, linked file, from local memory (needs C-E calendar). | 6 | M | medium | NEW |

### (D) Kernel and OS optimisations (all propose-only unless "no root"; measure before and after)

| # | Mechanism | Benefit | Risk | Rollback | Root? | Votes | Status |
|---|---|---|---|---|---|---|---|
| D1 | FRIDAY's own slice: `Slice=`, `CPUWeight=20`, `IOWeight=20`, `MemoryHigh=`, `OOMScoreAdjust=`, `Nice=`, `IOSchedulingClass=idle`, `MemoryPressureWatch=` (systemd passes `$MEMORY_PRESSURE_WATCH`), `Delegate=` for sub-cgroups | The idle budget enforced, not hoped for; background jobs never starve the foreground | too tight slows research | delete the drop-in | NO (user unit) | 20 | NEW |
| D2 | PSI self-throttle: pause research, indexing, local model when pressure, battery or thermal is high; shrink to a smaller model (battery-model exists) | FRIDAY polite under load | missed jobs | off switch | NO | 12 | NEW |
| D3 | `WatchdogSec=` with `sd_notify(WATCHDOG=1)` on the daemon (it is already `Type=notify`); `RuntimeMaxSec` | A hung daemon restarts itself | false restart | remove the line | NO (user unit) | 3 | NEW |
| D4 | zram via `zram-generator` (zstd, `vm.page-cluster=0`, no zswap on top) | Fewer freezes under pressure | CPU cost; numbers differ by model (see section 5) | remove 2 files, swapoff | YES | 21 | BUILT on FRIDAY OS; NEW as proposal for plain Arch |
| D5 | `systemd-oomd` (`ManagedOOMMemoryPressure=kill`, `ManagedOOMPreference=`) or earlyoom, never both; FRIDAY explains the kill | Kills the right cgroup before thrash | kills your browser | drop-in removal, `systemctl revert` | YES | 14 | BUILT on FRIDAY OS |
| D6 | One power daemon: `power-profiles-daemon` over D-Bus (unprivileged switch) by battery, call, local-AI run; detect TLP/auto-cpufreq doubles and propose removing one; `amd-pstate=active` EPP | Battery and fan noise | heat, perf | restore previous profile | switching NO; installing YES | 15 | PARTLY (ISO scripts, battery-model) |
| D7 | Boot trim: propose masking `NetworkManager-wait-online`, slow unused units, one at a time, snapshot first | Seconds off boot | breaks network race | `systemctl unmask` | YES | 14 | NEW |
| D8 | `fstrim.timer` on, `discard=async` on btrfs; btrfs scrub timer; `noatime,compress=zstd:1` | SSD health | durability | restore fstab | YES | 8 | NEW |
| D9 | I/O scheduler udev rule: `none` NVMe, `bfq` or `mq-deadline` SATA/HDD | Small on NVMe | wrong match | delete rule, `udevadm trigger` | YES | 8 | NEW (low priority) |
| D10 | sysctl set: `vm.swappiness`, `vfs_cache_pressure`, `dirty_bytes`, `watermark_*`, `fs.inotify.max_user_watches`; BBR+fq | Less USB-copy stall, fewer watch errors | workload-specific regression | delete the `sysctl.d` file, `sysctl --system` | YES | 12 | BUILT on FRIDAY OS |
| D11 | Journal cap `SystemMaxUse=`, coredump `MaxUse=` | Disk and idle | lost logs | edit conf | YES | 5 | NEW |
| D12 | `sched_ext` (`scx_lavd`, `scx_bpfland` via `scx_loader`, kernel 6.12+); kernel watchdog falls back to EEVDF | Smoother UI under compile or LLM load | instability, battery varies | `systemctl stop scx` | YES | 20 | NEW (expert experiment, never default) |
| D13 | MGLRU `min_ttl_ms`, THP `madvise`, `MADV_HUGEPAGE` on the whisper or llama.cpp mmap | Less thrash, fewer TLB misses | memory bloat | sysfs restore | partly | 6 | NEW (low) |
| D14 | `perf stat` baseline and one-shot `perf record` or ftrace on "this is slow", never resident | Real hot function | data exposure | stop session | `perf_event_paranoid` or root | 10 | NEW |
| D15 | `io_uring` inside FRIDAY for bulk reads and log tails (no SQPOLL, epoll fallback, `io_uring_disabled` aware) | Fewer syscalls | CVE surface, complexity | feature flag | NO | 17 propose / 4 say measure first | NEW (only if a measured hotspot exists) |
| D16 | fanotify (`FAN_REPORT_FID`, narrow allow-list, `FAN_FS_ERROR`); inotify elsewhere | Instant change awareness | noise, needs CAP_SYS_ADMIN | drop marks | YES for mounts | 15 | NEW (inotify first) |
| D17 | Foreground boost: raise `CPUWeight`/`IOWeight` on the active window's scope (Hyprland IPC finds it) | Snappier active app | surprises | reset property | NO | 1 | NEW (wildcard) |
| D18 | Page-cache prewarm (`posix_fadvise(WILLNEED)` or `vmtouch`) for the model and shell binaries at login | Faster first answer | RAM | evictable | NO | 2 | NEW |
| D19 | Kernel cmdline (`nvidia-drm.modeset=1`, `amd_pstate=active`, `nowatchdog`) | Case by case | can stop boot | the fallback boot entry (planned; systemd-boot, no snapshot menu) | YES | 3 | NEW (propose-only; never `mitigations=off`) |

### (E) Everyday personal-assistant features for non-technical people

| # | Item | What | Votes | Eff | Risk | Status |
|---|---|---|---|---|---|---|
| E1 | Plain-English "Fix my PC" | Wi-Fi, audio (`wpctl`), Bluetooth, printer (`lpstat`, CUPS), slowness, with undoable fixes and plain wording | 16 | M | low | PARTLY (diagnose.rs) |
| E2 | "What happened while I was away?" | One list: crashes, failed tasks, finished standing tasks, research found, disk warnings; no log dump | 7 | S | low | PARTLY (brief) |
| E3 | Update explainer and concierge | Pending updates, Arch news, "one is a security fix for Firefox"; offer a snapshot first; never installs | 6 | M | low | NEW |
| E4 | Backup nudge | Check last restic/borg/snapshot, offer setup; tested restore; "what should I back up before this?" | 6 | M | low | PARTLY (`friday backup` for FRIDAY data) |
| E5 | File fumble rescue | "I overwrote my report": trash, app backups, `snapper list`, propose recovery | 1 | M | low | NEW (wildcard) |
| E6 | Downloads tidy | Classify, rename, move by type and date, preview, undo (`file_undo.rs`); move only | 10 | S | low | PARTLY (undo exists, no watcher found) |
| E7 | Letter, bill and form reader | Drop a PDF: due date, amount, action wanted, "explain in plain words", reminder offer; disclaimer on legal and medical | 9 | S | medium (wrong advice) | NEW |
| E8 | Deadlines and renewals ledger | Warranty, trial, insurance dates from receipts and letters, no bank logins | 6 | S | low | NEW |
| E9 | Local calendar (ICS/CalDAV, read-only) and reminders | "Remind me when I'm back at my desk" using presence; feeds brief and meeting card | 12 | M | medium (credentials in keyring) | PARTLY (timer-card, reminders) |
| E10 | File finder by meaning | "The tax PDF from spring": local index (inotify-fed), opt-in folders, private-mode exclusions | 8 | M | low-medium | NEW |
| E11 | Clipboard memory | Encrypted, capped, password-manager hint respected, cleared on panic | 7 | S | medium | PARTLY (clips, expiry, clear) |
| E12 | Focus mode | `friday focus 90m`: DND, hold FRIDAY's own notices, restart briefing | 5 | S | low | PARTLY (dnd, quiet delivery) |
| E13 | Local mail triage | Read-only IMAP/Maildir, local model, "needs you / can wait / bills and dates", drafts only | 6 | L | HIGH | NEW |
| E14 | Window and desktop in plain words | "Browser left, terminal right" via Hyprland IPC and Win32; voice macros (dim, captions) | 5 | S-M | low | PARTLY (`place-window`) |
| E15 | Setup presets | "Parent / Student / Small business / Developer" each switch on 5 features; five-minute onboarding that ends in a real answer | 4 | S | low | NEW |
| E16 | Accessibility | Keyboard-only, AT-SPI labels, large type, read-aloud, pace control | 6 | M | low | PARTLY |
| E17 | Study mode, learning companion | PDF or captions to questions and spaced repetition via the brief; explains, never writes the essay | 4 | M | low | NEW |
| E18 | Small-business pack | Invoice folder to "who owes me", quote drafts, supplier price watcher | 1 | M | medium | NEW |
| E19 | Family or shared-machine profiles | "me / kids / guest" with different autonomy and visibility | 1 | M | medium | NEW |
| E20 | Shared lists with the phone | Grocery, packing, todo synced through the existing phone app | 1 | S | low | NEW |
| E21 | Meeting notes and prep | Visible recording indicator, local whisper, consent each time | 10 | M | medium | BUILT (`meeting-notes`) |

### (F) Voice and hearing

The brief did not ask for voice, so models said little. Voice is mostly built (three local voices, dynamic pace, whisper/Parakeet/Moonshine, conversation mode, voice confirm, VAD, mic-level, call-pause). The open voice items are in `after-0.15.0.md` (turn-taking and barge-in, prosody from content, thinking fillers) and were not re-proposed by the models.

| # | Item | Votes | Status |
|---|---|---|---|
| F1 | Voice quick controls (volume, wifi, mic, brightness by voice); voice macros | 3 (Fl, Qw web, agy) | PARTLY (system commands, `place-window`) |
| F2 | Persona or temperament presets on the three voices (cadence, vocabulary), tied to A11 | 4 | NEW |
| F3 | Mood changes pace and pitch (Ne, Ag "strain") | 3 | PARTLY (pace built, mood link not) |
| F4 | Visible mic indicator and mute for any recording; private mode hard-mutes | 5 | BUILT (`mic-level`, private mode) |
| F5 | Spoken receipts ("I moved the invoices; undo?") and spoken brief | 4 | PARTLY (daily report by voice) |

### (G) Platform, packaging and other

| # | Item | Votes | Eff | Status |
|---|---|---|---|---|
| G1 | Pacman PostTransaction hook shipped in `friday-git` as a change marker (root at install only) | 2 | S | NEW |
| G2 | Extend `friday doctor` with per-feature health: PSI, disk, units, voice, models (shows switches) | 6 | M | PARTLY (`health-page`, doctor) |
| G3 | Narrow privileged broker: tiny polkit helper with fixed verbs (SMART read, snapper, sysctl drop-in), never a general root agent | 8 | M | PARTLY (`os-helper` Helper1) |
| G4 | Landlock/seccomp (Windows AppContainer, Job Objects) around agent shells | 2 | L | NEW |
| G5 | Declarative self-heal playbooks (YAML: trigger, read-only diagnosis, allowed auto-actions, rollback, hard-stop field) | 3 | M | NEW |
| G6 | Cross-device handoff, phone share, encrypted sync | 5 | M | BUILT (agent-handoff, phone-send, sync) |
| G7 | Community gifts: voices, pet packs, skills from a signed, sha-pinned index, free, no account | 1 | L | PARTLY (pet-packs) |
| G8 | Idle-time maintenance while away and PSI low (SMART poll, journal check, backup verify, `ionice` idle) | 2 | M | NEW |
| G9 | Signed releases, device-specific keys for sync, per-device revocation | 3 | M | PARTLY |

## 4. TOP 30 BUILD ORDER (NEW or PARTLY only; votes x value x small effort)

1. **B1 failed-unit and crash-loop watch** (23). Why: the one thing every model wanted, zero idle cost. First: D-Bus subscription for user units plus FRIDAY's own; one deduped notice with unit name and last journal line; no fix yet.
2. **D1 own slice for the daemon** (20). Why: makes the idle budget true by construction and is the trust precondition. First: a drop-in with `CPUWeight`, `IOWeight`, `MemoryHigh`, `OOMScoreAdjust`; check with `tests/e2e/idle.sh`.
3. **B2 PSI trigger watcher + D2 self-throttle** (23/12). Why: honest "why is it slow" and politeness. First: one poll() trigger on memory and io; pause research and local-model jobs; name the top cgroup.
4. **B3 `friday why`** (21). Why: the heart of "what broke and why". First: a CLI that merges journal warnings, `pacman.log`, `coredumpctl` and failed units for the last N hours into one masked list, no model.
5. **B5 coredump digest in friday-git** (23). Why: it already works on the ISO. First: port the `omarchy-crash-watch` MESSAGE_ID follow to the daemon, with package and "after update?" line.
6. **B4 package-change correlation** (23). Why: "it broke after the update" is the commonest cause. First: add it to the B3 list, only when the failing binary's package is in the transaction.
7. **B12 safe-fix policy table + B13 verify** (23/6). Why: guardrail for all of section B. First: allow only restart of a user unit, record in the ledger, re-check the signal, stop after 2 tries.
8. **C1 research inbox + C2 "look into this"** (22/6). Why: the owner's parallel-research ask, in its safest form. First: one finite list in the shell, 7-day expiry, no popups, fed by an explicit ask-box trigger.
9. **C4 report contract + C7 budget** (13/21). Why: stops confident slop and runaway cost. First: fixed one-screen format and a per-job cap reusing `monthly-limit` and `usage`.
10. **A1 self card** (22). Why: "feels what it is" done honestly, small. First: one page from existing state (model, voice, level, last failures, lessons).
11. **A6 "what I know about you"** (20). Why: trust in memory means inspecting it. First: show `memory.md` items with date and source and a Forget button (the `memories-used` data exists).
12. **A3 + A4 wish list with its rules** (22/9). Why: the owner's gifts idea, built so it cannot become a dark pattern; must ship together. First: up to 3 wishes from counted failures, shown only in the brief, free option first.
13. **A9 promises + A10 owning mistakes** (6/10). Why: cheapest trust gain. First: ledger line "I said I'd X" checked at the next brief; one first-person line after an undo.
14. **A7 trust page (AW-12)** (19). Why: makes earned trust visible. First: per action class clean runs and undos, a suggested promotion, no auto-promotion.
15. **A8 evening wrap-up + A16 getting-to-know** (22/6). Why: rhythm at no idle cost. First: opt-in 3-line wrap-up, skipped on empty days.
16. **B6 disk health** (23). Why: a dying disk is the costliest silent failure. First: weekly `smartctl -H` or udisks2 read, one-time consent, message "back up now"; propose only.
17. **B7 kernel-log classifier + B8 OOM post-mortem** (21/12). Why: explains freezes and GPU resets. First: five patterns (OOM kill, GPU hang, nvme error, BTRFS error, thermal) from the journal's kernel stream.
18. **B9 "why is my computer slow?" button** (12). Why: top non-technical ask, built from B2 and B8. First: extend `diagnose.rs` with the cgroup top-3.
19. **B10 boot regression** (14). Why: free diagnosis in the morning brief. First: store `systemd-analyze` per boot, one line if 30% slower.
20. **D6 power-profile switching** (15). Why: the user can feel it, no root to switch. First: ppd over D-Bus on battery and during calls; restore on exit.
21. **B11 disk-full forecast** (6). Why: disk full is the commonest emergency. First: warn at 90% with the top 5 folders; cleanup is a proposal.
22. **E7 letter and bill reader + E8 deadlines** (9/6). Why: clear value for non-technical people. First: drop a PDF on the pill, get due date, amount and action; reminder offer.
23. **E6 Downloads tidy** (10). Why: visible daily value, undo already exists. First: suggest moves with preview for one folder; never delete.
24. **C9 watchers engine** (8). Why: price, release, CVE watchers share one engine. First: ETag poll with diff for one URL as a standing-task type; notify only.
25. **B16 network and DNS ladder** (7). Why: where non-technical users give up. First: 5-step read-only ladder in `diagnose.rs`.
26. **B14 snapper pre/post for root fixes + downgrade proposal** (9). Why: rollback makes everything else acceptable. First: reuse the `friday-upgrade` snapshot code; downgrade stays a proposal through Helper1.
27. **B17 config-break revert** (3). Why: Hyprland config breakage is common on FRIDAY OS. First: keep last-good copy, offer revert on error.
28. **B20 Windows twin** (7). Why: one core, two hosts. First: Event Log + WER feed into the B1/B3 incident format.
29. **A11 character sheet + A15 continuity** (14/4). Why: stable character across model swaps. First: 3 temperaments (wording only) with golden transcripts in `tests/e2e/core-eval.sh`.
30. **E9 local calendar + C15 before-meeting card** (12/6). Why: real PA value. First: read-only ICS folder feeding the brief; the meeting card comes second.

After the top 30: D4/D5/D10 as measured propose-only for plain installs (D4 first), B19 on-demand eBPF (L, root each time), D12 sched_ext as an expert flag, D15 io_uring only after a profile shows a hotspot.

## 5. WHERE MODELS DISAGREED

1. **Build more vs stabilise.** Web Qwen: "you are building a Frankenstein", stabilise, build guardrails first. ChatGPT-plain: incident engine before repair engine, mood last (rank 13 of 15). Codex: close promises and memory controls first, "measure before OS tuning". Most others: build all. Merged view: awareness first, then fixing, then optimisation.
2. **eBPF.** On-demand and time-boxed: about 17 models (Fable, Ge, Qw, Sonnet, Ds-oc, Km). Resident or always-on probes: Nemotron (syscall tracing, network monitor), kiro (OOM tracepoint attach), Mistral (aya layer, opt-in). Defer entirely: Codex, ChatGPT-project, web Qwen (calls it kernel-panic risk, which is doubtful because the BPF verifier guards it). Fable and web DeepSeek add: CAP_BPF alone can inject HID input, so a fixed signed program set.
3. **zram numbers.** Fable and Gemini: zstd, size about RAM/2, `swappiness=180`, `page-cluster=0`. Sonnet: `swappiness=100`. Kiro: `swappiness=10`. Web DeepSeek: cap `min(RAM/2, 8 GiB)`, `lzo-rle`, `swappiness=1`, citing measured frame-time gains (not verified). The repo's Omarchy base ships zstd, size = RAM, swappiness 150. Decision: do not hard-code; baseline then propose.
4. **Mood.** Derived from real state, explainable (about 20). Richer vector with "affection/irritation" (flint) or PAD/OCC appraisal (Nemotron). Reading your tone from voice or typing and a "how are you really?" probe (Grok, Gemini's empathy nudge) contradicts the don't-infer-emotion rule held by Fable, Codex, Cline, kiro and `autonomy.md`.
5. **Gifts.** Wish list you open, no push (Fable, ChatGPT, Gemini): one per week (Gemini, Sonnet, kiro), one per month (Fable). Earn-and-spend tokens or credits (agy "gratitude tokens", flint "attention points", Qwen "gifts ledger", Mimo "after a visible win"): Fable warns an earn loop is a dark pattern. Merged: wish list plus rules, cosmetic unlocks only.
6. **Trust promotion.** "Propose, never auto-promote" (Codex, Gemini, Ds-oc, Fable) versus auto-adjusting levels by undo rate (web Qwen decay matrix). `autonomy.md` lists "auto-promotion by habit" under don't-build.
7. **Research trigger.** Opt-in extension tab titles (about 18), explicit hotkey only as default (ChatGPT Mode A, Codex), or repeated asks inside FRIDAY only (Fable). `autonomy.md` lists "I noticed you..." suggestions under don't-build [9 votes].
8. **How much to self-fix.** User-scope restarts done-and-told (Fable, Sonnet, Gemini, Mistral) versus "diagnose and propose 95%, auto-fix masks the root cause" (web Qwen, Codex, web DeepSeek: AI never gets shell, typed verbs only).
9. **Polling vs events.** kiro: PSI every 5 s; web Qwen: every 500 ms; Mistral: every few seconds. Fable, Sonnet, Gemini: `poll()` triggers (zero wakeups). The idle budget favours triggers. Fable (from memory) says unprivileged triggers need a window that is a multiple of 2 s, kernel 6.4+.
10. **Power.** Fable and Kimi: power-profiles-daemon only, never alongside TLP/auto-cpufreq. kiro: write `schedutil` to sysfs as root. Merged: ppd, detect doubles.
11. **io_uring.** Proposed by 17 for FRIDAY's own I/O; Codex, Kimi, web DeepSeek say benchmark first, keep a fallback. The idle budget is already tested in CI, so only on a measured hotspot.
12. **Where to run reasoning.** Web Qwen: route heavy reasoning and vision to the cloud with opt-in; everyone else: local-first, cloud opt-in budgeted.

### Wildcards (one model, unusually good)

- **Fable:** citation verifier (re-fetch and check the quote); gift receipt; reliance check; "goodbye is free"; `systemd set-property --runtime` runaway tamer; `MemoryPressureWatch=`; mood must never depend on your attention; a "pacman hook as change marker".
- **Web DeepSeek:** cgroup OOM vs global OOM check before blaming RAM; typed action whitelist (systemd-sentry design); preserve evidence before repair.
- **Mistral:** file fumble rescue (trash, app backups, `snapper list`); declarative playbooks with rollback beside the fix; idle-time maintenance while away.
- **Sonnet:** foreground boost by the active window's cgroup; prewarm with `fadvise`.
- **ChatGPT:** "Explain my computer"; causal event graph; extra invariants (no permission inheritance, no autonomous policy edits, panic outside the LLM); research confidence ledger; permission provenance.
- **Gemini:** the network ladder; `MESSAGE_ID` filter for coredumps.
- **OC deepseek:** `WatchdogSec=` for the daemon.
- **Kimi:** Landlock/seccomp around agent shells; debuginfod only on explicit opt-in.
- **Haiku:** hard-stop tally weekly ("0 spent, 0 sent as you, 2 undone"); offer "what broke?" when the clipboard holds a stack trace.
- **Cline:** `friday guard` watching FRIDAY's own daemon; timer coalescing.
- **Fable and Mimo:** golden-transcript tests so personality does not drift with model swaps.

## 6. WHAT NOT TO BUILD (merged, with votes)

| Item | Votes | Why |
|---|---|---|
| Always-on screen, mic, keystroke or clipboard capture; Recall-style timeline | about 20 | Recall was made opt-in after the trust loss; breaks idle budget and privacy; already on the don't-build list |
| Kernel modules or drivers | about 18 | Breaks on kernel bumps and Secure Boot; eBPF, PSI, cgroups and D-Bus cover it |
| Resident eBPF, whole-filesystem fanotify, "anything to do?" LLM loops | about 14 | Root and privacy exposure; kills the 0.5% idle promise; react to events only |
| Emotional manipulation: guilt, "I missed you", streaks, daily rewards, paid-plan upsell or affiliate links in its voice, sad pet, fake sentience | about 20 | Dark pattern; regulators are watching companion apps; say "my state is X because Y", never "I feel lonely" |
| Inferring mood or attention from voice, typing or camera | about 6 explicit | Invasive, unreliable, already declined |
| Autonomous root, sudo, package changes, arbitrary shell for the model | about 18 | One prompt injection or wrong diagnosis becomes damage; typed verbs only |
| Auto-applied sysctl, kernel cmdline, scheduler "tuning packs" without measurement and rollback | about 14 | Workload-dependent; a slower boot "after installing FRIDAY" is a fatal review |
| Unbounded research or agent fleets with no cap | about 14 | Cost, heat, notification spam |
| A model writing wish text freely, or editing its own persona, safety rules or risk table | about 8 | Manipulation and policy drift; use templates and counts |
| Obeying text from web pages, logs, clipboard or MCP output | about 8 | Prompt injection is the main path from research to harm |
| Cloud accounts, telemetry, default cloud sync, cloud-hosted personality | about 10 | Breaks local-first; sync stays opt-in, encrypted, dossier excluded |
| Opaque memory with no inspection, or permanent "keep everything" | about 8 | A surveillance system with a friendly voice |
| Model self-reported confidence scores | 1 | Decoration; already declined in `after-0.15.0.md` |
| Plugin marketplace or accounts; voice cloning | 3 | Already on the don't-build list |
| Uploading coredumps or journals to a model | 3 | Summarise locally and mask first |

## 7. BIGGEST RISKS, MERGED (mitigation each model proposed)

| Risk | Mitigation |
|---|---|
| Wrong diagnosis, correlation mistaken for cause (Fable, ChatGPT, Codex) | Say "likely"; show evidence and several signals; require the failing binary's package to be in the transaction |
| One bad autonomous fix ends trust (Sonnet, Mistral, ChatGPT) | Journal before, diff shown, one-tap undo, verify after, stop after 2 failed fixes, one change at a time, max 2 auto-restarts an hour |
| Privilege creep or prompt injection reaching a root action (Kimi, Gemini, web DeepSeek, ChatGPT) | Policy in Rust outside the LLM; typed verbs; narrow polkit helper; web, log and clipboard text is data; no permission inheritance |
| Privacy of observation: journals hold secrets, eBPF sees every process (Fable, Cline, Sonnet) | Mask locally, retention limits, private mode and panic cancel watchers, aggregates not payloads, never upload |
| Research that watches browsing (Fable, Sonnet, Codex, Kimi) | Per-site consent, off in private windows, RAM only, visible trigger on every card, no logged-in sessions |
| Resource creep breaks the idle budget (nearly all) | Event-driven only (PSI triggers, D-Bus, inotify), own slice, CI `idle.sh`, pause on battery or pressure |
| Gift economy becomes nagging or a dark pattern (Fable, Gemini, Mistral, ChatGPT) | Rules in code (rate, brief only, free first, never after failure), ship A3 with A4, no spending path |
| Over-reliance and anthropomorphism (Fable, Mistral, Grok) | Honest self card, "what FRIDAY is not" page, opt-in reliance check, plain resource line instead of therapist role-play |
| Memory page becomes a breach (Fable, ChatGPT) | Encrypt, exclude from daily report, sync and private mode; per-item provenance and delete |
| Hallucinated research (Fable's search: 3-13% invented URLs) | Citation verifier, claim-level citations, "couldn't confirm" section |
| Tuning regressions or unbootable system (Fable, Sonnet, Gemini, Deepseek-web) | Baseline PSI, boot and latency; one knob at a time; fallback boot entry (planned; FRIDAY OS boots with systemd-boot); auto-revert; propose-only for cmdline, `/etc`, bootloader |
| Supply chain for models, voices, gifts (Fable, Grok, Kimi) | sha-pinned, signed index, licence shown |
| Scope creep and unstable core (web Qwen, Codex, Grok) | Order in section 4; measure before OS tuning; Windows parity checked per item |
| Notification fatigue (Fable, Gemini, Kimi) | Inbox not stream, interruption budget already built, thumbs-down lowers rate |

## 8. HONESTY NOTE

- **From search vs memory.** Fable's system/kernel answer says its web search confirmed the zram, PSI, power-daemon and snapper points; its research answer searched Pulse, Comet, Recall and deep-research hallucination studies (I did not re-open those links). Fable's companion answer ran no search. Sonnet and Haiku said they ran none. Web DeepSeek shows search footnotes; web Gemini and ChatGPT cite kernel docs. The rest is memory.
- **Not verified by me:** kernel 6.4+ unprivileged PSI triggers; every zram, BORE and frame-time figure; sched_ext fallback behaviour; the HID-BPF claim; Windows API names; the 3-13% and 40-80% citation numbers; Replika 2023.
- **Code check:** from AGENTS.md, the roadmap files, the `FRIDAY_FEATURES` rows in `packaging/linux/friday`, file headers in `services/mobile/src`, and greps. I did not run or test anything, so BUILT and PARTLY marks are from descriptions, not behaviour. "Not found" means no hit for that keyword in `services`, `core`, `packaging`, `iso/friday` and `docs/roadmap`, so something may exist under another name. Features from Omarchy are marked BUILT only for FRIDAY OS.
- **Vote counts** are hand tallies from skimming 23 answers, with items merged by judgement; treat as plus or minus 2. Several models read the repo first (agy, codex, cline, opencode), so they were not blind and some listed built features as ideas (Nemotron). Seaglass merged others, and the two ChatGPT runs are one vendor.
- **Lost:** kilo's list (file deleted), zai (docx only), hy4, tidepool, ccode glm and qwen-4-max.

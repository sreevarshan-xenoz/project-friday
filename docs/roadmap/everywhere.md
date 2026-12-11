# FRIDAY Everywhere: one assistant across your devices

Status: the owner's next plan (2026-12-10), after the queue in progress and a
real-hardware pass. Nothing here is built yet. Source: an outside review of
this repository and `friday-mobile` (ChatGPT, 2026-12-10), kept for its ideas;
the order and the rules below are what we adopt.

## The direction

FRIDAY is one assistant that lives on your devices, not an app installed on
each of them. The PC gives compute, the phone gives mobility and sensors, a
watch gives quick interaction, an always-on machine gives persistence. They
share one identity, one set of goals and one permission model.

Two foundations already exist:

- **project-friday**: reasoning, memory, goals and missions, autonomy and the
  hard stops, system awareness, the desktop shells, the pets.
- **friday-mobile**: pairing, QUIC/iroh transport, remote desktop, window
  borrowing, phone biometrics for Linux approvals, files and clipboard,
  per-device permissions, Home Assistant, an experimental watch app.

The work is connecting them so they feel like one product. These are product
names and boundaries, not new repositories:

| Name | What it is | State |
|---|---|---|
| FRIDAY Core | reasoning, memory, goals, permissions, identity | exists (this repo) |
| FRIDAY OS and desktop | the working environment | exists |
| FRIDAY Mobile | the portable way into all of it | exists (friday-mobile) |
| FRIDAY Link | the shared device link, from friday-mobile's transport | to name and extract |
| FRIDAY Home | an always-on FRIDAY on an old PC or mini PC | new |
| FRIDAY Watch | voice asks, alerts, quick controls | experimental in friday-mobile |
| FRIDAY Web | a small self-hosted page for unfamiliar devices | later |

## Priorities

Scored by value, effort, how much existing code it reuses:

| # | Item | What it means | Score |
|---|---|---|---|
| 1 | Cross-device continuity | a conversation and a project follow you from laptop to phone to desktop, by your choice | 10 |
| 2 | Mission control | start a mission from the phone, see its real progress and evidence, steer it, get its result | 9.7 |
| 3 | FRIDAY Trust | one approval system: phone biometrics, an approval bound to the exact action, device, arguments and expiry, revocation, egress, one emergency stop for every device | 9.6 |
| 4 | Capability routing | paired devices say what they can do; FRIDAY runs a job on the one that can (GPU, on AC power, awake), one coordinator and workers, not a cluster | 9.4 |
| 5 | FRIDAY Home | asks, permitted project knowledge, queued tasks and smart home while the main PC sleeps | 9.1 |
| 6 | Universal workspace | one workspace with a desktop app, a Linux window from another machine and a phone app (window borrowing plus workspace restore) | 9.0 |
| 7 | FRIDAY Flow | cross-device automations FRIDAY can write and explain, inspectable and deterministic | 8.7 |
| 8 | Universal search | files, notes and tasks you allowed, across paired computers | 8.5 |
| 9 | Companion continuity | the pet follows the device you are using, without guilt-tripping you | 8.0 |
| 10 | FRIDAY Watch | from the experimental watch app | 7.0 |
| 11 | FRIDAY Web | a small self-hosted browser page | 6.5 |

## Five narrow contracts

No new orchestration framework and no new transport: friday-mobile's local API
and FRIDAY packets are the start. Each contract gets a spec under `specs/`.

| Contract | Carries |
|---|---|
| Device registry | device id, platform, availability, capabilities, resources (GPU, AC power), protocol version, permissions |
| Session | conversation and project continuity, explicit handoff |
| Task | submit, inspect, pause, cancel, resume, with durable ids |
| Approval | the exact action, target device, arguments, expiry, revocation |
| Event | receipts, notifications, results, state changes |

## The known gap to close first

friday-mobile's `server/src/plugins/friday_ask.rs` runs
`friday-ctl goal --json --new-conversation` for every phone ask, and keeps
unacknowledged answers in memory for 15 minutes (ten per phone), lost on a
restart. Keep isolation as the default and add continuity on purpose:
conversation ids the person picks, opt-in shared thought threads, project
continuation, durable task and result ids, an offline queue with expiry,
private per-device conversations and an explicit handoff.

## Milestones

0. **Prove what exists.** Real-hardware tests, cross-repo compatibility,
   reconnects, first-hour onboarding, permission enforcement. This comes first
   (the owner's hardware pass), because breadth already outruns proof: about 150
   feature switches here and over a thousand open owed checks in friday-mobile.
1. **One FRIDAY experience.** Shared threads, project awareness on the phone,
   durable result delivery, unified approvals.
2. **Mission control** from the phone.
3. **FRIDAY Mesh.** Device registry, capability routing, universal workspace,
   explicit cross-device permissions.
4. **FRIDAY Home.** The always-on node, recovery, backups, a task queue.
5. **Ambient.** Watch, web, companion travel, voice across devices, Flow.

### First milestone: FRIDAY Everywhere (acceptance test)

1. Pair an Android phone with a FRIDAY PC.
2. Start a project conversation on the desktop.
3. Continue the same conversation on the phone.
4. Submit a mission from the phone.
5. See its verified progress remotely.
6. Disconnect and reconnect without duplicating the mission.
7. Approve a privileged step with the phone's biometrics.
8. Receive the mission's artifact on the phone.
9. Go back to the desktop and find the project context restored.
10. Panic, private mode and revoking the device all work.

It counts only when it passes on real Android, Windows and Linux hardware.

## Rules that do not bend

- A model, a mission or the companion can never grant itself a permission.
- An approval covers one exact action on one device until it expires; it is
  never a blanket yes to similar actions.
- Panic and private mode win on every device.
- Zero mandatory subscriptions: your machines, peer-to-peer links, local or
  permitted free models, your disks. Electricity, hardware, relays and any
  paid model you choose are still real costs.
- A subsystem earns its place (AGENTS.md).

## Don't build

A new Android OS, a browser engine, our own hardware, a mandatory cloud, a
second memory system, a plugin marketplace, an agent brain on every device, a
new remote-access protocol.

## Smaller ideas kept for later

Universal handoff and drop, smart clipboard (only what you share), presence
routing, pocket researcher, idea inbox into thought threads, project
briefings, study mode, artifact delivery, device and network doctor, power
coordinator, storage intelligence across machines, remote recovery, update
coordinator, an encrypted vault, a personal notification router, focus across
devices, family spaces, guest access, FRIDAY Moments, living wallpapers tied
to FRIDAY's state, phone-camera vision.

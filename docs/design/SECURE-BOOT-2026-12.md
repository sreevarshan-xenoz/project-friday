# Secure Boot for FRIDAY OS (design note, 2026-12-06)

Status: proposal. Nothing is built. Not tested.

## Why

FRIDAY OS today tells people to turn Secure Boot off (the pinned Omarchy
manual, `02-getting-started.md`; the configurator's dual-boot note). That
blocks anticheat games (Easy Anti-Cheat needs a trusted boot chain), and
Windows setups that require it. Omarchy 4.6 added an opt-in Secure Boot path;
this note says how FRIDAY OS could offer the same, from public descriptions
of 4.6 (not read from its code).

## How Omarchy 4.6 does it (as publicly described)

- Bootloader moves from Limine to systemd-boot, because a Microsoft-signed
  shim only chains to GRUB or systemd-boot.
- Kernel and bootloader are signed with a key Omarchy generates on the machine.
- Setup today: clear the firmware's Secure Boot keys once (removes the
  Microsoft keys), then `omarchy-boot-secure enable` enrolls the owner's keys.
- Later: a Microsoft-signed shim so the BIOS step goes away (still pending).
- Needs x86 + TPM 2.0; hibernation is off while on. Existing installs migrate
  with a trial boot that falls back to the old bootloader.

## Proposal (small version)

1. Opt-in command `friday secure-boot status|enable|disable`, switch
   `secure-boot` (off by default, in the Features page and parity list).
2. `enable` uses `sbctl`: create keys, enroll them (with `--microsoft` kept
   unless the person asks for the strict mode anticheat needs), sign the
   kernel and bootloader, and add a pacman hook that re-signs on every
   kernel or bootloader update. Without the hook the next update bricks boot.
3. Bootloader (owner decision 2026-12-06): switch FRIDAY OS to systemd-boot,
   as Omarchy 4.6 did. One small EFI binary, easy for sbctl to sign and
   re-sign, and the only bootloader besides GRUB a Microsoft-signed shim
   accepts, so the later no-BIOS-step route stays open. GRUB was considered
   and rejected: bigger, more Secure Boot bugs in its history, no gain here.
   Cost: the Limine snapshot menu (limine-snapper, `omarchy-refresh-limine`,
   the pinned Omarchy's entry tool) has to be replaced by systemd-boot
   entries for snapper snapshots; how is not yet worked out. The switch is
   its own change, done and tested in the VM before any signing, and it is
   offered for new installs first; existing installs get a trial boot that
   falls back to Limine.
4. Safety: refuse unless the firmware is in Setup Mode or the person
   confirms; run only on the installed system, never in the live ISO; keep
   the old boot entry until a trial boot succeeds; `disable` restores it.
   This is a boot-chain change, so it always asks (installing / overwriting
   hard stop) and is never done by a goal on its own.
5. Docs: replace "turn Secure Boot off" with "off by default, opt in later",
   and say the strict mode removes the Microsoft keys (some GPU and device
   option ROMs may then fail to load, so keep a recovery USB).

## Left out on purpose

Microsoft shim submission, factory preinstall flow, TPM-sealed disk unlock,
unified kernel image. Each is its own project.

## Exit test

In the QEMU VM with OVMF in Setup Mode: `friday secure-boot enable`,
reboot, `bootctl`/`sbctl status` show signed and enforcing; update the kernel
package and reboot again (hook works); `disable` returns to the old state.
Real hardware and an actual anticheat game: owed to the owner.

## Open questions

- Whether own-key signing is accepted by Epic's anticheat is not known from
  the public notes (they only say the key must be one Epic recognizes).
  Check before promising games.
- How snapper snapshot boot entries work under systemd-boot in the pinned
  Omarchy; this decides how big the bootloader switch is.

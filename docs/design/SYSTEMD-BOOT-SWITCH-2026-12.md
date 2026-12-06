# Switching FRIDAY OS from Limine to systemd-boot: survey (2026-12-06)

Status: survey only. Nothing changed, nothing booted. Written for the Secure Boot
note (`docs/design/SECURE-BOOT-2026-12.md` on `origin/docs/secure-boot-note`).

Legend: **[repo]** read in this checkout, or in the pinned Omarchy
(`0b3f1b7e`, `version` file says `4.0.0.alpha`, staged to a temp dir with
`fetch-omarchy.sh`); **[general]** general knowledge, not checked here.

## Headline: the premise is wrong for the installer

**FRIDAY's installer already installs systemd-boot, not Limine.** [repo] No
installed FRIDAY OS has a Limine bootloader, `limine-*` tools, snapper or a
Btrfs root. The survey of "where Limine is installed" finds only dead Omarchy
code and two stray config files. Existing installs therefore need no migration
and no trial boot. The Secure Boot note's "cost" of replacing the Limine
snapshot menu does not exist. What is left is making the already-present
systemd-boot setup match what `sbctl` needs (section 5).

## 1. Where Limine appears (a) and what is actually live (b)

| # | Where | What it does | Live on an installed FRIDAY OS? |
|---|---|---|---|
| 1 | `iso/friday/airootfs/root/installer:236` `# systemd-boot needs UEFI: stop before touching the disk on a BIOS boot.` | UEFI guard | yes, systemd-boot |
| 2 | `installer:298-299` `parted -s "$TARGET_DISK" mkpart ESP fat32 1MiB 1024MiB` / `set 1 esp on` | erase mode: one 1 GiB FAT32 ESP, `/boot` is the ESP (kernels live on it) | yes |
| 3 | `installer:326-328` `mount -o fmask=0077,dmask=0077 "$BOOT_PART" /mnt/boot` | root-only ESP (bootctl flags a readable random seed) | yes |
| 4 | `installer:1122-1126` `bootctl --path=/mnt/boot install` + `loader.conf` (`default arch.conf`, `timeout 2`) | erase mode bootloader install; no `--variables=no`, so bootctl writes the firmware entry itself | yes |
| 5 | `installer:1150-1155` entry `/mnt/boot/loader/entries/arch.conf`: `linux /vmlinuz-linux`, `initrd /initramfs-linux.img`, `options $ROOT_OPTIONS rw quiet splash ${SERIAL}console=tty1` | the only entry, written once, static (no fallback-initramfs entry, no kernel-install, no hook) | yes |
| 6 | `installer:1131` `sed -i -E '/^HOOKS=\(/ ... s/\b(systemd\|udev)\b/\1 plymouth/ }' /mnt/etc/mkinitcpio.conf` and `:1145` `arch-chroot /mnt mkinitcpio -P` | plymouth in the initramfs, plain mkinitcpio (not UKI, not `limine-mkinitcpio`) | yes |
| 7 | `installer:1136` `friday_add_crypt_hook ... cryptroot` (LUKS) | `encrypt`-style hook, `root=` ends up in `$ROOT_OPTIONS` | yes |
| 8 | `iso/friday/airootfs/etc/limine-entry-tool.d/omarchy-defaults.conf:13` `ENABLE_LIMINE_FALLBACK=yes` (also `:3` cmdline `quiet splash ...`, `:10` `initramfs_async=0`, `:25` `MAX_SNAPSHOT_ENTRIES=6`) | Omarchy's config for `limine-entry-tool` | **no.** The installer copies only skel, sddm, sysctl, fastfetch, plymouth, profile.d (`installer:515-524`); no `limine-entry-tool.d`, no `mkinitcpio.conf.d`. Only `/usr/share/omarchy` is rsynced whole (`installer:513`). The files sit in the live ISO tree and, via the rsync of the live `/etc`, nowhere else |
| 9 | `.../etc/limine-entry-tool.d/omarchy-uki.conf:1` `ENABLE_UKI=yes` | same | no |
| 10 | `.../etc/mkinitcpio.conf.d/omarchy_hooks.conf:1` `HOOKS=(base udev plymouth keyboard ... encrypt filesystems fsck btrfs-overlayfs)` incl. the NVIDIA "drop kms" logic and the vconsole bundling | Omarchy's initramfs hooks, `btrfs-overlayfs` | no (not copied to the target; the installer edits `/etc/mkinitcpio.conf` instead) |
| 11 | Omarchy `bin/omarchy-refresh-limine:14-19` `sudo mv /boot/limine.conf ...; sudo limine-update; sudo limine-snapper-sync` | resets Limine config | no. The installer symlinks every `omarchy*` bin into `/usr/bin` (`installer:506-509`), so the command exists but would fail (no `/boot/limine.conf`). Also called by `omarchy-reinstall-configs:21` |
| 12 | Omarchy `bin/omarchy-snapshot:47` `sudo limine-snapper-restore`; `default/snapper/root`; `install/config/snapper.sh` (`systemctl enable --now snapper-cleanup.timer limine-snapper-sync.service`) | snapshot and restore from the Limine menu | no. `snapper.sh` never runs: FRIDAY does not run Omarchy's `install/`. Root is ext4 (`mkfs.ext4` at `installer:320`), and `snapper` is not in the pacstrap list (`installer:375-`) |
| 13 | Omarchy `bin/omarchy-setup-direct-boot` (efibootmgr entry for "Omarchy" UKI) | direct boot | no (needs the UKI at `EFI/Linux`, which FRIDAY does not build) |
| 14 | Omarchy `bin/omarchy-hibernation-setup:24-25` `omarchy-cmd-missing limine-mkinitcpio` -> `Skipping hibernation setup (requires Limine bootloader)`; `omarchy-hibernation-remove:52`, `omarchy-plymouth-set:69`, `omarchy-refresh-plymouth:9` (`limine-mkinitcpio`) | resume drop-in `/etc/limine-entry-tool.d/resume.conf`, rebuild image | no. Hibernation silently skipped; plymouth set/refresh guarded by `omarchy-cmd-present limine-mkinitcpio`, so they do not rebuild the initramfs on FRIDAY (separate small bug, see section 6, item 1) |
| 15 | Omarchy `bin/omarchy-upgrade-to-quattro` (42 hits), `omarchy-provision-owner` (30), `omarchy-system-factory-reset` (28), `omarchy-provision-owner.service` | quattro upgrade, factory reset, owner provisioning: edit `/boot/limine.conf`, `limine-update` | no (not part of the FRIDAY install flow; grep of the repo outside the pin finds no caller) |
| 16 | Omarchy `install/hardware/apple/fix-t2.sh:29-30` writes `/etc/limine-entry-tool.d/t2-mac.conf` (`intel_iommu=on iommu=pt pm_async=off mem_sleep_default=deep`); `install/hardware/intel/fred.sh:3`, `asus/*` drop-ins; `install/hardware/nvidia.sh` | per-hardware kernel cmdline via Limine drop-ins | no. FRIDAY's installer has no NVIDIA, T2 or hardware step at all (grep of `installer` for `nvidia` only finds the NIM API key, `:867`) |
| 17 | Omarchy tests `test/shell.d/limine-cmdline-migration-test.sh`, `t2-hardware-test.sh`, `nvidia-kms-migration-test.sh`, `snapper-test.sh`; migrations `1786482992`, `1784917531`, `1785944594`, `1786605598` | Omarchy's own checks of #8, #10, #14, #16 | not run by FRIDAY (no `shell.d` reference in `iso/`, `packaging/`, `.github/`) |
| 18 | Omarchy `install/omarchy-other.packages:20-22,41` `limine`, `limine-mkinitcpio-hook`, `limine-snapper-sync`, `snapper` | package list | not used by FRIDAY (its own pacstrap list has none) |
| 19 | Omarchy manual `manual/47-system-snapshots.md:5,19`, `50-dual-boot-install.md:36-38` (`limine-scan`), `02-getting-started.md:7` (turn Secure Boot off) | user docs; shipped inside `/usr/share/omarchy` | stale on FRIDAY (docs say Limine); `limine-scan` does not exist |

Plymouth (`iso/friday/plymouth/`, `installer:526-545`) is bootloader-neutral:
the theme is copied and the `plymouth` hook plus `quiet splash` on the entry do
the work, the same on any loader.

The live ISO itself boots through archiso's own `efiboot/loader/entries/*`
(systemd-boot) and `syslinux/` (BIOS) [repo: `test/checks/installer.sh:156`
reads `efiboot/loader/entries/01-archiso-linux.conf`]; `grub` is in
`packages.x86_64:37`. None of that is Limine.

### Systemd-boot equivalents of the Limine pieces (b)

| Limine piece | systemd-boot equivalent | Status |
|---|---|---|
| `limine-update` / `limine-deploy` (copy loader to ESP) | `bootctl install` (done, `installer:1083,1122`); on package update `bootctl update` via `systemd-boot-update.service` or a pacman hook | install **[repo]**; update not set up (no `systemd-boot-update` anywhere in the repo) |
| `/boot/limine.conf` | `/boot/loader/loader.conf` + `/boot/loader/entries/*.conf` | done, one entry |
| `limine-entry-tool` / `limine-mkinitcpio` (rebuild initramfs and entries on kernel update) | mkinitcpio's own pacman hook (copies `vmlinuz`/initramfs to `/boot` because `/boot` is the ESP) **[general]**; `kernel-install` with `90-loaderentry`/`systemd-boot` plugins if entries should follow kernels | the first is live; kernel-install not used |
| `KERNEL_CMDLINE[default]+=` drop-ins in `/etc/limine-entry-tool.d` | the `options` line of the entry (static file today), or `/etc/kernel/cmdline` if kernel-install or UKI is adopted | static `options` only |
| UKI (`CUSTOM_UKI_NAME`, `EFI/Linux`) | systemd-boot lists UKIs in `EFI/Linux/*.efi` automatically (`ukify`/mkinitcpio `.preset` with `default_uki`) **[general]** | not used; also the natural unit for sbctl signing |
| `ENABLE_LIMINE_FALLBACK` | `EFI/BOOT/BOOTX64.EFI` written by `bootctl install` (it is; the alongside path restores Windows' copy, `installer:1079-1084`); a fallback-initramfs entry for rescue | loader yes; fallback entry no |
| `limine-snapper-sync` (snapshot entries) | none needed today: no snapper, ext4. If Btrfs+snapper is adopted later: systemd-boot cannot read Btrfs, so the kernel must be on the ESP (it is) and a snapshot entry would need `options ... rootflags=subvol=@/.snapshots/N/snapshot` generated by a script run from a snap-pac/pacman hook **[general]**; kernels in the snapshot are not used, so only the root subvolume changes | not applicable now |
| `limine-scan` / `FIND_BOOTLOADERS=yes` | automatic: Windows Boot Manager on the same ESP, other loaders via `bootctl` autoentries **[general]** | see section 3 |
| `BOOT_ORDER`, `timeout`, theme | `loader.conf` `default`/`timeout`/`console-mode`; no theme | done |
| `omarchy-setup-direct-boot` | `bootctl set-default`, or `efibootmgr --loader '\EFI\systemd\systemd-bootx64.efi'` (the alongside path already does this, `installer:1105-1106`) | partly |
| Hibernation resume cmdline | `resume=` / `resume_offset=` in `options` | n/a, hibernation was skipped anyway |
| NVIDIA / T2 / FRED cmdline drop-ins | the same `options` line | FRIDAY has none of these steps |

## 2. Cmdline migration test, NVIDIA kms migration, T2

Omarchy's three tests (item 17 above) check Limine drop-in contents or the
Omarchy `mkinitcpio.conf.d/omarchy_hooks.conf`. They test Omarchy's files as
shipped in `airootfs/etc/`; FRIDAY neither runs them nor installs those files
to the target. Nothing there needs porting for the switch. If NVIDIA, T2 or
FRED cmdline parameters are wanted later, they go into the `options` line;
today the installer has no hardware step, so this is a feature gap, not a
switch task.

## 3. Dual boot with Windows (c)

What the installer does today **[repo]**:

- **Alongside mode** (`configurator:178-243`, `installer:274-300`,
  `friday-tui.sh:380-495`): `friday_disk_scan` looks only at the **chosen
  disk**. It mounts each EFI partition there read-only and prefers the one
  with `EFI/Microsoft/Boot/bootmgfw.efi` (`friday-tui.sh:412-419`). FRIDAY is
  put into free space as a 1 GiB **XBOOTLDR** partition (type
  `bc13c2ff-...`, `friday-tui.sh:369,483`) plus the root; kernels and entries
  live on XBOOTLDR (`/mnt/boot`), and systemd-boot goes onto Windows' ESP
  (`bootctl --esp-path=/mnt/efi --boot-path=/mnt/boot --variables=no install`,
  `installer:1083`). Windows' fallback `BOOTX64.EFI` is restored after
  (`:1079-1084`), a before/after file list of the ESP is checked
  (`:1088-1094`, tested by `install-test.sh:144`), and a firmware entry
  "FRIDAY OS" is created with `efibootmgr` (`:1105`) with `BootOrder` and
  `BootNext` set per `BOOT_DEFAULT` (`:1110-1118`). `bootctl list` showing
  Windows is checked in the VM (`install-test.sh:208`).
- **Erase mode**: one new ESP on the wiped disk; nothing else considered.
- **Windows on another drive**: not handled. The scan sees only the target
  disk, so alongside is refused if that disk has no ESP (`configurator:198`
  `it has no EFI partition to share`); erase mode on a second disk makes its own
  ESP, and systemd-boot there will **not** list the Windows installed on a
  different disk's ESP (**[general]**: it finds Windows Boot Manager only on the
  ESP/XBOOTLDR it was loaded from). The person picks Windows from the firmware
  boot menu (F12). The installer does not say this. `configurator:228-230` only
  warns about BitLocker and Secure Boot.
- **Another Linux's ESP folders** are noted (`others`, `friday-tui.sh:402-407`)
  and its `loader.conf` kept (`installer:1086-1087`).

For the switch this is already the target state: no change in behaviour.

## 4. How the test VM can prove it (d)

Existing harness **[repo]**: `iso/friday/test/run-qemu.sh` (OVMF 4M code and
vars, `:13,129,165`; `--headless --daemon --reset-disk`, SSH port forward,
`vm-control.py`); `iso/friday/test/install-test.sh` (unattended install,
reboot into the disk, ~40 checks, weekly CI `install-test.yml`;
`INSTALL_TEST_ALONGSIDE=1` for the stand-in Windows). Boot-related checks that
exist: `install-test.sh:180` (entry has `quiet splash`, initramfs has the
theme), `:144` (ESP unchanged), `:208` (Windows in `bootctl list`). The host has
`/usr/share/edk2/x64/OVMF_CODE.secboot.4m.fd` and `OVMF_VARS.4m.fd` (listed
2026-12-06), which is what Secure Boot Setup Mode tests need; `run-qemu.sh` uses
the non-secboot code image.

No check proves: a kernel update is bootable, a second entry exists, the loader
binary is updated, or the entry survives `mkinitcpio -P`. These are the gaps
Secure Boot depends on.

## 5. Smallest ordered list of changes (each one commit, with its test)

Because systemd-boot is already in place, "the switch" collapses into a few
hardening steps that Secure Boot needs. Nothing here may touch the host.

| # | Commit | Test |
|---|---|---|
| 1 | `docs: FRIDAY OS boots with systemd-boot` fix the Secure Boot note and R5-0 audit/brainstorm mentions ("Omarchy has snapper+Limine") that imply Limine; say that Omarchy's bundled Limine docs/tools do not apply | `grep -n -i limine docs` reviewed; no code |
| 2 | `fix(iso): drop the unused Limine config from airootfs` remove `airootfs/etc/limine-entry-tool.d/*` (or keep only the cmdline text as a comment in the installer); keep `omarchy_hooks.conf` for now | `bash iso/friday/test/run-checks.sh` (static) green; ISO builds; `install-test.sh` unchanged result |
| 3 | `fix(iso): keep the systemd-boot binary current` enable `systemd-boot-update.service` in the target (or a `bootctl update` pacman hook) in `installer` after `bootctl install`; matters for sbctl re-signing | new check in `install-test.sh`: `systemctl is-enabled systemd-boot-update` on the installed disk; static check in `test/checks/installer.sh` that the installer enables it |
| 4 | `feat(iso): a fallback boot entry` write `arch-fallback.conf` with `/initramfs-linux-fallback.img` next to `arch.conf` (same `$ROOT_OPTIONS`); lowers lockout risk before signing work | VM: `bootctl list` shows two entries; boot the fallback via `efi`/`loader` default change and reach SSH |
| 5 | `test(iso): kernel update stays bootable` in `install-test.sh`: after install, reinstall the `linux` package (or `mkinitcpio -P`), reboot, SSH up, `bootctl status` shows the entry | extend `install-test.sh`; run once in the VM |
| 6 | `test(iso): Secure Boot VM harness` `run-qemu.sh` option for `OVMF_CODE.secboot.4m.fd` plus a vars file in Setup Mode (blank PK); boot the installed disk with Secure Boot on and confirm it refuses unsigned `systemd-bootx64.efi` | a new `--secure-boot` run; expected: firmware refuses, `bootctl` unsigned. This is the base the `sbctl` work in the Secure Boot note builds on |
| 7 | optional later: UKI | only if the owner wants it: `mkinitcpio` preset `default_uki`, `ukify`, entries in `EFI/Linux`. It is the cleanest unit for sbctl but changes how the cmdline is set (`/etc/kernel/cmdline`); its own design |

Not in the list on purpose: a snapshot boot menu. FRIDAY OS has no snapshots
on a boot-visible filesystem (ext4, no snapper), and `friday-upgrade`
(`packaging/linux/upgrade/friday-upgrade:59-60`) only snapshots when `snapper`
and Btrfs are present. If Btrfs+snapper is adopted later, that is its own
design (see the snapshot row in section 1).

## 6. Found on the way (not part of the switch)

1. `omarchy-plymouth-set:69` and `omarchy-refresh-plymouth:9` rebuild the
   initramfs only when `limine-mkinitcpio` exists. On FRIDAY OS it does not, so
   changing the plymouth theme would not rebuild the initramfs. Worth a patch
   in `omarchy-patches/` (`mkinitcpio -P` fallback). Not verified by running it.
2. Omarchy's manual (inside `/usr/share/omarchy/manual`) tells users about
   Limine, `limine-scan` and Direct Boot. Stale on FRIDAY OS.
3. `omarchy_hooks.conf` lists `btrfs-overlayfs`, which is unused on ext4; it
   is also not installed to the target, so harmless.
4. Erase mode runs `bootctl --path=/mnt/boot install` without `--variables=no`
   (alongside passes it), so the firmware entry and boot order are chosen by
   bootctl. Fine for an erased disk, noted for the VM test (#6).

## 7. What I could not determine

- Whether Omarchy 4.6 (the version the Secure Boot note describes) changes any
  of this: the pin is `4.0.0.alpha`, and I did not read 4.6's code.
- How the installed system behaves at runtime: nothing was booted, so "dead
  code" in items 11-18 is from reading the installer (it does not copy or
  call them) and from the absence of `limine*`/`snapper` in its package list,
  not from a run. Checking `ls /boot /etc/limine-entry-tool.d; pacman -Q limine
  snapper` on a VM install would confirm.
- Whether `systemd-boot-update.service` is enabled on installed systems by some
  other package: the repo does not enable it; the Arch `systemd` package ships
  it disabled (general knowledge).
- Real-hardware firmware behaviour for Windows on a second disk, and with
  Secure Boot's Microsoft keys.
- Whether snapshot entries under systemd-boot are wanted at all: no snapshot
  feature exists in FRIDAY OS today.

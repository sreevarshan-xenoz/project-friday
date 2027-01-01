#!/usr/bin/env bash
# Syntax, permissions and required files in the ISO profile.
source "$(dirname "$0")/lib.sh"

echo "shell scripts parse"
for f in "$AIROOTFS/root/configurator" "$AIROOTFS/root/installer" "$AIROOTFS/root/friday-tui.sh" \
         "$REPO_ROOT/packaging/linux/friday" "$PROFILE_DIR/build-iso.sh" \
         "$PROFILE_DIR/test/run-qemu.sh"; do
  expect "bash -n ${f#"$REPO_ROOT"/}" bash -n "$f"
done
QEMU_SH="$PROFILE_DIR/test/run-qemu.sh"
if grep -qF -- '--secure-boot)' "$QEMU_SH" && grep -qF 'OVMF_CODE.secboot.4m.fd' "$QEMU_SH"; then pass "run-qemu.sh has --secure-boot with the secboot firmware"; else fail "run-qemu.sh lacks --secure-boot or the secboot firmware"; fi
if need zsh; then
  expect "zsh -n _friday completion" zsh -n "$REPO_ROOT/packaging/linux/_friday"
else skip "zsh completion syntax (no zsh)"; fi

echo "FRIDAY Settings covers the commands (docs/SETTINGS-PAGES.md)"
SETTINGS_QML=$(cat "$REPO_ROOT"/packaging/linux/shell/settings/*.qml)
for need in '"voice", "speak"' '"say"' '"screen-text"' '"app-context"' '"sent"' '"forget"' '"setup-ai"' '"free-models-train", "status"' \
            '"desktop", "status"' '"tasks", "status"' '"phone", "status"' '"face", "status"' '"helper", "status"' '"doctor"' '"report"' '"daemon", "restart"' 'friday connect' 'friday private' '"feature", "list"' '"autonomy", "status"' \
            '"reflex", "list", "--json"' '"reflex", "source", "list", "--json"' '"digest", "status"' '"wallpaper", "engine", "status"' '"wallpaper", "engine", "skwd"' '"wallpaper", "engine", "swaybg"' '"wallpaper", "pick"'; do
  if grep -qF -- "$need" <<<"$SETTINGS_QML"; then pass "Settings uses $need"; else fail "no FRIDAY Settings page uses $need"; fi
done
# Pairing a phone starts a server that lets it control this computer: the page
# runs `phone on --yes` only from its confirmation card, after showing what it allows.
PERM="$REPO_ROOT/packaging/linux/shell/settings/PermissionsPage.qml"
if [[ "$(grep -c 'phoneOn.run()' "$PERM")" == 1 ]] && grep 'phoneOn.run()' "$PERM" | grep -q 'confirmingPhone = false'; then
  pass "Settings runs 'phone on' only from its confirmation card"
else fail "Settings may run 'phone on' without the confirmation card"; fi
for page in Home AI Voice Permissions Privacy Features Health Accessibility Appearance Reflexes; do
  [[ -f "$REPO_ROOT/packaging/linux/shell/settings/${page}Page.qml" ]] && pass "page file $page" || fail "missing ${page}Page.qml"
done
# The Reflexes page: every `friday reflex` and `friday digest` word it runs is in the CLI, and it
# runs only commands that narrow. Turning a rule or a switch on, removing a rule and adding a
# source open a terminal (Terminal.qml), where friday-ctl's person-at-a-terminal guard decides.
RPAGE="$REPO_ROOT/packaging/linux/shell/settings/ReflexesPage.qml"
CLI_REFLEX=$(sed -n '/^friday_reflex() {/,/^}/p' "$REPO_ROOT/packaging/linux/friday")
CLI_DIGEST=$(sed -n '/^friday_digest() {/,/^}/p' "$REPO_ROOT/packaging/linux/friday")
for v in $(grep -oE '"reflex", "[a-z-]+"' "$RPAGE" | sed 's/.*, "//; s/"//' | sort -u); do
  if grep -qE "(^|[[:space:]|])$v([|)]|\$)" <<<"$CLI_REFLEX"; then pass "the Reflexes page's 'reflex $v' is a CLI word"; else fail "the Reflexes page runs 'reflex $v', which the CLI lacks"; fi
done
for v in $(grep -oE '"digest", "[a-z-]+"' "$RPAGE" | sed 's/.*, "//; s/"//' | sort -u); do
  if grep -qE "(^|[[:space:]|])$v(:[0-9]|[|)])" <<<"$CLI_DIGEST"; then pass "the Reflexes page's 'digest $v' is a CLI word"; else fail "the Reflexes page runs 'digest $v', which the CLI lacks"; fi
done
widen=$(grep -nE 'act\.args = \["reflex", ("(enable|remove|add|on)"|"goals", "on"|"source", "forge", "every"|"source", "files", "add")|act\.args = \["digest", "on"|onArgs: \["' "$RPAGE" || true)
if [[ -z "$widen" ]]; then pass "the Reflexes page runs no command that widens (they open a terminal)"; else fail "the Reflexes page runs a widening command itself: $widen"; fi
grep -qF 'terminalOnArgs: ["reflex", "on"]' "$RPAGE" && grep -qF 'terminalOnArgs: ["reflex", "goals", "on"]' "$RPAGE" && grep -qF 'terminalOnArgs: ["digest", "on"]' "$RPAGE" \
  && pass "the Reflexes page turns reflexes, goals and the digest on only in a terminal" || fail "the Reflexes page may turn a switch on without a terminal"
grep -qF -- "Health & updates" "$REPO_ROOT/windows-tray/FridayTray/Fluent/SettingsWindow.xaml.cs" && pass "Windows has the Health & updates page" || fail "Windows lacks the Health & updates page"

echo "the Windows desktop pet (switch desktop-pet)"
WT="$REPO_ROOT/windows-tray/FridayTray"
for sheet in idle think happy; do
  if cmp -s "$WT/Fluent/Pets/cookie/$sheet.png" "$REPO_ROOT/packaging/linux/shell/pets/cookie/$sheet.png"; then pass "the Windows pet's $sheet sheet is FRIDAY Shell's Cookie sheet"; else fail "the Windows pet's $sheet sheet is missing or differs from packaging/linux/shell/pets/cookie/$sheet.png"; fi
done
contains "the tray exe carries the pet's sprites (so the MSI ships them)" "$(cat "$WT/FridayTray.csproj")" '<Resource Include="Fluent\Pets\cookie\**\*.png" />'
contains "the pet window never takes focus" "$(cat "$WT/Fluent/PetWindow.cs")" 'Native.WS_EX_NOACTIVATE'
contains "the pet window is not activated when shown" "$(cat "$WT/Fluent/PetWindow.cs")" 'ShowActivated = false'
contains "the pet window has no taskbar entry" "$(cat "$WT/Fluent/PetWindow.cs")" 'ShowInTaskbar = false'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$WT/PetHost.cs" "$WT/Fluent/PetWindow.cs"; then fail "the Windows pet adds a timer or polling loop (it must ride the tray's status timer)"; else pass "the Windows pet adds no timer or loop of its own"; fi
contains "the tray's status timer drives the pet" "$(sed -n '/private void UpdateStatus/,/^    }/p' "$WT/TrayContext.cs")" '_pet.Refresh(state)'
contains "the pet is in --screenshots" "$(cat "$WT/Screenshots.cs")" 'SamplePet'
contains "Settings can turn the pet on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or DesktopPet.SwitchName'

echo "the Windows pet's failure mark, why card and ring (switch pet-ring)"
CORE="$REPO_ROOT/windows-tray/FridayTray.Core"
contains "the switch is the Linux one: pet-ring, off until its flag file exists" "$(cat "$CORE/PetRing.cs")" 'public const string SwitchName = "pet-ring";'
contains "pet-ring is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-ring",'
contains "Settings can turn pet-ring on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or PetRing.SwitchName'
for line in "That didn't finish" "That didn't finish, and there is nothing more to say about why. Try again." "What's on screen" "Summarise selection" "What is on my screen, in short?" "Summarise this in a few sentences."; do
  contains "the Windows pet says '$line' as FRIDAY Shell does" "$(cat "$CORE/PetRing.cs")" "$line"
  contains "FRIDAY Shell's pet says '$line' too" "$(cat "$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml" "$REPO_ROOT/packaging/linux/friday-link/PetWhyCard.qml")" "$line"
done
contains "the why text is what friday-ctl fix-it says" "$(cat "$WT/PetHost.cs")" '["fix-it"]'
contains "fix-it runs when the card opens, from ToggleWhy only" "$(sed -n '/private void ToggleWhy/,/^    }/p' "$WT/PetHost.cs")" 'ReadWhyAsync(card)'
contains "a failure's mark is judged by the pet's own rules (fail, error, abort; not cancel)" "$(cat "$CORE/PetRing.cs")" '"fail|error|abort"'
contains "the pet's menu runs nothing when it opens (a line runs on its own click)" "$(cat "$WT/Fluent/PetMenuWindow.cs")" 'b.Click += (_, _) => { Close(); run(id); };'
contains "the tray's status timer carries the mark too (the same Refresh)" "$(cat "$WT/PetHost.cs")" '_fail.Update('
contains "the failure mark, why card and ring are in --screenshots" "$(cat "$WT/Screenshots.cs")" '"pet-fail"'
contains "the why card is in --screenshots" "$(cat "$WT/Screenshots.cs")" '"pet-why"'
contains "the ring is in --screenshots" "$(cat "$WT/Screenshots.cs")" '"pet-ring"'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$WT/Fluent/PetWhyWindow.cs" "$WT/Fluent/PetMenuWindow.cs" "$CORE/PetRing.cs"; then fail "the pet's cards or rules add a timer or polling loop"; else pass "the pet's cards and rules add no timer or loop"; fi

echo "the Windows pet's typed box and hold-to-talk (switch pet-bubble)"
contains "the switch is the Linux one: pet-bubble, off until its flag file exists" "$(cat "$CORE/PetBubble.cs")" 'public const string SwitchName = "pet-bubble";'
contains "pet-bubble is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-bubble",'
contains "Settings can turn pet-bubble on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or PetBubble.SwitchName'
for line in 'Ask FRIDAY…' 'Ask FRIDAY' 'Listening'; do
  contains "the Windows pet says '$line' as FRIDAY Shell does" "$(cat "$CORE/PetBubble.cs")" "\"$line\""
  contains "FRIDAY Shell's pet says '$line' too" "$(cat "$REPO_ROOT/packaging/linux/friday-link/PetAskBox.qml")" "\"$line\""
done
contains "a long press waits the hold on Win+Y (0.4 s), the pet's Linux press" "$(cat "$CORE/PetBubble.cs")" 'public static TimeSpan HoldTime => Listening.HoldDelay;'
contains "the hold time is FRIDAY Shell's 400 ms" "$(cat "$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml")" 'interval: pet.bubbleOn ? 400 : 600'
# The ask routes: a click, a Retry, the ring's two lines and the typed box: five, each a click or an Enter.
n=$(grep -E '\b_(ask|send)\(' "$WT/PetHost.cs" | grep -vcE '^ *//' || true)
[[ "$n" == 5 ]] && pass "an ask starts in five places only on the Windows pet, each a click or an Enter: the pet click, Retry, the ring's two lines and the typed box ($n)" || fail "an unexpected ask route in PetHost.cs ($n)"
contains "Enter asks through the ask box's own path (AskAsync's typed question)" "$(sed -n '/private async Task AskFromPetAsync/,/^    }/p' "$WT/TrayContext.cs")" 'AskAsync(kind, prefill: prefill, typed: typed)'
contains "an empty box sends nothing" "$(cat "$WT/Fluent/PetAskWindow.cs")" 'PetBubble.Question(_input.Text) is not { } question'
contains "the box closes on Esc, a click away and the corner button (CardWindow's Esc, Deactivated)" "$(cat "$WT/Fluent/PetAskWindow.cs")" 'Deactivated += (_, _) => { if (!closing) Close(); };'
contains "the pet's window still never takes focus (the box is its own window)" "$(cat "$WT/Fluent/PetWindow.cs")" 'Native.WS_EX_NOACTIVATE'
# The listening is Win+Y's: one place starts `friday-ctl listen hold`, and both holds go through it.
[[ "$(grep -c 'psi.ArgumentList.Add("hold")' "$WT/TrayContext.cs")" == 1 ]] && pass "friday-ctl listen hold starts in one place only (TalkAsync)" || fail "friday-ctl listen hold starts in more than one place"
contains "Win+Y's hold goes through TalkAsync" "$(sed -n '/private async Task AskOrTalkAsync/,/^    }/p' "$WT/TrayContext.cs")" 'TalkAsync(AskKeyHeld,'
contains "the pet's hold goes through TalkAsync" "$(sed -n '/private async Task PetPressAsync/,/^    }/p' "$WT/TrayContext.cs")" 'TalkAsync(_pet.TalkHeld, _pet.TalkDiscard,'
contains "a thrown-away talk kills the listener and asks nothing" "$(sed -n '/private async Task TalkAsync/,/^    }/p' "$WT/TrayContext.cs")" 'if (discard.IsCancellationRequested)'
contains "the pet is told when the tray quits and the listener is killed" "$(sed -n '/protected override void ExitThreadCore/,/^    }/p' "$WT/TrayContext.cs")" '_pet.Shutdown();'
contains "the listener is killed on quit too" "$(sed -n '/protected override void ExitThreadCore/,/^    }/p' "$WT/TrayContext.cs")" 'talker.Kill(entireProcessTree: true)'
for end in Release Timeout Escape Private Panic SwitchOff Hidden Locked TrayExit SecondPress; do
  contains "a talk can end by $end" "$(cat "$CORE/PetBubble.cs")" "$end"
done
contains "the pet's hold watches the button and Esc on every turn of the tray's hold loop" "$(sed -n '/public bool TalkHeld/,/^    }/p' "$WT/PetHost.cs")" 'PetWindow.ButtonDown(), (Native.GetAsyncKeyState(0x1B)'
contains "the hold looks at private mode, panic and the switches while it runs" "$(sed -n '/public bool TalkHeld/,/^    }/p' "$WT/PetHost.cs")" 'PetBubble.Blocker('
contains "the pet's status tick ends a hold when the pet hides or a switch goes" "$(sed -n '/private void Apply/,/^    }/p' "$WT/PetHost.cs")" 'EndHold(blocked)'
contains "closing the pet window (switch off, tray) ends a hold" "$(sed -n '/private void Close()/,/^    }/p' "$WT/PetHost.cs")" 'EndHold(PetHoldEnd.SwitchOff)'
contains "the lock screen hides the pet and so ends a hold (the same Apply)" "$(sed -n '/private void OnSession/,/^    }/p' "$WT/PetHost.cs")" 'Apply()'
contains "a second press ends a hold" "$(sed -n '/private void Pressed/,/^    }/p' "$WT/PetHost.cs")" 'EndHold(PetHoldEnd.SecondPress)'
contains "letting go over the pet ends a hold at once" "$(cat "$WT/PetHost.cs")" '_window.Released += () => EndHold(PetHoldEnd.Release);'
contains "private mode and panic refuse to start a talk" "$(sed -n '/public PetTalkStart TalkStart/,/^    }/p' "$WT/PetHost.cs")" 'PetBubble.Blocker('
contains "a talk is not started without the switch, hold-to-talk and voice set up (the gate)" "$(sed -n '/public PetTalkStart TalkStart/,/^    }/p' "$WT/PetHost.cs")" 'PetBubble.Gate(bubble, AppSettings.FeatureOn(env, "hold-to-talk"), Listening.Installed('
contains "the listening pet is in --screenshots" "$(cat "$WT/Screenshots.cs")" '"pet-listening"'
contains "the typed box is in --screenshots" "$(cat "$WT/Screenshots.cs")" '"pet-bubble"'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$WT/Fluent/PetAskWindow.cs" "$CORE/PetBubble.cs"; then fail "the pet's typed box or hold rules add a timer or polling loop"; else pass "the pet's typed box and hold rules add no timer or loop (the tray's own hold loop does the waiting)"; fi

echo "the Windows pet lives (switch pet-living)"
LP="$CORE/PetLiving.cs"
PETQ="$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml"
contains "the switch is the Linux one: pet-living, off until its flag file exists" "$(cat "$LP")" 'public const string SwitchName = "pet-living";'
contains "pet-living is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-living",'
contains "Settings can turn pet-living on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or PetLiving.SwitchName'
# Sprites: only FRIDAY Shell's own files, byte for byte, and nothing else in the folder.
for sheet in walk dance stretch play sleep baby/idle; do
  if cmp -s "$WT/Fluent/Pets/cookie/$sheet.png" "$REPO_ROOT/packaging/linux/shell/pets/cookie/$sheet.png"; then pass "the Windows pet's $sheet sheet is FRIDAY Shell's Cookie sheet"; else fail "the Windows pet's $sheet sheet is missing or differs from packaging/linux/shell/pets/cookie/$sheet.png"; fi
done
extra=0
while IFS= read -r f; do
  rel="${f#"$WT/Fluent/Pets/"}"
  cmp -s "$f" "$REPO_ROOT/packaging/linux/shell/pets/$rel" || { extra=1; fail "the Windows pet has a picture of its own: $rel (reuse FRIDAY Shell's, add no art)"; }
done < <(find "$WT/Fluent/Pets" -type f)
[[ $extra == 0 ]] && pass "every picture in the Windows pet's folder is a copy of FRIDAY Shell's (no new art)"
missing=0
for sheet in $( { sed -n '/public string Sheet =>/,/};/p' "$LP"; grep -E '^        \["' "$LP"; } | grep -oE '"[a-z]+(/[a-z]+)?"' | tr -d '"' | sort -u); do
  [[ -f "$WT/Fluent/Pets/cookie/$sheet.png" ]] || { missing=1; fail "PetLiving.cs names a sheet that is not embedded: $sheet"; }
done
[[ $missing == 0 ]] && pass "every sheet PetLiving.cs names is in the exe's pet folder"
# The geometry table is Shell's, line for line.
geoms=$(sed -n '/readonly property var geoms/,/^  })/p' "$PETQ")
n=0; ok=1
while IFS= read -r l; do
  if [[ $l =~ \"([a-z/]+)\":\ \{\ w:\ ([0-9]+),\ h:\ ([0-9]+),\ ox:\ (-?[0-9]+),\ oy:\ (-?[0-9]+)\ \} ]]; then
    n=$((n+1))
    want="[\"${BASH_REMATCH[1]}\"] = new(${BASH_REMATCH[2]}, ${BASH_REMATCH[3]}, ${BASH_REMATCH[4]}, ${BASH_REMATCH[5]}),"
    grep -qF -- "$want" "$LP" || { ok=0; fail "the Windows geometry table lacks Shell's line: $want"; }
  fi
done <<<"$geoms"
[[ $n == 6 && $ok == 1 && "$(grep -cE '^        \["[a-z/]+"\] = new\(' "$LP")" == 6 ]] && pass "the Windows pet's geometry table (6 cells) equals FRIDAY Shell's, line for line" || fail "the Windows geometry table differs from Shell's ($n of Shell's lines read)"
contains "the plain cell is Shell's 160 px square" "$(cat "$PETQ")" 'readonly property var std: ({ w: 160, h: 160, ox: 0, oy: 0 })'
contains "so is the Windows one" "$(cat "$LP")" 'Std = new(160, 160, 0, 0)'
for pair in 'babyClosed: 44@@BabyClosed = 44' 'babyK: 0.72@@BabyK = 0.72' 'walkMax: 130@@WalkMax = 130' '? 186 - 110 : 54@@ScarfXRight = 54, ScarfXLeft = 186 - 110' 'y: hit.y + 88 * pet.k@@ScarfY = 88' 'width: 56 * pet.k@@ScarfW = 56' 'height: 34 * pet.k@@ScarfH = 34' '8.9@@BabyShift = 8.9' '95.7@@BabyMiddle = 95.7' '(pet.flip ? 186 -@@Mirror = 186' 'interval: 45000@@TickEvery = TimeSpan.FromSeconds(45)' 'Date.now() + 1800000@@StayAwake = TimeSpan.FromMinutes(30)' 'interval: 1800000@@WakeEvery = TimeSpan.FromMinutes(30)' 'timeout: 600@@AwayAfter = TimeSpan.FromMinutes(10)' 'h >= 23 || h < 7@@h >= 23 || h < 7' 'pet.mood === "sleepy"@@Mood == "sleepy"' 'path > 260@@_path > 260' 'now - since > 1500@@TotalMilliseconds > 1500' 'now - lastPet > 20000@@TotalMilliseconds > 20000'; do
  q="${pair%%@@*}"; w="${pair#*@@}"
  if grep -qF -- "$q" "$PETQ" && grep -qF -- "$w" "$LP"; then pass "Shell and Windows agree: $w"; else fail "Shell ('$q') and Windows ('$w') disagree or lack it"; fi
done
# The scarf: the same colours and the same shapes (Shell's cell numbers) as Shell's own drawing.
for c in $(sed -n '/id: scarfItem/,/^  }/p' "$PETQ" | grep -oE '#[0-9a-f]{6}' | sort -u); do
  contains "the Windows scarf uses Shell's colour $c" "$(cat "$WT/Fluent/PetWindow.cs")" "$c"
done
contains "the Windows scarf's band is Shell's (a smile curve, 4 thick at the ends)" "$(cat "$WT/Fluent/PetWindow.cs")" 'M1,3 Q28,15 55,3 L54,7 Q28,23 2,7 L1,3 Z'
contains "and its tail" "$(cat "$WT/Fluent/PetWindow.cs")" 'M8,10 L19,11 L16.5,25 Q11.5,31 7.5,24 L8,10 Z'
contains "and its underside line" "$(cat "$WT/Fluent/PetWindow.cs")" 'M4,7.2 Q28,21.5 52,7.2'
contains "and its knot" "$(cat "$WT/Fluent/PetWindow.cs")" 'M8.5,8.5 A5.5,4 0 0 1 19.5,8.5 A5.5,4 0 0 1 8.5,8.5 Z'
for p in 'startX: 8; startY: 10' 'PathLine { x: 19; y: 11 }' 'PathQuad { x: 7.5; y: 24; controlX: 11.5; controlY: 31 }' 'startX: 1; startY: 3' 'PathQuad { x: 55; y: 3; controlX: 28; controlY: 15 }' 'PathQuad { x: 2; y: 7; controlX: 28; controlY: 23 }' 'PathQuad { x: 52; y: 7.2; controlX: 28; controlY: 21.5 }' 'PathArc { x: 19.5; y: 8.5; radiusX: 5.5; radiusY: 4'; do
  contains "Shell's scarf still has: $p" "$(sed -n '/id: scarfItem/,/^  }/p' "$PETQ")" "$p"
done
# The engine's numbers the pet's words and tests rely on.
for c in 'TEEN_BOND: i32 = 50' 'PLAY_BOND: i32 = 55' 'STRETCH_BOND: i32 = 65' 'DANCE_BOND: i32 = 75' 'SCARF_BOND: i32 = 90'; do
  contains "the engine still has $c (the Windows pet plays what it is told: tricks are gated there)" "$(cat "$REPO_ROOT/services/mobile/src/pet_life.rs")" "$c"
done
# Where it runs: the tray's status tick and friday-ctl, with no timer or loop of its own.
contains "the living pet rides the same status tick (Apply, from the tray's Refresh)" "$(sed -n '/private void Apply/,/^    }/p' "$WT/PetHost.cs")" 'Live(pose, around)'
contains "the living pet is told the idle time by Windows, once a tick (GetLastInputInfo), not by a hook" "$(sed -n '/private void Live/,/^    }/p' "$WT/PetHost.cs")" 'Native.IdleMilliseconds()'
contains "the stage and tricks come from friday-ctl pet (wake, and touch cheer or pet)" "$(cat "$WT/PetHost.cs")" 'RunLifeAsync(["wake"])'
contains "the idle roll is friday-ctl pet act, with walk only when one is possible now (Shell's rule)" "$(sed -n '/private async Task RunActAsync/,/^    }/p' "$WT/PetHost.cs")" '["pet", "act", "walk"] : ["pet", "act"]'
contains "Shell asks the same" "$(cat "$PETQ")" 'actCmd.command = ["friday-ctl", "pet", "act"].concat(pet.canWalk ? ["walk"] : []);'
contains "a good answer is a cheer touch, as in Shell" "$(sed -n '/private void Live/,/^    }/p' "$WT/PetHost.cs")" '"cheer"'
contains "Shell's good answer is a cheer touch" "$(cat "$PETQ")" 'pet.life(["touch", pet.lively ? "cheer" : "ask"])'
contains "a stroke is a pet touch, as in Shell" "$(cat "$WT/PetHost.cs")" 'RunLifeAsync(["touch", "pet"])'
contains "Shell's stroke is a pet touch" "$(cat "$PETQ")" 'pet.life(["touch", "pet"]);'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$LP" "$WT/PetHost.cs" "$WT/Fluent/PetWindow.cs"; then fail "the living pet adds a timer or polling loop (it must ride the tray's status timer)"; else pass "the living pet adds no timer or loop of its own (the status tick, and two animations only while a move plays)"; fi
[[ "$(grep -c 'BeginAnimation(ImageBrush.ViewboxProperty, move)' "$WT/Fluent/PetWindow.cs")" == 2 ]] && pass "the sprite sheet is stepped by one keyframe animation per drawing path (the old pose and the look)" || fail "the pet's sheet animation count changed"
# Etiquette: inert in all of these.
contains "calm is hidden-or-not plus card, listening and drag" "$(cat "$LP")" 'DesktopPet.Visible(s) && !cardOpen && !listening && !dragging'
contains "the host asks calm with the open cards, the hold and the drag" "$(sed -n '/private void Live/,/^    }/p' "$WT/PetHost.cs")" 'PetLiving.Calm(around, CardOpen, _hold.Active, _window!.Dragging)'
contains "a hidden pet (private mode, panic, full screen, locked, sent away) stops its move" "$(sed -n '/private void Apply/,/^    }/p' "$WT/PetHost.cs")" '_life.End();'
[[ "$(grep -c 'HoldStill();' "$WT/PetHost.cs")" == 8 ]] && pass "the typed box, the why card, the ring, a listening, a held approval and its card, a drop's card and the den each hold the pet still (8 places)" || fail "HoldStill is not called by the box, the card, the ring, the listening, a held approval and its card, a drop's card and the den"
contains "a drag stops the move first" "$(cat "$WT/PetHost.cs")" '_window.DragStarted += _life.End;'
contains "the window stops its move before a drag (the pet never moves while it is dragged)" "$(cat "$WT/Fluent/PetWindow.cs")" 'DragStarted?.Invoke();
        StopMoving();'
contains "the pointer arriving stops a walk, as in Shell" "$(cat "$WT/PetHost.cs")" '_window.MouseEnter += (_, _) => { if (_life.Move == PetMove.Walk)'
contains "the cards follow the walked pet (Beside uses where it is drawn)" "$(sed -n '/public void Beside/,/^    }/p' "$WT/Fluent/PetWindow.cs")" 'var petLeft = Left + OffX - WalkX;'
contains "reduced motion draws still frames (Windows' animations off)" "$(cat "$WT/Fluent/PetWindow.cs")" '!look.Playing || !SystemParameters.ClientAreaAnimation'
contains "UI Automation sees the sprite (a Label with its name) and what it is doing (the sheet, which way it faces, the scarf)" "$(cat "$WT/Fluent/PetWindow.cs")" 'AutomationProperties.SetItemStatus(_sprite, look.Sheet'
contains "the five living pets are in --screenshots" "$(cat "$WT/Screenshots.cs")" '"pet-baby"'
for name in pet-teen pet-sleep pet-walk pet-scarf; do contains "$name is in --screenshots" "$(cat "$WT/Screenshots.cs")" "\"$name\""; done
for w in 'Windows has no pet life' 'the living Cookie (baby and teen, sleep, walks)'; do
  if grep -qF -- "$w" "$REPO_ROOT/docs/USING.md"; then fail "docs/USING.md still says the Windows pet has no life ('$w')"; else pass "docs/USING.md no longer says '$w'"; fi
done

echo "the Windows pet holds an approval and has a private pose (switches pet-approvals, pet-etiquette)"
PA="$CORE/PetApprovals.cs"
PE="$CORE/PetEtiquette.cs"
PAW="$WT/Fluent/PetApprovalWindow.cs"
contains "the switch is the Linux one: pet-approvals, off until its flag file exists" "$(cat "$PA")" 'public const string SwitchName = "pet-approvals";'
contains "pet-approvals is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-approvals",'
contains "Settings can turn pet-approvals on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or PetApprovals.SwitchName'
contains "the switch is the Linux one: pet-etiquette, off until its flag file exists" "$(cat "$PE")" 'public const string SwitchName = "pet-etiquette";'
contains "pet-etiquette is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-etiquette",'
contains "Settings can turn pet-etiquette on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or PetEtiquette.SwitchName'
for line in "Hold for one second to approve" "Hold Yes for one second to approve. Esc closes this and decides nothing." "More below: scroll to read all of it" "FRIDAY is waiting for your OK: " "Approval waiting: " "Delete or overwrite" "Install or sudo" "Send as you" "Asks first"; do
  contains "the Windows pet says '$line' as FRIDAY Shell does" "$(cat "$PA")" "$line"
  contains "FRIDAY Shell's pet says '$line' too" "$(cat "$PETQ")" "$line"
done
contains "the Windows pet says 'Private mode is on' as FRIDAY Shell does" "$(cat "$PE")" '"Private mode is on"'
contains "FRIDAY Shell's pet says 'Private mode is on' too" "$(cat "$PETQ")" 'Accessible.name: "Private mode is on"'
contains "Yes is greyed for Shell's 600 ms" "$(cat "$PETQ")" 'interval: 600'
contains "and the Windows card's is 600 ms" "$(cat "$PA")" 'ArmAfter = TimeSpan.FromMilliseconds(600)'
contains "Yes is held for Shell's one second" "$(cat "$PETQ")" 'readonly property int holdMs: 1000'
contains "and the Windows hold is one second" "$(cat "$PA")" 'HoldFor = TimeSpan.FromMilliseconds(1000)'
contains "Shell's private pose is Cookie's frame 20, and the baby's 44" "$(cat "$PETQ")" 'closedFrame: ({ cookie: 20'
contains "and the Windows pose is frame 20" "$(cat "$PE")" 'ClosedFrame = 20'
contains "Shell's baby frame is 44 (BabyClosed = 44 is checked against it above)" "$(cat "$PETQ")" 'babyClosed: 44'
contains "Shell dims the private pose to 0.55" "$(cat "$PETQ")" 'opacity: pet.priv ? 0.55'
contains "and so does the Windows pose" "$(cat "$PE")" 'Dim = 0.55'
contains "Shell's pose is private mode itself, with or without pet-etiquette" "$(cat "$PETQ")" 'readonly property bool priv: Friday.privateMode'
contains "the Windows pose needs the switch (without it the Windows pet steps aside in private mode)" "$(cat "$PE")" 'switchOn && s.SwitchOn && s.Private && !s.Panicked'
contains "a held approval is never held in private mode, after panic or while hidden (it is the pet's own visibility)" "$(cat "$PA")" 'switchOn && waiting > 0 && DesktopPet.Visible(s)'
# One answer route: the same file the tray's prompt window writes, through AgentRuns.Answer, from one place.
[[ "$(grep -c 'AgentRuns.Answer(' "$WT/PetHost.cs")" == 1 ]] && pass "an approval is answered in one place on the pet (AgentRuns.Answer, the prompt window's own)" || fail "the pet answers an approval in more than one place"
contains "the answer is bound to the step the card showed" "$(sed -n '/private void Answer(PetApproval/,/^    }/p' "$WT/PetHost.cs")" 'shown.Pending'
contains "an answer is claimed once per question" "$(sed -n '/private void Answer(PetApproval/,/^    }/p' "$WT/PetHost.cs")" '_held.Claim(shown'
contains "Yes approves only a held, open, armed, same-question, still-pressed card" "$(sed -n '/private void Approve(PetApproval/,/^    }/p' "$WT/PetHost.cs")" 'PetApprovals.MayApprove('
contains "the Yes hold ends only with the button still down" "$(cat "$PAW")" 'Mouse.LeftButton != MouseButtonState.Pressed'
contains "Yes is no Tab stop (a label that takes no focus)" "$(cat "$PAW")" 'Focusable = false,'
if grep -nE 'KeyDown|KeyUp|IsDefault|InputBinding|Key\.(Enter|Return|Space)|Click \+=' <(grep -v '^ *//' "$PAW" | grep -v '^ *///') | grep -vE 'denyButton\.Click' | grep -q .; then fail "a key or a click other than Deny's can reach the approval card's Yes"; else pass "Enter and Space are bound to nothing in the card; only Deny has a click handler (Yes has no key route)"; fi
if grep -nE 'always|voice|[Ss]peak|[Ll]isten|Ctl\.|Say\(' <(grep -v '^ *//' "$PAW" | grep -v '^ *///') <(sed -n '/private void ToggleApproval/,/private void CloseApproval/p' "$WT/PetHost.cs" | grep -v '^ *//' | grep -v '^ *///') | grep -q .; then fail "the pet's approval code has a voice, always-allow or friday-ctl route"; else pass "the pet's approval code has no voice, always-allow or friday-ctl route"; fi
contains "the tray's own status tick hands the pet the runs it already reads" "$(sed -n '/private void CheckAgentRuns/,/^    }/p' "$WT/TrayContext.cs")" '_pet.Approvals(runs);'
contains "a click on a held pet opens the card; a private pose click does nothing" "$(sed -n '/private void OnClick/,/^    }/p' "$WT/PetHost.cs")" 'if (_privPose)'
contains "no menu is offered while it holds an approval or in the private pose" "$(sed -n '/private void OpenMenu/,/^    }/p' "$WT/PetHost.cs")" '_hold.Active || _holding || _privPose'
contains "a talk does not start while it holds or in the private pose" "$(sed -n '/public PetTalkStart TalkStart/,/^    }/p' "$WT/PetHost.cs")" '_holding || _privPose'
contains "the private pose closes every card and draws nothing else" "$(sed -n '/private void Apply/,/^    }/p' "$WT/PetHost.cs")" 'SetPrivate(true, PetEtiquette.Look('
contains "the held approval is in --screenshots (pet-hold)" "$(cat "$WT/Screenshots.cs")" '"pet-hold"'
contains "the approval card is in --screenshots (pet-approval)" "$(cat "$WT/Screenshots.cs")" '"pet-approval"'
contains "the private pose is in --screenshots (pet-private)" "$(cat "$WT/Screenshots.cs")" '"pet-private"'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$PA" "$PE" "$PAW"; then fail "the held approval or the private pose adds a timer or polling loop"; else pass "the held approval and the private pose add no timer or loop (the 0.6 s and 1 s are one animation each, and the tray's status tick does the rest)"; fi
[[ "$(grep -c 'BeginAnimation(' "$PAW")" == 3 ]] && pass "the card's animations are the arm wait, the fill and its reset only (3 BeginAnimation calls)" || fail "the approval card's animation count changed"
for w in 'held approvals, progress pips' 'the private pose and its menu'; do
  if grep -qF -- "$w" "$REPO_ROOT/docs/USING.md"; then fail "docs/USING.md still says the Windows pet lacks it ('$w')"; else pass "docs/USING.md no longer says '$w'"; fi
done

echo "the Windows pet takes drops and shows progress (switches pet-drop, pet-progress)"
PD="$CORE/PetDrop.cs"
PP="$CORE/PetProgress.cs"
PDW="$WT/Fluent/PetDropWindow.cs"
PW="$WT/Fluent/PetWindow.cs"
PH="$WT/PetHost.cs"
contains "the switch is the Linux one: pet-drop, off until its flag file exists" "$(cat "$PD")" 'public const string SwitchName = "pet-drop";'
contains "Linux's catalogue has pet-drop, off by default" "$(grep '^pet-drop|' "$REPO_ROOT/packaging/linux/friday")" 'Off by default.'
contains "pet-drop is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-drop",'
contains "Settings can turn pet-drop on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or PetDrop.SwitchName'
contains "the switch is the Linux one: pet-progress, off until its flag file exists" "$(cat "$PP")" 'public const string SwitchName = "pet-progress";'
contains "Linux's catalogue has pet-progress, off by default" "$(grep '^pet-progress|' "$REPO_ROOT/packaging/linux/friday")" 'Off by default.'
contains "pet-progress is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-progress",'
contains "Settings can turn pet-progress on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or PetProgress.SwitchName'
# The drop's limits and words are FRIDAY Shell's.
contains "Shell takes 20 files" "$(cat "$PETQ")" 'files.slice(0, 20)'
contains "and the Windows pet takes 20" "$(cat "$PD")" 'MaxFiles = 20'
contains "Shell takes 4000 characters of text" "$(cat "$PETQ")" 'text.slice(0, 4000)'
contains "and the Windows pet takes 4000" "$(cat "$PD")" 'MaxText = 4000'
contains "Shell shows 80 characters" "$(cat "$PETQ")" 'slice(0, 80)'
contains "and the Windows card shows 80" "$(cat "$PD")" 'ShownChars = 80'
contains "Shell lists five names" "$(cat "$PETQ")" 'pet.stageFiles.slice(0, 5)'
contains "and the Windows card lists five" "$(cat "$PD")" 'ShownFiles = 5'
contains "Shell's card opens 200 px from the pointer" "$(cat "$PETQ")" 'Math.max(12, 200 - px)'
contains "and the Windows card's gap is 200" "$(cat "$PD")" 'MinGap = 200'
for line in "Nothing has been read or sent yet." "FRIDAY reads one file at a time: the one marked >. Click a name to change it." "That text looks like a password or token, so I won't send it."; do
  contains "the Windows pet says '$line'" "$(cat "$PD")" "$line"
done
contains "Shell says 'Nothing has been read or sent yet.'" "$(cat "$PETQ")" 'Nothing has been read or sent yet.'
contains "Shell says the one-at-a-time line" "$(cat "$PETQ")" 'FRIDAY reads one file at a time: the one marked >. Click a name to change it.'
for q in 'Summarize this' 'Explain this simply' 'What is this, in short?'; do
  contains "the Windows pet asks '$q'" "$(cat "$PD")" "\"$q\""
  contains "Shell asks '$q'" "$(cat "$PETQ")" "\"$q\""
done
for v in 'Summarise' 'Explain' 'What is this?' 'Ask...'; do
  contains "the Windows card has the button '$v'" "$(cat "$PD")" "\"$v\""
  contains "Shell's card has the chip '$v'" "$(cat "$PETQ")" "text: \"$v\""
done
contains "a file goes in as the question's own @file, as Shell's --about does" "$(cat "$PD")" '" @file \"" + path'
contains "text is the context and refused when token-shaped (the daemon's rule)" "$(cat "$PD")" 'Asking.LooksLikeSecret(item.Text)'
contains "a link with a login is refused" "$(cat "$PD")" "host.Contains('@')"
# Nothing is asked until a button is pressed.
[[ "$(grep -c '_dropAsk(' "$PH")" == 2 ]] && pass "a drop is asked in two places only: a card button and the Ask... box (2)" || fail "an unexpected ask route for a drop in PetHost.cs"
c=$(sed -n '/private void ChooseDrop/,/^    }/p' "$PH")
[[ "$(grep -c '_dropAsk(' <<<"$c")" == 2 ]] && pass "both are in ChooseDrop" || fail "a drop is asked outside ChooseDrop"
[[ "$c" == *'if (!DropAllowed())'* && "$(grep -c 'DropAllowed()' <<<"$c")" == 2 ]] && pass "private mode, panic and hiding are looked at again at the button and at the Ask... box's Enter" || fail "a drop button does not look at private mode again"
c=$(sed -n '/private void OnDropped/,/^    }/p' "$PH")
if grep -qE '_dropAsk|Ctl\.|File\.(Read|Open)|ReadAll|FileStream|StreamReader|_send\(|_ask\(' <<<"$c"; then fail "catching a drop reads or asks something"; else pass "catching a drop reads no file and asks nothing"; fi
contains "a drop is taken only when the pet may take it" "$c" 'if (_window is null || !DropAllowed())'
contains "the pet's own checks are the Linux ones: switch, on screen, not private, no talk" "$(cat "$PD")" 'switchOn && DesktopPet.Visible(s) && !listening'
contains "the window is a drop target only while the host says so" "$(cat "$PW")" 'set => AllowDrop = value;'
contains "the host sets it from the same check on every tick" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" '_window.DropOn = dropAllowed;'
contains "and closes the card when the check fails" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'CloseDrop();'
contains "the window offers no drop when the switch is off (Effects None)" "$(cat "$PW")" 'DropOn && PetDrop.Formats.Any'
contains "a drop is read from the drop's own names and text (no file opened)" "$(sed -n '/public static (string\[\] Files, string? Text, string\[\] Urls) ReadDrop/,/^    }/p' "$PW")" 'DataFormats.FileDrop'
[[ "$(grep -c 'choose(' "$PDW")" == 1 ]] && pass "the drop card calls back from one place only (the buttons that are not Cancel)" || fail "the drop card calls back from an unexpected place"
contains "Cancel only closes the card" "$(cat "$PDW")" 'cancel.Click += (_, _) => Close();'
contains "Esc, the corner button and a click away only close (the card base and Deactivated)" "$(cat "$PDW")" 'Deactivated += (_, _) => { if (!_closing) Close(); };'
if grep -qE 'Ctl\.|File\.|Process|Task\.|_ask|friday-ctl' <(grep -v '^ *//' "$PDW" | grep -v '^ *///'); then fail "the drop card runs or reads something"; else pass "the drop card runs and reads nothing"; fi
contains "the drop card opens at least 200 px from the pointer" "$(sed -n '/private void OnDropped/,/^    }/p' "$PH")" 'PetDrop.Extra(pointerFromLeft)'
contains "a drop's card is in --screenshots (pet-drop)" "$(cat "$WT/Screenshots.cs")" '"pet-drop"'
contains "the pips are in --screenshots (pet-pips)" "$(cat "$WT/Screenshots.cs")" '"pet-pips"'
contains "the parcel is in --screenshots (pet-parcel)" "$(cat "$WT/Screenshots.cs")" '"pet-parcel"'
# Progress: the same source and the same table as Shell.
for ph in 'observe: 1, attend: 1, investigate: 1, plan: 2, simulate: 2, execute: 2' 'verify: 3, reflect: 3, consolidate: 3, learn: 3'; do
  contains "Shell's pip stages have: $ph" "$(cat "$PETQ")" "$ph"
done
for ph in '"observe" or "attend" or "investigate" => 1' '"plan" or "simulate" or "execute" => 2' '"verify" or "reflect" or "consolidate" or "learn" => 3'; do
  contains "the Windows stages have: $ph" "$(cat "$PP")" "$ph"
done
contains "Shell's parcel lasts a minute" "$(cat "$PETQ")" 'Date.now() - pet.parcelAt > 60000'
contains "and the Windows parcel lasts a minute" "$(cat "$PP")" 'ParcelFor = TimeSpan.FromSeconds(60)'
contains "Shell shows the parcel for a goal that completed" "$(cat "$PETQ")" '/^completed$/i.test(Friday.lastOutcome)'
contains "and so does Windows (state.json's last outcome)" "$(cat "$PP")" '"completed"'
contains "the pips read the phase and the id of state.json's current goal" "$(cat "$WT/DaemonState.cs")" 'cur.TryGetProperty("id"'
contains "and its phase" "$(cat "$WT/DaemonState.cs")" 'cur.TryGetProperty("phase"'
contains "the pips are drawn from the status tick's Apply" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" '_window.SetProgress('
contains "a new ask takes the parcel" "$(sed -n '/public void Asking/,/^    }/p' "$PH")" '_progress.Take();'
contains "the parcel opens the last answer, as the tray menu's Last answer does" "$(cat "$WT/TrayContext.cs")" '() => Open(_install.Paths.LastAnswerFile));'
contains "a click on the parcel is not a click on the pet" "$(cat "$PW")" '_parcel.MouseLeftButtonDown += (_, e) => e.Handled = true;'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$PD" "$PP" "$PDW" "$PH" "$PW"; then fail "the drop or the progress adds a timer or polling loop"; else pass "the drop and the progress add no timer or loop (the tray's status tick does the rest)"; fi
[[ "$(grep -c 'BeginAnimation(' "$PW")" == 17 ]] && pass "the pet window's animations are the old 8, the poke's 3 (clear x, clear y, play one), the egg's 3 (rock, hatch, let go) and the lean's 3 (set upright with no ease, let the clock go, play the ease); the pips, the parcel and the badge are still" || fail "the pet window's animation count changed"
[[ -z "$(git -C "$REPO_ROOT" ls-files -o --exclude-standard windows-tray/FridayTray/Fluent | grep -E '\.(png|jpg|ico|bmp)$')" ]] && pass "no new picture was added for the pips, the parcel or the card (shapes only)" || fail "a new picture was added"
for w in 'files dropped on the pet, progress pips'; do
  if grep -qF -- "$w" "$REPO_ROOT/docs/USING.md"; then fail "docs/USING.md still says the Windows pet lacks it ('$w')"; else pass "docs/USING.md no longer says '$w'"; fi
done

echo "the Windows pet has an agent badge, speech bubbles and a poke (switches pet-agents, pet-speech)"
PAG="$CORE/PetAgents.cs"
PSP="$CORE/PetSpeech.cs"
PPK="$CORE/PetPoke.cs"
PSW="$WT/Fluent/PetSpeechWindow.cs"
LNX="$REPO_ROOT/packaging/linux/friday"
contains "the switch is the Linux one: pet-agents" "$(cat "$PAG")" 'public const string SwitchName = "pet-agents";'
contains "the switch is the Linux one: pet-speech" "$(cat "$PSP")" 'public const string SwitchName = "pet-speech";'
[[ -n "$(grep '^pet-agents|' "$LNX")" && "$(grep '^pet-agents|' "$LNX")" != *'Off by default.'* ]] && pass "Linux's catalogue has pet-agents, on by default (so on Windows it is on unless switched off)" || fail "pet-agents changed its default on Linux"
[[ -n "$(grep '^pet-speech|' "$LNX")" && "$(grep '^pet-speech|' "$LNX")" != *'Off by default.'* ]] && pass "Linux's catalogue has pet-speech, on by default" || fail "pet-speech changed its default on Linux"
contains "pet-agents is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-agents",'
contains "pet-speech is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-speech",'
contains "Quiet preset turns pet-speech off, as Linux's list does" "$(cat "$CORE/QuietPreset.cs")" '"pet-speech",'
contains "Linux's quiet list has pet-speech" "$(grep '^FRIDAY_QUIET_OFF=' "$LNX")" 'pet-speech'
contains "Simple mode turns pet-agents off, as Linux's list does" "$(cat "$CORE/SimpleMode.cs")" '"pet-agents",'
contains "Linux's simple list has pet-agents" "$(grep '^FRIDAY_SIMPLE_OFF=' "$LNX")" 'pet-agents'
contains "FRIDAY_FEATURES_OFF wins: the agent switch is read through FeatureOn" "$(cat "$PAG")" 'AppSettings.FeatureOn(env, SwitchName)'
contains "and so is the speech switch, with pet-life which the engine needs" "$(cat "$PSP")" 'AppSettings.FeatureOn(env, SwitchName) && AppSettings.FeatureOn(env, PetLiving.LifeSwitch)'
# The words and numbers are Shell's.
contains "Shell says '<agent> is waiting for you'" "$(cat "$PETQ")" 'pet.waitingAgent + " is waiting for you"'
contains "and the Windows pet does" "$(cat "$PAG")" '" is waiting for you"'
contains "Shell says '<agent> is done'" "$(cat "$PETQ")" '" is done"'
contains "and the Windows pet does" "$(cat "$PAG")" '" is done"'
contains "Shell says '<agent> stopped'" "$(cat "$PETQ")" '" stopped"'
contains "and the Windows pet does" "$(cat "$PAG")" '" stopped"'
contains "Shell's badge is 18 px, 8 px in from the pet's top right" "$(sed -n '/A run waiting for your OK: a small badge on the pet/,/^  }/p' "$PETQ")" 'anchors { right: hit.right; top: hit.top; margins: 8 }'
contains "and the Windows badge is 18 px at the same place" "$(cat "$PW")" 'Canvas.SetLeft(_agent, DesktopPet.Size - 18 - 8);'
contains "Shell's badge shows a ! in the warning colour" "$(sed -n '/A run waiting for your OK: a small badge on the pet/,/^  }/p' "$PETQ")" 'text: "!"'
contains "Shell's default bubble patience is 7000 ms" "$(cat "$PETQ")" 'property int persist: 7000'
contains "and the Windows default is 7000 ms" "$(cat "$PSP")" 'DefaultStay = TimeSpan.FromMilliseconds(7000)'
contains "the bubble stays as long as the engine's persist_ms says" "$(cat "$PETQ")" 'if (j.life.persist_ms) pet.persist = j.life.persist_ms;'
contains "and so does the Windows pet" "$(cat "$CORE/PetLiving.cs")" 'life.TryGetProperty("persist_ms"'
contains "Shell says the engine's life.line" "$(cat "$PETQ")" 'if (j.life.line)'
contains "and the Windows pet reads life.line" "$(cat "$CORE/PetLiving.cs")" 'Str(life, "line")'
contains "a click on the bubble is a shush, as on Linux" "$(cat "$PETQ")" 'pet.life(["touch", "shush"])'
contains "and so on Windows" "$(sed -n '/private void OnSpeechDismissed/,/^    }/p' "$PH")" '["touch", "shush"]'
contains "Shell pokes with touch poke" "$(cat "$PETQ")" 'pet.life(["touch", "poke"])'
contains "and the Windows pet tells the engine the same two words" "$(cat "$PPK")" 'Args = ["touch", "poke"]'
contains "Shell's flinch is 6 px" "$(sed -n '/id: flinch/,/^  }/p' "$PETQ")" 'to: -6'
contains "and the Windows flinch is 6 px, three 50 ms steps" "$(cat "$PPK")" 'FlinchPx = 6, StepMs = 50'
contains "Shell's ring ends with a Poke line" "$(cat "$PETQ")" 'label: "Poke", hint: "friday-ctl pet touch poke"'
contains "and so does the Windows ring" "$(cat "$PPK")" 'Hint = "friday-ctl pet touch poke"'
# The rules: the agent lines need only pet-agents; the engine's lines need pet-speech; both respect the pet's etiquette.
contains "an agent line is shown only with pet-agents" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'agentsOn ? line : null'
contains "the engine's line needs pet-speech" "$(sed -n '/private void Speak(/,/^    }/p' "$PH")" 'if (PetSpeech.IsOn(env))'
contains "a line the engine gives is taken for the pet that is out, whichever it is (an egg gets none from the engine, and the engine's budget is not spent on a line nobody sees)" "$(sed -n '/private async Task RunLifeAsync/,/^    }/p' "$PH")" 'if (PetSpeech.Clean(answer.Line) is { } engineLine)'
contains "a line is shown only when the pet may speak (private mode, panic, full screen, lock, a card, listening, dragging)" "$(sed -n '/private void Speak(/,/^    }/p' "$PH")" 'PetSpeech.May(around, privatePose, CardOpen || holding, _hold.Active, _window.Dragging)'
contains "the rule has the pet's own visibility in it (private mode, panic, full screen, locked, sent away)" "$(cat "$PSP")" 'DesktopPet.Visible(s) && !privatePose'
contains "a line the rules do not allow is dropped, not kept" "$(cat "$PSP")" 'if (!may || PetSpeech.Clean(line) is not { } text)'
contains "a poke is taken only by the living, calm, visible, non-private pet" "$(cat "$PPK")" 'livingOn && DesktopPet.Visible(s) && !privatePose && !cardOpen && !listening && !dragging'
contains "the poke checks the switches and the rules again at the click" "$(sed -n '/private void Poke()/,/^    }/p' "$PH")" 'PetPoke.Allowed(true, around, _privPose, CardOpen, _hold.Active, w.Dragging)'
[[ "$(grep -c 'RunLifeAsync(PetPoke.Args' "$PH")" == 1 ]] && pass "a poke reaches the engine from one place" || fail "the pet pokes the engine from more than one place"
contains "a card, the typed box or a listening takes the bubble away first" "$(sed -n '/private void HoldStill/,/^    }/p' "$PH")" 'DropSpeech();'
contains "the pet hiding takes the bubble away" "$(sed -n '/if (!visible)/,/return;/p' "$PH")" 'DropSpeech();'
contains "closing the pet takes the bubble away" "$(sed -n '/    private void Close()/,/^    }/p' "$PH")" 'DropSpeech();'
contains "the bubble is a window that takes no focus" "$(cat "$PSW")" 'Native.WS_EX_NOACTIVATE | Native.WS_EX_TOOLWINDOW'
contains "and is not activated when shown" "$(cat "$PSW")" 'ShowActivated = false;'
contains "and is only as big as its words" "$(cat "$PSW")" 'SizeToContent = SizeToContent.WidthAndHeight;'
if grep -qE 'KeyDown|KeyUp|Key\.|new [A-Za-z.]*Button|Ctl\.|File\.|Process|Task\.' <(grep -v '^ *//' "$PSW" | grep -v '^ *///'); then fail "the bubble takes keys, has buttons or runs something"; else pass "the bubble takes no keys, has no buttons and runs nothing (a click only dismisses)"; fi
contains "the badge is not a click target of its own (it is part of the pet)" "$(cat "$PW")" '_body.Children.Add(_agent);'
contains "the badge is hidden in the private pose" "$(cat "$CORE/PetAgents.cs")" 'public static bool Shown(bool switchOn, bool privatePose) => switchOn && !privatePose;'
contains "the badge is drawn from the tick's Apply" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" '_window.SetAgents(_badge, PetAgents.Shown(agentsOn, privatePose));'
contains "the tray hands the pet the runs it already reads on its own tick" "$(sed -n '/private void CheckAgentRuns/,/^    }/p' "$WT/TrayContext.cs")" '_pet.Approvals(runs);'
contains "without the ring the living pet's right click pokes (no menu, no card)" "$(sed -n '/private void OpenMenu/,/^    }/p' "$PH")" 'if (!ring && _window.Lively)'
contains "a right click that closed a card (a click away) is not a poke: the pet notes when a card last closed" "$(sed -n '/private void OpenMenu/,/^    }/p' "$PH")" 'PetPoke.AfterCard'
contains "the ring's Poke line is offered to the living pet" "$(sed -n '/private void OpenMenu/,/^    }/p' "$PH")" 'pokeOn: _window.Lively'
contains "the agent badge is in --screenshots (pet-badge)" "$(cat "$WT/Screenshots.cs")" '"pet-badge"'
contains "a speech bubble is in --screenshots (pet-speech)" "$(cat "$WT/Screenshots.cs")" '"pet-speech"'
contains "a poke is in --screenshots (pet-poke)" "$(cat "$WT/Screenshots.cs")" '"pet-poke"'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$PAG" "$PSP" "$PPK" "$PSW"; then fail "the badge, the speech or the poke adds a timer or polling loop"; else pass "the badge, the speech and the poke add no timer or loop (the tray's status tick does the rest)"; fi
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' <(sed -n '/private void Speak(/,/private void ToggleWhy/p' "$PH" | grep -v '^ *//' | grep -v '^ *///'); then fail "the host's speech or poke code adds a timer or loop"; else pass "the host's speech and poke code add no timer or loop"; fi
[[ -z "$(git -C "$REPO_ROOT" ls-files -o --exclude-standard windows-tray/FridayTray | grep -E '\.(png|jpg|ico|bmp)$')" ]] && pass "no new picture was added for the badge, the bubble or the poke (shapes and text; the poke reuses the living pet)" || fail "a new picture was added"
for w in 'the agent badge, other pets'; do
  if grep -qF -- "$w" "$REPO_ROOT/docs/USING.md"; then fail "docs/USING.md still says the Windows pet lacks it ('$w')"; else pass "docs/USING.md no longer says '$w'"; fi
done
if grep -qF 'Poke (the Windows pet has no poke yet)' "$REPO_ROOT/docs/USING.md" || grep -qF 'Windows has no Poke yet' "$REPO_ROOT/docs/USING.md"; then fail "docs/USING.md still says the Windows pet has no poke"; else pass "docs/USING.md no longer says the Windows pet has no poke"; fi

echo "the Windows pet is any of FRIDAY's six pets and notices the machine (switch pet-reactions)"
PCH="$CORE/PetChoice.cs"
PRE="$CORE/PetReactions.cs"
CFGQ="$REPO_ROOT/packaging/linux/shell/common/Config.qml"
contains "Shell's pets are cookie, ferro, iris, bolt, kiri and nox" "$(cat "$CFGQ")" 'readonly property var builtInPets: ["cookie", "ferro", "iris", "bolt", "kiri", "nox"]'
contains "and so are the Windows pets, in that order" "$(cat "$PCH")" 'Pets = [Cookie, "ferro", "iris", "bolt", "kiri", "nox"]'
contains "the friday CLI lists the same six" "$(cat "$LNX")" 'pets="cookie ferro iris bolt kiri nox"'
contains "Shell's Control drawer offers off and then the pets" "$(cat "$REPO_ROOT/packaging/linux/shell/drawers/ControlDrawer.qml")" 'model: ["off"].concat(Config.pets)'
contains "Shell's Control drawer picks a pet through the CLI, which says so when it has not hatched" "$(cat "$REPO_ROOT/packaging/linux/shell/drawers/ControlDrawer.qml")" 'petCmd.command = ["friday", "shell", "pet", modelData]'
contains "the shell asks the engine again when the pick in shell.json changes (no timer)" "$(cat "$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml")" 'function onPetChanged() { pet.life(["wake"]); }'
contains "the answer pill says the truth about Esc (it takes no keyboard focus until clicked)" "$(cat "$REPO_ROOT/packaging/linux/shell/answer/AnswerPill.qml")" '"Click, then Esc closes"'
contains "the pill's links use the signal colour" "$(cat "$REPO_ROOT/packaging/linux/shell/answer/AnswerPill.qml")" 'linkColor: Theme.signal'
contains "the tour card stays off an open drawer" "$(cat "$REPO_ROOT/packaging/linux/shell/tour/TourCard.qml")" 'Shell.drawer === ""'
contains "Settings (Appearance) offers the same row" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'foreach (var p in PetChoice.Choices)'
contains "a pick is kept in friday.env like the palette" "$(cat "$PCH")" 'EnvFile.WithSetting(existing, EnvKey,'
contains "the pet is picked from the env on every tick (Apply), and the engine's family may decide (PetFamily.Species)" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'var pick = PetChoice.Pick(env);'
contains "another pet (or Off) closes and reopens the window with that pet's sheets" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" '_window.Species != species'
contains "only Cookie lives, and not as an egg (Shell: species === \"cookie\")" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'var lively = engineOn && PetChoice.CanLive(species) && !showEgg;'
contains "Shell's living pet is Cookie's alone" "$(cat "$PETQ")" 'lively: lives && Config.petLiving && !custom && species === "cookie"'
contains "the window reads the sheet from the pet's own folder" "$(cat "$PW")" 'new Uri(PetChoice.Resource(Species, name))'
contains "the private pose uses the pet's own closed frame" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'PetEtiquette.Look(_life.Baby, _life.FacingLeft, species)'
contains "Shell's closed frames are cookie 20, ferro 13, bolt 8" "$(cat "$PETQ")" 'closedFrame: ({ cookie: 20, ferro: 13, bolt: 8 })'
for pair in 'Cookie => 20,' '"ferro" => 13,' '"bolt" => 8,'; do
  contains "the Windows closed frame table has $pair" "$(cat "$PCH")" "$pair"
done
contains "Shell draws every other pet in the plain 160 px cell (the geometry table is Cookie's life sheets only)" "$(cat "$PETQ")" 'readonly property var g: lively ? (geoms[sheet] || std) : std'
for pet in ferro iris bolt kiri nox; do
  contains "the tray exe carries $pet's sprites" "$(cat "$WT/FridayTray.csproj")" "<Resource Include=\"Fluent\\Pets\\$pet\\*.png\" />"
  for sheet in idle think happy; do
    if cmp -s "$WT/Fluent/Pets/$pet/$sheet.png" "$REPO_ROOT/packaging/linux/shell/pets/$pet/$sheet.png"; then pass "the Windows $pet $sheet sheet is FRIDAY Shell's"; else fail "the Windows $pet $sheet sheet is missing or differs from packaging/linux/shell/pets/$pet/$sheet.png"; fi
  done
  [[ "$(find "$WT/Fluent/Pets/$pet" -type f | wc -l)" == 3 ]] && pass "$pet has exactly idle, think and happy (no art of its own)" || fail "$pet's folder has files other than its three sheets"
done
# The switch is Linux's, with its default (on unless switched off) and its rules.
contains "the switch is the Linux one: pet-reactions" "$(cat "$PRE")" 'public const string SwitchName = "pet-reactions";'
[[ -n "$(grep '^pet-reactions|' "$LNX")" && "$(grep '^pet-reactions|' "$LNX")" != *'Off by default.'* ]] && pass "Linux's catalogue has pet-reactions, on by default (so on Windows it is on unless switched off)" || fail "pet-reactions changed its default on Linux"
contains "pet-reactions is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-reactions",'
contains "Quiet preset turns it off, as Linux's list does" "$(cat "$CORE/QuietPreset.cs")" '"pet-reactions",'
contains "Linux's quiet list has pet-reactions" "$(grep '^FRIDAY_QUIET_OFF=' "$LNX")" 'pet-reactions'
contains "FRIDAY_FEATURES_OFF wins, and pet-life (Shell's pet.lives) is needed" "$(cat "$PRE")" 'AppSettings.FeatureOn(env, SwitchName) && AppSettings.FeatureOn(env, PetLiving.LifeSwitch)'
contains "Shell reacts only with the pet's life and the switch" "$(cat "$PETQ")" 'if (!pet.lives || !Config.featureOn("pet-reactions")'
contains "Shell's cooldown is five minutes" "$(cat "$PETQ")" 'if (now - pet.lastReact < 300000) return;'
contains "and so is the Windows one" "$(cat "$PRE")" 'Cooldown = TimeSpan.FromMinutes(5)'
contains "Shell hops (happy) on the charger and stirs (idle) when unplugged" "$(cat "$PETQ")" 'pet.react(UPower.onBattery ? "idle" : "happy")'
contains "Windows: unplugged is a stir, plugged in a hop" "$(cat "$PRE")" 'return now == true ? PetReaction.Stir : PetReaction.Hop;'
contains "Shell stirs when the network drops" "$(cat "$PETQ")" 'else { if (pet.lives && Config.featureOn("pet-reactions")) pet.droppedAt = Date.now(); pet.react("idle"); }'
contains "Shell hops when the network comes back (reactBack)" "$(cat "$PETQ")" 'if (Network.connected) pet.reactBack();'
RB="$(sed -n '/function reactBack()/,/^  }/p' "$PETQ")"
contains "the return hops (happy), only after a drop it saw" "$RB" 'if (pet.droppedAt === 0 || now - pet.droppedAt < 3000) return;'
contains "the return has its own five-minute stamp (lastReactBack), apart from the shared one" "$RB" 'if (now - pet.lastReactBack < 300000) return;'
if grep -qE 'pet\.lastReact([^B]|$)' <<<"$RB"; then fail "the return touches the shared lastReact"; else pass "the return neither reads nor writes the shared cooldown"; fi
if grep -qE 'Timer|Qt\.callLater|setTimeout' <<<"$RB"; then fail "the return adds a timer"; else pass "the return adds no timer (events only)"; fi
contains "the return plays the happy hop and spends the remembered drop" "$RB" 'pet.move = "happy";'
contains "the return keeps every quiet rule of react()" "$RB" 'if (!pet.lives || !Config.featureOn("pet-reactions") || pet.egg || pet.hatchHold || pet.move !== "" || pet.away || pet.priv) return;'
contains "Windows: only a drop is a stir, a return is its own rule" "$(cat "$PRE")" 'before && !now ? PetReaction.Stir : PetReaction.None'
contains "Windows: the return has its own stamp and a three-second flap rule" "$(cat "$PRE")" 'now - dropped < Flap || !switchOn || !may || now - _lastBack < PetReactions.Cooldown'
contains "Windows: the host notes a drop and reacts to a return" "$(sed -n '/private void OnNetwork/,/^    }/p' "$PH")" 'ReactBack();'
contains "Windows: starting to listen forgets any drop (starting online is no return)" "$(sed -n '/private void ListenMachine/,/^    }/p' "$PH")" '_reactor.Forget();'
contains "a reaction plays the happy sheet for a hop and the idle sheet for a stir" "$(cat "$PRE")" 'r == PetReaction.Hop ? PetMove.Happy : PetMove.Idle'
contains "the charger is read from Windows' own event" "$(sed -n '/private void ListenMachine/,/^    }/p' "$PH")" 'SystemEvents.PowerModeChanged += OnPower;'
contains "the network is read from Windows' own event" "$(sed -n '/private void ListenMachine/,/^    }/p' "$PH")" 'NetworkChange.NetworkAvailabilityChanged += OnNetwork;'
contains "both are let go again" "$(sed -n '/private void ListenMachine/,/^    }/p' "$PH")" 'NetworkChange.NetworkAvailabilityChanged -= OnNetwork;'
contains "the events are listened to only while the pet and its switch are on (the tick's Apply)" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'ListenMachine(PetReactions.IsOn(env));'
contains "closing the pet stops listening" "$(sed -n '/    private void Close()/,/^    }/p' "$PH")" 'ListenMachine(false);'
contains "a battery level changing is not a reaction (only the charger's own change)" "$(sed -n '/private void OnPower/,/^    }/p' "$PH")" 'if (e.Mode != PowerModes.StatusChange)'
contains "a reaction is taken through the rules and the cooldown, in one place" "$(sed -n '/private void React(PetReaction reaction)/,/^    }/p' "$PH")" 'if (_reactor.Take(reaction, on, may, DateTime.UtcNow)'
contains "the rules are the pet's own calm (private mode, panic, full screen, locked, sent away, a card, listening, dragging) and more" "$(cat "$PRE")" 'PetLiving.Calm(s, cardOpen, listening, dragging) && !holding && !privatePose && !busy && !egg && motion'
contains "the host asks them with the open cards, the hold, the drag, the held approval, the private pose and what is playing" "$(sed -n '/private (bool On, bool May, bool Motion) Reactable()/,/^    }/p' "$PH")" 'PetReactions.May(around, CardOpen, _hold.Active, _window!.Dragging, _holding, _privPose, busy, _eggShown, motion)'
contains "a return is taken through its own rules in one place and draws through Apply" "$(sed -n '/private void ReactBack()/,/^    }/p' "$PH")" 'if (_reactor.TakeBack(on, may, DateTime.UtcNow) && _life.React(PetReaction.Hop, motion))'
contains "FRIDAY Material's pet hops on the return too" "$(cat "$REPO_ROOT/packaging/linux/material/quickshell/modules/friday/FridayPet.qml")" 'if (Network.wifi || Network.ethernet) pet.reactBack();'
contains "a reaction that plays draws through the tick's Apply" "$(sed -n '/private void React(PetReaction reaction)/,/^    }/p' "$PH")" 'Apply();'
contains "a reaction in the plain window is drawn by SetLook, and ends back at the pose" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'a reaction is playing, once'
contains "a move that plays out reaches the host for every pet" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" '_window.MoveEnded += MoveEnded;'
contains "the five pets are in --screenshots" "$(cat "$WT/Screenshots.cs")" 'PetChoice.Pets.Where(p => p != PetChoice.Cookie)'
contains "a reaction is in --screenshots (pet-reaction)" "$(cat "$WT/Screenshots.cs")" '"pet-reaction"'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$PCH" "$PRE"; then fail "the pet choice or the reactions add a timer or polling loop"; else pass "the pet choice and the reactions add no timer or loop (Windows' own events and the tray's status tick do the rest)"; fi
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' <(sed -n '/private void ListenMachine/,/private void OnSession/p' "$PH" | grep -v '^ *//' | grep -v '^ *///'); then fail "the host's reaction code adds a timer or loop"; else pass "the host's reaction code adds no timer or loop"; fi
[[ "$(grep -cE '(NetworkAvailabilityChanged|PowerModeChanged) [+-]=' "$PH")" == 4 ]] && pass "the host subscribes to the two events in one place only (and lets them go there)" || fail "the host touches the power or network events outside ListenMachine"
if grep -qE 'Ctl\.|_ask\(|_send\(|Process\.Start|HttpClient|WebRequest' <(sed -n '/private void ListenMachine/,/private void OnSession/p' "$PH" | grep -v '^ *//' | grep -v '^ *///'); then fail "a reaction asks, sends or runs something"; else pass "a reaction asks, sends and runs nothing (it only plays a sheet)"; fi
for w in 'other pets and the Material and Pop looks' 'a charger or network reaction (`pet-reactions`)' 'the charger and network reactions (`pet-reactions`, `pet-eggs`)'; do
  if grep -qF -- "$w" "$REPO_ROOT/docs/USING.md"; then fail "docs/USING.md still says the Windows pet lacks it ('$w')"; else pass "docs/USING.md no longer says '$w'"; fi
done

echo "the Windows pet has eggs, hatching and a den (switches pet-life, pet-eggs)"
PF="$CORE/PetFamily.cs"
DENW="$WT/Fluent/PetDenWindow.cs"
PW_EGG="$(sed -n '/_egg = new System.Windows.Controls.Border/,/^        };/p' "$PW")"
for sw in pet-life pet-eggs; do
  [[ -n "$(grep "^$sw|" "$LNX")" && "$(grep "^$sw|" "$LNX")" != *'Off by default.'* ]] && pass "Linux's catalogue has $sw, on by default (so on Windows it is on unless switched off)" || fail "$sw changed its default on Linux"
  contains "$sw is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" "(\"$sw\","
  contains "Quiet preset turns $sw off, as Linux's list does" "$(cat "$CORE/QuietPreset.cs")" "\"$sw\","
  contains "Linux's quiet list has $sw" "$(grep '^FRIDAY_QUIET_OFF=' "$LNX")" "$sw"
done
contains "the switch is the Linux one: pet-eggs" "$(cat "$PF")" 'public const string EggsSwitch = "pet-eggs";'
contains "the engine's family wins over Settings' pick, as in Shell" "$(cat "$PF")" 'engineOn && engine is { Off: false } && PetChoice.Pets.Contains(engine.Active) ? engine.Active'
contains "Shell: the engine's pet when the pet lives, else shell.json's pick" "$(cat "$PETQ")" 'species: custom ? Config.pet : (lives && lifeSpecies !== "" ? lifeSpecies : Config.pet)'
contains "the host picks the pet through the family on every tick" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'var species = PetFamily.Species(pick, _family, engineOn);'
# The egg: Shell's drawing and rocking, and no picture of its own.
contains "Shell's egg is 46 by 60 and fully rounded" "$(sed -n '/An egg until it hatches/,/id: eggShape/p' "$PETQ")" 'radius: 23'
contains "and the Windows egg is 46 by 60, fully rounded (23)" "$PW_EGG" 'Width = 46,'
contains "the Windows egg's corners" "$PW_EGG" 'CornerRadius = new CornerRadius(23),'
contains "Shell's egg is the accent at 0.85" "$(cat "$PETQ")" 'opacity: 0.85'
contains "and the Windows egg is too" "$PW_EGG" 'Opacity = 0.85,'
contains "Shell's egg sits 10 px above the pet's foot" "$(cat "$PETQ")" 'bottomMargin: 10'
contains "and the Windows egg too" "$(cat "$PW")" 'Canvas.SetTop(_eggHost, DesktopPet.Size - 10 - 60);'
contains "Shell warms the egg's edge over 259200 s (three days), at most 0.7" "$(cat "$PETQ")" 'Math.min(0.7, 1 - (pet.hatchAt - Date.now() / 1000) / 259200)'
contains "and so does the Windows warmth" "$(cat "$PF")" 'Math.Clamp(1 - (hatchAt - nowUnix) / HatchSeconds, 0, 0.7)'
contains "and the engine's egg takes three days" "$(cat "$REPO_ROOT/services/mobile/src/pet_life.rs")" 'const HATCH_SECS: i64 = 3 * 86_400;'
contains "Shell's egg rocks -5, 5, 0 in 90 ms steps" "$(sed -n '/id: eggSway/,/^    }/p' "$PETQ")" 'NumberAnimation { to: -5; duration: 90 * Theme.speedScale }'
contains "and the Windows egg rocks 5 degrees in 90 ms steps" "$(cat "$PF")" 'public const int RockStepMs = 90, HoldMs = 2500;'
contains "Shell holds the hatching for 2.5 s" "$(sed -n '/id: hatchBeat/,/^  }/p' "$PETQ")" 'interval: 2500'
contains "the hatching is one window animation: it rocks, holds, then says done" "$(sed -n '/public void Hatch(Action done)/,/^    }/p' "$PW")" '_eggTilt.BeginAnimation(RotateTransform.AngleProperty, move);'
contains "an egg rocks when it is clicked, as in Shell (and the click goes on)" "$(sed -n '/private void OnClick/,/^    }/p' "$PH")" '_window?.Wobble();'
contains "Shell rocks the egg on a click" "$(cat "$PETQ")" 'if (pet.egg) eggSway.start();'
contains "the egg is not drawn as a sprite (so the rest of the window is still click-through)" "$(sed -n '/public void SetEgg/,/^    }/p' "$PW")" '_sprite.Visibility = on ? Visibility.Collapsed : Visibility.Visible;'
contains "an egg draws no pose and plays no reaction" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'an egg shows nothing but the egg: no pose, no reaction'
contains "a reaction waits while the egg shows" "$(sed -n '/private (bool On, bool May, bool Motion) Reactable()/,/^    }/p' "$PH")" '_eggShown'
contains "the private pose dims the egg" "$(sed -n '/public void SetPrivate/,/^    }/p' "$PW")" '_eggHost.Opacity = 0.55;'
# The hatching and the first word.
contains "Shell's debut words" "$(cat "$PETQ")" 'cookie: "…oh. hello.", ferro: "online.", iris: "so bright!", bolt: "ready!", kiri: "mm. hi.", nox: "…too bright."'
for pair in 'cookie@@"cookie" => "…oh. hello."' 'ferro@@"ferro" => "online."' 'iris@@"iris" => "so bright!"' 'bolt@@"bolt" => "ready!"' 'kiri@@"kiri" => "mm. hi."' 'nox@@"nox" => "…too bright."'; do
  contains "the Windows pet says ${pair%%@@*}'s first word as Shell does" "$(cat "$PF")" "${pair##*@@}"
done
contains "Shell notices a hatching from the engine's answer (hatched is the active pet)" "$(cat "$PETQ")" 'if (j.hatched && j.hatched === j.active)'
contains "the Windows host notices it from the same answer, once" "$(sed -n '/private async Task RunLifeAsync/,/^    }/p' "$PH")" 'var hatched = _hatch.Observe(answer);'
contains "a hatching plays only while the pet is on screen and not in its private pose" "$(sed -n '/private async Task RunLifeAsync/,/^    }/p' "$PH")" 'if (hatched is not null && _window.IsVisible && !_privPose)'
contains "the first word is a bubble through the same quiet rules, never spoken aloud" "$(sed -n '/private void Speak(/,/^    }/p' "$PH")" 'PetFamily.DebutLine(first, PetSpeech.IsOn(env), may)'
contains "a pet that hides while it hatches gets no first word" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" '_debut = "";'
if grep -qE 'Ctl\.Say|Speak\(|ReadAloud|\.Say\(' <(sed -n '/private void StartHatch/,/private void ToggleDen/p' "$PH" | grep -v '^ *//' | grep -v '^ *///'); then fail "the hatching speaks aloud"; else pass "the hatching never speaks aloud (it is a bubble)"; fi
contains "the family is asked on the same two occasions as the living pet (every half hour, back from away)" "$(sed -n '/private void AskFamily/,/^    }/p' "$PH")" 'PetLiving.WakeEvery'
contains "the engine is the living pet's gate: pet-living and pet-life (no new switch to poll on)" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" 'var engineOn = PetLiving.IsOn(env, File.Exists(PetLiving.FlagFile(paths)));'
# The den.
contains "Shell opens the den with a middle click" "$(cat "$PETQ")" 'if (m.button === Qt.MiddleButton) { pet.toggleDen(); return; }'
contains "so does the Windows pet" "$(cat "$PW")" 'e.ChangedButton == MouseButton.Middle'
contains "the host opens the den from it" "$(sed -n '/private void Apply/,/^    }/p' "$PH")" '_window.MiddleClicked += ToggleDen;'
contains "the den is the engine's: pet den, pet switch and pet egg" "$(cat "$PH" "$PF")" '["pet", "den"]'
contains "Shell asks pet den" "$(cat "$PETQ")" 'command: ["friday-ctl", "pet", "den"]'
contains "Shell brings a pet out with pet switch" "$(cat "$PETQ")" '["friday-ctl", "pet", "switch", slot.modelData.species]'
contains "and the Windows den runs pet switch" "$(cat "$PF")" 'SwitchArgs(string species) => ["pet", "switch", species]'
contains "Shell's egg buttons are pet egg out|later and turn" "$(cat "$PETQ")" '["friday-ctl", "pet", "egg", slot.modelData.dormant ? "out" : "later", slot.modelData.species]'
contains "and the Windows egg commands are the same words" "$(cat "$PF")" 'PetEggAct.Out => "out", PetEggAct.Turn => "turn", _ => "later"'
contains "Shell's den captions" "$(cat "$PETQ")" 'text: slot.modelData.egg ? "egg" : slot.modelData.species + (slot.modelData.active ? " •" : "")'
contains "and the Windows den's" "$(cat "$PF")" 'e.Egg ? "egg" : e.Species + (e.Active ? " •" : "")'
contains "Shell's den shows stones" "$(cat "$PETQ")" 'text: slot.modelData.stones + " stones"'
contains "the den draws each pet from the idle sheet the tray already carries (no art)" "$(cat "$DENW")" 'PetChoice.Resource(species, "idle")'
contains "a hatched pet that is out cannot be brought out again, an egg cannot be brought out" "$(cat "$PF")" 'CanSwitch(PetDenEntry e) => !e.Egg && !e.Active'
contains "the den is a card like the others: Esc (CardWindow) and a click elsewhere close it" "$(cat "$DENW")" 'Deactivated += (_, _) => { if (!_closing) Close(); };'
contains "one card at a time: the den closes the others when it opens" "$(sed -n '/private void ToggleDen/,/^    }/p' "$PH")" 'CloseCards(menu: true);'
contains "and the ring closes the den" "$(sed -n '/private void OpenMenu/,/^    }/p' "$PH")" 'CloseDen();'
contains "the den is inert in the private pose, holding an approval and with the engine off" "$(sed -n '/private void ToggleDen/,/^    }/p' "$PH")" 'if (_window is null || _privPose || _holding || !EngineOn('
contains "a choice is run through the engine and the family asked again on the next status tick" "$(sed -n '/private async Task ChooseAsync/,/^    }/p' "$PH")" '_wakeAt = DateTime.MinValue;'
contains "the den is in the open cards (a card open stills the pet)" "$(grep 'private bool CardOpen' "$PH")" '_den is { IsClosed: false }'
contains "the egg is in --screenshots (pet-egg)" "$(cat "$WT/Screenshots.cs")" '"pet-egg"'
contains "the hatching is in --screenshots (pet-hatch)" "$(cat "$WT/Screenshots.cs")" '"pet-hatch"'
contains "the den is in --screenshots (pet-den)" "$(cat "$WT/Screenshots.cs")" '"pet-den"'
# No timer, no loop, no art, no engine poll of its own.
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$PF" "$DENW" "$PH" "$PW"; then fail "the egg, the hatching or the den adds a timer or polling loop"; else pass "the egg, the hatching and the den add no timer or loop (the status tick, and one window animation each while one plays)"; fi
[[ "$(grep -c 'RunLifeAsync(\["wake"\])' "$PH")" == 4 ]] && pass "the engine is asked wake in four places only: every half hour and back from away, for the living pet and for the family (a den choice only sets _wakeAt)" || fail "the number of places that ask the engine wake changed ($(grep -c 'RunLifeAsync(\["wake"\])' "$PH"))"
[[ -z "$(git -C "$REPO_ROOT" ls-files -o --exclude-standard windows-tray/FridayTray | grep -E '\.(png|jpg|ico|bmp)$')" ]] && pass "no new picture was added for the egg or the den (shapes and the pets' own sheets only)" || fail "a new picture was added for the egg or the den"
for w in 'Not on Windows yet: eggs, hatching and the den' 'it has no eggs, den or return ritual yet' 'the engine'"'"'s speech bubbles, eggs and the den'; do
  if grep -qF -- "$w" "$REPO_ROOT/docs/USING.md"; then fail "docs/USING.md still says the Windows pet lacks eggs or a den ('$w')"; else pass "docs/USING.md no longer says '$w'"; fi
done
contains "docs/USING.md has the Windows paragraph for eggs, hatching and the den" "$(cat "$REPO_ROOT/docs/USING.md")" '#### Eggs, hatching and the den (switches pet-life, pet-eggs)'

echo "FRIDAY Shell text size goes through Theme"
for f in desktop/Pet.qml desktop/WallpaperFade.qml components/Aura.qml; do
  if grep -nE 'duration: *[0-9]+ *[;}]|duration: *[0-9]+$' "$REPO_ROOT/packaging/linux/shell/$f" >/dev/null; then fail "$f has a bare numeric duration (use Theme.fast/medium/slow or N * Theme.speedScale)"; else pass "$f has no bare numeric duration"; fi
done
if grep -nE 'font\.pixelSize: *[0-9]' "$REPO_ROOT/packaging/linux/shell/answer/AnswerPill.qml" >/dev/null; then fail "the answer pill has a literal font.pixelSize (use Theme.fontS/M/L/XL or Theme.px)"; else pass "the answer pill has no literal font.pixelSize"; fi

echo "The pet steps aside (pet-etiquette)"
PET="$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml"
ETQ="$REPO_ROOT/packaging/linux/friday-link/Etiquette.qml"
grep -qF 'hmon.activeWorkspace.hasFullscreen' "$PET" && pass "the pet reads Hyprland's fullscreen state from the workspace (an event, not a poll)" || fail "the pet no longer reads Hyprland's fullscreen state"
grep -qF 'visible: !Etiquette.hidden && !pet.fullscreen' "$PET" && pass "a full screen window on its monitor hides the pet" || fail "the pet is not hidden in full screen"
grep -qF 'mask: pet.away ? noInput : taking' "$PET" && pass "a hidden pet takes no input" || fail "a hidden pet may take input"
t=$(grep -cE '^ *(running|enabled): .*(pet\.lives|pet\.move|Theme\.motion)' "$PET")
g=$(grep -E '^ *(running|enabled): .*(pet\.lives|pet\.move|Theme\.motion)' "$PET" | grep -c 'pet\.away && !pet\.priv\|!pet\.away && !pet\.priv')
[[ "$t" -ge 4 && "$t" == "$g" ]] && pass "every pet timer and the idle monitor stop while it is hidden or private ($t)" || fail "a pet timer does not stop while hidden or private ($g of $t)"
grep -qF 'if (!pet.lives || pet.priv) return;' "$PET" && pass "the pet writes no life events in private mode" || fail "the pet may write life events in private mode"
grep -qF 'function say(text) { if (pet.priv) return;' "$PET" && pass "the pet says nothing of its own in private mode" || fail "the pet may speak in private mode"
grep -qF 'if (pet.priv) { pet.menuOpen = !pet.menuOpen; return; }' "$PET" && grep -qF '["friday", "private", "off"]' "$PET" && grep -qF '["friday", "panic"]' "$PET" \
  && pass "in private mode a click opens only Private off and Panic" || fail "a private-mode click does more than the two-item menu"
grep -qF 'if (pet.priv) return;' "$PET" && grep -qF 'd.accepted = false;' "$PET" && pass "private mode refuses a drop (with a bubble once)" || fail "private mode may accept a drop"
grep -qF 'pet.priv ? "idle"' "$PET" && grep -qF 'closedFrame' "$PET" && pass "the private pose is the still idle sheet (eyes-closed frame where the sheet has one)" || fail "the private pose is missing"
grep -qF 'FridayFeatures.petEtiquette && streams.some' "$ETQ" && pass "voice-only call apps are read only with pet-etiquette on" || fail "call apps are read without the switch"
if grep -nE 'application\.(process\.binary|name)' "$ETQ" | grep -qv 'who ='; then fail "Etiquette reads an app name outside the call check"; else pass "Etiquette reads an app name only for the call check"; fi
FF="$REPO_ROOT/packaging/linux/friday-link/FridayFeatures.qml"
grep -qF 'FileView {' "$FF" && grep -qF '/friday/pet-etiquette' "$FF" && grep -qF 'FridayFeatures.petEtiquette' "$REPO_ROOT/packaging/linux/shell/common/Config.qml" && pass "both desktops read pet-etiquette's flag file (the link's FridayFeatures; the shell's Config reads it from there)" || fail "the link does not read pet-etiquette's flag file"
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on Pet.qml, Etiquette.qml and Config.qml" qmllint -I /usr/lib/qt6/qml -I "$REPO_ROOT/packaging/linux/shell" "$PET" "$ETQ" "$REPO_ROOT/packaging/linux/shell/common/Config.qml"
else skip "qmllint (not installed)"; fi

echo "The pet holds a pending approval (pet-approvals)"
grep -qF 'path: pet.stateDir + "/confirm-pending"' "$PET" && grep -qF 'watchChanges: true' "$PET" && pass "the pet watches confirm-pending (a file watch, no timer)" || fail "the pet does not watch confirm-pending"
grep -qF 'readonly property bool holding: Config.petApprovals' "$PET" && pass "holding an approval needs the pet-approvals switch" || fail "the pet holds an approval without the switch"
h=$(grep -A1 'readonly property bool holding:' "$PET" | tr -d '\n')
if [[ "$h" == *'!Friday.privateMode'* && "$h" == *'!Friday.panicked'* && "$h" == *'!Etiquette.hidden'* && "$h" == *'!pet.fullscreen'* ]]; then pass "no envelope or card in private mode, after panic, or while the pet steps aside"; else fail "the card can show in private mode, after panic or while hidden"; fi
grep -qF 'command: ["friday", "confirm", "deny"]' "$PET" && pass "Deny runs friday confirm deny (the typed cancel's route)" || fail "Deny does not run friday confirm deny"
if grep -nE '"friday", *"(ask|goal)"|friday-ctl", *"(say|listen)"|"confirm", *"(run|yes|always)"|always|voice|speak|listen' <(sed -n '/Held approvals (switch: pet-approvals)\. `confirm-pending`/,/end of the approval card/p' "$PET" | grep -v '^ *//') | grep -q .; then fail "the pet's approval code has a voice, always-allow or ask route"; else pass "the pet's approval code has no voice, always-allow or ask route"; fi
grep -qF 'command = ["friday", "confirm", "approve", pet.approvalToken]' "$PET" && pass "Yes runs friday confirm approve with the card's token" || fail "Yes does not run friday confirm approve <token>"
[[ "$(grep -c '"friday", "confirm", "approve"' "$PET")" == 1 ]] && pass "the only route to a yes is that one command" || fail "the pet has another approve route"
c=$(sed -n '/id: approvalCard/,/end of the approval card/p' "$PET")
[[ "$(grep -c 'Chip {' <<<"$c")" == 1 && "$c" == *'text: "Deny"'* ]] && pass "the card has one Chip, Deny; Yes is the hold button" || fail "the card does not have exactly one Chip, Deny"
[[ "$c" == *'id: yesBtn'* && "$c" == *'Accessible.name: "Hold for one second to approve"'* ]] && pass "Yes is named \"Hold for one second to approve\" for a screen reader" || fail "Yes has no accessible hold name"
if grep -iqE 'always|voice|speak|listen' <<<"$(grep -v '^ *//' <<<"$c")"; then fail "the card offers or names a voice or always-allow answer"; else pass "the card has no always-allow or voice text"; fi
grep -qF 'interval: 600' "$PET" && grep -qF 'onTriggered: pet.armed = true' "$PET" && grep -qF 'opacity: pet.armed ? 1 : 0.45' "$PET" && pass "Yes is greyed for a 600 ms arming timer after the card opens" || fail "Yes has no 600 ms arming timer"
grep -qF 'if (pet.armed && pet.cardOpen && pet.holding) holdAnim.restart()' "$PET" && pass "a press counts only if it starts after arming" || fail "a press before arming can start the hold"
[[ "$(grep -c 'readonly property int holdMs: 1000' "$PET")" == 1 && "$(grep -A8 'id: holdAnim' "$PET" | grep -c 'duration: pet.holdMs')" == 1 && "$(grep -c 'holdAnim.restart()' "$PET")" == 1 && "$(grep -c 'pet.approve()' "$PET")" == 1 ]] && pass "one 1000 ms hold (real time, not scaled by motion), started only by a press, ends in approve" || fail "the 1000 ms hold is not a single press-started animation"
[[ "$c" == *'onReleased: pet.rearmHold()'* && "$c" == *'onExited: pet.rearmHold()'* && "$c" == *'onCanceled: pet.rearmHold()'* && "$c" == *'Window.onActiveChanged: if (!Window.active) pet.rearmHold()'* ]] && pass "letting go, moving off, a cancelled press or losing focus resets the hold" || fail "a way out of the hold does not reset it"
grep -qF 'onApprovalTokenChanged: pet.rearm()' "$PET" && grep -qF 'onApprovalActionChanged: pet.rearm()' "$PET" && grep -qF 'onApprovalDirChanged: pet.rearm()' "$PET" && grep -qF 'onApprovalKindChanged: pet.rearm()' "$PET" && grep -qF 'onCardOpenChanged: pet.rearm()' "$PET" && pass "a change in the question (token, folder, action or kind) or a new card resets the hold and re-arms" || fail "a changed question does not reset the hold"
if grep -nE 'Keys\.on(Return|Enter|Space)Pressed|Keys\.onPressed|Qt\.Key_(Return|Enter|Space)|Shortcut' <(sed -n '/Held approvals (switch: pet-approvals)\. `confirm-pending`/,/end of the approval card/p' "$PET") | grep -q .; then fail "Enter or Space is bound in the approval card"; else pass "Enter and Space are bound to nothing in the card (Yes has no key route)"; fi
[[ "$c" == *'focus: true'* && "$(sed -n '/id: denyChip/,/pet.deny()/p' <<<"$c" | wc -l)" -ge 3 ]] && grep -qF 'denyChip.forceActiveFocus()' "$PET" && pass "focus and the first Tab stop are on Deny" || fail "Deny does not take focus first"
[[ "$(sed -n '/id: yesBtn/,/Accessible.name/p' <<<"$c" | grep -c 'activeFocusOnTab: true')" == 0 && "$c" != *'Accessible.onPressAction'* ]] && pass "Yes is not a Tab stop and has no press action from a screen reader" || fail "Yes can be reached or pressed by key or screen reader"
[[ "$c" == *'text: pet.approvalAction'* && "$c" == *'text: pet.kindText'* ]] && pass "the card shows the action verbatim and a word for its kind" || fail "the card lacks the verbatim action or the kind word"
grep -qF 'Keys.onEscapePressed: pet.cardOpen = false' "$PET" && grep -qF 'onCleared: pet.cardOpen = false' "$PET" && pass "Esc and a click away close the card without deciding" || fail "Esc or a click away does not close the card"
grep -qF 'Region { item: approvalCard.visible ? approvalCard : hit }' "$PET" && pass "the card takes the pointer; the rest of the window still does not" || fail "the card is not in the input mask"
grep -qF 'cardGap = Math.max(12, 200 - px)' "$PET" && pass "the card opens at least 200 px from the pointer" || fail "the card may open under the pointer"
t=$(grep -cE '^ *(running|enabled): .*(pet\.lives|pet\.move|Theme\.motion)' "$PET")
g=$(grep -E '^ *(running|enabled): .*(pet\.lives|pet\.move|Theme\.motion)' "$PET" | grep -c 'pet\.away && !pet\.priv')
[[ "$t" -ge 4 && "$t" == "$g" ]] && pass "the pet's move timers still stop while hidden or private ($t); the two it owns also stop while it holds" || fail "a pet timer lost its hidden-or-private guard"
[[ "$(grep -cE '^ *(running|enabled): .*pet\.holding' "$PET")" == 2 ]] && pass "the idle and frame timers stop while it holds an approval" || fail "a timer runs while the pet holds an approval"
if ! sed -n '/id: envelope/,/id: approvalCard/p' "$PET" | grep -qE 'Timer|interval:|SequentialAnimation|NumberAnimation|Behavior on'; then pass "the envelope adds no timer or animation"; else fail "the envelope adds a timer or animation"; fi
# The card's only timer is the 600 ms arming one, started only while the card is open; its only animation is the hold, running only while pressed.
[[ "$(grep -cE 'Timer \{|interval:' <<<"$c")" == 0 && "$(sed -n '/id: armTimer/,/^  }/p' "$PET" | grep -cE 'running:')" == 0 && "$(sed -n '/id: holdAnim/,/onFinished/p' "$PET" | grep -cE 'running:')" == 0 ]] && pass "the card has no timer of its own; the arming timer and the hold have no running: binding (the card starts them and a close stops them)" || fail "a card timer or animation runs on a binding"
grep -qF 'armTimer.stop();' "$PET" && grep -qF 'if (pet.cardOpen && pet.holding) armTimer.start();' "$PET" && pass "the arming timer starts only while the card is open" || fail "the arming timer can run with the card closed"
grep -qF 'petApprovalsFlag' "$REPO_ROOT/packaging/linux/shell/common/Config.qml" && grep -qF '/friday/pet-approvals' "$REPO_ROOT/packaging/linux/shell/common/Config.qml" && pass "the shell reads pet-approvals' flag file" || fail "the shell does not read pet-approvals' flag file"
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on Pet.qml and Config.qml (pet-approvals)" qmllint -I /usr/lib/qt6/qml -I "$REPO_ROOT/packaging/linux/shell" "$PET" "$REPO_ROOT/packaging/linux/shell/common/Config.qml"
else skip "qmllint (not installed)"; fi

echo "The pet stages a drop (pet-drop)"
CFG="$REPO_ROOT/packaging/linux/shell/common/Config.qml"
grep -qF 'petDropFlag && featureOn("pet-drop")' "$CFG" && grep -qF '/friday/pet-drop' "$CFG" && pass "the shell reads pet-drop's flag file and the switch" || fail "the shell does not read pet-drop"
grep -qF 'keys: Config.petDrop ? ["text/uri-list", "text/plain"] : ["text/uri-list"]' "$PET" && pass "text and links are taken only with the switch on" || fail "text is taken without the switch"
grep -qF 'if (Config.petDrop) { if (pet.caught(d)) d.acceptProposedAction(); return; }' "$PET" && pass "with the switch on a drop only stages (no ask in onDropped)" || fail "a drop does not stage first"
grep -qF 'What is this, in short?' <(sed -n '/id: drop/,$p' "$PET") && pass "with the switch off a dropped file is asked about as before" || fail "the switch-off drop changed"
# Nothing asks until a chip is clicked: the only places that start an ask are the old drop path, stagedAsk, the pet click and the two one-click ring lines.
d=$(grep -E '"friday", *"ask"' "$PET" | grep -vcE '^ *//')
[[ "$d" == 6 ]] && pass "an ask starts in six places only, each one a click or an Enter: the pet click, the old file drop, a staged chip, the ring's screen and selection lines, and the typed ask of pet-bubble ($d)" || fail "an unexpected ask route in Pet.qml ($d)"
c=$(sed -n '/Drops (switch: pet-drop). A drop only stages/,/end of the drop card/p' "$PET" | grep -v '^ *//')
for v in 'text: "Summarise"' 'text: "Explain"' 'text: "Ask..."' 'text: "Cancel"' 'text: "What is this?"'; do [[ "$c" == *"$v"* ]] || fail "the drop card lacks the chip $v"; done
pass "the drop card has Summarise, Explain, Ask..., What is this? and Cancel"
[[ "$(grep -cE 'Launch\.run|Process \{|running = true' <<<"$c")" == 1 ]] && pass "the drop card starts a process in one place only (stagedAsk)" || fail "the drop card runs something outside stagedAsk"
[[ "$(sed -n '/function caught/,/^  }/p' <<<"$c" | grep -cE 'Launch\.run|friday|FileView|Process')" == 0 ]] && pass "catching a drop reads and runs nothing" || fail "catching a drop reads or runs something"
grep -qF 'pet.stageGap = Math.max(12, 200 - px);' "$PET" && grep -qF 'anchors { right: hit.left; rightMargin: pet.stageGap; bottom: hit.bottom }' "$PET" && pass "the drop card opens at least 200 px from the pointer" || fail "the drop card may open under the pointer"
grep -qF 'Keys.onEscapePressed: pet.unstage()' "$PET" && grep -qF 'onCleared: pet.unstage()' "$PET" && grep -qF 'onClicked: pet.unstage()' "$PET" && pass "Cancel, Esc and a click away drop the item" || fail "the card cannot be dismissed one way"
grep -qF 'Region { item: stageCard.visible ? stageCard : hit }' "$PET" && pass "the drop card takes the pointer; the rest of the window still does not" || fail "the drop card is not in the input mask"
dbl=$(grep 'readonly property bool dropBlocked:' "$PET")
if [[ "$dbl" == *'pet.priv'* && "$dbl" == *'Friday.privateMode'* && "$dbl" == *'Friday.panicked'* && "$dbl" == *'pet.fullscreen'* ]] && grep -qF 'onDropBlockedChanged: if (pet.dropBlocked) pet.unstage()' "$PET"; then pass "private mode, panic and full screen refuse a drop and close the card"; else fail "a drop is not refused in private mode, after panic or full screen"; fi
if [[ "$c" == *Timer* || "$c" == *interval:* ]]; then fail "the drop card has a timer"; else pass "the drop card has no timer"; fi
[[ "$c" == *'--about'* && "$c" == *'--text'* && "$c" != *'@file'* ]] && pass "a staged ask goes through friday ask --about and --text" || fail "a staged ask does not use the CLI's own flags"
grep -qE 'URL|https' <<<"$(sed -n '/function caught/,/^  }/p' <<<"$c")" && grep -qF 'includes("@")' "$PET" && pass "a link with a login in it is refused" || fail "a link with a login is taken"
PRV="$REPO_ROOT/packaging/linux/shell/desktop/PetDropPreview.qml"
if grep -qF 'target: "petdrop"' "$PRV" && ! grep -qE 'Launch.run|Process|FileView|Timer' "$PRV"; then pass "the preview hook only shows the card (it asks and reads nothing)"; else fail "the drop preview hook does more than show the card"; fi
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on Pet.qml and Config.qml (pet-drop)" qmllint -I /usr/lib/qt6/qml -I "$REPO_ROOT/packaging/linux/shell" "$PET" "$CFG"
else skip "qmllint (not installed)"; fi

echo "The pet shows progress (pet-progress)"
CFG="$REPO_ROOT/packaging/linux/shell/common/Config.qml"
grep -qF 'petProgressFlag && featureOn("pet-progress")' "$CFG" && grep -qF '/friday/pet-progress' "$CFG" && pass "the shell reads pet-progress' flag file and the switch" || fail "the shell does not read pet-progress"
pc=$(sed -n '/^  \/\/ Progress (switch: pet-progress)/,/end of the progress block/p' "$PET" | grep -v '^ *//')
[[ -n "$pc" ]] && pass "the progress block is there" || fail "the progress block is missing"
[[ "$pc" != *Timer* && "$pc" != *interval:* && "$pc" != *Animation* && "$pc" != *Behavior* ]] && pass "the progress block has no timer or animation" || fail "the progress block has a timer or animation"
[[ "$pc" != *'%'* ]] && pass "no percent anywhere in the progress block" || fail "a percent in the progress block"
# The pips are driven by Friday.phase only, and only advance.
[[ "$pc" == *'Friday.phase'* && "$pc" == *'Math.max(pet.pipStage, n)'* && "$pc" == *'function onPhaseChanged() { pet.pipSync(); }'* ]] && pass "pips are set from the phase on a phase change, and only go up" || fail "pips are not driven by the phase alone"
[[ "$pc" == *'pet.pipStages[Friday.phase] || 0'* ]] && pass "an unknown or missing phase gives stage 0 (no pips)" || fail "an unknown phase may show pips"
python3 -I - "$PET" "$REPO_ROOT/packaging/linux/friday-link/Friday.qml" <<'PYEOF' && pass "every mapped phase is a real daemon phase and the three stages are all used" || fail "the phase to stage table does not match the phases"
import re, sys
pet = open(sys.argv[1]).read()
m = re.search(r'pipStages: \(\{(.*?)\}\)', pet, re.S)
table = dict((k, int(v)) for k, v in re.findall(r'(\w+): (\d)', m.group(1)))
fr = open(sys.argv[2]).read()
phases = re.findall(r'"(\w+)"', re.search(r'readonly property var phases: \[(.*?)\]', fr, re.S).group(1))
assert set(table) <= set(phases), set(table) - set(phases)
assert "idle" not in table
assert sorted(set(table.values())) == [1, 2, 3]
order = [table[p] for p in phases if p in table]
assert order == sorted(order), order
PYEOF
grep -qF 'visible: pet.progressOk && pet.parcel' "$PET" && grep -qF 'readonly property bool progressOk: Config.petProgress && !pet.away && !pet.priv && !pet.holding && !Friday.privateMode && !Friday.panicked' "$PET" && pass "private mode, panic, hidden, full screen and a held approval hide the pips and the parcel" || fail "the pips or parcel can show while stepped aside"
grep -qF '/^completed$/i.test(Friday.lastOutcome)' "$PET" && grep -qF 'Qt.callLater(pet.parcelCheck)' "$PET" && pass "only a completed goal leaves a parcel" || fail "the parcel is not limited to completed"
grep -qF 'function openParcel() { pet.parcel = false; Answer.openFull(); }' "$PET" && grep -qF 'if (pet.parcel && Date.now() - pet.parcelAt > 60000) pet.parcel = false;' "$PET" && pass "a click opens the last answer; the existing idle tick ends the parcel" || fail "the parcel click or expiry changed"
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on Pet.qml and Config.qml (pet-progress)" qmllint -I /usr/lib/qt6/qml -I "$REPO_ROOT/packaging/linux/shell" "$PET" "$CFG"
else skip "qmllint (not installed)"; fi

echo "The pet takes a typed ask and a held talk (pet-bubble)"
CFGB="$REPO_ROOT/packaging/linux/shell/common/Config.qml"
grep -qF 'readonly property bool petBubble: petBubbleFlag && featureOn("pet-bubble")' "$CFGB" && grep -qF '/friday/pet-bubble' "$CFGB" && grep -qF 'bubbleFile.reload()' "$CFGB" && pass "the shell reads pet-bubble's flag file (watched, and re-read on the existing tick) and the switch" || fail "the shell does not read pet-bubble"
b=$(sed -n '/^  \/\/ Anchored ask (switch: pet-bubble)/,/end of the bubble block/p' "$PET" | grep -v '^ *//')
[[ -n "$b" ]] && pass "the bubble block is in one place" || fail "no bubble block found"
[[ "$b" != *Timer* && "$b" != *interval:* && "$b" != *Animation* && "$b" != *Behavior* ]] && pass "the bubble block has no timer or animation (the hold rides the existing press timer)" || fail "the bubble block has a timer or animation"
# The typed ask is ONE argv element, never built into a shell string.
sa=$(sed -n '/function sendAsk(t)/,/^  }/p' <<<"$b")
[[ "$sa" == *'Launch.run(["friday", "ask", q.startsWith("-") ? " " + q : q]);'* && "$sa" != *'sh'*'-c'* && "$sa" != *'bash'* && "$(grep -cE 'Launch.run' <<<"$sa")" == 1 ]] && pass "the typed text is passed to friday ask as one argument (never through a shell string)" || fail "the typed ask is not one argv element"
grep -qE '"(sh|bash|zsh)"' <<<"$b" && fail "the bubble block starts a shell" || pass "the bubble block starts no shell"
[[ "$sa" == *'if (q === "" || !pet.askShown) return;'* ]] && pass "empty text sends nothing, and nothing is sent while the box is not shown" || fail "an empty ask can be sent"
[[ "$b" == *'Keys.onEscapePressed: pet.askOpen = false'* && "$b" == *'onCleared: { pet.askOpen = false; pet.stopTalk(); }'* && "$b" == *'onAccepted: pet.sendAsk(text)'* ]] && pass "Enter sends; Esc and a click away close the box and send nothing" || fail "the box cannot be dismissed one way"
[[ "$b" == *'Accessible.name: "Ask FRIDAY"'* && "$b" == *'Accessible.role: Accessible.EditableText'* && "$b" == *'text: "Ask FRIDAY…"'* ]] && pass "the field has an accessible name and the placeholder Ask FRIDAY…" || fail "the field lacks its accessible name or placeholder"
grep -qF 'Region { item: askCard.visible ? askCard : hit }' "$PET" && grep -qF 'pet.askGap = Math.max(12, 200 - px);' "$PET" && grep -qF 'anchors { right: hit.left; rightMargin: pet.askGap; bottom: hit.bottom }' "$PET" && pass "the box takes the pointer and opens at least 200 px from it" || fail "the box may open under the pointer or is not in the input mask"
# Private mode, panic, hidden, full screen and a held approval show no box and never listen.
bb=$(grep 'readonly property bool bubbleBlocked:' "$PET")
[[ "$bb" == *'pet.dropBlocked || pet.holding || pet.away'* ]] && grep -qF 'readonly property bool askShown: pet.askOpen && !pet.bubbleBlocked' "$PET" && grep -qF 'readonly property bool dropBlocked: pet.priv || Friday.privateMode || Friday.panicked || Etiquette.hidden || pet.fullscreen' "$PET" && pass "private mode, panic, a hidden or full-screen pet and a held approval show no box and never listen" || fail "the bubble is not refused in a private or stepped-aside state"
# The hold: the mic starts in one place, only from a press that is still held and after voice status says on.
[[ "$(grep -c '"hold", "start"' <<<"$b")" == 1 && "$(grep -c 'holdStart.running = true' <<<"$b")" == 1 ]] && pass "friday hold start is in one place and started from one line" || fail "friday hold start can run from another place"
vs=$(sed -n '/id: voiceCmd/,/id: holdStart/p' <<<"$b")
[[ "$vs" == *'command: ["friday", "voice", "status"]'* && "$vs" == *'if (pet.bubbleBlocked || !pet.bubbleOn) return;'* && "$vs" == *'if (!/^Voice: on/.test(text)) { pet.line = "Voice is off: friday voice setup"; bubbleHide.restart(); return; }'* && "$vs" == *'if (!tap.pressed || tap.pressSeq !== pet.talkSeq || tap.moved) return;'* ]] && pass "the mic needs voice on, the same press still held, and no blocked state; without voice the hold says Voice is off: friday voice setup" || fail "the mic can start without a held press or without voice"
[[ "$(grep -c 'pet.startTalk(' "$PET")" == 1 && "$(grep -c 'startTalk(tap.pressSeq)' "$PET")" == 1 ]] && pass "talking starts only from the press timer" || fail "talking starts from another place"
# Every stop path runs `friday hold end` (stopTalk), and only stopTalk runs it.
[[ "$(grep -c '"hold", "end"' <<<"$b")" == 2 ]] && pass "friday hold end is run by stopTalk (and by the start's exit, so the end never overtakes the start)" || fail "friday hold end is run from an unexpected place"
st=$(sed -n '/function stopTalk()/,/^  }/p' <<<"$b")
[[ "$st" == *'if (!pet.talking) return;'* && "$st" == *'pet.talking = false;'* ]] || fail "stopTalk is not guarded by talking"
ok=1
for w in 'onReleased: pet.stopTalk()' 'onCanceled: pet.stopTalk()' 'Keys.onEscapePressed: pet.stopTalk()' 'Window.onActiveChanged: if (!Window.active) pet.stopTalk()' "onExited: { lastX = -1; pet.stopTalk(); }" 'onVisibleChanged: if (!pet.visible) pet.stopTalk()' 'Component.onDestruction: pet.stopTalk()' 'onCleared: { pet.askOpen = false; pet.stopTalk(); }' 'onBubbleBlockedChanged: if (pet.bubbleBlocked) { pet.stopTalk(); pet.askOpen = false; }' 'function onPetBubbleChanged() { if (!Config.petBubble) pet.stopTalk(); }'; do
  grep -qF -- "$w" "$PET" || { ok=0; echo "  missing stop path: $w"; }
done
[[ $ok == 1 ]] && pass "release, cancel, Esc, losing focus, the pointer leaving, a click away, hiding, a blocked state (private, panic, full screen), the switch going off and the shell reloading all run friday hold end" || fail "a stop path does not run friday hold end"
grep -qF 'environment: ({ FRIDAY_HOLD_DELAY: "0" })' "$PET" && pass "the hold starts recording at once (the pet's own 0.4 s press is the hold)" || fail "the hold has a second delay"
[[ "$(grep -c 'FRIDAY_HOLD_DELAY' "$REPO_ROOT/packaging/linux/friday")" -ge 1 ]] && grep -qF 'most=30' "$REPO_ROOT/packaging/linux/friday" && pass "friday hold caps a recording at 30 s by itself" || fail "friday hold has no length cap"
[[ "$(sed -n '/id: micMark/,/^  }/p' <<<"$b" | grep -cE 'Timer|Animation|Behavior')" == 0 && "$b" == *'visible: pet.talking'* ]] && pass "the listening look is a still microphone shown only while talking" || fail "the listening look animates or shows when not talking"
grep -qF 'opacity: pet.priv ? 0.55 : pet.talking ? 0.6 :' "$PET" && pass "the pose is dimmed while listening (no new sprite)" || fail "the pose is not dimmed while listening"
# A click opens the box you can close, whatever the switch says (hardware report 1, finding 12:
# the central box it used to open could not be closed by a click).
grep -qF 'else if (!pet.bubbleBlocked && (pet.bubbleOn || pet.hmon !== null)) pet.toggleAsk(m.x);' "$PET" && grep -qF 'else Launch.run(["friday", "ask"]);' "$PET" && pass "a click opens the box with pet-bubble off too (in a blocked state, or off Hyprland without the switch, it runs friday ask)" || fail "a click does not open the box beside the pet"
cb=$(sed -n '/id: askClose/,/^    }/p' <<<"$b")
[[ "$cb" == *'Accessible.name: "Close"'* && "$cb" == *'onClicked: pet.askOpen = false'* && "$b" == *'width: parent.width - 24 - askClose.width - 4'* && "$cb" != *'Launch'* ]] && pass "the box has a close button, and it sends nothing" || fail "the box has no close button"
[[ "$(grep -c 'running: .*pet\.bubbleOn' "$PET")" == 1 && "$(grep -c 'ringPoke' "$PET")" == 2 ]] && pass "the only running binding on the switch is the press timer; the ring's Poke line is added only with the switch on" || fail "an unexpected binding on pet-bubble"
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on Pet.qml and Config.qml (pet-bubble)" qmllint -I /usr/lib/qt6/qml -I "$REPO_ROOT/packaging/linux/shell" "$PET" "$CFGB"
else skip "qmllint (not installed)"; fi

echo "Pet.qml and Config.qml: no method or property name is declared twice (a bad merge once did)"
dup=$(python3 -I - "$PET" "$REPO_ROOT/packaging/linux/shell/common/Config.qml" <<'PYEOF'
import re, sys
bad = []
for f in sys.argv[1:]:
    s = open(f).read()
    for kind, rx in (("function", r"^  function (\w+)\("), ("property", r"^  (?:readonly )?property \w+ (\w+)")):
        names = re.findall(rx, s, re.M)
        bad += [f"{f.rsplit('/', 1)[-1]}: {kind} {n}" for n in sorted({n for n in names if names.count(n) > 1})]
print("ok" if not bad else "; ".join(bad))
PYEOF
)
[[ "$dup" == ok ]] && pass "no method or property is declared twice in Pet.qml or Config.qml" || fail "duplicate declarations: $dup"

echo "Pet.qml: everything drawn is placed from hit (a flinch once left the pet at the window's left edge)"
pp=$(python3 -I - "$PET" <<'PYEOF'
import re, sys
s = open(sys.argv[1]).read()
bad = []
# No animation may write x or y of the drawn pet (body, scarf) or of hit: they move by their bindings only.
for m in re.finditer(r'target: *(body|hit|scarfItem)\b[^\n]*', s):
    blk = s[m.start():m.start() + 200].split('\n')[0]
    if re.search(r'property: *"(x|y)"', blk): bad.append("an animation writes " + m.group(1) + " x/y")
if re.search(r'Behavior on (x|y)\b', s): bad.append("a Behavior on x or y")
if re.search(r'\b(body|hit|scarfItem)\.(x|y) *=[^=]', s): bad.append("a script assigns x/y")
# Their x and y bindings start from hit and add only the sheet table and the shake offset.
for name in ("body", "scarfItem"):
    m = re.search(r'id: ' + name + r'\n(.*?)\n  \}', s, re.S)
    xs = re.findall(r'^    x: (.*)$', m.group(1), re.M) if m else []
    if len(xs) != 1 or not xs[0].startswith("hit.x + ") or not xs[0].endswith("+ pet.shakeX"): bad.append(name + ".x is not hit.x + sheet table + pet.shakeX")
m = re.search(r'id: body\n(.*?)\n  \}', s, re.S)
ys = re.findall(r'^    y: (.*)$', m.group(1), re.M) if m else []
if ys != ["hit.y + pet.g.oy * pet.k"]: bad.append("body.y is not hit.y + the sheet table")
print("ok" if not bad else "; ".join(bad))
PYEOF
)
[[ "$pp" == ok ]] && pass "body and scarf x/y derive only from hit, the sheet table and the shake offset; no animation or script writes them" || fail "the drawn pet can leave its click area: $pp"
grep -qF 'target: pet; property: "shakeX"' "$PET" && pass "the flinch moves only the shake offset" || fail "the flinch does not move the shake offset"

echo "Config.qml: each FileView has one id and one path (a bad merge once fused two)"
fv=$(python3 -I - "$REPO_ROOT/packaging/linux/shell/common/Config.qml" <<'PYEOF'
import re, sys
s = open(sys.argv[1]).read()
bad = []
for m in re.finditer(r"FileView \{(.*?)\n  \}", s, re.S):
    body = m.group(1)
    if len(re.findall(r"^    id:", body, re.M)) != 1 or len(re.findall(r"^    path:", body, re.M)) != 1:
        bad.append(body.strip().splitlines()[0])
print("ok" if not bad else "bad block near: " + "; ".join(bad))
PYEOF
)
[[ "$fv" == ok ]] && pass "every FileView in Config.qml has exactly one id and one path" || fail "Config.qml FileView: $fv"

echo "The pet grows up and lives (pet-living)"
PETS="$REPO_ROOT/packaging/linux/shell/pets/cookie"
# Every sheet in Pet.qml's table is on disk at exactly 8 x 6 of its cell, and the table lists no more and no fewer than Cookie's six new sheets.
sheets=$(python3 -I - "$PET" "$PETS" <<'PYEOF'
import re, struct, sys
pet, d = sys.argv[1], sys.argv[2]
rows = re.findall(r'"([a-z/]+)": \{ w: (\d+), h: (\d+), ox: (-?\d+), oy: (-?\d+) \}', open(pet).read())
want = {"walk", "dance", "stretch", "play", "sleep", "baby/idle"}
bad = [] if {r[0] for r in rows} == want else ["table lists " + ",".join(sorted(r[0] for r in rows))]
for name, w, h, _, _ in rows:
    try:
        wh = struct.unpack(">II", open(f"{d}/{name}.png", "rb").read(24)[16:24])
    except OSError:
        bad.append(name + " missing"); continue
    if wh != (8 * int(w), 6 * int(h)):
        bad.append(f"{name} is {wh[0]}x{wh[1]}, table says {8*int(w)}x{6*int(h)}")
    # A cell must not be absurdly big (memory): under 3 MP a sheet.
    if wh[0] * wh[1] > 3_000_000:
        bad.append(name + " is over 3 megapixels")
print("ok" if not bad else "; ".join(bad))
PYEOF
)
[[ "$sheets" == ok ]] && pass "Cookie's six life sheets exist, each 8x6 cells of the size Pet.qml's table says" || fail "life sheets: $sheets"
[[ "$(grep -c 'pet\.dir +' "$PET")" == 1 ]] && grep -qF 'source: pet.sheet === "" ? "" : pet.dir + pet.sheet + ".png"' "$PET" && pass "one image loads one sheet by name: only the sheet in use is loaded" || fail "the pet loads more than the sheet in use"
grep -qF 'readonly property bool lively: lives && Config.petLiving' "$PET" && grep -qF 'species === "cookie"' "$PET" && pass "living needs the pet-living switch and is Cookie only" || fail "living is not gated on pet-living and Cookie"
grep -qF 'petLivingFlag' "$REPO_ROOT/packaging/linux/shell/common/Config.qml" && grep -qF '/friday/pet-living' "$REPO_ROOT/packaging/linux/shell/common/Config.qml" && pass "the shell reads pet-living's flag file" || fail "the shell does not read pet-living's flag file"
[[ "$(grep -c 'Timer {' "$PET")" == 9 ]] && pass "the pet has its nine timers (seven plus the approval card's arming one and the press one; pet-living and pet-bubble add none)" || fail "the pet's timer count changed"
grep -qF 'actCmd.command = ["friday-ctl", "pet", "act"].concat(pet.canWalk ? ["walk"] : [])' "$PET" && pass "activities are rolled by the engine on the existing idle tick" || fail "the idle tick does not ask the engine"
t=$(sed -n '/function tick()/,/^  }/p' "$PET")
[[ "$t" == *'if (!pet.lively) { pet.move = "idle"; return; }'* ]] && pass "with the switch off the idle tick is exactly the old one (a breath)" || fail "the idle tick changed for a pet that is not living"
w=$(grep -A1 'readonly property bool canWalk:' "$PET" | tr -d '\n')
if [[ "$w" == *'Theme.motion'* && "$w" == *'!Friday.working'* && "$w" == *'!tap.containsMouse'* && "$w" == *'pet.line === ""'* && "$w" == *'!pet.asleep'* ]]; then pass "a walk needs motion, no work, no pointer on the pet, no bubble and an awake pet"; else fail "canWalk lost a guard"; fi
d=$(sed -n '/function doAct(m)/,/^  }/p' "$PET")
if [[ "$d" == *'pet.away'* && "$d" == *'pet.priv'* && "$d" == *'pet.holding'* && "$d" == *'Friday.working'* && "$d" == *'!Theme.motion'* ]]; then pass "private, full screen, a held approval, work and reduced motion all win over an activity"; else fail "doAct lost a guard"; fi
grep -qF 'function onContainsMouseChanged() { if (tap.containsMouse && pet.move === "walk") pet.move = ""; }' "$PET" && pass "the pointer arriving stops a walk" || fail "a walk does not stop for the pointer"
grep -qF 'onMoveChanged: { frame = 0; if (move !== "walk") walkAnim.stop(); }' "$PET" && grep -qF 'flinch.stop(); shakeX = 0; eggSway.stop(); ritual.stop(); bubbleHide.stop(); visitEnd.stop(); walkAnim.stop();' "$PET" && pass "a walk stops with its move and when the pet is hidden or private" || fail "a walk can outlive its move"
r=$(sed -n '/function rouse(quiet)/,/^  }/p' "$PET")
[[ "$r" == *'!Theme.motion'* ]] && pass "waking plays no stretch with reduced motion" || fail "waking stretches with reduced motion"
n=$(sed -n '/function nap()/,/^  }/p' "$PET")
[[ "$n" == *'pet.away'* && "$n" == *'pet.priv'* && "$n" == *'pet.holding'* && "$n" == *'Friday.working'* ]] && pass "it does not doze while hidden, private, holding an approval or working" || fail "nap lost a guard"
grep -qF 'if (isIdle) pet.nap();' "$PET" && grep -qF 'pet.rouse(false); pet.life(["wake"]);' "$PET" && pass "it dozes off when the idle monitor says you are away and wakes when you are back" || fail "the idle monitor does not put it to sleep and wake it"
if sed -n '/id: scarfItem/,/Accessible.name: "A red scarf"/p' "$PET" | grep -qE 'Timer|Animation|Behavior|layer\.enabled'; then fail "the scarf has a timer, animation or texture"; else pass "the scarf is a plain still drawing (no timer, animation or texture)"; fi
grep -qF 'function preview(words: string): string' "$PET" && pass "a move can be previewed through quickshell ipc (friday shell ipc pet preview)" || fail "no preview call"
c=$(grep -A4 'if sub == "act"' "$REPO_ROOT/services/mobile/src/bin/friday-ctl.rs")
[[ "$c" == *'opt_in_on("pet-living")'* ]] && pass "friday-ctl pet act answers idle unless pet-living is on" || fail "pet act is not gated on pet-living"
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on Pet.qml and Config.qml (pet-living)" qmllint -I /usr/lib/qt6/qml -I "$REPO_ROOT/packaging/linux/shell" "$PET" "$REPO_ROOT/packaging/linux/shell/common/Config.qml"
else skip "qmllint (not installed)"; fi

echo "The pet shows why a failure happened and has a right-click ring (pet-ring)"
CFGQ="$REPO_ROOT/packaging/linux/shell/common/Config.qml"
grep -qF 'readonly property bool ringOn: Config.petRing' "$PET" && grep -qF 'readonly property bool petRing: petRingFlag && featureOn("pet-ring")' "$CFGQ" && pass "the ring and the failure mark need the pet-ring switch" || fail "pet-ring is not gated on its switch"
grep -qF 'petRingFlag' "$CFGQ" && grep -qF '/friday/pet-ring' "$CFGQ" && grep -qF 'ringFile.reload()' "$CFGQ" && pass "the shell reads pet-ring's flag file (watched, and re-read on the existing tick)" || fail "the shell does not read pet-ring's flag file"
r=$(sed -n '/A failure.s why and the right-click ring (switch: pet-ring)\. Everything/,/end of the ring/p' "$PET")
[[ -n "$r" ]] && pass "the ring block is in one place after the approval card" || fail "no ring block found"
[[ "$r" == *'readonly property bool failShown: pet.ringOn && pet.failMark && !pet.ringBusy'* && "$r" == *'readonly property bool ringBusy: pet.priv || pet.away || pet.holding'* ]] && pass "the failure mark needs the switch and is not shown in private mode, while hidden or while an approval is held" || fail "the failure mark lost a guard"
[[ "$r" == *'pet.failMark = !pet.priv && Friday.lastFailed && !/cancel/i.test(Friday.lastOutcome);'* && "$r" == *'if (Friday.working) { pet.failMark = false; pet.whyOpen = false; }'* ]] && pass "a failed ask or goal sets the mark; a new ask or a good answer clears it (a cancel is not a failure)" || fail "the mark is not driven by Friday.lastFailed"
[[ "$r" == *'Number(Friday.last.completed_ms || 0)'* && "$r" == *'if (pet.failSeen < 0) { pet.failSeen = d; return; }'* && "$r" == *'if (!pet.ringOn || !Friday.present) return;'* ]] && pass "a failure from before the shell started is not news, and nothing is read with the switch off" || fail "the mark can show an old failure"
if sed -n '/id: failMarkItem/,/^  }/p' <<<"$r" | grep -qE 'Timer|Animation|Behavior'; then fail "the failure mark animates or has a timer"; else pass "the failure mark is a still shape (no timer, animation or behaviour)"; fi
grep -qF 'command: ["friday", "fix-it"]' <<<"$r" && pass "the card's reason is what friday fix-it says (a cause and one step, no raw error)" || fail "the card's reason is not friday fix-it"
if grep -qE 'lastDetail|Friday\.lastGoal \+|result|error:' <<<"$(grep -v '^ *//' <<<"$r" | grep -v 'Theme.error')"; then fail "the card could show a raw result or error"; else pass "the card never shows the raw result or error"; fi
[[ "$r" == *'if (Answer.goal !== "") Answer.askAgain();'* ]] && pass "Retry is the answer pill's Ask again (Answer.askAgain)" || fail "Retry is not the answer pill's route"
[[ "$(grep -c 'text: "Retry"' <<<"$r")" == 1 && "$(grep -c 'text: "Close"' <<<"$r")" == 1 && "$(sed -n '/id: whyCard/,/id: ringCard/p' <<<"$r" | grep -c 'Chip {')" == 2 ]] && pass "the why card has two buttons, Retry and Close" || fail "the why card does not have exactly Retry and Close"
grep -qF 'function whyClosed() { pet.whyOpen = false; pet.failMark = false; }' <<<"$r" && grep -qF 'onClicked: pet.whyClosed()' <<<"$r" && pass "Close clears the mark" || fail "Close does not clear the mark"
[[ "$r" == *'Keys.onEscapePressed: pet.whyOpen = false'* && "$r" == *'Keys.onEscapePressed: pet.ringOpen = false'* && "$r" == *'onCleared: { pet.ringOpen = false; pet.whyOpen = false; }'* ]] && pass "Esc and a click away close the why card and the ring" || fail "Esc or a click away does not close them"
grep -qF 'Region { item: ringCard.visible ? ringCard : hit }' "$PET" && grep -qF 'Region { item: whyCard.visible ? whyCard : hit }' "$PET" && pass "the ring and the why card take the pointer; the rest of the window still does not" || fail "the ring or the why card is not in the input mask"
ring=$(sed -n '/function ringRun(id)/,/^  }/p' "$PET")
want=('friday", "ask", "--screen"' 'friday", "ask", "--selection"' 'friday", "mute", "pet", "--for", "1h"' 'friday", "private", Friday.privateMode ? "off" : "on"' 'friday", "panic"')
ok=1; for w in "${want[@]}"; do grep -qF "$w" <<<"$ring" || ok=0; done
[[ $ok == 1 && "$(grep -c 'Launch.run' <<<"$ring")" == 5 && "$(grep -c 'id === ' <<<"$ring")" == 6 ]] && pass "the ring has five lines and each is one existing command (ask --screen, ask --selection, mute pet --for 1h, private on|off, panic), plus the Poke line pet-bubble adds" || fail "a ring line is not exactly one existing command"
hints=$(grep -cE '^ *\{ id: "[a-z]+", label: .*hint: .*"friday ' <<<"$r"); [[ "$hints" == 5 ]] && pass "each ring line names its command on the menu (a hint under the label)" || fail "a ring line does not name its command ($hints hints)"
for cmd in 'friday ask --screen' 'friday ask --selection' 'friday mute pet --for 1h' 'friday private on' 'friday panic'; do
  grep -qF "$cmd" "$REPO_ROOT/docs/USING.md" || fail "USING.md does not name: $cmd"
done; pass "USING.md names every ring command"
# Private mode: the pose's own two-line menu comes first; the ring is behind it and its card is not shown while private.
a=$(grep -n 'if (pet.priv) { pet.menuOpen = !pet.menuOpen; return; }' "$PET" | cut -d: -f1); b=$(grep -n 'if (pet.ringOn) pet.toggleRing()' "$PET" | cut -d: -f1)
[[ -n "$a" && -n "$b" && "$a" -lt "$b" && "$r" == *'readonly property bool ringShown: pet.ringOpen && pet.ringOn && !pet.ringBusy'* && "$r" == *'function onPrivChanged() { if (pet.priv) { pet.failMark = false; pet.whyOpen = false; pet.ringOpen = false; } }'* ]] && pass "in the private pose the old two-line menu answers the click and the ring and the why card close" || fail "the ring can open in the private pose"
grep -qF 'if (m.button === Qt.RightButton) { if (pet.ringOn) pet.toggleRing(); else pet.life(["touch", "poke"]); }' "$PET" && pass "with the switch off a right click pokes exactly as before" || fail "the right click changed with the switch off"
[[ "$(grep -c 'pet.life(\["touch", "poke"\])' "$PET")" == 3 && "$r" == *'else { pet.rouse(false); pet.life(["touch", "poke"]); }'* ]] && pass "the poke has three routes only: the old right click (switch off), the long press (pet-bubble off) and the ring's Poke line (pet-bubble on)" || fail "the poke has another route"
[[ "$r" == *'running: (pet.bubbleOn ? !pet.bubbleBlocked : pet.ringOn) && tap.pressed && tap.pressedButtons === Qt.LeftButton && !tap.moved && !pet.ringBusy'* && "$r" == *'interval: pet.bubbleOn ? 400 : 600'* && "$r" == *'repeat: false'* ]] && pass "the long press is a 600 ms timer that runs only while the pet is pressed, still, with the switch on" || fail "the long-press timer can run when not pressed"
grep -qF 'if (pressed && Math.abs(m.x - pressX) + Math.abs(m.y - pressY) > 8) moved = true;' "$PET" && grep -qF 'if (tap.longDone) { tap.longDone = false; return; }' "$PET" && pass "moving cancels the long press and a poke's release asks nothing" || fail "the long press does not stop on a move"
if grep -nE '^ *(running|enabled):.*(pet\.ringOn|failMark|ringOpen|whyOpen)' "$PET" | grep -v 'tap.pressed' | grep -q .; then fail "a timer runs on the ring's state without a press"; else pass "no timer runs on the ring's or the mark's state (nothing new runs at rest)"; fi
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on Pet.qml and Config.qml (pet-ring)" qmllint -I /usr/lib/qt6/qml -I "$REPO_ROOT/packaging/linux/shell" "$PET" "$CFGQ"
else skip "qmllint (not installed)"; fi

echo "Hyprland Lua configs parse"
LUAC=$(command -v luac5.4 || command -v luac || true)
LUA=$(command -v lua5.4 || command -v lua || true)
if [[ -n "$LUAC" || -n "$LUA" ]]; then
  while IFS= read -r f <&3; do
    label=${f#"$REPO_ROOT"/}
    [[ -n "$LUAC" ]] && expect "luac -p $label" "$LUAC" -p "$f"
    [[ -n "$LUA" ]] && expect "lua loadfile $label" "$LUA" -e 'assert(loadfile(assert(arg[0]))); os.exit(0)' "$f" </dev/null
  done 3< <(find "$REPO_ROOT/packaging/linux/hyprland" "$AIROOTFS/etc/skel/.config/hypr" "$AIROOTFS/usr/share/friday/dots-hyprland/.config/hypr" -name '*.lua' | sort)
else skip "Lua syntax (no lua/luac)"; fi
if grep -ri 'omarchy' "$REPO_ROOT/packaging/linux/hyprland"; then
  fail "packaging/linux/hyprland still mentions omarchy"
else
  pass "packaging/linux/hyprland has no omarchy references"
fi

echo "Hyprland accepts the shipped configs (Hyprland --verify-config)"
# Hyprland refuses to run as root: as root (CI) the checks run as `nobody`,
# otherwise as the user running them.
unpriv=()
if [ "$(id -u)" = 0 ]; then command -v runuser >/dev/null 2>&1 && unpriv=(runuser -u nobody --) || unpriv=(false); fi
if need Hyprland && [ "${unpriv[0]:-}" != false ]; then
  for cfg in "usr/share/friday/dots-hyprland/.config/hypr:Dots-Hyprland" "etc/skel/.config/hypr:FRIDAY OS"; do
    src="$AIROOTFS/${cfg%%:*}"; label="${cfg##*:}"
    # Outside $WORK: mktemp's 0700 directory is not reachable by `nobody`.
    H=$(mktemp -d /tmp/friday-hypr-verify.XXXXXX); chmod 755 "$H"
    mkdir -p "$H/.config"; cp -a "$src" "$H/.config/hypr"; chmod -R a+rwX "$H"
    out=$(cd "$H" && "${unpriv[@]}" env HOME="$H" XDG_CONFIG_HOME="$H/.config" XDG_STATE_HOME="$H/.local/state" XDG_RUNTIME_DIR="$H" \
      FRIDAY_HYPR_DIR="$REPO_ROOT/packaging/linux/hyprland" timeout 60 \
      Hyprland --verify-config -c "$H/.config/hypr/hyprland.lua" 2>&1)
    if grep -q "config ok" <<<"$out"; then pass "$label config"
    else
      fail "$label config:"
      if grep -q "Config parsing result" <<<"$out"; then sed -n '/Config parsing result/,$p' <<<"$out"
      else tail -n 5 <<<"$out"; fi | sed 's/^/      /'
    fi
    rm -rf "$H"
  done
else skip "Hyprland config verification (needs Hyprland)"; fi
echo "Hyprland accepts FRIDAY Material's window look, colours and rules (on top of FRIDAY OS's config)"
if need Hyprland && [ "${unpriv[0]:-}" != false ]; then
  H=$(mktemp -d /tmp/friday-hypr-verify.XXXXXX); chmod 755 "$H"
  mkdir -p "$H/.config"; cp -a "$AIROOTFS/etc/skel/.config/hypr" "$H/.config/hypr"
  printf 'for _, name in ipairs({ "look", "colors", "rules" }) do dofile("%s/packaging/linux/material/hypr/" .. name .. ".lua") end\n' "$REPO_ROOT" >>"$H/.config/hypr/hyprland.lua"
  chmod -R a+rwX "$H"
  out=$(cd "$H" && "${unpriv[@]}" env HOME="$H" XDG_CONFIG_HOME="$H/.config" XDG_STATE_HOME="$H/.local/state" XDG_RUNTIME_DIR="$H" \
    FRIDAY_HYPR_DIR="$REPO_ROOT/packaging/linux/hyprland" timeout 60 \
    Hyprland --verify-config -c "$H/.config/hypr/hyprland.lua" 2>&1)
  if grep -q "config ok" <<<"$out"; then pass "FRIDAY OS config with FRIDAY Material's files"
  else fail "FRIDAY OS config with FRIDAY Material's files:"; sed -n '/Config parsing result/,$p' <<<"$out" | sed 's/^/      /'; fi
  rm -rf "$H"
else skip "Hyprland verification of FRIDAY Material's files (needs Hyprland)"; fi

echo "FRIDAY Shell can be used with a screen reader"
# Whatever takes keyboard focus says what it is; an icon-only button says
# what it does (its tooltip is its name).
nameless=""
while IFS= read -r f; do grep -q 'Accessible.role' "$f" || nameless+="${f#"$REPO_ROOT"/} "; done \
  < <(grep -rl 'activeFocusOnTab: true' "$REPO_ROOT/packaging/linux/shell")
[ -z "$nameless" ] && pass "every focusable control has an accessible role" || fail "no Accessible.role in: $nameless"
unnamed=$(grep -rn -A8 'IconButton {' "$REPO_ROOT/packaging/linux/shell" --include='*.qml' \
  | awk '/IconButton \{/ { if (n) print at; at = $0; n = 1; if ($0 ~ /tooltip:/) n = 0; next } /tooltip:/ { n = 0 } /^--$/ { if (n) print at; n = 0 } END { if (n) print at }' \
  | grep -v 'components/IconButton.qml' || true)
[ -z "$unnamed" ] && pass "every icon button has a name" || fail "icon buttons with no tooltip (name): $unnamed"
# The answer pill: every Chip there has a label (its accessible name), and
# the card, the answer text and the follow-up box announce themselves.
PILL="$REPO_ROOT/packaging/linux/shell/answer/AnswerPill.qml"
chipless=$(awk '/Chip \{/ { if (open && !has) bad++; open = 1; has = ($0 ~ /text:/); next } open && /text:/ { has = 1 } /^      }$/ { if (open && !has) bad++; open = 0 } END { print bad + 0 }' "$PILL")
[ "$chipless" = 0 ] && pass "every answer pill chip has a label" || fail "answer pill: $chipless chip(s) with no text (no accessible name)"
for need in 'Accessible.role: Accessible.Dialog' 'Accessible.role: Accessible.StaticText' 'Accessible.role: Accessible.EditableText'; do
  grep -qF -- "$need" "$PILL" && pass "answer pill has $need" || fail "answer pill lacks $need"
done
for need in 'That was wrong' 'Try a better model' 'Try another model' 'wrong-retry-button' '!card.showWrongRetry'; do
  grep -qF -- "$need" "$PILL" && pass "answer pill has $need" || fail "answer pill lacks $need"
done
ANSWER_SVC="$REPO_ROOT/packaging/linux/friday-link/Answer.qml"
grep -qF -- '!root.isPrivateOrLocal(root.meta)' "$ANSWER_SVC" \
  && pass "Answer.qml blocks Try another/better model in private mode or local answers" \
  || fail "Answer.qml lacks private/local guard on canTryAnother"

echo "FRIDAY Shell's look reaches Hyprland"
F_CLI="$REPO_ROOT/packaging/linux/friday"
THEME_QML="$REPO_ROOT/packaging/linux/shell/common/Theme.qml"
# The window borders use the palettes' accent and outline: the CLI's copy of
# them must match Theme.qml.
for pal in core ember polar frost moss dawn walnut rose nocturne mauve neon eclipse contrast; do
  block=$(sed -n "/readonly property var $pal: ({/,/})/p" "$THEME_QML")
  acc=$(grep -oE 'accent: "#[0-9a-f]{6}"' <<<"$block" | grep -oE '[0-9a-f]{6}')
  out=$(grep -oE 'outline: "#[0-9a-f]{6}"' <<<"$block" | grep -oE '[0-9a-f]{6}')
  line=$(grep -E "^ +(\*\)\s+palette=)?$pal\)? .*accent=" "$F_CLI" | head -1)
  if [[ -n "$acc" && "$line" == *"accent=$acc outline=$out"* ]]; then pass "$pal: window borders match the shell ($acc / $out)"
  else fail "$pal: friday's hypr-look colours ($line) differ from Theme.qml ($acc / $out)"; fi
done
# Look's presets and friday shell preset list the same pairs.
qml_presets=$(grep -oE '\{ name: "[a-z]+", style: "[a-z]+", palette: "[a-z]+" \}' "$REPO_ROOT/packaging/linux/shell/common/Config.qml" \
  | sed -E 's/.*name: "([a-z]+)", style: "([a-z]+)", palette: "([a-z]+)".*/\1:\2:\3/' | tr '\n' ' ' | sed 's/ $//')
cli_presets=$(sed -n 's/^ *presets="\(.*\)"$/\1/p' "$F_CLI")
if [[ -n "$qml_presets" && "$qml_presets" == "$cli_presets" ]]; then pass "presets match in Look and the CLI ($qml_presets)"
else fail "presets differ: Config.qml [$qml_presets], friday [$cli_presets]"; fi
# The desktop pets: the same list in Look and the CLI, and each has its
# three sprite sheets (8x6 frames of 160 px).
qml_pets=$(sed -n 's/^ *readonly property var builtInPets: \[\(.*\)\]$/\1/p' "$REPO_ROOT/packaging/linux/shell/common/Config.qml" | tr -d '"' | sed 's/, */ /g')
cli_pets=$(sed -n 's/^ *pets="\([a-z ]*\)"$/\1/p' "$F_CLI")
if [[ -n "$qml_pets" && "$qml_pets" == "$cli_pets" ]]; then pass "pets match in Look and the CLI ($qml_pets)"
else fail "pets differ: Config.qml [$qml_pets], friday [$cli_pets]"; fi
for pet in $qml_pets; do
  for s in idle think happy; do
    f="$REPO_ROOT/packaging/linux/shell/pets/$pet/$s.png"
    if [ -f "$f" ] && [ "$(python3 -I -c 'import struct,sys; d=open(sys.argv[1],"rb").read(24); print("%dx%d" % struct.unpack(">II", d[16:24]))' "$f")" = 1280x960 ]; then pass "pet $pet: $s sheet"
    else fail "pet $pet: $s.png missing or not 1280x960"; fi
  done
done
grep -q 'dofile(friday_look)' "$AIROOTFS/etc/skel/.config/hypr/hyprland.lua" \
  && pass "FRIDAY OS's hyprland.lua loads FRIDAY Shell's window look" \
  || fail "FRIDAY OS's hyprland.lua does not load ~/.config/friday/hypr-look.lua"
if need Hyprland jq && [ "${unpriv[0]:-}" != false ]; then
  for look in lean:core island:polar dock:walnut; do
    H=$(mktemp -d /tmp/friday-hypr-look.XXXXXX); chmod 755 "$H"
    mkdir -p "$H/.config/friday"; cp -a "$AIROOTFS/etc/skel/.config/hypr" "$H/.config/hypr"
    printf '{ "style": "%s", "palette": "%s" }\n' "${look%%:*}" "${look##*:}" >"$H/.config/friday/shell.json"
    HOME="$H" XDG_CONFIG_HOME="" HYPRLAND_INSTANCE_SIGNATURE="" \
      bash -c 'source <(sed -n "/^shell_window_look() {/,/^}/p" "$1"); shell_window_look' _ "$F_CLI"
    chmod -R a+rwX "$H"
    out=$(cd "$H" && "${unpriv[@]}" env HOME="$H" XDG_CONFIG_HOME="$H/.config" XDG_STATE_HOME="$H/.local/state" XDG_RUNTIME_DIR="$H" \
      FRIDAY_HYPR_DIR="$REPO_ROOT/packaging/linux/hyprland" timeout 60 \
      Hyprland --verify-config -c "$H/.config/hypr/hyprland.lua" 2>&1)
    if [[ -s "$H/.config/friday/hypr-look.lua" ]] && grep -q "config ok" <<<"$out"; then
      pass "Hyprland accepts the ${look%%:*}/${look##*:} window look"
    else
      fail "${look%%:*}/${look##*:} window look:"; tail -n 5 <<<"$out" | sed 's/^/      /'
    fi
    rm -rf "$H"
  done
else skip "window look verification (needs Hyprland, jq)"; fi
own_line=$(grep -n 'chown -R "$USERNAME:$USERNAME" "$USER_HOME/.config/friday"' "$AIROOTFS/root/installer" | head -1 | cut -d: -f1)
style_line=$(grep -n "friday shell style '\$SHELL_STYLE_ID'" "$AIROOTFS/root/installer" | head -1 | cut -d: -f1)
if [[ -n "$own_line" && -n "$style_line" ]] && (( own_line < style_line )) \
   && grep -q 'jq -n --arg style "$SHELL_STYLE_ID"' "$AIROOTFS/root/installer"; then
  pass "installer saves the chosen style and writes the window look as the user"
else
  fail "installer doesn't save the style, or runs friday shell style before the user owns ~/.config/friday"
fi
for opt in "Aperture (a floating capsule at the top" "Lean (thin borders, small gaps, no blur" "FRIDAY Shell Core" "FRIDAY Shell Polar" "Island (floating pills along the top)" "Dock (floating bar along the bottom)" "Rail (a slim column down the left edge)" "Keystone (one notch in the middle of the top edge)" "Orbit (two floating pills, the middle left clear)" "Statusline (one slim line along the bottom, like a terminal's)" "Glaze (one floating glass bar along the top, a lit rim)" "Blade (flush, a hairline that follows the workspace; sliders on hover)" "Taskbar (along the bottom, the way Windows lays it out)" "Neon (slim and square-cut, a hairline of accent under it)" "Monolith (one solid square slab along the top, like a HUD)" "Cookie (a little smoke creature; it thinks while FRIDAY works)" "Ferro (a cyber fox)" "Iris (a little drone with a camera eye)" "Bolt (a robot cat)" "Kiri (an origami bird)" "Nox (a moth spirit)" "No pet" "FRIDAY Shell Dawn" "FRIDAY Shell Neon" "FRIDAY default (swaybg)" "Skwd-wall (beta, animated wallpapers, from the AUR)"; do
  grep -qF "$opt" "$AIROOTFS/root/configurator" && pass "installer offers: $opt" || fail "installer no longer offers: $opt"
done
# Settings has more pages than its window is high: the list scrolls and shows the page you are on (Health was out of reach).
if awk '/id: nav$/ {n=NR} /model: win.pages/ {m=NR} END {exit !(n && m > n)}' "$REPO_ROOT/packaging/linux/shell/settings/SettingsWindow.qml" && grep -q 'nav.reveal(this)' "$REPO_ROOT/packaging/linux/shell/settings/SettingsWindow.qml"; then pass "the Settings page list scrolls"
else fail "the Settings page list doesn't scroll: the last pages are cut off"; fi
# The Eclipse login: the same settings as FRIDAY's (a missing one falls back to the theme's own look), and its picture is there.
sd="$AIROOTFS/usr/share/sddm/themes/silent-friday"
if diff <(sed -nE 's/^(\[.*\]|[a-z-]+ =).*/\1/p' "$sd/configs/friday.conf") <(sed -nE 's/^(\[.*\]|[a-z-]+ =).*/\1/p' "$sd/configs/eclipse.conf") >/dev/null \
   && [[ -s "$sd/backgrounds/$(sed -nE 's/^background = "(.*)"/\1/p' "$sd/configs/eclipse.conf" | sort -u)" ]] \
   && grep -q 'ConfigFile=configs/eclipse.conf' "$AIROOTFS/root/installer"; then pass "the Eclipse login screen has every setting and its picture"
else fail "the Eclipse login screen lacks a setting, its picture or the installer's line"; fi
# Every look FRIDAY Shell has can be picked in the installer, and the pick is the one that gets saved.
miss=""
for st in $(sed -nE 's/.*readonly property var styles: \[(.*)\].*/\1/p' "$REPO_ROOT/packaging/linux/shell/common/Config.qml" | tr -d '",'); do
  label=$(grep -oE "\"${st^} \([^\"]*\)\"" "$AIROOTFS/root/configurator" | head -1 | tr -d '"')
  got=$(SHELL_STYLE="${label:-none}" bash -c "$(sed -n '/^  case "\$SHELL_STYLE" in/,/^  esac/p' "$AIROOTFS/root/installer"); echo \$SHELL_STYLE_ID")
  [[ -n "$label" && "$got" == "$st" ]] || miss+=" $st"
done
[[ -z "$miss" ]] && pass "the installer offers and saves every FRIDAY Shell style" || fail "the installer doesn't offer or save:$miss"
grep -q '"FRIDAY Shell Eclipse (' "$AIROOTFS/root/configurator" && grep -q '"FRIDAY Shell Eclipse"\*) SHELL_PALETTE="eclipse"' "$AIROOTFS/root/installer" \
  && pass "the installer offers the eclipse colours" || fail "the installer doesn't offer the eclipse colours"
grep -q 'FRIDAY_WALLPAPER_ENGINE="${FRIDAY_WALLPAPER_ENGINE:-swaybg}"' "$AIROOTFS/root/installer" \
  && grep -q 'aur:skwd-suite-bin' "$AIROOTFS/root/installer" \
  && grep -q 'aur:skwd-lens-model' "$AIROOTFS/root/installer" \
  && grep -q 'skwd-walld.service' "$AIROOTFS/root/friday-tui.sh" \
  && grep -q 'friday wallpaper engine skwd' "$AIROOTFS/root/friday-tui.sh" \
  && pass "installer wires FRIDAY_WALLPAPER_ENGINE=skwd AUR packages and offline user unit enable" \
  || fail "installer missing skwd-wall AUR/service wiring"

echo "FRIDAY OS on niri"
grep -qF '"niri (scrollable tiling' "$AIROOTFS/root/configurator" \
  && pass "installer offers niri" || fail "installer no longer offers niri"
grep -qE 'pacstrap_with_retry .*' "$AIROOTFS/root/installer" && grep -A8 'pacstrap_with_retry /mnt base' "$AIROOTFS/root/installer" | grep -q 'niri xwayland-satellite' \
  && pass "installer installs niri and xwayland-satellite" || fail "installer does not install niri and xwayland-satellite"
grep -q 'SESSION_FILE=niri.desktop' "$AIROOTFS/root/installer" \
  && pass "choosing niri starts niri (autologin and SDDM's preselected session)" || fail "choosing niri does not change the session"
NIRI_CONF="$AIROOTFS/etc/skel/.config/niri/config.kdl"
expect "the new user gets a default niri look" test -s "$AIROOTFS/etc/skel/.config/friday/niri-look.kdl"
if need niri jq; then
  for look in default lean:core island:polar dock:walnut; do
    H=$(mktemp -d /tmp/friday-niri.XXXXXX)
    mkdir -p "$H/.config/niri" "$H/.config/friday"
    # The packaged FRIDAY snippet from this tree instead of /usr/share.
    sed "s|include \"/usr/share/friday/niri/friday.kdl\"|include \"$REPO_ROOT/packaging/linux/niri/friday.kdl\"|" \
      "$NIRI_CONF" >"$H/.config/niri/config.kdl"
    if [[ $look == default ]]; then
      cp "$AIROOTFS/etc/skel/.config/friday/niri-look.kdl" "$H/.config/friday/"
    else
      printf '{ "style": "%s", "palette": "%s" }\n' "${look%%:*}" "${look##*:}" >"$H/.config/friday/shell.json"
      HOME="$H" XDG_CONFIG_HOME="" HYPRLAND_INSTANCE_SIGNATURE="" \
        bash -c 'source <(sed -n "/^shell_window_look() {/,/^}/p" "$1"); shell_window_look' _ "$F_CLI"
    fi
    out=$(niri validate -c "$H/.config/niri/config.kdl" 2>&1)
    if grep -q "config is valid" <<<"$out"; then pass "niri accepts FRIDAY OS's config with the ${look/:/\/} look"
    else fail "niri rejects FRIDAY OS's config with the ${look/:/\/} look:"; grep -v DEBUG <<<"$out" | tail -n 6 | sed 's/^/      /'; fi
    rm -rf "$H"
  done
  grep -q 'spawn-at-startup "friday" "shell"' "$REPO_ROOT/packaging/linux/niri/friday.kdl" \
    && pass "niri starts FRIDAY Shell" || fail "niri does not start FRIDAY Shell"
  for key in 'Mod+Y ' 'Mod+Alt+Y ' 'Mod+Ctrl+Y '; do
    grep -q "^ *$key" "$REPO_ROOT/packaging/linux/niri/friday.kdl" && pass "niri binds $key" || fail "niri does not bind $key"
  done
elif [[ "${CI:-}" == "true" ]]; then
  fail "niri config validation (needs niri, jq)"
else skip "niri config validation (needs niri, jq)"; fi

echo "FRIDAY comes from its package, not loose files in airootfs"
# pacman refuses to install over files it doesn't own, so these must not be in
# airootfs (the friday-git package installs them).
for f in usr/bin/friday usr/bin/friday-ctl usr/bin/friday-linux-daemon usr/lib/friday \
         usr/lib/systemd/user/friday-linux-daemon.service etc/systemd/user/friday-linux-daemon.service \
         usr/share/zsh/site-functions/_friday usr/share/applications/friday.desktop usr/share/friday/hyprland; do
  if [[ -e "$AIROOTFS/$f" ]]; then fail "airootfs/$f would conflict with the friday-git package"
  else pass "$f is left to the package"; fi
done
grep -qx 'friday-git' "$PROFILE_DIR/packages.x86_64" && pass "live ISO installs friday-git" \
  || fail "friday-git is not in packages.x86_64"
grep -q 'pacstrap_with_retry -U /mnt "$FRIDAY_PKG"' "$AIROOTFS/root/installer" \
  && pass "installer installs the friday-git package" || fail "installer does not install friday-git"
grep -q "friday-mobile-\*.pkg.tar.zst" "$AIROOTFS/root/installer" \
  && pass "installer installs the friday-mobile package" || fail "installer does not install friday-mobile"
grep -q "packaging/arch/friday-mobile/PKGBUILD" "$PROFILE_DIR/build-iso.sh" \
  && pass "build-iso.sh builds the friday-mobile package" || fail "build-iso.sh does not build friday-mobile"
grep -q "friday-wallpapers-\*.pkg.tar.zst" "$AIROOTFS/root/installer" \
  && pass "installer installs the wallpapers package" || fail "installer does not install friday-wallpapers"
grep -q "packaging/arch/wallpapers/PKGBUILD" "$PROFILE_DIR/build-iso.sh" \
  && pass "build-iso.sh builds the wallpapers package" || fail "build-iso.sh does not build friday-wallpapers"
# The installer maps its theme choice to a FRIDAY palette and picks that
# palette's first wallpaper (core's when it has none): run its lines on a
# fake root.
R=$(mktemp -d /tmp/friday-wp.XXXXXX)
mkdir -p "$R/usr/share/friday/wallpapers/core" "$R/usr/share/friday/wallpapers/polar" "$R/usr/share/friday/wallpapers/empty"
touch "$R/usr/share/friday/wallpapers/core/0-horizon.jpg" "$R/usr/share/friday/wallpapers/core/arcs.jpg" \
  "$R/usr/share/friday/wallpapers/polar/fjord.jpg"
snippet=$(sed -n '/^  SHELL_PALETTE="core"$/,/^  mkdir -p "\/mnt\$USER_HOME\/.config\/friday"$/p' "$AIROOTFS/root/installer" | sed "s|/mnt|$R|g")
while IFS='|' read -r theme want_pal want_wp; do
  got=$( USER_HOME=/home/u USERNAME=u THEME=$theme; eval "$snippet"; echo "$SHELL_PALETTE $WALLPAPER" )
  if [[ $got == "$want_pal $want_wp" ]]; then pass "installer theme \"$theme\": the $want_pal palette, wallpaper ${want_wp##*/}"
  else fail "installer theme \"$theme\": got \"$got\", want \"$want_pal $want_wp\""; fi
done <<'EOF_CASES'
FRIDAY Shell Core (obsidian)|core|/usr/share/friday/wallpapers/core/0-horizon.jpg
FRIDAY Shell Polar (arctic)|polar|/usr/share/friday/wallpapers/polar/fjord.jpg
FRIDAY Shell Moss|moss|/usr/share/friday/wallpapers/core/0-horizon.jpg
FRIDAY Shell Ember|ember|/usr/share/friday/wallpapers/core/0-horizon.jpg
FRIDAY Tokyo Night (Default Cybernetic Dark)|nocturne|/usr/share/friday/wallpapers/core/0-horizon.jpg
FRIDAY Catppuccin Mocha|mauve|/usr/share/friday/wallpapers/core/0-horizon.jpg
FRIDAY Nord Arctic|polar|/usr/share/friday/wallpapers/polar/fjord.jpg
EOF_CASES
rm -rf "$R"
grep -q 'git clone -q "https://aur.archlinux.org/\$2.git"' "$AIROOTFS/root/installer" \
  && pass "installer builds Brave and Zen from the AUR (never Flathub)" || fail "installer does not build the AUR browsers"
# Brave and Zen are built from a reviewed recipe commit, not the AUR's latest.
pins="$AIROOTFS/usr/share/friday-installer/aur-pins"
for p in brave-bin zen-browser-bin skwd-suite-bin skwd-lens-model; do
  grep -qE "^$p +[0-9a-f]{40}$" "$pins" && pass "$p is pinned to a recipe commit" || fail "$p has no 40-digit pin in aur-pins"
done
for p in "$(awk '$1 == "skwd-suite-bin" { print "FRIDAY_SKWD_PIN=" $2 }' "$pins")" "$(awk '$1 == "skwd-lens-model" { print "FRIDAY_SKWD_MODEL_PIN=" $2 }' "$pins")"; do
  grep -qx "$p" "$REPO_ROOT/packaging/linux/friday" && pass "friday setup-retry has the same ${p%%=*}" || fail "friday setup-retry and aur-pins differ: $p"
done
grep -q 'git checkout -q "\$3"' "$AIROOTFS/root/installer" && pass "the installer builds the pinned commit" || fail "the installer ignores aur-pins"
# The update channel: the installer's [friday] repo must be where release.yml
# publishes (the rolling "pacman" release).
if grep -q '^Server = https://github.com/sreevarshan-xenoz/project-friday/releases/download/pacman$' "$AIROOTFS/root/installer" \
   && grep -q 'gh release upload pacman ' "$REPO_ROOT/.github/workflows/release.yml"; then
  pass "installed systems update FRIDAY from the release workflow's pacman repo"
else fail "the installer's [friday] repo and release.yml's pacman release don't match"; fi
# Updates are signed: installed systems require FRIDAY's release key, which
# friday-git ships; the committed fingerprint must be that key's.
if grep -q '^SigLevel = Required DatabaseRequired$' "$AIROOTFS/root/installer" \
   && grep -q 'pacman-key --lsign-key' "$AIROOTFS/root/installer"; then
  pass "installed systems require FRIDAY's signature on updates"
else fail "the installer's [friday] repo doesn't require signatures"; fi
# L-17: the database is fetched at install, so the first pacman command does not warn that it is missing.
grep -qE '^arch-chroot /mnt timeout [0-9]+ pacman -Sy ' "$AIROOTFS/root/installer" \
  && pass "the installer syncs the [friday] database (no missing-database warning at first use)" \
  || fail "the installer never syncs the [friday] database"
key="$REPO_ROOT/packaging/arch/friday-signing-key.asc"
if need gpg && [[ -f "$key" ]]; then
  shown=$(gpg --batch --with-colons --show-keys "$key" 2>/dev/null | awk -F: '/^fpr/{print $10; exit}')
  if [[ -n "$shown" && "$shown" == "$(cat "$REPO_ROOT/packaging/arch/friday-signing-key.fpr")" ]] \
     && grep -q 'friday-signing-key.asc' "$REPO_ROOT/packaging/arch/PKGBUILD"; then
    pass "the release key's fingerprint matches and friday-git ships the key"
  else fail "packaging/arch/friday-signing-key.{asc,fpr} disagree or friday-git doesn't ship them"; fi
else skip "release key check (needs gpg)"; fi
# bash sets $HOSTNAME to the live system's name, so an unattended install that
# defaulted from it was named "archiso" (found in a VM install, 2026-11-14).
if (unset FRIDAY_HOSTNAME; HOSTNAME=archiso; eval "$(grep -m1 '^HOSTNAME=' "$AIROOTFS/root/installer")"; [[ $HOSTNAME == friday ]]); then
  pass "unattended install names the computer friday, not the live system's hostname"
else fail "installer takes its hostname default from bash's \$HOSTNAME"; fi
# `friday` is the CLI (packaging/linux/friday); an alias to friday-ctl in the
# default shell config sent `friday connect` / `setup-ai` / `doctor` typed in a
# terminal to the wrong program (found recording a demo, 2026-11-14).
if grep -rqsE "^[[:space:]]*alias[[:space:]]+friday=" "$AIROOTFS/etc/skel"; then
  fail "etc/skel aliases friday, which shadows the friday CLI"
else pass "etc/skel leaves the friday command alone"; fi
# L-19: no agent's config goes into a new home (agents are opt-in; agent-control is off by default).
skel_agents=$(find "$AIROOTFS/etc/skel" \( -path '*/.config/opencode*' -o -path '*/.claude*' -o -path '*/.gemini*' -o -path '*/.codex*' -o -path '*/.config/kilo*' -o -path '*/.config/cline*' \) 2>/dev/null | head -n 3)
if [[ -z "$skel_agents" ]]; then pass "etc/skel ships no coding agent's config"
else fail "etc/skel ships an agent config: $skel_agents"; fi

echo "scripts are stored executable in git"
for f in packaging/linux/friday iso/friday/airootfs/root/configurator iso/friday/airootfs/root/installer; do
  mode=$(git -C "$REPO_ROOT" ls-files -s "$f" | awk '{print $1}')
  if [[ "$mode" == 100755 ]]; then pass "$f is 100755"; else fail "$f is ${mode:-untracked} (want 100755)"; fi
done

echo "files the desktop needs are present"
QS="$AIROOTFS/usr/share/friday/dots-hyprland/.config/quickshell/ii"
for f in "$QS/shell.qml" "$QS/services/Friday.qml" "$QS/modules/ii/bar/FridayIndicator.qml" \
         "$QS/modules/common/widgets/shapes/material-shapes.js"; do
  expect "${f#"$AIROOTFS"/}" test -s "$f"
done
# Every relative QML import directory must exist (a lost git submodule broke the shell once).
count=$(grep -rhoE '^import "[^"]+"' "$QS" --include='*.qml' 2>/dev/null | sort -u | wc -l)
pass "scanned $count distinct relative QML imports"
while IFS=: read -r file imp; do
  dir=$(dirname "$file"); target=$(sed -E 's/^import "([^"]+)".*/\1/' <<<"$imp")
  [[ -e "$dir/$target" ]] || fail "QML import $target missing (from ${file#"$QS"/})"
done < <(grep -rHoE '^import "[^"]+"' "$QS" --include='*.qml')
# Module-style imports of the shell itself (`import qs.modules.x.y`) map to directories.
while IFS= read -r mod; do
  [[ -d "$QS/$(tr . / <<<"${mod#qs.}")" ]] || fail "QML module $mod has no directory"
done < <(grep -rhoE '^import qs(\.[A-Za-z0-9_]+)+' "$QS" --include='*.qml' | awk '{print $2}' | sort -u)
pass "shell-internal QML modules resolve"

echo "FRIDAY Material (the vendored ii-p3drovfx desktop, packaging/linux/material)"
MAT="$REPO_ROOT/packaging/linux/material"; MQS="$MAT/quickshell"
for f in "$MQS/shell.qml" "$MQS/modules/common/widgets/shapes/material-shapes.js" "$MQS/assets/icons/friday.svg" \
         "$MAT/hypr/rules.lua" "$MAT/hypr/look.lua" "$MAT/hypr/colors.lua" "$MAT/matugen/friday.toml" "$MAT/LICENSE" "$MAT/VENDORED.txt" "$MAT/FRIDAY-CHANGES.txt"; do
  expect "${f#"$REPO_ROOT"/}" test -s "$f"
done
if cmp -s "$REPO_ROOT/packaging/linux/brand/friday.svg" "$MQS/assets/icons/friday.svg"; then pass "its FRIDAY logo is a copy of brand/friday.svg"
else fail "assets/icons/friday.svg differs from packaging/linux/brand/friday.svg"; fi
# Every relative QML import directory and every shell-internal module resolves (as for the dots above).
count=$(grep -rhoE '^import "[^"]+"' "$MQS" --include='*.qml' 2>/dev/null | sort -u | wc -l)
pass "scanned $count distinct relative QML imports in FRIDAY Material"
while IFS=: read -r file imp; do
  dir=$(dirname "$file"); target=$(sed -E 's/^import "([^"]+)".*/\1/' <<<"$imp")
  [[ -e "$dir/$target" ]] || fail "FRIDAY Material: QML import $target missing (from ${file#"$MQS"/})"
done < <(grep -rHoE '^import "[^"]+"' "$MQS" --include='*.qml')
while IFS= read -r mod; do
  # (The standalone apps, like notes and clock, have their own root: apps/.)
  [[ -d "$MQS/$(tr . / <<<"${mod#qs.}")" || -d "$MQS/apps/$(tr . / <<<"${mod#qs.}")" ]] || fail "FRIDAY Material: QML module $mod has no directory"
done < <(grep -rhoE '^import qs(\.[A-Za-z0-9_]+)+' "$MQS" --include='*.qml' | awk '{print $2}' | sort -u)
pass "FRIDAY Material's internal QML modules resolve"
# No secrets and no programs: no key, token or .env file; no executable binary of any kind.
secret_files=$(find "$MAT" \( -name '.env' -o -name '.env.*' -o -name '*.pem' -o -name '*.key' -o -name 'id_rsa*' -o -name 'google_token.json' \) -print)
if [[ -z "$secret_files" ]]; then pass "FRIDAY Material has no .env, key or token file"
else fail "secret-looking files in FRIDAY Material: $secret_files"; fi
secret_hits=$(grep -rIlE '(ghp_[A-Za-z0-9]{20}|github_pat_[A-Za-z0-9_]{20}|sk-[A-Za-z0-9]{32}|AIza[0-9A-Za-z_-]{35}|xox[bp]-[0-9A-Za-z-]{10}|-----BEGIN [A-Z ]*PRIVATE KEY|AKIA[0-9A-Z]{16})' "$MAT" 2>/dev/null || true)
if [[ -z "$secret_hits" ]]; then pass "no key or token text in FRIDAY Material"
else fail "key or token text in: ${secret_hits//$REPO_ROOT\//}"; fi
if need python3; then
  bins=$(python3 -I - "$MAT" <<'PY'
import os, sys
magics = (b"\x7fELF", b"MZ", b"\xfe\xed\xfa", b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\x00asm", b"#!")
for root, dirs, files in os.walk(sys.argv[1]):
    for f in files:
        p = os.path.join(root, f)
        if os.path.islink(p):
            continue
        with open(p, "rb") as h:
            head = h.read(4)
        if head.startswith(magics[:-1]) or f.endswith((".so", ".exe", ".dll", ".dylib", ".AppImage", ".wasm", ".jar")):
            print(p)
PY
)
  if [[ -z "$bins" ]]; then pass "FRIDAY Material ships no binary program"
  else fail "binary programs in FRIDAY Material: ${bins//$REPO_ROOT\//}"; fi
else skip "binary scan of FRIDAY Material (no python3)"; fi
# The helpers' installers download nothing: they build from source.
for f in rust-helpers.sh cpp-helpers.sh; do
  if grep -q 'FRIDAY Material downloads nothing' "$MQS/scripts/$f" && bash -n "$MQS/scripts/$f"; then pass "scripts/$f downloads nothing (builds from source) and parses"
  else fail "scripts/$f can still download programs, or does not parse"; fi
done
# Everything that talks to a web service starts off (the list is in VENDORED.txt).
CFGQ="$MQS/modules/common/Config.qml"
for pair in 'aiPlanUsage:enabled' 'aiPlanUsage:claudeNetworkEnabled' 'sports:apiEnabled' 'holidays:enable' 'updates:enableCheck' 'update:autoCheckInterval' \
            'lyricsService:enable' 'webSuggestions:enable' 'quicklinks:fetchFavicons' 'musicVideo:enable' 'localsend:autoStart' 'cheatsheet:enableGmail'; do
  obj=${pair%%:*}; key=${pair##*:}
  line=$(awk -v o="$obj" -v k="$key" '$0 ~ "property JsonObject " o ":" {f=1} f && $0 ~ "property [a-z]+ " k ":" {print; exit}' "$CFGQ")
  if [[ "$line" == *"FRIDAY: off by default"* ]] && grep -qE ': (false|"disabled")' <<<"$line"; then pass "$obj.$key is off by default"
  else fail "$obj.$key is not off by default: $line"; fi
done
contains "weather waits for bar.weather.enable" "$(grep -n 'readonly property bool canStart' "$MQS/services/Weather.qml")" "Config.options.bar.weather.enable"
if need luac5.4 || need luac; then
  LC=$(command -v luac5.4 || command -v luac)
  for f in "$MAT"/hypr/*.lua; do expect "luac -p ${f#"$REPO_ROOT"/}" "$LC" -p "$f"; done
fi
# friday look desktop is Linux only and its package lines are present.
contains "the package installs FRIDAY Material" "$(cat "$REPO_ROOT/packaging/arch/PKGBUILD")" 'usr/share/friday/material'
contains "and declares its licence" "$(cat "$REPO_ROOT/packaging/arch/PKGBUILD")" "'GPL-3.0-only'"
# The FRIDAY link (packaging/linux/friday-link): one definition of the shell contract, a copy in each
# desktop (friday-link/sync.sh writes them), nothing from either desktop imported, and FRIDAY's own
# singletons (the same names in both) not shadowed by a second definition.
LINK="$REPO_ROOT/packaging/linux/friday-link"
expect "the FRIDAY link: FRIDAY Shell's, Material's and Pop's copies equal friday-link/ (bash friday-link/sync.sh)" bash "$LINK/sync.sh" --check
if grep -qE '^import (qs|"\.\./)' "$LINK"/*.qml; then fail "friday-link imports from a desktop (it must need only Qt, Quickshell and its Io, Wayland and Pipewire modules)"
else pass "friday-link imports nothing from either desktop"; fi
for t in answer ring captions tour shell notifications; do
  n=$(grep -rhE "^\s*target: \"$t\"" "$REPO_ROOT/packaging/linux/shell" "$MQS" "$REPO_ROOT/packaging/linux/pop/quickshell" --include='*.qml' | wc -l)
  if (( n == 3 )); then pass "IPC target $t is defined once per desktop (in its copy of the link)"
  else fail "IPC target $t is defined $n times across the three desktops (want 3: one link copy each)"; fi
done
# The safety hooks in FRIDAY Material: one lock screen, cards of FRIDAY's that no DND hides.
contains "Material: Session.lock() runs friday lock" "$(cat "$MQS/modules/common/functions/Session.qml")" '["friday", "lock"]'
contains "Material: its own lock surface hands over to friday lock" "$(cat "$MQS/modules/common/panels/lock/LockScreen.qml")" '["friday", "lock"]'
contains "Material: FRIDAY's critical cards bypass do-not-disturb" "$(cat "$MQS/services/Notifications.qml")" 'isFridayCritical'
for f in agent_runs decision_cards earned_trust; do
  if grep -q -- '"--urgency=critical"' "$REPO_ROOT/services/mobile/src/$f.rs" && grep -q -- '"--category=friday\.' "$REPO_ROOT/services/mobile/src/$f.rs"; then pass "$f.rs: its card is critical and tagged (no desktop hides it)"
  else fail "$f.rs: its notify-send card is not critical and tagged"; fi
done
# FRIDAY's Settings pages in FRIDAY Material (modules/friday/pages/): a file and a registry row for
# each page it carries (Appearance and Accessibility set FRIDAY Shell's own look, so they are not
# there), and nothing run that the page of FRIDAY Shell's Settings does not run.
MP="$MQS/modules/friday/pages"; MREG="$MQS/modules/common/SettingsPageRegistry.qml"
for page in Home AI Voice Permissions Privacy Agents Memory Activity Features Keys Commands Health; do
  if [[ -f "$MP/Friday${page}Page.qml" ]] && grep -qF "\"id\": \"friday-${page,,}\"" "$MREG" && grep -qF "modules/friday/pages/Friday${page}Page.qml" "$MREG"; then pass "Material: Settings page $page (file and registry row)"
  else fail "Material: Settings page $page is missing its file or its registry row"; fi
done
extra=$(python3 - "$REPO_ROOT/packaging/linux/shell/settings" "$MP" <<'PY'
import re, sys, glob
arr = re.compile(r'\[\s*"[^"\n]*"(?:\s*,\s*"[^"\n]*")*\s*\]')
def arrays(files):
    out = set()
    for f in files:
        for m in arr.findall(open(f).read()):
            out.add(re.sub(r"\s+", "", m))
    return out
for a in sorted(arrays(glob.glob(sys.argv[2] + "/Friday*Page.qml")) - arrays(glob.glob(sys.argv[1] + "/*Page.qml"))):
    print(a)
PY
)
if [[ -z "$extra" ]]; then pass "Material: its Settings pages run only commands the pages of FRIDAY Shell's Settings run"
else fail "Material: a Settings page runs a command FRIDAY Shell's page does not: $extra"; fi
MPERM="$MP/FridayPermissionsPage.qml"
if [[ "$(grep -c 'phoneOn.run()' "$MPERM")" == 1 ]] && grep 'phoneOn.run()' "$MPERM" | grep -q 'confirmingPhone = false'; then pass "Material: Settings runs 'phone on' only from its confirmation card"
else fail "Material: Settings may run 'phone on' without the confirmation card"; fi
if [[ "$(grep -c -- '--only' "$MP/FridayAIPage.qml")" == 1 ]] && grep -q -- '--keep-others' "$MP/FridayAIPage.qml" && grep -q 'confirmingFree' "$MP/FridayAIPage.qml"; then pass "Material: Settings AI page keeps saved keys unless the free-models confirm is accepted"
else fail "Material: Settings AI page may delete saved keys without asking"; fi
# The bar's status pills and mark, and Etiquette running beside Presence.
contains "Material: the bar has FRIDAY's private and panic pills" "$(cat "$MQS/modules/ii/bar/registry/BarWidgetRegistry.qml")" 'friday_status_indicator'
contains "Material: they are in the default bar layout, and old configs get them (a config version of their own)" "$(grep -E 'friday_status_indicator|currentConfigVersion: 37' "$MQS/modules/common/Config.qml")" '"id": "friday_status_indicator", // FRIDAY'
contains "Material: the bar's mark is the FridayOrb" "$(cat "$MQS/modules/ii/bar/widgets/policies/ExpressivePoliciesPanelButton.qml")" 'FridayOrb'
contains "Material: Etiquette is started with Presence" "$(cat "$MQS/modules/friday/FridayHost.qml")" 'Presence.on, Etiquette.hidden'
# The tree parses: qmllint on the module FRIDAY wrote (modules/friday) and on the vendored files FRIDAY
# changed gates on syntax errors; the vendored bulk is counted only (a tree this size has warnings of its own).
QL=""; for c in /usr/lib/qt6/bin/qmllint qmllint6 qmllint; do if command -v "$c" >/dev/null 2>&1; then QL=$(command -v "$c"); break; fi; done
if [[ -n "$QL" ]]; then
  mapfile -t own < <(find "$MQS/modules/friday" -name '*.qml' | sort)
  changed=("$MQS/shell.qml" "$MQS/GlobalStates.qml" "$MQS/modules/common/Config.qml" "$MQS/services/Weather.qml" "$MQS/services/LocalSend.qml" \
           "$MQS/modules/settings/configs/AboutConfig.qml" "$MQS/modules/welcome/WelcomePageRegistry.qml" "$MQS/modules/ii/overview/Overview.qml" \
           "$MQS/modules/ii/bar/widgets/policies/PoliciesPanelButton.qml" "$MQS/modules/ii/background/widgets/WidgetsRegistry.qml" \
           "$MQS/modules/ii/background/widgets/WidgetStateManager.qml" "$MQS/services/CalendarIcsFileImport.qml" "$MQS/apps/services/CalendarIcsFileImport.qml" \
           "$MQS/modules/ii/cheatsheet/timetable/EventSidebar.qml" "$MQS/apps/calendar/EventSidebar.qml")
  syn=$("$QL" "${own[@]}" "${changed[@]}" 2>&1 | grep -c '\[syntax\]' || true)
  if [[ "$syn" == 0 ]]; then pass "qmllint: no syntax error in modules/friday (${#own[@]} files) or the ${#changed[@]} vendored files FRIDAY changed"
  else fail "qmllint: $syn syntax errors in modules/friday or a changed vendored file"; fi
  qml_n=$(find "$MQS" -name '*.qml' | wc -l)
  bulk=$(find "$MQS" -name '*.qml' -not -path "$MQS/modules/friday/*" -print0 | xargs -0 "$QL" 2>&1 | grep -c '\[syntax\]' || true)
  pass "qmllint (counts only, not gating): $qml_n QML files in FRIDAY Material; $bulk syntax errors among the vendored bulk"
else skip "qmllint of FRIDAY Material (no qmllint)"; fi

# Overlap defaults (docs/design/MATERIAL-NATIVE-AUDIT.md, section 6): what FRIDAY already does is off in Material's
# own defaults (Settings can turn each on), new defaults reach old configs through a migration, and the two
# binds that stay live are routed to FRIDAY's.
def_of() { awk -v o="$1" -v k="$2" '$0 ~ "property JsonObject " o ":" {f=1} f && $0 ~ "property [a-z]+ " k ":" {print; exit}' "$CFGQ"; }
for trio in 'policies:ai: 0' 'policies:phone: 0' 'emailApp:enable: false' 'clipboard:enable: false' 'modules:clipboard: false' 'cheatsheet:gmailPanel: false'; do
  obj=${trio%%:*}; rest=${trio#*:}; key=${rest%%:*}; want=${rest#*: }
  if [[ "$obj" == modules || "$obj" == clipboard || "$obj" == cheatsheet ]]; then
    line=$(grep -nE "property (bool|int) $key: $want( |$)" "$CFGQ" | grep -E 'FRIDAY: off by default' | head -1)
  else line=$(def_of "$obj" "$key"); fi
  if [[ "$line" == *"FRIDAY: off by default"* && "$line" == *"property "*" $key: $want"* ]]; then pass "Material default: $obj.$key is $want (hidden; Settings can turn it on)"
  else fail "Material default: $obj.$key is not $want with a FRIDAY comment: $line"; fi
done
if grep -q '"id": "password_manager"' "$CFGQ"; then fail "Material default: the password manager is in the default bar"
else pass "Material default: no password manager in the default bar (add it in Edit Mode)"; fi
if grep -qE 'property JsonObject dictation|dictation: *\{' "$CFGQ" && grep -A3 'property JsonObject dictation' "$CFGQ" | grep -q 'enabled: true'; then fail "Material default: dictation is on"
else pass "Material default: dictation is off (FRIDAY's hold-to-dictate is the one voice typing)"; fi
if grep -q 'from < 37' "$CFGQ" && grep -q 'currentConfigVersion: 37' "$CFGQ" && grep -A22 'from < 37' "$CFGQ" | grep -q 'policies").ai = 0' \
   && grep -A22 'from < 37' "$CFGQ" | grep -q '"policies").phone = 0' && grep -A22 'from < 37' "$CFGQ" | grep -q 'emailApp").enable = false'; then pass "Material: a config migration (version 37) applies the overlap defaults to old configs"
else fail "Material: config version 37 and its overlap migration are missing"; fi
contains "Material: its clipboard bind opens FRIDAY's picker while its own panel is off" "$(grep -A6 'function toggleClipboard' "$MQS/modules/ii/overview/Overview.qml")" '"friday", "clips", "pick"'
contains "Material: its cheatsheet and keybinds open FRIDAY's Keys page" "$(grep -A3 'function openFridayKeys' "$MQS/GlobalStates.qml")" '"friday", "settings", "Keys"'
contains "Material: its calendar can import FRIDAY's calendar list" "$(cat "$MQS/services/CalendarIcsFileImport.qml")" 'friday/calendars'
contains "Material: its own Welcome is reachable from Settings (About)" "$(cat "$MQS/modules/settings/configs/AboutConfig.qml")" 'GlobalStates.toggleWelcome()'
# The pet, the desktop widget and the tour card (PR 7).
for f in FridayPet FridayPetWindow FridayPetPick FridayTourCard FridayDeskWidget; do expect "Material: modules/friday/$f.qml" test -s "$MQS/modules/friday/$f.qml"; done
contains "Material: the pet steps aside for Etiquette (the first extra it holds back) and a fullscreen window" "$(cat "$MQS/modules/friday/FridayPet.qml")" 'present: !Etiquette.hidden && !pet.fullscreen'
contains "Material: the pet is loaded only while its switch is on (own window only as a fallback)" "$(cat "$MQS/modules/friday/FridayHost.qml")" 'active: FridayPetPick.shown && !FridayPetPick.hosted'
contains "Material: the pet is drawn inside the one corner window, not in a window of its own" "$(cat "$MQS/modules/ii/screenCorners/ScreenCorners.qml")" 'sourceComponent: FridayPet {'
if grep -qE '^PanelWindow|WlrLayershell' "$MQS/modules/friday/FridayPet.qml"; then fail "Material: the pet is a window again (it is an Item inside its host's window)"; else pass "Material: the pet itself is an Item (no window of its own)"; fi
contains "Material: only the pet's square, bubble and den take the pointer in the corner window" "$(cat "$MQS/modules/ii/screenCorners/ScreenCorners.qml")" 'petLoader.item.maskHit'
contains "Material: the pet's timers stop while it is hidden or the screen is idle" "$(cat "$MQS/modules/friday/FridayPet.qml")" 'FridayTheme.motion && pet.calm'
contains "Material: the pet loads one still frame at rest (a clip of the sheet), the whole sheet only for a move" "$(cat "$MQS/modules/friday/FridayPet.qml")" 'sourceClipRect: Qt.rect((pet.stillFrame % 8) * pet.g.w, Math.floor(pet.stillFrame / 8) * pet.g.h, pet.g.w, pet.g.h)'
contains "Material: the pet's switch is desktop-pet, as in FRIDAY Shell" "$(cat "$MQS/modules/friday/FridayPetPick.qml")" 'FridayFeatures.on("desktop-pet")'
contains "Material: the desktop widget is in its widget registry" "$(cat "$MQS/modules/ii/background/widgets/WidgetsRegistry.qml")" '"widgetId": "friday"'
contains "Material: the desktop widget obeys the switch desktop-widgets" "$(cat "$MQS/modules/friday/FridayDeskWidget.qml")" 'FridayFeatures.on("desktop-widgets")'
contains "Material: a fresh desktop starts with FRIDAY's widget" "$(cat "$MQS/modules/ii/background/widgets/WidgetStateManager.qml")" '"widgetId": "friday"'
if grep -q 'function tourBegin' "$MQS/modules/friday/FridayHost.qml"; then fail "Material: the host still turns the tour into notifications"; else pass "Material: the tour is a card (no notification fallback in the host)"; fi
contains "Material: the tour card is loaded while the tour runs" "$(cat "$MQS/modules/friday/FridayHost.qml")" 'component: FridayTourCard'
# Pet, widget and tour files import nothing of FRIDAY Shell's.
if grep -qE '^import qs\.(common|components|link)$' "$MQS"/modules/friday/Friday{Pet,PetWindow,PetPick,TourCard,DeskWidget}.qml; then fail "Material: a FRIDAY file imports FRIDAY Shell's modules"; else pass "Material: pet, widget and tour card import only Material's modules and the link"; fi

echo "FRIDAY Pop (the vendored SekaiPop desktop, packaging/linux/pop)"
POP="$REPO_ROOT/packaging/linux/pop"; PQS="$POP/quickshell"
for f in "$PQS/shell.qml" "$PQS/assets/images/friday.svg" "$PQS/modules/friday/FridayHost.qml" "$PQS/modules/friday/FridayPopWindow.qml" \
         "$PQS/modules/friday/FridayAnswerCard.qml" "$PQS/modules/friday/FridayCardsWindow.qml" "$PQS/modules/friday/FridayPet.qml" \
         "$PQS/modules/friday/shaders/petTint.frag.qsb" "$POP/hypr/rules.lua" "$POP/hypr/look.lua" "$POP/LICENSE" "$POP/VENDORED.txt" \
         "$POP/FRIDAY-CHANGES.txt" "$POP/update-from-upstream.sh" "$POP/wallpaper-packs/anime.manifest" "$POP/wallpaper-packs/girl.manifest" \
         "$POP/wallpaper-packs/manga.manifest" "$POP/wallpaper-packs/pop-default.pin"; do
  expect "${f#"$REPO_ROOT"/}" test -s "$f"
done
if cmp -s "$REPO_ROOT/packaging/linux/brand/friday.svg" "$PQS/assets/images/friday.svg"; then pass "Pop: its FRIDAY logo is a copy of brand/friday.svg"
else fail "Pop: assets/images/friday.svg differs from packaging/linux/brand/friday.svg"; fi
# The artwork that is not ours to ship: no fan-art wallpaper, and no picture over 1 MB at all.
if [[ -e "$PQS/assets/images/default-wallpaper.png" ]]; then fail "Pop: upstream's default wallpaper (fan art) is in the tree"; else pass "Pop: upstream's fan-art default wallpaper is not in the tree"; fi
big=$(find "$POP" -type f \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.webp' -o -iname '*.gif' -o -iname '*.svg' -o -iname '*.mp4' -o -iname '*.webm' \) -size +1048576c -print)
if [[ -z "$big" ]]; then pass "Pop: no picture or video over 1 MB (the images are three small patterns, the logo and the SVG icon set)"
else fail "Pop: pictures over 1 MB: ${big//$REPO_ROOT\//}"; fi
pics=$(find "$POP" -type f \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.webp' -o -iname '*.gif' \) -printf '%P\n' | sort | tr '\n' ' ')
if [[ "$pics" == "quickshell/assets/images/lcd-mesh.png quickshell/assets/images/lock-dots.png quickshell/assets/images/phone-shadow.png " ]]; then pass "Pop: the only bitmaps are the three reviewed patterns"
else fail "Pop: a bitmap that is not on the reviewed list: $pics"; fi
# The shell is FRIDAY's: nothing names Omarchy, the unit-theme names and Project SEKAI wording are gone from what is shown.
if grep -rIqiE 'omarchy' "$POP" --exclude=VENDORED.txt --exclude=FRIDAY-CHANGES.txt 2>/dev/null; then fail "Pop: the word Omarchy is in the tree"; else pass "Pop: the tree does not name Omarchy"; fi
oldnames=$(grep -rIlE 'Virtual Singer|Leo/need|MORE MORE JUMP|Vivid BAD SQUAD|Wonderlands.?x?.?Showtime|Nightcord at 25' "$POP" --exclude=VENDORED.txt --exclude=FRIDAY-CHANGES.txt 2>/dev/null || true)
if [[ -z "$oldnames" ]]; then pass "Pop: the six unit-theme names are renamed everywhere"; else fail "Pop: unit-theme names left in ${oldnames//$REPO_ROOT\//}"; fi
shown=$(grep -rnE '"[^"]*(Project (Sekai|SEKAI)|Sekai Pad|Welcome to Sekai)[^"]*"' "$PQS" --include='*.qml' --include='*.js' 2>/dev/null | grep -vE '^\S+:[0-9]+:\s*//' || true)
if [[ -z "$shown" ]]; then pass "Pop: no Project SEKAI wording in a string it shows"; else fail "Pop: Project SEKAI wording in a shown string: $shown"; fi
for t in "Teal" "Blue" "Green" "Pink" "Orange" "Violet"; do
  grep -q "name: \"$t\"" "$PQS/services/ThemeService.qml" && pass "Pop: theme $t is listed" || fail "Pop: theme $t is not in ThemeService"
done
# Secrets and programs: none.
secret_files=$(find "$POP" \( -name '.env' -o -name '.env.*' -o -name '*.pem' -o -name '*.key' -o -name 'id_rsa*' \) -print)
if [[ -z "$secret_files" ]]; then pass "Pop has no .env, key or token file"; else fail "secret-looking files in Pop: $secret_files"; fi
secret_hits=$(grep -rIE '(ghp_[A-Za-z0-9]{20}|github_pat_[A-Za-z0-9_]{20}|sk-[A-Za-z0-9]{32}|AIza[0-9A-Za-z_-]{35}|xox[bp]-[0-9A-Za-z-]{10}|-----BEGIN [A-Z ]*PRIVATE KEY|AKIA[0-9A-Z]{16})' "$POP" 2>/dev/null | cut -d: -f1 | sort -u || true)
if [[ -z "$secret_hits" ]]; then pass "no key or token text in Pop"; else fail "key or token text in: ${secret_hits//$REPO_ROOT\//}"; fi
if need python3; then
  bins=$(python3 -I - "$POP" <<'PY'
import os, sys
magics = (b"\x7fELF", b"MZ", b"\xfe\xed\xfa", b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\x00asm")
for root, dirs, files in os.walk(sys.argv[1]):
    for f in files:
        p = os.path.join(root, f)
        if os.path.islink(p):
            continue
        with open(p, "rb") as h:
            head = h.read(4)
        if head.startswith(magics) or f.endswith((".so", ".exe", ".dll", ".dylib", ".AppImage", ".wasm", ".jar")):
            print(p)
PY
)
  if [[ -z "$bins" ]]; then pass "Pop ships no binary program (the .qsb files are compiled shaders)"; else fail "binary programs in Pop: ${bins//$REPO_ROOT\//}"; fi
else skip "binary scan of Pop (no python3)"; fi
# Every relative QML import and every shell-internal module resolves.
while IFS=: read -r file imp; do
  dir=$(dirname "$file"); target=$(sed -E 's/^import "([^"]+)".*/\1/' <<<"$imp")
  [[ -e "$dir/$target" ]] || fail "Pop: QML import $target missing (from ${file#"$PQS"/})"
done < <(grep -rHoE '^import "[^"]+"' "$PQS" --include='*.qml')
while IFS= read -r mod; do
  [[ -d "$PQS/$(tr . / <<<"${mod#qs.}")" ]] || fail "Pop: QML module $mod has no directory"
done < <(grep -rhoE '^import qs(\.[A-Za-z0-9_]+)+' "$PQS" --include='*.qml' | awk '{print $2}' | sort -u)
pass "Pop's internal QML modules resolve"
# Everything that talks to a web service starts off (the list is in FRIDAY-CHANGES.txt).
SETQ="$PQS/services/SettingsService.qml"
for k in net.weather net.lyrics net.wallhaven net.plugins bar.weather bar.discord launcher.webSuggestions updates.shellNotify lock.lyrics lock.fingerprint; do
  if grep -qE "^\s*\"$k\": false," "$SETQ"; then pass "Pop: $k is off by default"; else fail "Pop: $k is not off by default"; fi
done
contains "Pop: weather waits for net.weather" "$(cat "$PQS/services/WeatherSource.qml")" 'SettingsService.flag("net.weather")'
contains "Pop: lyrics wait for net.lyrics" "$(cat "$PQS/services/LyricsService.qml")" 'SettingsService.flag("net.lyrics")'
contains "Pop: Wallhaven waits for net.wallhaven" "$(cat "$PQS/services/WallhavenService.qml")" 'SettingsService.flag("net.wallhaven")'
contains "Pop: plugin lists and installs wait for net.plugins" "$(cat "$PQS/services/PluginRepoService.qml")" 'SettingsService.flag("net.plugins")'
contains "Pop: the upstream update check asks nothing" "$(cat "$PQS/services/UpdateService.qml")" 'updated with FRIDAY'
if grep -rqE 'uguu\.se/upload|lens\.google\.com' "$PQS" --include='*.sh' --include='*.qml' --include='*.js'; then fail "Pop: the region picker can still upload a screenshot"; else pass "Pop: nothing uploads a screenshot (Image search is removed)"; fi
if bash -c "cd /tmp && bash '$PQS/scripts/discordVoice/vencord-companion/install.sh'" >/dev/null 2>&1; then fail "Pop: the Vencord installer ran"; else pass "Pop: the Vencord installer refuses"; fi
# One lock screen, FRIDAY's; first-run wallpaper FRIDAY's; FRIDAY's cards bypass do-not-disturb.
contains "Pop: lock() runs friday lock" "$(cat "$PQS/services/LockState.qml")" '["friday", "lock"]'
contains "Pop: the first-run wallpaper is FRIDAY's" "$(cat "$PQS/shell.qml")" 'FRIDAY_POP_WALLPAPER'
contains "Pop: FRIDAY's cards are handed over before do-not-disturb is looked at" "$(cat "$PQS/services/NotificationSource.qml")" 'FridayCards.accepts(n)'
contains "Pop: FridayCards takes critical and button cards from FRIDAY only" "$(cat "$PQS/modules/friday/FridayCards.qml")" 'String(n.appName) === "FRIDAY" && (n.actions.length > 0 || root.isCritical(n))'
contains "Pop: shell.qml loads FridayHost" "$(cat "$PQS/shell.qml")" 'FridayHost {'
# The pop-up and swallow motion is Pop's own (SekaiPopup's curves), reused by every FRIDAY card.
for f in FridayAnswerCard FridayCardsWindow FridayTourCard FridayPanel; do
  contains "Pop: $f opens and closes through FridayPopWindow" "$(cat "$PQS/modules/friday/$f.qml")" 'FridayPopWindow {'
done
contains "Pop: FridayPopWindow pops in with SekaiPopup's curve" "$(cat "$PQS/modules/friday/FridayPopWindow.qml")" 'duration: 340; easing.type: Easing.OutBack; easing.overshoot: 1.3'
contains "Pop: FridayPopWindow swallows with SekaiPopup's curve" "$(cat "$PQS/modules/friday/FridayPopWindow.qml")" 'duration: 170; easing.type: Easing.InCubic'
contains "Pop: SekaiPopup still has the curves FridayPopWindow copies" "$(cat "$PQS/modules/sekai/bar/SekaiPopup.qml")" 'easing.overshoot: 1.3'
if grep -rhoE 'WlrLayershell.namespace: "[^"]+"' "$PQS/modules/friday" | grep -vq '"sekaipop-friday-'; then fail "Pop: a FRIDAY window has a namespace outside sekaipop-friday-* (the no-animation layer rule would miss it)"; else pass "Pop: every FRIDAY window is in the sekaipop-friday-* namespace"; fi
contains "Pop: the pet steps aside for Etiquette and a fullscreen window" "$(cat "$PQS/modules/friday/FridayPet.qml")" 'present: !Etiquette.hidden && !pet.fullscreen'
contains "Pop: the pet is loaded only while its switch is on" "$(cat "$PQS/modules/friday/FridayHost.qml")" 'active: FridayPetPick.shown'
contains "Pop: the pet loads one still frame at rest" "$(cat "$PQS/modules/friday/FridayPet.qml")" 'sourceClipRect: Qt.rect((pet.stillFrame % 8) * pet.g.w, '
# The pets of Material and Pop stage a drop like FRIDAY Shell's (switch: pet-drop): the card is the link's
# PetDropCard (one source, three equal copies), nothing is asked or read until a button is clicked, and
# private mode, panic and a hidden pet refuse a drop. Their pets draw their own (older) copy of Pet.qml, which
# once asked about a dropped file at once even with the switch on.
echo "The pets of Material and Pop stage a drop (pet-drop)"
PDC="$REPO_ROOT/packaging/linux/friday-link/PetDropCard.qml"; PDB="$REPO_ROOT/packaging/linux/friday-link/PetDropBus.qml"
SHELL_PET="$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml"
if cmp -s "$PDC" "$REPO_ROOT/packaging/linux/shell/link/PetDropCard.qml" && cmp -s "$PDC" "$MQS/modules/friday/link/PetDropCard.qml" && cmp -s "$PDC" "$PQS/modules/friday/link/PetDropCard.qml" \
   && cmp -s "$PDB" "$REPO_ROOT/packaging/linux/shell/link/PetDropBus.qml" && cmp -s "$PDB" "$MQS/modules/friday/link/PetDropBus.qml" && cmp -s "$PDB" "$PQS/modules/friday/link/PetDropBus.qml"; then
  pass "the drop card and its preview hook are the same file in the link and in FRIDAY Shell's, Material's and Pop's copies"
else fail "a copy of PetDropCard.qml or PetDropBus.qml differs from friday-link/ (bash packaging/linux/friday-link/sync.sh)"; fi
FF="$REPO_ROOT/packaging/linux/friday-link/FridayFeatures.qml"
grep -qF 'petDropFlag && on("pet-drop")' "$FF" && grep -qF '/friday/pet-drop' "$FF" && pass "the link's FridayFeatures reads pet-drop's flag file and the switch (the link imports no desktop's Config)" || fail "the link does not read pet-drop"
# The card says what FRIDAY Shell's says, and asks the same way: every string is in both files.
for w in '"Nothing has been read or sent yet."' '"FRIDAY reads one file at a time: the one marked >. Click a name to change it."' '"Caught: "' '"A web link"' '"Text, "' '" characters"' \
         '"I won'"'"'t take that link"' '"Summarize this"' '"Explain this simply"' '"What is this, in short?"' '"--about"' '"--text"' '"Summarise"' '"Explain"' '"What is this?"' '"Ask..."' '"Cancel"' \
         '.slice(0, 80)' '"and "' '" more"'; do
  if grep -qF -- "$w" "$SHELL_PET" && grep -qF -- "$w" "$PDC"; then :; else fail "the drop card's wording $w differs from FRIDAY Shell's"; fi
done
pass "the drop card's wording and ask commands are FRIDAY Shell's"
grep -qF 'readonly property bool open: card.kind !== "" && card.switchOn && !card.blocked' "$PDC" && grep -qF 'onBlockedChanged: if (card.blocked) card.unstage()' "$PDC" && grep -qF 'onSwitchOnChanged: if (!card.switchOn) card.unstage()' "$PDC" \
  && pass "the card shows only with the switch on and not blocked, and closes when either changes" || fail "the card can show with the switch off or while blocked"
grep -qF 'Keys.onEscapePressed: card.unstage()' "$PDC" && grep -qF 'onCleared: card.unstage()' "$PDC" && grep -qF 'onClicked: card.unstage()' "$PDC" && grep -qF 'card.gap = Math.max(12, 200 - px);' "$PDC" \
  && pass "the card closes on Cancel, Esc and a click away, and opens at least 200 px from the pointer" || fail "the card cannot be dismissed one way, or may open under the pointer"
pc=$(grep -v '^ *//' "$PDC")
[[ "$(grep -cE 'Launch.run' <<<"$pc")" == 1 && "$(sed -n '/function stagedAsk/,/^  }/p' <<<"$pc" | grep -c 'Launch.run(cmd)')" == 1 ]] && pass "the card starts a process in one place only (stagedAsk, run by a button)" || fail "the card runs something outside stagedAsk"
[[ "$(sed -n '/function caught/,/^  }/p' <<<"$pc" | grep -cE 'Launch.run|friday|FileView|Process')" == 0 && "$(grep -cE 'FileView|Process \{|readFile|Timer|interval:' <<<"$pc")" == 0 ]] && pass "catching a drop reads and runs nothing, and the card has no file read and no timer" || fail "the card reads a file, runs something at catch time or has a timer"
if grep -qE 'Launch.run|Process|FileView|Timer' "$PDB"; then fail "the drop preview hook does more than show the card"; else pass "the preview hook (IPC petdrop) only shows the card"; fi
for look in "Material:$MQS" "Pop:$PQS"; do
  n=${look%%:*}; d=${look#*:}; PET="$d/modules/friday/FridayPet.qml"; WIN="$d/modules/friday/FridayPetWindow.qml"
  grep -qF 'switchOn: FridayFeatures.petDrop' "$PET" && grep -qF 'keys: FridayFeatures.petDrop ? ["text/uri-list", "text/plain"] : ["text/uri-list"]' "$PET" && pass "$n: the pet reads the pet-drop switch (text and links only with it on)" || fail "$n: the pet does not read pet-drop"
  python3 -I - "$PET" <<'PY' && pass "$n: with the switch on a drop only stages (no ask before the card's button)" || fail "$n: a drop can ask before the card's button"
import re, sys
s = open(sys.argv[1]).read()
m = re.search(r'onDropped: d => \{(.*?)\n    \}\n  \}', s, re.S)
assert m, "no onDropped"
b = m.group(1)
i = b.index('if (FridayFeatures.petDrop) { if (dropCard.caught(d)) d.acceptProposedAction(); return; }')
assert b.index('if (pet.dropBlocked) return;') < i < b.index('execDetached'), "the staged path must return before the old ask"
assert b.count('execDetached') == 1
PY
  grep -qF 'readonly property bool dropBlocked: pet.priv || Friday.privateMode || Friday.panicked || Etiquette.hidden || pet.fullscreen' "$PET" && grep -qF 'blocked: pet.dropBlocked || approvalCard.holding' "$PET" && grep -qF 'if (pet.dropBlocked) return;' "$PET" && grep -qF 'd.accepted = false;' "$PET" \
    && pass "$n: private mode, panic and a hidden or full-screen pet refuse a drop (also with the switch off) and close the card" || fail "$n: a drop is not refused in private mode, after panic or while hidden"
  grep -qF 'PetDropCard {' "$PET" && grep -qF 'anchors { right: hit.left; rightMargin: dropCard.gap; bottom: hit.bottom }' "$PET" && pass "$n: the pet shows the link's PetDropCard beside it" || fail "$n: the pet has no drop card"
  [[ "$(grep -E '"friday", *"ask"' "$PET" | grep -vcE '^ *//')" == 2 ]] && pass "$n: an ask starts in two places only: the pet click and the old file drop (switch off)" || fail "$n: an unexpected ask route in FridayPet.qml"
  grep -qF 'readonly property var maskDen: pet.present ? (denCard.visible ? denCard : dropCard.visible ? dropCard : approvalCard.visible ? approvalCard : whyCard.visible ? whyCard : ringCard.visible ? ringCard : askBox.card.visible ? askBox.card : privMenu.visible ? privMenu : progress.parcelItem.visible ? progress.parcelItem : hit) : null' "$PET" && grep -qF 'Region { item: pet.maskDen }' "$WIN" && pass "$n: the card takes the pointer (the den's slot of the input region)" || fail "$n: the card is not in the input region"
  grep -qF 'WlrLayershell.keyboardFocus: pet.cardOpen ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None' "$WIN" && pass "$n: the pet's own window takes keys only while a card is open" || fail "$n: the pet's window takes keys outside the card"
  grep -qF 'readonly property bool priv: Friday.privateMode' "$PET" && grep -qF 'readonly property bool calm: pet.present && !pet.priv && !approvalCard.holding && !stillMonitor.isIdle' "$PET" \
    && grep -qF 'if (!pet.lives || pet.priv) return;' "$PET" && grep -qF 'function say(text) { if (pet.priv) return;' "$PET" && grep -qF 'Private mode is on: I take nothing. Private off first.' "$PET" \
    && pass "$n: private mode (whatever pet-etiquette says) stops every timer, says nothing, writes no life event and refuses drops" || fail "$n: the private pose is missing or not inert"
  grep -qF 'if (pet.priv) { privMenu.toggle(); return; }' <(sed -n '/id: tap/,/id: drop/p' "$PET") && grep -qF 'opacity: pet.priv ? 0.55' "$PET" && grep -qF 'closedFrame' "$PET" && pass "$n: the private pose is dimmed, eyes closed (the sheet's closed frame), with a lock, and a click only opens the menu" || fail "$n: the private pose lacks its look or a click acts"
  if grep -qE 'running: .*pet\.lives\s*$' "$PET"; then fail "$n: a pet timer runs in private mode"; else pass "$n: no timer runs on pet-life alone (each stops in private mode)"; fi
  if command -v qmllint >/dev/null 2>&1; then
    if qmllint "$PET" "$WIN" 2>&1 | grep -qiE 'syntax error'; then fail "$n: qmllint finds a syntax error in the pet files"; else pass "$n: qmllint: no syntax error in FridayPet.qml and FridayPetWindow.qml"; fi
  fi
done
if command -v qmllint >/dev/null 2>&1; then
  # (PetDropBus.qml, a singleton like ShellBus.qml, exits non-zero with no message under qmllint, so it is left out.)
  expect "qmllint is clean on the link's PetDropCard.qml and FridayFeatures.qml" qmllint -I /usr/lib/qt6/qml "$PDC" "$FF"
else skip "qmllint of the link (not installed)"; fi

# The pets of Material and Pop hold an approval like FRIDAY Shell's (switch: pet-approvals): the card is the
# link's PetApprovalCard (one source, three equal copies) with the link's PetEnvelope; Yes is a one-second
# hold and nothing else approves; the file `confirm-pending` is watched, never polled; private mode, panic and
# a hidden pet hide the card. Their pets draw their own (older) copy of Pet.qml, which had none of it.
echo "The pets of Material and Pop hold an approval (pet-approvals)"
PAC="$REPO_ROOT/packaging/linux/friday-link/PetApprovalCard.qml"; PEN="$REPO_ROOT/packaging/linux/friday-link/PetEnvelope.qml"
same=1
for f in PetApprovalCard.qml PetEnvelope.qml FridayFeatures.qml; do
  for d in "$REPO_ROOT/packaging/linux/shell/link" "$MQS/modules/friday/link" "$PQS/modules/friday/link"; do
    cmp -s "$REPO_ROOT/packaging/linux/friday-link/$f" "$d/$f" || same=0
  done
done
[[ $same == 1 ]] && pass "the approval card, the envelope and FridayFeatures are the same file in the link and in FRIDAY Shell's, Material's and Pop's copies" || fail "a copy of PetApprovalCard.qml, PetEnvelope.qml or FridayFeatures.qml differs from friday-link/ (bash packaging/linux/friday-link/sync.sh)"
grep -qF 'petApprovalsFlag && on("pet-approvals")' "$FF" && grep -qF '/friday/pet-approvals' "$FF" && pass "the link's FridayFeatures reads pet-approvals' flag file and the switch (no new switch)" || fail "the link does not read pet-approvals"
[[ "$(grep -c 'Timer {' "$FF")" == 1 ]] && grep -qF 'approvalsFile.reload();' "$FF" && pass "the flag rides FridayFeatures' one existing re-read timer (no new timer)" || fail "FridayFeatures has a new timer or does not re-read the approvals flag"
if grep -qE '^import qs|Config\.|Theme\.' "$PAC" "$PEN"; then fail "the approval card or envelope imports or reads a desktop's Config or theme"; else pass "the approval card and envelope import no desktop's Config or theme (colours come in as properties)"; fi
# The card says what FRIDAY Shell's says: every string is in both files.
for w in '"FRIDAY wants to run:"' '"More below: scroll to read all of it"' '"Deny"' '"Yes"' '"hold to approve"' '"Hold Yes for one second to approve. Esc closes this and decides nothing."' \
         '"Approval waiting: "' '"Hold for one second to approve"' '"Spend"' '"Send as you"' '"Delete or overwrite"' '"Install or sudo"' '"Asks first"' \
         '"that one was already answered"' '"that action changed; look again"' '"FRIDAY is waiting for your OK: "' '". Open the card"' 'interval: 600' 'holdMs: 1000'; do
  if grep -qF -- "$w" "$SHELL_PET" && { grep -qF -- "$w" "$PAC" || grep -qF -- "$w" "$PEN"; }; then :; else fail "the approval card's wording $w differs from FRIDAY Shell's"; fi
done
pass "the approval card's wording, 600 ms arming and 1000 ms hold are FRIDAY Shell's"
for cmdline in '"friday", "confirm", "deny"' '"friday", "confirm", "approve", card.token'; do
  grep -qF -- "${cmdline//card.token/pet.approvalToken}" "$SHELL_PET" && grep -qF -- "$cmdline" "$PAC" || fail "the approval card's command $cmdline differs from FRIDAY Shell's"
done
pass "Yes runs friday confirm approve <token> and Deny runs friday confirm deny, as in FRIDAY Shell's"
pa=$(grep -v '^ *//' "$PAC")
# Nothing approves except the end of the one-second hold.
[[ "$(grep -c '"confirm", "approve"' <<<"$pa")" == 1 && "$(grep -c 'approveCmd.running = true' <<<"$pa")" == 1 && "$(grep -c 'card.approve()' <<<"$pa")" == 1 && "$(grep -c 'holdAnim.restart()' <<<"$pa")" == 1 ]] \
  && grep -qF 'onFinished: card.approve()' "$PAC" && pass "the only route to a yes: the end of the hold animation calls approve(), which runs the one approve command" || fail "the approval card has another way to approve"
grep -qF 'if (card.armed && card.cardOpen && card.holding) holdAnim.restart()' "$PAC" && grep -qF 'if (!card.holding || !card.cardOpen || !card.armed || card.token === "") return;' "$PAC" && pass "a press counts only after arming, and approve() re-checks that the card is open, armed and holding with a token" || fail "a press before arming can start the hold, or approve() does not re-check"
[[ "$(grep -A8 'id: holdAnim' "$PAC" | grep -c 'duration: card.holdMs')" == 1 && "$(grep -c 'readonly property int holdMs: 1000' "$PAC")" == 1 && "$(sed -n '/id: holdAnim/,/onFinished/p' "$PAC" | grep -cE 'running:')" == 0 ]] && pass "one 1000 ms hold (real time, not scaled by motion), with no running: binding: only a press starts it" || fail "the hold is not a single press-started 1000 ms animation"
yb=$(sed -n '/id: yesBtn/,$p' "$PAC")
[[ "$yb" == *'onReleased: card.rearmHold()'* && "$yb" == *'onExited: card.rearmHold()'* && "$yb" == *'onCanceled: card.rearmHold()'* ]] && grep -qF 'Window.onActiveChanged: if (!Window.active) card.rearmHold()' "$PAC" && pass "letting go, moving off, a cancelled press or losing focus resets the hold" || fail "a way out of the hold does not reset it"
grep -qF 'onHoldingChanged: if (!card.holding) card.cardOpen = false' "$PAC" && grep -qF 'onCardOpenChanged: card.rearm()' "$PAC" && pass "private mode, panic or a hidden pet (blocked) makes holding false, which closes the card and stops the hold" || fail "a block does not close the card and stop the hold"
for k in Token Dir Action Kind; do grep -qF "on${k}Changed: card.rearm()" "$PAC" || fail "a change of the question's $k does not reset the hold"; done
pass "a change in the question (token, folder, action or kind) resets the hold and re-arms"
if sed -n '/id: yesBtn/,$p' <<<"$pa" | grep -nE 'Keys\.onPressed|Keys\.onSpacePressed|Qt\.Key_|Shortcut|activeFocusOnTab|Accessible\.onPressAction' | grep -q .; then fail "Yes has a key, tab or screen-reader press route"; else pass "Yes is not a Tab stop and has no key or screen-reader press (Enter and Space reach only Deny)"; fi
[[ "$(grep -c 'DenyChip {' <<<"$pa")" == 1 && "$(sed -n '/id: denyChip/,/card.deny()/p' "$PAC" | grep -c 'label: "Deny"')" == 1 && "$(grep -c 'Keys.onReturnPressed\|Keys.onEnterPressed' <<<"$pa")" == 2 ]] && grep -qF 'denyChip.forceActiveFocus()' "$PAC" && pass "one chip, Deny, has the focus (Enter and Return press only it)" || fail "the card has another chip or Deny does not take focus"
grep -qF 'function deny() {' "$PAC" && [[ "$(sed -n '/function deny() {/,/^  }/p' "$PAC" | grep -c 'denyCmd.running = true')" == 1 ]] && pass "No runs friday confirm deny and closes the card" || fail "No does not deny"
if grep -iqE 'always|voice|speak|listen|"ask"|"goal"|"run"|"yes"[^;]*confirm' <<<"$pa"; then fail "the approval card has a voice, always-allow or ask route"; else pass "the approval card has no voice, always-allow or ask route"; fi
grep -qF 'Keys.onEscapePressed: card.cardOpen = false' "$PAC" && grep -qF 'onCleared: card.cardOpen = false' "$PAC" && pass "Esc and a click away close the card without deciding" || fail "Esc or a click away does not close the card"
[[ "$(grep -c 'Timer {' "$PAC")" == 1 && "$(sed -n '/id: armTimer/,/^  }/p' "$PAC" | grep -cE 'running:')" == 0 && "$(grep -c 'armTimer.start()' "$PAC")" == 1 ]] && grep -qF 'if (card.cardOpen && card.holding) armTimer.start();' "$PAC" && pass "the card's one timer is the 600 ms arming one: no running: binding, started only while the card is open" || fail "the approval card has a timer beyond the arming one, or one that runs on a binding"
grep -qF 'path: card.stateDir + "/confirm-pending"' "$PAC" && [[ "$(grep -c 'FileView {' "$PAC")" == 1 && "$(grep -A4 'FileView {' "$PAC" | grep -c 'watchChanges: true')" == 1 ]] && pass "the question comes from one watched file, confirm-pending (the same watch FRIDAY Shell uses; no polling)" || fail "the approval card does not watch confirm-pending"
if sed -n '/id: envelope/,$p' "$PEN" | grep -qE 'Timer|interval:|Animation|Behavior on'; then fail "the envelope has a timer or animation"; else pass "the envelope is a still drawing (no timer or animation)"; fi
for look in "Material:$MQS" "Pop:$PQS"; do
  n=${look%%:*}; d=${look#*:}; PET="$d/modules/friday/FridayPet.qml"; WIN="$d/modules/friday/FridayPetWindow.qml"
  grep -qF 'switchOn: FridayFeatures.petApprovals' "$PET" && grep -qF 'PetApprovalCard {' "$PET" && grep -qF 'PetEnvelope {' "$PET" && pass "$n: the pet reads the pet-approvals switch through FridayFeatures and shows the link's card and envelope" || fail "$n: the pet does not read pet-approvals or lacks the card"
  grep -qF 'blocked: pet.dropBlocked' <(sed -n '/PetApprovalCard {/,$p' "$PET") && pass "$n: private mode, panic and a hidden or full-screen pet hide the approval card (the drop card's block list)" || fail "$n: the approval card is not blocked in private mode or after panic"
  grep -qF 'if (approvalCard.holding && m.button === Qt.LeftButton) { approvalCard.toggle(m.x); return; }' "$PET" && [[ "$(grep -v '^ *//' "$PET" | grep -cE '"confirm"|approve\(|\.approve')" == 0 ]] && pass "$n: a click on the pet only opens the card; the pet itself has no approve route" || fail "$n: a click on the pet can approve, or the pet runs confirm"
  grep -qF 'onSaid: line => pet.say(line)' "$PET" && grep -qF 'anchors { right: hit.left; rightMargin: approvalCard.gap; bottom: hit.bottom }' "$PET" && pass "$n: the card sits beside the pet, at least 200 px from the pointer, and the pet says when an answer found the question gone" || fail "$n: the approval card is not placed beside the pet"
  grep -qF 'blocked: pet.dropBlocked || approvalCard.holding' "$PET" && grep -qF 'function toggleDen() { if (pet.priv || approvalCard.open) return;' "$PET" && grep -qF 'onOpenChanged: if (approvalCard.open) { pet.denOpen = false; ringCard.close(); whyCard.close(); askBox.close(); }' "$PET" && pass "$n: at most one card: the drop card is refused and the den shut while a question waits" || fail "$n: the approval card can show beside the den or the drop card"
  grep -qF 'readonly property bool cardOpen: dropCard.open || approvalCard.open' "$PET" && grep -qF 'readonly property real boxWidth: pet.walkRoom + pet.padR + (approvalCard.open ?' "$PET" && grep -qF 'readonly property real boxHeight: pet.padB + (approvalCard.open ?' "$PET" && pass "$n: the pet's box grows for the card and its window takes keys only while a card is open" || fail "$n: the box or the key focus ignores the approval card"
  [[ "$(grep -c 'Timer {' "$PET")" == 8 ]] && pass "$n: the pet still has its eight timers (the eighth is the press timer of pet-bubble and pet-ring, which runs only while the pointer is down) (the card's arming timer is in the link, started only while the card is open)" || fail "$n: the pet's timer count changed"
  if command -v qmllint >/dev/null 2>&1; then
    if qmllint "$PET" "$WIN" 2>&1 | grep -qiE 'syntax error'; then fail "$n: qmllint finds a syntax error in the pet files (approvals)"; else pass "$n: qmllint: no syntax error in FridayPet.qml and FridayPetWindow.qml (approvals)"; fi
  fi
done
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on the link's PetApprovalCard.qml and PetEnvelope.qml" qmllint -I /usr/lib/qt6/qml "$PAC" "$PEN"
else skip "qmllint of the approval card (not installed)"; fi
grep -qF 'pet-approvals now works in all three looks' "$REPO_ROOT/docs/USING.md" && grep -qF 'pet-approvals' "$MQS/../FRIDAY-CHANGES.txt" && grep -qF 'pet-approvals' "$PQS/../FRIDAY-CHANGES.txt" && pass "USING.md and both FRIDAY-CHANGES.txt files say approvals work in the Material and Pop pets" || fail "the docs or a FRIDAY-CHANGES.txt do not mention the Material and Pop pets' approvals"
# The pets of Material and Pop get FRIDAY Shell's private-mode menu and its progress pips and parcel
# (switch: pet-progress): the link's PetPrivateMenu and PetProgress (one source, three equal copies), read
# through FridayFeatures like pet-drop and pet-approvals. Their pets draw their own (older) copy of Pet.qml.
echo "The pets of Material and Pop have the private menu and the progress pips (pet-progress)"
PPM="$REPO_ROOT/packaging/linux/friday-link/PetPrivateMenu.qml"; PPG="$REPO_ROOT/packaging/linux/friday-link/PetProgress.qml"
same=1
for f in PetPrivateMenu.qml PetProgress.qml FridayFeatures.qml; do
  for d in "$REPO_ROOT/packaging/linux/shell/link" "$MQS/modules/friday/link" "$PQS/modules/friday/link"; do
    cmp -s "$REPO_ROOT/packaging/linux/friday-link/$f" "$d/$f" || same=0
  done
done
[[ $same == 1 ]] && pass "the private menu, the progress pips and FridayFeatures are the same file in the link and in FRIDAY Shell's, Material's and Pop's copies" || fail "a copy of PetPrivateMenu.qml, PetProgress.qml or FridayFeatures.qml differs from friday-link/ (bash packaging/linux/friday-link/sync.sh)"
grep -qF 'petProgressFlag && on("pet-progress")' "$FF" && grep -qF '/friday/pet-progress' "$FF" && pass "the link's FridayFeatures reads pet-progress' flag file and the switch (no new switch)" || fail "the link does not read pet-progress"
[[ "$(grep -c 'Timer {' "$FF")" == 1 ]] && grep -qF 'progressFile.reload();' "$FF" && pass "the progress flag rides FridayFeatures' one existing re-read timer (no new timer)" || fail "FridayFeatures has a new timer or does not re-read the progress flag"
if grep -qE '^import qs|Config\.|Theme\.' "$PPM" "$PPG"; then fail "the private menu or the progress pips import or read a desktop's Config or theme"; else pass "the private menu and the progress pips import no desktop's Config or theme (colours come in as properties)"; fi
# The menu: FRIDAY Shell's two lines, each the CLI's own command, run by a click and nothing else.
for w in '"Private off"' '"Panic"' '["friday", "private", "off"]' '["friday", "panic"]'; do
  if grep -qF -- "$w" "$SHELL_PET" && grep -qF -- "$w" "$PPM"; then :; else fail "the private menu's $w differs from FRIDAY Shell's"; fi
done
pass "the private menu's two lines and their commands (friday private off, friday panic) are FRIDAY Shell's"
pm=$(grep -v '^ *//' "$PPM")
[[ "$(grep -c 'Launch.run' <<<"$pm")" == 2 && "$(grep -B2 'Launch.run' <<<"$pm" | grep -c 'onClicked:')" == 2 ]] && pass "the menu runs something in two places only, each a click on a line (opening it runs nothing)" || fail "the private menu runs something outside a click"
if grep -qE 'Timer|interval:|FileView|Process|Keys\.|Shortcut|Component\.onCompleted|onVisibleChanged|onOpenChanged' <<<"$pm"; then fail "the private menu has a timer, a file read, a key route or an on-open hook"; else pass "the private menu has no timer, file read, key route or on-open hook"; fi
grep -qF 'function toggle() { if (menu.active) menu.open = !menu.open; }' "$PPM" && grep -qF 'onActiveChanged: if (!menu.active) menu.open = false' "$PPM" && grep -qF 'visible: menu.active && menu.open' "$PPM" && pass "the menu opens only while active and closes the moment that stops" || fail "the menu can open or stay open while not active"
# The pips and the parcel: FRIDAY Shell's mapping, wording and states.
pg=$(grep -v '^ *//' "$PPG")
[[ "$pg" != *Timer* && "$pg" != *interval:* && "$pg" != *Animation* && "$pg" != *Behavior* && "$pg" != *FileView* && "$pg" != *Process* && "$pg" != *'%'* ]] && pass "the progress pips have no timer, animation, file read, process or percent" || fail "the progress pips have a timer, animation, file read, process or percent"
python3 -I - "$SHELL_PET" "$PPG" "$REPO_ROOT/packaging/linux/friday-link/Friday.qml" <<'PYEOF' && pass "the phase to stage table and the stage names equal FRIDAY Shell's, and every mapped phase is a real daemon phase" || fail "the phase to stage table or the stage names differ from FRIDAY Shell's"
import re, sys
def table(path):
    s = open(path).read()
    m = re.search(r'pipStages: \(\{(.*?)\}\)', s, re.S)
    return dict((k, int(v)) for k, v in re.findall(r'(\w+): (\d)', m.group(1))), re.search(r'pipNames: (\[.*?\])', s).group(1)
shell, shell_names = table(sys.argv[1])
link, link_names = table(sys.argv[2])
assert shell == link, (shell, link)
assert shell_names == link_names == '["", "thinking", "working", "checking"]', (shell_names, link_names)
fr = open(sys.argv[3]).read()
phases = re.findall(r'"(\w+)"', re.search(r'readonly property var phases: \[(.*?)\]', fr, re.S).group(1))
assert set(link) <= set(phases) and sorted(set(link.values())) == [1, 2, 3]
PYEOF
for w in '"Working: "' '"FRIDAY finished: open the answer"' 'Friday.phase' '(prog.pipStages[Friday.phase] || 0)' 'Math.max(prog.pipStage, n)' '/^completed$/i.test(Friday.lastOutcome)' 'Date.now() - prog.parcelAt > 60000' 'Qt.callLater(prog.parcelCheck)' 'Answer.openFull()'; do
  s=${w//prog./pet.}
  if grep -qF -- "$s" "$SHELL_PET"; then :; else fail "the progress wording or state $w is not FRIDAY Shell's"; fi
  grep -qF -- "$w" "$PPG" || fail "the progress pips lack $w"
done
pass "the pips' and the parcel's wording and states (names, tooltip, parcel label, completed only, 60 s, open the answer) are FRIDAY Shell's"
[[ "$pg" == *'function onPhaseChanged() { prog.pipSync(); }'* && "$pg" == *'onGoalIdChanged: { prog.pipStage = 0; prog.pipSync(); }'* && "$pg" == *'prog.pipStage = Friday.working ? Math.max(prog.pipStage, n) : 0;'* ]] && pass "the pips follow the published phase on a phase change, only go up within a goal and clear with it" || fail "the pips are not driven by the published phase alone"
grep -qF 'readonly property bool progressOk: prog.switchOn && !prog.blocked' "$PPG" && grep -qF 'visible: prog.progressOk && prog.pipStage > 0' "$PPG" && grep -qF 'visible: prog.progressOk && prog.parcel && !prog.cardsOpen' "$PPG" && pass "nothing is drawn with the switch off or while blocked (the pips need a stage, the parcel a completed goal)" || fail "the pips or the parcel can draw with the switch off or while blocked"
grep -qF 'onSwitchOnChanged: { prog.pipSync(); if (!prog.switchOn) prog.parcel = false; }' "$PPG" && grep -qF '!Friday.privateMode && !Friday.panicked && /^completed$/i.test(Friday.lastOutcome)' "$PPG" && pass "turning the switch off drops the parcel, and no parcel is left by a goal that ends in private mode or after panic" || fail "the parcel survives the switch or a private goal"
[[ "$(grep -c 'MouseArea {' <<<"$pg")" == 1 && "$(grep -c 'Launch.run' <<<"$pg")" == 0 && "$(grep -c 'Answer.openFull()' <<<"$pg")" == 1 && "$(grep -c 'onClicked: prog.openParcel()' <<<"$pg")" == 1 ]] && pass "the parcel's click is the one pointer area and the one thing that runs (Answer.openFull)" || fail "the progress pips take the pointer or run something outside the parcel click"
for look in "Material:$MQS" "Pop:$PQS"; do
  n=${look%%:*}; d=${look#*:}; PET="$d/modules/friday/FridayPet.qml"; WIN="$d/modules/friday/FridayPetWindow.qml"
  grep -qF 'PetPrivateMenu {' "$PET" && grep -qF 'PetProgress {' "$PET" && grep -qF 'switchOn: FridayFeatures.petProgress' "$PET" && pass "$n: the pet reads the pet-progress switch through FridayFeatures and shows the link's pips, parcel and private menu" || fail "$n: the pet does not read pet-progress or lacks the private menu or the pips"
  grep -qF 'blocked: pet.dropBlocked || approvalCard.holding' <(sed -n '/PetProgress {/,/^  }/p' "$PET") && grep -qF 'cardsOpen: pet.denOpen || dropCard.open' "$PET" && pass "$n: private mode, panic, a hidden or full-screen pet and a held approval hide the pips and the parcel; the parcel yields to the den and the drop card" || fail "$n: the pips or the parcel can show in private mode, after panic, while hidden or while an approval is held"
  grep -qF 'active: pet.priv && !Friday.panicked && pet.present' "$PET" && grep -qF 'readonly property bool priv: Friday.privateMode' "$PET" && pass "$n: the private menu is for the private pose only (private mode, as in FRIDAY Shell) and panic or a hidden pet closes it" || fail "$n: the private menu can show outside the private pose, after panic or while hidden"
  grep -qF 'if (pet.priv) { privMenu.toggle(); return; }' <(sed -n '/id: tap/,/id: drop/p' "$PET") && [[ "$(grep -v '^ *//' "$PET" | grep -cE '"private"|"panic"')" == 0 ]] && pass "$n: a click on the private pet only opens the menu; the pet itself runs neither private nor panic" || fail "$n: a click in private mode does more than open the menu, or the pet runs private or panic"
  grep -qF 'hovered: tap.containsMouse' "$PET" && grep -qF 'onTriggered: pet.tick()' "$PET" && pass "$n: the parcel is aged by the pet's existing idle tick and the tooltip follows the pointer on the pet (no timer, no extra input region)" || fail "$n: the progress pips have their own tick or input region"
  [[ "$(grep -c 'Timer {' "$PET")" == 8 && "$(grep -c 'Timer {' <(sed -n '/PetPrivateMenu {/,/An egg until it hatches/p' "$PET"))" == 0 ]] && pass "$n: still eight pet timers (the menu and the pips add none)" || fail "$n: the pet's timer count changed"
  [[ "$(grep -E '"friday", *"ask"' "$PET" | grep -vcE '^ *//')" == 2 ]] && pass "$n: an ask still starts in two places only (the menu and the pips add none)" || fail "$n: an unexpected ask route in FridayPet.qml"
  grep -qF 'privMenu.visible ? privMenu : progress.parcelItem.visible ? progress.parcelItem : hit' "$PET" && grep -qF 'Region { item: pet.maskDen }' "$WIN" && pass "$n: the menu and the parcel take the pointer in the den's slot (no host change)" || fail "$n: the menu or the parcel is not in the input region"
  grep -qF 'WlrLayershell.keyboardFocus: pet.cardOpen ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None' "$WIN" && grep -qF 'readonly property bool cardOpen: dropCard.open || approvalCard.open' "$PET" && pass "$n: the window takes keys only while a card is open (the menu and the pips take none)" || fail "$n: the menu or the pips take keys"
  if command -v qmllint >/dev/null 2>&1; then
    if qmllint "$PET" "$WIN" 2>&1 | grep -qiE 'syntax error'; then fail "$n: qmllint finds a syntax error in the pet files (private menu, progress)"; else pass "$n: qmllint: no syntax error in FridayPet.qml and FridayPetWindow.qml (private menu, progress)"; fi
  fi
done
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on the link's PetPrivateMenu.qml, PetProgress.qml and FridayFeatures.qml" qmllint -I /usr/lib/qt6/qml "$PPM" "$PPG" "$FF"
else skip "qmllint of the private menu and the pips (not installed)"; fi
grep -qF 'pet-progress and the private menu now work in all three looks' "$REPO_ROOT/docs/USING.md" && grep -qF 'pet-progress' "$MQS/../FRIDAY-CHANGES.txt" && grep -qF 'pet-progress' "$PQS/../FRIDAY-CHANGES.txt" && pass "USING.md and both FRIDAY-CHANGES.txt files say the private menu and the progress pips work in the Material and Pop pets" || fail "the docs or a FRIDAY-CHANGES.txt do not mention the Material and Pop pets' private menu and progress"

# The pets of Material and Pop get FRIDAY Shell's failure mark, why card and right-click ring
# (switch: pet-ring): the link's PetFailMark, PetWhyCard and PetRingCard (one source, three equal copies),
# read through FridayFeatures like the other pet switches.
echo "The pets of Material and Pop show a failure's why and a right-click ring (pet-ring)"
PFM="$REPO_ROOT/packaging/linux/friday-link/PetFailMark.qml"; PWC="$REPO_ROOT/packaging/linux/friday-link/PetWhyCard.qml"; PRC="$REPO_ROOT/packaging/linux/friday-link/PetRingCard.qml"
same=1
for f in PetFailMark.qml PetWhyCard.qml PetRingCard.qml FridayFeatures.qml; do
  for d in "$REPO_ROOT/packaging/linux/shell/link" "$MQS/modules/friday/link" "$PQS/modules/friday/link"; do
    cmp -s "$REPO_ROOT/packaging/linux/friday-link/$f" "$d/$f" || same=0
  done
done
[[ $same == 1 ]] && pass "the failure mark, the why card, the ring and FridayFeatures are the same file in the link and in FRIDAY Shell's, Material's and Pop's copies" || fail "a copy of PetFailMark.qml, PetWhyCard.qml, PetRingCard.qml or FridayFeatures.qml differs from friday-link/ (bash packaging/linux/friday-link/sync.sh)"
bash "$REPO_ROOT/packaging/linux/friday-link/sync.sh" --check >/dev/null 2>&1 && pass "friday-link/sync.sh --check passes" || fail "friday-link/sync.sh --check fails"
grep -qF 'petRingFlag && on("pet-ring")' "$FF" && grep -qF '/friday/pet-ring' "$FF" && pass "the link's FridayFeatures reads pet-ring's flag file and the switch (no new switch)" || fail "the link does not read pet-ring"
[[ "$(grep -c 'Timer {' "$FF")" == 1 ]] && grep -qF 'ringFile.reload();' "$FF" && pass "the ring flag rides FridayFeatures' one existing re-read timer (no new timer)" || fail "FridayFeatures has a new timer or does not re-read the ring flag"
if grep -qE '^import qs|Config\.|Theme\.' "$PFM" "$PWC" "$PRC"; then fail "the failure mark, the why card or the ring import or read a desktop's Config or theme"; else pass "the failure mark, the why card and the ring import no desktop's Config or theme (colours come in as properties)"; fi
# The wording and the commands are FRIDAY Shell's: every string is in both files.
for w in '"That didn'"'"'t finish"' '"Looking…"' '"That didn'"'"'t finish, and there is nothing more to say about why. Try again."' 't.startsWith("What went wrong")' '["friday", "fix-it"]' '"Retry"' '"Close"' \
         '"Why that didn'"'"'t finish"' '"That didn'"'"'t finish. Click to see why"' 'maximumLineCount: 8' 'Answer.askAgain()' 'Friday.ask(Friday.lastGoal)' \
         '"What'"'"'s on screen"' '"Summarise selection"' '"Quiet the pet for an hour"' '"Private off"' '"Private on"' '"Panic"' '"Poke"' '"Pet actions"' \
         'hint: "friday ask --screen"' 'hint: "friday ask --selection"' 'hint: "friday mute pet --for 1h"' 'hint: "friday panic"' 'hint: "friday-ctl pet touch poke"' 'hint: Friday.privateMode ? "friday private off" : "friday private on"' \
         '["friday", "ask", "--screen", "What is on my screen, in short?"]' '["friday", "ask", "--selection", "Summarise this in a few sentences."]' '["friday", "mute", "pet", "--for", "1h"]' '["friday", "private", Friday.privateMode ? "off" : "on"]' '["friday", "panic"]'; do
  if grep -qF -- "$w" "$SHELL_PET" && cat "$PFM" "$PWC" "$PRC" | grep -qF -- "$w"; then :; else fail "the why card or ring wording or command $w differs from FRIDAY Shell's"; fi
done
pass "the why card's, the mark's and the ring's wording and commands (fix-it, mute pet for an hour, ask --screen and --selection, private, panic, Poke) are FRIDAY Shell's"
# The failure logic is Shell's: the same state, the same outcomes, and no raw error text anywhere.
for w in 'Number(Friday.last.completed_ms || 0)' 'Friday.lastFailed && !/cancel/i.test(Friday.lastOutcome)' 'if (Friday.working)' 'if (card.failSeen < 0) { card.failSeen = d; return; }'; do
  s=${w//card./pet.}
  if grep -qF -- "$s" "$SHELL_PET"; then :; else fail "the failure logic $w is not FRIDAY Shell's"; fi
  grep -qF -- "$w" "$PWC" || fail "the why card lacks $w"
done
pass "the mark follows state.json's last_goal.completed_ms and outcome (a cancel is not a failure; a failure from before the shell started is not news)"
wc=$(grep -v '^ *//' "$PWC")
grep -qF 'if (Friday.working) { card.failMark = false; card.whyOpen = false; }' "$PWC" && grep -qF 'if (!card.failMark) card.whyOpen = false;' "$PWC" && grep -qF 'function onPrivateModeChanged() { if (Friday.privateMode) { card.failMark = false; card.whyOpen = false; } }' "$PWC" && pass "a new ask or a good answer clears the mark, and so does private mode" || fail "a new ask, a good answer or private mode does not clear the mark"
if grep -qE 'lastDetail|\.error\b|\.result\b|failed_reason|\.partial' <<<"$wc"; then fail "the why card reads a raw error or result field"; else pass "the why card never reads state.json's error or result text (only friday fix-it's own words)"; fi
[[ "$(grep -c 'card.whyText = ' <<<"$wc")" == 2 && "$wc" == *'card.whyText = t.startsWith("What went wrong") ? t :'* ]] && pass "the card shows only fix-it's \"What went wrong\" text or the fixed fallback line (never other output, raw model or provider errors included)" || fail "the card can show text other than fix-it's own or the fallback"
# Nothing runs without a click.
rc=$(grep -v '^ *//' "$PRC")
[[ "$(grep -c 'Launch.run' <<<"$rc")" == 5 && "$(sed -n '/function ringRun(id) {/,/^  }/p' <<<"$rc" | grep -c 'Launch.run')" == 5 ]] && pass "the ring runs something in one function only (ringRun), five commands and the pet's own poke" || fail "the ring runs something outside ringRun"
[[ "$(grep -c 'ringRun(' <<<"$rc")" == 3 && "$(grep -B1 'ring.ringRun(ringRow.modelData.id)' <<<"$rc" | grep -c 'onClicked:\|Accessible.onPressAction:')" == 2 ]] && pass "ringRun is called from a click on a line and a screen reader's press only (opening the ring runs nothing)" || fail "ringRun is called from somewhere other than a line"
if grep -qE 'Timer|interval:|FileView|Process|Component\.onCompleted|onVisibleChanged|onOpenChanged' <<<"$rc"; then fail "the ring has a timer, a file read, a process or an on-open hook"; else pass "the ring has no timer, file read, process or on-open hook"; fi
[[ "$(grep -c 'whyCmd.running = true' <<<"$wc")" == 1 && "$(sed -n '/function toggle() {/,/^  }/p' <<<"$wc" | grep -c 'whyCmd.running = true')" == 1 && "$(grep -c 'running:' <<<"$wc")" == 0 && "$(grep -c 'Launch.run' <<<"$wc")" == 0 && "$(grep -c 'Friday.ask(' <<<"$wc")" == 1 && "$(sed -n '/function whyRetry() {/,/^  }/p' <<<"$wc" | grep -c 'Friday.ask(\|Answer.askAgain()')" == 2 ]] && pass "the why card runs friday fix-it only when it opens, and asks only from its Retry (Ask again)" || fail "the why card runs something outside opening and Retry"
if grep -qE 'Timer|interval:|Animation|Behavior|FileView' <<<"$wc" || grep -qE 'Timer|Animation|Behavior|FileView|Process|Launch.run|MouseArea' <(grep -v '^ *//' "$PFM"); then fail "the why card or the mark has a timer, animation or file read, or the mark takes the pointer"; else pass "the why card and the mark have no timer, animation or file read, and the mark takes no pointer (a click on the pet opens the card)"; fi
grep -qF 'readonly property bool markShown: card.switchOn && card.failMark && !card.blocked' "$PWC" && grep -qF 'readonly property bool open: card.whyOpen && card.markShown' "$PWC" && grep -qF 'readonly property bool open: ring.ringOpen && ring.switchOn && !ring.blocked' "$PRC" && grep -qF 'onBlockedChanged: if (card.blocked) card.whyOpen = false' "$PWC" && grep -qF 'onBlockedChanged: if (ring.blocked) ring.ringOpen = false' "$PRC" && grep -qF 'onSwitchOnChanged: if (!card.switchOn) { card.failMark = false; card.whyOpen = false; }' "$PWC" && pass "nothing is drawn with the switch off or while blocked, and either going away closes the cards (the switch off also drops the mark)" || fail "the mark, the card or the ring can draw with the switch off or while blocked"
grep -qF 'Keys.onEscapePressed: card.whyOpen = false' "$PWC" && grep -qF 'Keys.onEscapePressed: ring.ringOpen = false' "$PRC" && grep -qF 'onCleared: card.whyOpen = false' "$PWC" && grep -qF 'onCleared: ring.ringOpen = false' "$PRC" && pass "Esc or a click away closes the why card and the ring, running nothing" || fail "the why card or the ring cannot be dismissed by Esc or a click away"
roles_new=$(cat "$PFM" "$PWC" "$PRC" | grep -o 'Accessible\.role: Accessible\.[A-Za-z]*' | sort -u)
roles_old=$(cat "$PDC" "$PAC" "$PEN" "$PPM" | grep -o 'Accessible\.role: Accessible\.[A-Za-z]*' | sort -u)
[[ -n "$roles_new" && -z "$(comm -23 <(echo "$roles_new") <(echo "$roles_old"))" ]] && pass "every Accessible role the new files use is one the shipped link files already use (the VM once caught an invalid role that qmllint missed)" || fail "a new file uses an Accessible role that no shipped link file uses (check it is one of Qt's)"
for look in "Material:$MQS" "Pop:$PQS"; do
  n=${look%%:*}; d=${look#*:}; PET="$d/modules/friday/FridayPet.qml"; WIN="$d/modules/friday/FridayPetWindow.qml"
  [[ "$(grep -c 'switchOn: FridayFeatures.petRing' "$PET")" == 2 ]] && grep -qF 'PetWhyCard {' "$PET" && grep -qF 'PetRingCard {' "$PET" && grep -qF 'PetFailMark {' "$PET" && pass "$n: the pet reads the pet-ring switch through FridayFeatures and shows the link's mark, why card and ring" || fail "$n: the pet does not read pet-ring through FridayFeatures or lacks the mark, the why card or the ring"
  [[ "$(sed -n '/PetWhyCard {/,/^  }/p' "$PET" | grep -c 'blocked: pet.dropBlocked || approvalCard.holding')" == 1 && "$(sed -n '/PetRingCard {/,/^  }/p' "$PET" | grep -c 'blocked: pet.dropBlocked || approvalCard.holding')" == 1 ]] && grep -qF 'readonly property bool dropBlocked: pet.priv || Friday.privateMode || Friday.panicked || Etiquette.hidden || pet.fullscreen' "$PET" && pass "$n: private mode, panic, a hidden or full-screen pet and a held approval hide the mark, the why card and the ring" || fail "$n: the mark, the why card or the ring can show in private mode, after panic, while hidden or while an approval is held"
  grep -qF 'if (pet.priv) { privMenu.toggle(); return; }' <(sed -n '/id: tap/,/id: drop/p' "$PET") && grep -qF 'if (whyCard.markShown && m.button === Qt.LeftButton) { whyCard.toggle(); return; }' "$PET" && grep -qF 'if (m.button === Qt.RightButton) { if (ringCard.switchOn) ringCard.toggle(); else pet.life(["touch", "poke"]); }' "$PET" && pass "$n: a left click on a marked pet opens the why card, a right click opens the ring (or pokes with the switch off), and the private pose keeps its own menu" || fail "$n: the pet's click routes for the mark and the ring are wrong"
  [[ "$(grep -v '^ *//' "$PET" | grep -cE 'fix-it|"mute"|"--screen"|"--selection"|Launch.run\(\["friday", "private"')" == 0 ]] && pass "$n: the pet itself runs none of the ring's commands (they are the ring's, run by its lines)" || fail "$n: the pet runs a ring or why command itself"
  [[ "$(grep -c 'Timer {' "$PET")" == 8 && "$(grep -c 'Timer {' <(sed -n '/PetFailMark {/,/Private mode: a small lock/p' "$PET"))" == 0 && "$(grep -c 'Timer {' <(sed -n '/PetWhyCard {/,$p' "$PET"))" == 0 ]] && pass "$n: still eight pet timers (the mark, the why card and the ring add none)" || fail "$n: the pet's timer count changed"
  [[ "$(grep -E '"friday", *"ask"' "$PET" | grep -vcE '^ *//')" == 2 ]] && pass "$n: an ask still starts in two places only (the ring's are in the link)" || fail "$n: an unexpected ask route in FridayPet.qml"
  grep -qF 'readonly property bool cardOpen: dropCard.open || approvalCard.open || whyCard.open || ringCard.open' "$PET" && grep -qF 'WlrLayershell.keyboardFocus: pet.cardOpen ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None' "$WIN" && pass "$n: the window takes keys only while a card (drop, approval, why or ring) is open" || fail "$n: the window can take keys with no card open, or not for the new cards"
  grep -qF 'approvalCard.visible ? approvalCard : whyCard.visible ? whyCard : ringCard.visible ? ringCard : askBox.card.visible ? askBox.card : privMenu.visible ? privMenu' "$PET" && grep -qF 'Region { item: pet.maskDen }' "$WIN" && pass "$n: the why card and the ring take the pointer in the den's slot (no host change)" || fail "$n: the why card or the ring is not in the input region"
  [[ "$(grep -c 'ringCard.close(); whyCard.close()' "$PET")" == 4 && "$(grep -c 'onOpenChanged: if (whyCard.open) { pet.denOpen = false; ringCard.close(); dropCard.unstage(); askBox.close(); }' "$PET")" == 1 && "$(grep -c 'onOpenChanged: if (ringCard.open) { pet.denOpen = false; whyCard.close(); dropCard.unstage(); askBox.close(); }' "$PET")" == 1 ]] && pass "$n: one card at a time (the den, the drop card, the approval card, the why card and the ring each close the others)" || fail "$n: two cards can be open together"
  grep -qF 'onPoked: pet.life(["touch", "poke"])' "$PET" && pass "$n: the ring's Poke is the pet's own poke (friday-ctl pet touch poke, with pet-life), as a right click was" || fail "$n: the ring's Poke does not reach the pet's poke"
  if command -v qmllint >/dev/null 2>&1; then
    if qmllint "$PET" "$WIN" 2>&1 | grep -qiE 'syntax error'; then fail "$n: qmllint finds a syntax error in the pet files (pet-ring)"; else pass "$n: qmllint: no syntax error in FridayPet.qml and FridayPetWindow.qml (pet-ring)"; fi
  fi
done
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on the link's PetFailMark.qml, PetWhyCard.qml, PetRingCard.qml and FridayFeatures.qml" qmllint -I /usr/lib/qt6/qml "$PFM" "$PWC" "$PRC" "$FF"
else skip "qmllint of the failure mark, the why card and the ring (not installed)"; fi
grep -qF 'pet-ring now works in all three looks' "$REPO_ROOT/docs/USING.md" && grep -qF 'pet-ring' "$MQS/../FRIDAY-CHANGES.txt" && grep -qF 'pet-ring' "$PQS/../FRIDAY-CHANGES.txt" && pass "USING.md and both FRIDAY-CHANGES.txt files say the failure mark, the why card and the ring work in the Material and Pop pets" || fail "the docs or a FRIDAY-CHANGES.txt do not mention the Material and Pop pets' pet-ring"

# The pets of Material and Pop get FRIDAY Shell's anchored typed ask and hold-to-talk (switch:
# pet-bubble): the link's PetAskBox (one source, three equal copies), read through FridayFeatures.
echo "The pets of Material and Pop take a typed ask and a held talk (pet-bubble)"
PAB="$REPO_ROOT/packaging/linux/friday-link/PetAskBox.qml"
same=1
for f in PetAskBox.qml PetRingCard.qml FridayFeatures.qml; do
  for d in "$REPO_ROOT/packaging/linux/shell/link" "$MQS/modules/friday/link" "$PQS/modules/friday/link"; do
    cmp -s "$REPO_ROOT/packaging/linux/friday-link/$f" "$d/$f" || same=0
  done
done
[[ $same == 1 ]] && pass "the ask box, the ring and FridayFeatures are the same file in the link and in FRIDAY Shell's, Material's and Pop's copies" || fail "a copy of PetAskBox.qml, PetRingCard.qml or FridayFeatures.qml differs from friday-link/ (bash packaging/linux/friday-link/sync.sh)"
bash "$REPO_ROOT/packaging/linux/friday-link/sync.sh" --check >/dev/null 2>&1 && pass "friday-link/sync.sh --check passes (pet-bubble)" || fail "friday-link/sync.sh --check fails (pet-bubble)"
grep -qF 'petBubbleFlag && on("pet-bubble")' "$FF" && grep -qF '/friday/pet-bubble' "$FF" && pass "the link's FridayFeatures reads pet-bubble's flag file and the switch (no new switch)" || fail "the link does not read pet-bubble"
[[ "$(grep -c 'Timer {' "$FF")" == 1 ]] && grep -qF 'bubbleFile.reload();' "$FF" && pass "the bubble flag rides FridayFeatures' one existing re-read timer (no new timer)" || fail "FridayFeatures has a new timer or does not re-read the bubble flag"
if grep -qE '^import qs|Config\.|Theme\.' "$PAB"; then fail "the ask box imports or reads a desktop's Config or theme"; else pass "the ask box imports no desktop's Config or theme (colours come in as properties)"; fi
pb=$(grep -v '^ *//' "$PAB")
# The wording and the commands are FRIDAY Shell's: every string is in both files.
for w in 'Accessible.name: "Ask FRIDAY"' 'Accessible.role: Accessible.EditableText' 'Accessible.description: "Press Enter to ask, Escape to close"' 'text: "Ask FRIDAY…"' '"Voice is off: friday voice setup"' \
         'command: ["friday", "voice", "status"]' 'command: ["friday", "hold", "start", "--pet"]' 'environment: ({ FRIDAY_HOLD_DELAY: "0" })' '["friday", "hold", "end", "--pet"]' '!/^Voice: on/.test(text)' \
         'Launch.run(["friday", "ask", q.startsWith("-") ? " " + q : q]);' 'Accessible.name: "Listening"' 'Math.max(12, 200 - px)' 'width: 320'; do
  if grep -qF -- "$w" "$SHELL_PET" && grep -qF -- "$w" "$PAB"; then :; else fail "the ask box wording or command $w differs from FRIDAY Shell's"; fi
done
pass "the ask box's wording and commands (Ask FRIDAY…, voice status, hold start and end, the one-argument ask with the leading-dash rule, the gap, Voice is off) are FRIDAY Shell's"
# The typed ask is ONE argv element, never built into a shell string; empty text sends nothing.
sa=$(sed -n '/function sendAsk(t) {/,/^  }/p' <<<"$pb")
[[ "$sa" == *'Launch.run(["friday", "ask", q.startsWith("-") ? " " + q : q]);'* && "$sa" != *'sh'*'-c'* && "$sa" != *'bash'* && "$(grep -cE 'Launch.run' <<<"$sa")" == 1 ]] && pass "the typed text is passed to friday ask as one argument (never through a shell)" || fail "the typed text is not passed as one argument"
grep -qE '"(sh|bash|zsh)"' <<<"$pb" && fail "the ask box starts a shell" || pass "the ask box starts no shell"
[[ "$sa" == *'if (q === "" || !box.open) return;'* ]] && pass "empty text sends nothing, and nothing is sent while the box is not shown" || fail "an empty ask can be sent"
[[ "$(grep -c 'Keys.onEscapePressed: box.askOpen = false' <<<"$pb")" == 2 && "$pb" == *'onCleared: { box.askOpen = false; box.stopTalk(); }'* && "$pb" == *'onAccepted: box.sendAsk(text)'* ]] && pass "Enter sends; Esc and a click away close the box and send nothing" || fail "the box cannot be dismissed by Esc or a click away, or Enter does not send"
cb=$(sed -n '/id: askClose/,/^    }/p' <<<"$pb")
[[ "$cb" == *'Accessible.name: "Close"'* && "$cb" == *'onClicked: box.askOpen = false'* && "$pb" == *'width: parent.width - 24 - askClose.width - 4'* && "$cb" != *'Launch'* ]] && pass "the box has a close button, and it sends nothing" || fail "the box has no close button"
[[ "$pb" == *'readonly property bool open: box.askOpen && !box.blocked'* && "$pb" == *'readonly property bool clickOpens: box.switchOn || box.hypr'* ]] && pass "the box opens with pet-bubble off too; the switch is hold-to-talk's" || fail "the box still needs pet-bubble"
tg=$(sed -n '/function toggle(px) {/,/^  }/p' <<<"$pb")
[[ -n "$tg" && "$(grep -cE 'Launch.run|hold|ask"' <<<"$tg")" == 0 ]] && pass "opening the box runs nothing (a click alone never asks and never starts the microphone)" || fail "opening the box runs something"
# The hold: the mic starts in one place, only from a press that is still held, after `friday voice status` says on.
[[ "$(grep -c '"hold", "start"' <<<"$pb")" == 1 && "$(grep -c 'holdStart.running = true' <<<"$pb")" == 1 ]] && pass "friday hold start is in one place and started from one line" || fail "friday hold start can run from another place"
vs=$(sed -n '/id: voiceCmd/,/id: holdStart/p' <<<"$pb")
[[ "$vs" == *'if (box.blocked || !box.switchOn) return;'* && "$vs" == *'if (!/^Voice: on/.test(text)) { box.said("Voice is off: friday voice setup"); return; }'* && "$vs" == *'if (!box.pressed || box.pressSeq !== box.talkSeq || box.moved) return;'* ]] && pass "the microphone opens only if voice is on, the box is not blocked and the same press is still held and has not moved" || fail "the hold can start without voice, while blocked or after the press ended"
sk=$(sed -n '/function startTalk(seq) {/,/^  }/p' <<<"$pb")
[[ "$sk" == *'if (!box.switchOn || box.blocked || box.talking) return;'* && "$(grep -c 'voiceCmd.running = true' <<<"$pb")" == 1 ]] && pass "startTalk does nothing with the switch off, while blocked or while already listening" || fail "startTalk is not guarded"
# Every stop path runs `friday hold end` (stopTalk), and only stopTalk and the start's exit run it.
[[ "$(grep -c '"hold", "end"' <<<"$pb")" == 2 ]] && pass "friday hold end is run by stopTalk (and by the start's exit, so the end never overtakes the start)" || fail "friday hold end is run from an unexpected place"
st=$(sed -n '/function stopTalk() {/,/^  }/p' <<<"$pb")
[[ "$st" == *'if (!box.talking) return;'* && "$st" == *'box.talking = false;'* && "$st" == *'if (holdStart.running) box.endPending = true;'* ]] && pass "stopTalk ends only a hold that began, and waits for the start to return first" || fail "stopTalk is not guarded by talking"
ok=1
for w in 'onBlockedChanged: if (box.blocked) { box.stopTalk(); box.askOpen = false; }' 'onSwitchOnChanged: if (!box.switchOn) box.stopTalk()' 'onVisibleChanged: if (!box.visible) box.stopTalk()' 'Component.onDestruction: box.stopTalk()' 'onCleared: { box.askOpen = false; box.stopTalk(); }'; do
  grep -qF -- "$w" "$PAB" || { ok=0; echo "  missing stop path: $w"; }
done
[[ $ok == 1 ]] && pass "a blocked state (private mode, panic, hidden, full screen, a held approval), the switch going off, the pet hidden, a click away and the pet going away all run friday hold end" || fail "a stop path of the hold does not run friday hold end"
[[ "$(sed -n '/id: micMark/,/^  }/p' <<<"$pb" | grep -cE 'Timer|Animation|Behavior')" == 0 && "$pb" == *'visible: box.talking'* ]] && pass "the listening look is a still microphone shown only while talking" || fail "the listening look animates or shows when not talking"
if grep -qE 'Timer|interval:|Animation|Behavior|FileView|running: *[^t]' <<<"$pb"; then fail "the ask box has a timer, an animation, a file read or a running binding"; else pass "the ask box has no timer, animation, file read or running binding (the long press is the pet's press timer)"; fi
[[ "$(grep -c 'Launch.run' <<<"$pb")" == 3 && "$(grep -c 'Process {' <<<"$pb")" == 2 ]] && pass "the ask box starts three things only: the ask, the hold end and (as Processes) voice status and hold start" || fail "the ask box runs an unexpected command"
rcx=$(grep -v '^ *//' "$PRC")
[[ "$rcx" == *'property bool showPoke: false'* && "$rcx" == *'.concat(ring.showPoke ? [ring.ringPoke] : [])'* && "$(grep -c 'ringPoke' <<<"$rcx")" == 2 ]] && pass "the ring's Poke line is there only when the pet says so (showPoke, off by default): with pet-bubble on, as in Shell" || fail "the ring still shows Poke unconditionally"
roles_new=$(grep -o 'Accessible\.role: Accessible\.[A-Za-z]*' "$PAB" | sort -u)
roles_old=$(cat "$SHELL_PET" "$PDC" "$PAC" "$PEN" "$PPM" | grep -o 'Accessible\.role: Accessible\.[A-Za-z]*' | sort -u)
[[ -n "$roles_new" && -z "$(comm -23 <(echo "$roles_new") <(echo "$roles_old"))" ]] && pass "every Accessible role the ask box uses is one FRIDAY Shell's pet or the shipped link files already use" || fail "the ask box uses an Accessible role no shipped file uses (check it is one of Qt's)"
for look in "Material:$MQS" "Pop:$PQS"; do
  n=${look%%:*}; d=${look#*:}; PET="$d/modules/friday/FridayPet.qml"; WIN="$d/modules/friday/FridayPetWindow.qml"
  ab=$(sed -n '/^  PetAskBox {/,/^  }/p' "$PET")
  [[ "$(grep -c 'switchOn: FridayFeatures.petBubble' "$PET")" == 1 && -n "$ab" && "$(grep -c 'PetAskBox {' "$PET")" == 1 ]] && pass "$n: the pet reads the pet-bubble switch through FridayFeatures and shows the link's ask box" || fail "$n: the pet does not read pet-bubble through FridayFeatures or lacks the ask box"
  [[ "$ab" == *'blocked: pet.dropBlocked || approvalCard.holding'* ]] && grep -qF 'readonly property bool dropBlocked: pet.priv || Friday.privateMode || Friday.panicked || Etiquette.hidden || pet.fullscreen' "$PET" && pass "$n: private mode, panic, a hidden or full-screen pet and a held approval hide the box and end a hold" || fail "$n: the box can show or listen in private mode, after panic, while hidden or while an approval is held"
  # A click: private mode and a held approval go first (as in Shell); the long press's release asks nothing; with the switch on a click opens the box and, blocked, does nothing.
  oc=$(sed -n '/id: tap/,/id: drop/p' "$PET")
  c=$(sed -n '/onClicked: m => {/,/^    }/p' <<<"$oc")
  l1=$(grep -n 'if (pet.priv) { privMenu.toggle(); return; }' <<<"$c" | cut -d: -f1); l2=$(grep -n 'approvalCard.holding && m.button === Qt.LeftButton' <<<"$c" | cut -d: -f1); l3=$(grep -n 'if (tap.longDone) { tap.longDone = false; return; }' <<<"$c" | cut -d: -f1); l4=$(grep -n 'else if (!askBox.blocked && askBox.clickOpens) askBox.toggle(m.x);' <<<"$c" | cut -d: -f1)
  [[ -n "$l1" && -n "$l2" && -n "$l3" && -n "$l4" && "$l1" -lt "$l2" && "$l2" -lt "$l3" && "$l3" -lt "$l4" ]] && grep -qF 'else if (!askBox.switchOn) Quickshell.execDetached(["friday", "ask"]);' <<<"$c" && pass "$n: a left click opens the ask box (private mode and a held approval first; the release of a long press opens and asks nothing; blocked, a click does nothing with pet-bubble on and runs friday ask with it off)" || fail "$n: the pet's click routes for pet-bubble are wrong"
  [[ "$(grep -v '^ *//' "$PET" | grep -c '"hold"')" == 0 && "$(grep -v '^ *//' <<<"$c" | grep -c 'execDetached')" == 1 && "$(grep -c 'askBox.toggle(' <<<"$c")" == 1 ]] && pass "$n: a click alone never runs friday hold, and runs friday ask only with the switch off (plus the old drop-less route)" || fail "$n: a click can start the microphone or ask with the switch on"
  # The long press is the one press timer: only while the pointer is down, still and unblocked; hold at 0.4 s with pet-bubble, poke at 0.6 s with pet-ring alone.
  pt=$(sed -n '/id: pressTimer/,/^  }/p' "$PET")
  [[ "$pt" == *'interval: askBox.switchOn ? 400 : 600'* && "$pt" == *'repeat: false'* && "$pt" == *'running: (askBox.switchOn ? !askBox.blocked : ringCard.switchOn) && tap.pressed && tap.pressedButtons === Qt.LeftButton && !tap.moved && !pet.dropBlocked && !approvalCard.holding'* && "$pt" == *'if (askBox.switchOn) askBox.startTalk(tap.pressSeq);'* && "$pt" == *'else pet.life(["touch", "poke"]);'* ]] && pass "$n: the long press is one press timer that runs only while the pet is pressed, still and unblocked: 0.4 s starts the hold with pet-bubble, 0.6 s pokes with pet-ring alone" || fail "$n: the press timer can run when not pressed or blocked, or starts something else"
  [[ "$(grep -c 'askBox.startTalk(' "$PET")" == 1 && "$(grep -c 'startTalk(tap.pressSeq)' "$PET")" == 1 && "$(grep -cE '^ *running:.*askBox' "$PET")" == 1 ]] && pass "$n: the hold starts only from the press timer (and the one running binding on the switch is that timer's)" || fail "$n: the hold starts from another place or another timer runs on pet-bubble"
  ok=1
  for w in 'onReleased: askBox.stopTalk()' 'onCanceled: askBox.stopTalk()' 'Keys.onEscapePressed: askBox.stopTalk()' 'Window.onActiveChanged: if (!Window.active) askBox.stopTalk()' 'onExited: { lastX = -1; askBox.stopTalk(); }' 'if (pressed && (m.x < 0 || m.y < 0 || m.x > width || m.y > height)) askBox.stopTalk();' 'onTalkStarted: tap.forceActiveFocus()'; do
    grep -qF -- "$w" <<<"$oc$ab" || { ok=0; echo "  missing: $w"; }
  done
  [[ $ok == 1 ]] && pass "$n: letting go, a cancelled press, Esc, losing focus, the pointer leaving the pet and a held press dragged off it each run friday hold end (the box's own stop paths cover the rest)" || fail "$n: a stop path of the hold is missing in the pet"
  [[ "$(grep -c 'Timer {' "$PET")" == 8 && "$(grep -c 'Timer {' <(sed -n '/^  PetAskBox {/,$p' "$PET"))" == 0 ]] && pass "$n: eight pet timers, the new one being the press timer (the ask box adds none)" || fail "$n: the pet's timer count changed"
  if grep -nE '^ *(running|enabled):' "$PET" | grep -E 'askBox|petBubble|talking|askOpen' | grep -v 'tap.pressed' | grep -q .; then fail "$n: a timer runs on the ask box's state without a press"; else pass "$n: no timer runs on the ask box's state (nothing new runs at rest)"; fi
  [[ "$(grep -E '"friday", *"ask"' "$PET" | grep -vcE '^ *//')" == 2 ]] && pass "$n: an ask still starts in two places only in FridayPet.qml (the box's is in the link)" || fail "$n: an unexpected ask route in FridayPet.qml"
  grep -qF 'readonly property bool cardOpen: dropCard.open || approvalCard.open || whyCard.open || ringCard.open || askBox.open' "$PET" && grep -qF 'WlrLayershell.keyboardFocus: pet.cardOpen ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None' "$WIN" && pass "$n: the window takes keys only while a card or the ask box is open (the typed box needs them)" || fail "$n: the window can take keys with no card or box open, or not for the box"
  grep -qF 'ringCard.visible ? ringCard : askBox.card.visible ? askBox.card : privMenu.visible' "$PET" && grep -qF 'Region { item: pet.maskDen }' "$WIN" && grep -qF 'askBox.open ? Math.max(size + 330, size + askBox.gap + askBox.card.width + 16)' "$PET" && pass "$n: the box shares the den's input-mask slot and the grown window (no host change)" || fail "$n: the ask box is not in the input region or the window size"
  [[ "$(grep -c 'askBox.close();' "$PET")" == 5 && "$ab" == *'onOpenChanged: if (askBox.open) { pet.denOpen = false; ringCard.close(); whyCard.close(); dropCard.unstage(); }'* ]] && pass "$n: one card or box at a time (the den, the drop, approval, why and ring cards each close the box, and the box closes them)" || fail "$n: the ask box can be open together with another card"
  grep -qF 'showPoke: askBox.switchOn' "$PET" && grep -qF 'if (m.button === Qt.RightButton) { if (ringCard.switchOn) ringCard.toggle(); else pet.life(["touch", "poke"]); }' "$PET" && pass "$n: as in Shell, the ring's Poke line is there with pet-bubble on; with it off a long press of 0.6 s pokes (pet-ring on) and a right click pokes (pet-ring off), so Poke is never offered twice" || fail "$n: the ring's Poke line or the right click does not follow Shell with pet-bubble on or off"
  grep -qF 'opacity: pet.priv ? 0.55 : askBox.talking ? 0.6 :' "$PET" && pass "$n: the pose is dimmed while listening (no new sprite)" || fail "$n: the pose is not dimmed while listening"
  grep -qF 'onSaid: line => { pet.line = line; bubbleHide.restart(); }' "$PET" && pass "$n: without voice set up the hold says so in the pet's bubble" || fail "$n: the voice-off line does not reach the pet's bubble"
  if command -v qmllint >/dev/null 2>&1; then
    if qmllint "$PET" "$WIN" 2>&1 | grep -qiE 'syntax error'; then fail "$n: qmllint finds a syntax error in the pet files (pet-bubble)"; else pass "$n: qmllint: no syntax error in FridayPet.qml and FridayPetWindow.qml (pet-bubble)"; fi
  fi
done
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on the link's PetAskBox.qml, PetRingCard.qml and FridayFeatures.qml (pet-bubble)" qmllint -I /usr/lib/qt6/qml "$PAB" "$PRC" "$FF"
else skip "qmllint of the ask box (not installed)"; fi
grep -qF 'pet-bubble now works in all three looks' "$REPO_ROOT/docs/USING.md" && grep -qF 'pet-bubble' "$MQS/../FRIDAY-CHANGES.txt" && grep -qF 'pet-bubble' "$PQS/../FRIDAY-CHANGES.txt" && pass "USING.md and both FRIDAY-CHANGES.txt files say the typed ask and the held talk work in the Material and Pop pets" || fail "the docs or a FRIDAY-CHANGES.txt do not mention the Material and Pop pets' pet-bubble"

# The pets of Material and Pop live like FRIDAY Shell's (switch: pet-living): the link's PetLiving (the sheet table, the
# stage) and PetScarf (the drawing), and one behaviour block in each FridayPet.qml, the same text in both.
echo "The pets of Material and Pop grow up and live (pet-living)"
PLV="$REPO_ROOT/packaging/linux/friday-link/PetLiving.qml"; PSC="$REPO_ROOT/packaging/linux/friday-link/PetScarf.qml"
same=1
for f in PetLiving.qml PetScarf.qml FridayFeatures.qml; do
  for d in "$REPO_ROOT/packaging/linux/shell/link" "$MQS/modules/friday/link" "$PQS/modules/friday/link"; do
    cmp -s "$REPO_ROOT/packaging/linux/friday-link/$f" "$d/$f" || same=0
  done
done
[[ $same == 1 ]] && pass "PetLiving, PetScarf and FridayFeatures are the same file in the link and in FRIDAY Shell's, Material's and Pop's copies" || fail "a copy of PetLiving.qml, PetScarf.qml or FridayFeatures.qml differs from friday-link/ (bash packaging/linux/friday-link/sync.sh)"
bash "$REPO_ROOT/packaging/linux/friday-link/sync.sh" --check >/dev/null 2>&1 && pass "friday-link/sync.sh --check passes (pet-living)" || fail "friday-link/sync.sh --check fails (pet-living)"
grep -qF 'petLiving: petLivingFlag && on("pet-living")' "$FF" && grep -qF '/friday/pet-living' "$FF" && pass "the link's FridayFeatures reads pet-living's flag file and the switch (off by default; no new switch)" || fail "the link does not read pet-living"
[[ "$(grep -c 'Timer {' "$FF")" == 1 ]] && grep -qF 'livingFile.reload();' "$FF" && pass "the living flag rides FridayFeatures' one existing re-read timer (no new timer)" || fail "FridayFeatures has a new timer or does not re-read the living flag"
if grep -qE '^import qs|Config\.|Theme\.' "$PLV" "$PSC"; then fail "PetLiving or PetScarf imports or reads a desktop's Config or theme"; else pass "PetLiving and PetScarf import no desktop's Config or theme"; fi
if grep -v '^ *//' "$PLV" "$PSC" | grep -qE 'Timer|interval:|Animation|Behavior|FileView|Process|Launch.run|MouseArea|layer\.enabled'; then fail "PetLiving or PetScarf has a timer, animation, file read, process, pointer area or texture"; else pass "PetLiving is plain data and PetScarf a plain still drawing (no timer, animation, file read, process or texture)"; fi
# The geometry table, babyK, babyClosed and the scarf's drawing are FRIDAY Shell's, equal row for row.
tbl=$(python3 -I - "$SHELL_PET" "$PLV" "$PSC" <<'PYEOF'
import re, sys
shell, plv, psc = (open(p).read() for p in sys.argv[1:4])
bad = []
row = r'"([a-z/]+)": \{ w: (\d+), h: (\d+), ox: (-?\d+), oy: (-?\d+) \}'
a, b = re.findall(row, shell), re.findall(row, plv)
if not a or a != b: bad.append("the sheet table differs")
for pat in (r'readonly property \w+ babyK: ([0-9.]+)', r'readonly property \w+ babyClosed: (\d+)', r'readonly property var std: (\(\{[^)]*\}\))'):
    x, y = re.findall(pat, shell), re.findall(pat, plv)
    if not x or x != y: bad.append(pat.split(":")[0].split()[-1] + " differs")
def lines(s):
    s = s[s.index("Shape {"):]
    return [l.strip() for l in s.splitlines() if l.strip() and not l.strip().startswith("//")]
sa, sb = lines(shell[shell.index("id: scarfItem"):]), lines(psc)
n = len(sb)
if sa[:n] != sb: bad.append("the scarf's drawing differs")
print("ok" if not bad else "; ".join(bad))
PYEOF
)
[[ "$tbl" == ok ]] && pass "the sheet table, the standard cell, babyK, babyClosed and the scarf's drawing are FRIDAY Shell's, equal" || fail "living data differs from FRIDAY Shell's: $tbl"
sheets=$(python3 -I - "$PLV" "$PETS" <<'PYEOF'
import re, struct, sys
src, d = sys.argv[1], sys.argv[2]
rows = re.findall(r'"([a-z/]+)": \{ w: (\d+), h: (\d+), ox: (-?\d+), oy: (-?\d+) \}', open(src).read())
want = {"walk", "dance", "stretch", "play", "sleep", "baby/idle"}
bad = [] if {r[0] for r in rows} == want else ["table lists " + ",".join(sorted(r[0] for r in rows))]
for name, w, h, _, _ in rows:
    try:
        wh = struct.unpack(">II", open(f"{d}/{name}.png", "rb").read(24)[16:24])
    except OSError:
        bad.append(name + " missing"); continue
    if wh != (8 * int(w), 6 * int(h)): bad.append(f"{name} is {wh[0]}x{wh[1]}, table says {8*int(w)}x{6*int(h)}")
for extra in ("idle", "think", "happy"):
    try: open(f"{d}/{extra}.png", "rb").close()
    except OSError: bad.append(extra + " missing")
print("ok" if not bad else "; ".join(bad))
PYEOF
)
[[ "$sheets" == ok ]] && pass "every sheet the link's table names (and idle, think, happy) exists in the shell's pets/cookie folder, 8x6 cells of the size the table says" || fail "living sheets: $sheets"
# No picture is added to either look: the sheets are read from the shell's pets folder (the package and the ISO are size-limited).
newbmp=$(find "$MQS/modules/friday" "$PQS/modules/friday" "$REPO_ROOT/packaging/linux/friday-link" -type f \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.webp' -o -iname '*.gif' -o -iname '*.svg' \) | head -3)
[[ -z "$newbmp" ]] && pass "no bitmap is added to Material's or Pop's friday folders or the link" || fail "a picture sits in a look's friday folder or the link: $newbmp"
dupes=$(python3 -I - "$PETS" "$MQS" "$PQS" <<'PYEOF'
import hashlib, os, sys
pets, *looks = sys.argv[1:]
def h(p): return hashlib.sha256(open(p, "rb").read()).hexdigest()
ours = {h(os.path.join(r, f)) for r, _, fs in os.walk(pets) for f in fs if f.endswith(".png")}
bad = []
for look in looks:
    for r, _, fs in os.walk(look):
        for f in fs:
            if f.lower().endswith((".png", ".jpg", ".jpeg", ".webp")) and h(os.path.join(r, f)) in ours: bad.append(os.path.join(r, f))
print("ok" if not bad else "; ".join(bad[:3]))
PYEOF
)
[[ "$dupes" == ok ]] && pass "no copy of one of Cookie's sheets sits in Material's or Pop's tree" || fail "a duplicated Cookie sheet: $dupes"
grep -qF 'readonly property string builtInDir: "file://" + shareDir + "/shell/pets/"' "$MQS/modules/friday/FridayPetPick.qml" && grep -qF 'readonly property string builtInDir: "file://" + shareDir + "/shell/pets/"' "$PQS/modules/friday/FridayPetPick.qml" && pass "both looks read the pets' sheets from the shell's pets/ folder" || fail "a look does not read the sheets from the shell's pets/ folder"
for look in "Material:$MQS" "Pop:$PQS"; do
  n=${look%%:*}; d=${look#*:}; PET="$d/modules/friday/FridayPet.qml"; WIN="$d/modules/friday/FridayPetWindow.qml"
  blk=$(sed -n '/pet-living -* begin/,/pet-living -* end/p' "$PET")
  nb=$(grep -v '^ *//' <<<"$blk")
  [[ -n "$blk" && "$(grep -c 'pet-living -* begin' "$PET")" == 1 && "$(grep -c 'pet-living -* end' "$PET")" == 1 ]] && pass "$n: the pet has one living block" || fail "$n: the pet's living block is missing or doubled"
  grep -qF 'readonly property bool lively: pet.lives && FridayFeatures.petLiving && !pet.custom && pet.species === "cookie"' "$PET" && pass "$n: living needs pet-life, the pet-living switch (through FridayFeatures) and is Cookie only" || fail "$n: living is not gated on pet-life, pet-living and Cookie"
  [[ "$(grep -c 'Timer {' "$PET")" == 8 && "$(grep -c 'Timer {' <<<"$nb")" == 0 && "$(grep -c 'FileView' <<<"$nb")" == 0 && "$(grep -c 'Process {' <<<"$nb")" == 1 ]] && pass "$n: still eight pet timers; the living block adds none, no file read and one Process (the engine's act)" || fail "$n: the pet's timer count changed or the living block polls"
  [[ "$(grep -c 'onTriggered: pet.tick()' "$PET")" == 1 && "$(grep -cE '^ *(running|enabled):.*(lively|asleep|walk)' "$PET")" == 0 ]] && pass "$n: the one 45 s idle tick calls tick(); nothing runs on living state (no new running binding)" || fail "$n: the idle tick or a running binding changed"
  grep -qF 'actCmd.command = ["friday-ctl", "pet", "act"].concat(pet.canWalk ? ["walk"] : []);' "$PET" && grep -qF 'actCmd.command = ["friday-ctl", "pet", "act"].concat(pet.canWalk ? ["walk"] : [])' "$SHELL_PET" && [[ "$(grep -c '"act"' "$PET")" == 1 ]] && pass "$n: activities are rolled by the engine (friday-ctl pet act), as in Shell, on the idle tick only" || fail "$n: the activity roll differs from Shell's or runs elsewhere"
  t=$(sed -n '/function tick() {/,/^  }/p' "$PET")
  [[ "$t" == *'if (!pet.lively) { pet.move = "idle"; return; }'* && "$t" == *'progress.tick();'* && "$t" == *'if (!pet.stirs) return;'* && "$t" == *'if (pet.baby) { pet.move = "idle"; return; }'* ]] && pass "$n: with the switch off the idle tick is exactly the old one (progress tick, a breath); a living pet that must not stir does nothing" || fail "$n: the idle tick changed for a pet that is not living or ignores a stop"
  ok=1
  for w in 'readonly property bool stirs: pet.lively && pet.calm && !Friday.panicked && !pet.cardOpen && !pet.denOpen' 'readonly property bool calm: pet.present && !pet.priv && !approvalCard.holding && !stillMonitor.isIdle'; do
    grep -qF -- "$w" "$PET" || { ok=0; echo "  missing: $w"; }
  done
  [[ $ok == 1 ]] && pass "$n: it stirs only when not private, hidden, full screen, idle, panicked, holding an approval, or with a card or the den open" || fail "$n: the rule for when it may move lost a condition"
  grep -qF 'onStirsChanged: if (!pet.stirs && pet.lively && pet.move !== "" && pet.move !== "think") pet.move = ""' "$PET" && pass "$n: a card opening, private mode, panic or hiding stops a move that is playing" || fail "$n: a move can outlive the pet being told to keep still"
  w=$(grep -A1 'readonly property bool canWalk:' "$PET" | tr -d '\n')
  if [[ "$w" == *'FridayTheme.motion'* && "$w" == *'!Friday.working'* && "$w" == *'!tap.containsMouse'* && "$w" == *'pet.line === ""'* && "$w" == *'!pet.asleep'* && "$w" == *'!pet.denOpen'* && "$w" == *'!pet.cardOpen'* ]]; then pass "$n: a walk needs motion, no work, no pointer on the pet, no bubble, no card or den and an awake pet"; else fail "$n: canWalk lost a guard"; fi
  dd=$(sed -n '/function doAct(m) {/,/^  }/p' "$PET")
  [[ "$dd" == *'!pet.stirs'* && "$dd" == *'Friday.working'* && "$dd" == *'!FridayTheme.motion'* && "$dd" == *'pet.asleep'* ]] && pass "$n: private, panic, hidden, a card, a held approval, work and reduced motion all win over an activity" || fail "$n: doAct lost a guard"
  nn=$(sed -n '/function nap() {/,/^  }/p' "$PET")
  [[ "$nn" == *'!pet.present'* && "$nn" == *'pet.priv'* && "$nn" == *'approvalCard.holding'* && "$nn" == *'Friday.working'* ]] && pass "$n: it does not doze while hidden, private, holding an approval or working" || fail "$n: nap lost a guard"
  rr=$(sed -n '/function rouse(quiet) {/,/^  }/p' "$PET")
  [[ "$rr" == *'!FridayTheme.motion'* && "$rr" == *'pet.priv'* && "$rr" == *'Friday.panicked'* && "$rr" == *'pet.cardOpen'* && "$rr" == *'living.tricks.includes("stretch")'* ]] && pass "$n: waking stretches only a teen that has learned it, and not with reduced motion, private, panic, hidden, a card or a held approval" || fail "$n: rouse lost a guard"
  grep -qF 'function onContainsMouseChanged() { if (tap.containsMouse && pet.move === "walk") pet.move = ""; }' "$PET" && grep -qF 'function onContainsMouseChanged() { if (tap.containsMouse && pet.move === "walk") pet.move = ""; }' "$SHELL_PET" && pass "$n: the pointer arriving stops a walk (Shell's line)" || fail "$n: a walk does not stop for the pointer"
  grep -qF 'onMoveChanged: { frame = 0; if (move !== "walk") walkAnim.stop(); }' "$PET" && grep -qF 'bubbleHide.stop(); visitEnd.stop(); walkAnim.stop(); }' "$PET" && pass "$n: a walk stops with its move and when the pet turns private" || fail "$n: a walk can outlive its move"
  grep -qF 'if (isIdle) pet.nap();' "$PET" && grep -qF 'else { pet.rouse(false); pet.life(["wake"]); }' "$PET" && pass "$n: it dozes off when the idle monitor says you are away and wakes when you are back (as Shell)" || fail "$n: the idle monitor does not put it to sleep and wake it"
  [[ "$(grep -c 'living.read(j.life);' "$PET")" == 1 ]] && grep -qF 'pet.life(["touch", pet.lively ? "cheer" : "ask"])' "$PET" && pass "$n: the stage, tricks and scarf are read from the life answer the pet already asks for (no poll), and a cheer can be a dance" || fail "$n: the stage is not read from the engine's answer"
  # What a person reads and the numbers are FRIDAY Shell's: every one is in both files.
  ok=1
  for w in 'h >= 23 || h < 7 || pet.mood === "sleepy"' 'pet.awakeUntil = Date.now() + 1800000;' 'walkAnim.duration = (pet.frames - 1) * Math.round(12500 / pet.tempo);' 'readonly property real walkMax: 130' 'easing.type: Easing.InOutSine' 'pet.move = (!pet.baby && ' 'if (pet.asleep) { pet.move = pet.baby ? "idle" : "sleep"; return; }' 'const left = pet.walkX < 1;' "[\"walk\", \"dance\", \"stretch\", \"play\", \"sleep\"]"; do
    if [[ "$w" == '["walk"'* ]]; then continue; fi
    grep -qF -- "$w" "$SHELL_PET" && grep -qF -- "$w" "$PET" || { ok=0; echo "  differs from Shell: $w"; }
  done
  [[ $ok == 1 ]] && pass "$n: the night hours, the half hour awake, the walk's length and reach, easing and sleeping rules are FRIDAY Shell's" || fail "$n: a living rule differs from FRIDAY Shell's"
  # Placement: the drawn pet derives from hit; nothing else offsets it (the flinch bug), and a walk moves `hit` by walkX alone.
  pp=$(python3 -I - "$PET" <<'PYEOF'
import re, sys
s = open(sys.argv[1]).read()
bad = []
for m in re.finditer(r'target: *(body|hit|scarfItem)\b[^\n]*', s):
    blk = s[m.start():m.start() + 200].split('\n')[0]
    if re.search(r'property: *"(x|y)"', blk): bad.append("an animation writes " + m.group(1) + " x/y")
if re.search(r'Behavior on (x|y)\b', s): bad.append("a Behavior on x or y")
if re.search(r'\b(body|hit|scarfItem)\.(x|y) *=[^=]', s): bad.append("a script assigns x/y")
for name in ("body", "scarfItem"):
    m = re.search(r'id: ' + name + r'\n(.*?)\n  \}', s, re.S)
    xs = re.findall(r'^    x: (.*)$', m.group(1), re.M) if m else []
    if len(xs) != 1 or not xs[0].startswith("hit.x + ") or not xs[0].endswith("+ pet.shakeX"): bad.append(name + ".x is not hit.x + sheet table + pet.shakeX")
m = re.search(r'id: body\n(.*?)\n  \}', s, re.S)
ys = re.findall(r'^    y: (.*)$', m.group(1), re.M) if m else []
if ys != ["hit.y + pet.g.oy * pet.k"]: bad.append("body.y is not hit.y + the sheet table")
m = re.search(r'id: hit\n(.*?)\n  \}', s, re.S)
if not m or "rightMargin: pet.insetRight + pet.padR + pet.walkX; bottomMargin: pet.insetBottom + pet.padB" not in m.group(1): bad.append("hit is not placed by the inset, padR and walkX")
print("ok" if not bad else "; ".join(bad))
PYEOF
)
  [[ "$pp" == ok ]] && pass "$n: body and scarf x/y derive only from hit, the sheet table and the shake offset; hit moves by walkX alone; no animation or script writes them" || fail "$n: the drawn pet can leave its click area: $pp"
  grep -qF 'NumberAnimation { target: pet; property: "shakeX"; to: -6;' "$PET" && ! grep -qE 'target: body; property: "x"' "$PET" && pass "$n: the flinch moves only the shake offset (it left the pet at the window's edge before)" || fail "$n: the flinch moves the body itself"
  # The window: only the pet's own window needs the room; the whole-screen corner window does not (and ScreenCorners.qml is untouched).
  [[ "$(grep -c 'boxed: true' "$WIN")" == 1 && "$(grep -c 'margins.right: .*pet.winRight' "$WIN")" == 1 && "$(grep -c 'margins.bottom: .*pet.winBottom' "$WIN")" == 1 && "$(grep -c 'implicitWidth: pet.boxWidth' "$WIN")" == 1 ]] && pass "$n: the pet's own window grows by the walk room and the sprite padding while it lives, and shifts out by the same" || fail "$n: the pet's window does not make room for the living pet"
  grep -qF 'readonly property real boxWidth: pet.walkRoom + pet.padR + (approvalCard.open' "$PET" && grep -qF 'readonly property real boxHeight: pet.padB + (approvalCard.open' "$PET" && pass "$n: the window's size adds walk room and padding to the card sizes (as Shell's does), the cards' own sizes unchanged" || fail "$n: the window size lost the walk room or padding"
  grep -qF 'readonly property int walkRoom: pet.boxed && pet.lively ? pet.walkMax : 0' "$PET" && grep -qF 'readonly property int padR: pet.boxed && pet.lively ? 48 : 0' "$PET" && pass "$n: with the switch off (or not boxed) there is no extra room: the window and the pet are what they were" || fail "$n: the room is not tied to the switch"
  # Drawing: one image per use, by sheet name, from the shell's folder; a mirrored pet reads the sheet backwards.
  [[ "$(grep -c 'pet\.dir + pet\.sheet' "$PET")" == 2 && "$(grep -c 'pet\.dir +' "$PET")" == 2 ]] && grep -qF 'x: -(pet.flip ? 7 - pet.frame % 8 : pet.frame % 8) * pet.g.w * pet.k' "$PET" && grep -qF 'sourceClipRect: Qt.rect((pet.stillFrame % 8) * pet.g.w, Math.floor(pet.stillFrame / 8) * pet.g.h, pet.g.w, pet.g.h)' "$PET" && pass "$n: one still frame at rest and the whole sheet only for a move, both by sheet name (only the sheet in use is loaded)" || fail "$n: the pet loads more than the sheet in use"
  [[ "$(grep -c 'PetScarf {' "$PET")" == 1 ]] && grep -qF 'visible: pet.wearsScarf && !pet.egg && !pet.hatchHold && !pet.priv && !pet.asleep && (pet.sheet === "idle" || pet.sheet === "think" || pet.sheet === "happy")' "$PET" && pass "$n: the scarf shows on a high-bond teen over the sitting poses only, never asleep, private, as an egg or on a baby" || fail "$n: the scarf's rule differs from Shell's"
  grep -qF 'opacity: pet.priv ? 0.55 : askBox.talking ? 0.6 : Friday.mode === "offline" ? 0.55 : pet.baby && pet.asleep ? 0.6 : pet.mood === "sleepy" ? 0.8 : 1' "$PET" && grep -qF 'readonly property int stillFrame: pet.baby && (pet.asleep || pet.priv) ? living.babyClosed : pet.priv ? (pet.closedFrame[pet.species] || 0) : 0' "$PET" && pass "$n: a baby asleep or private shows its eyes-closed frame, dimmed like Shell's; private teens keep the closed idle frame" || fail "$n: the sleeping or private pose differs from Shell's"
  dupd=$(python3 -I - "$PET" "$WIN" <<'PYEOF'
import re, sys
bad = []
for f in sys.argv[1:]:
    s = open(f).read()
    for kind, rx in (("property", r"^ *(?:readonly )?property (?:[\w<>.]+) (\w+)(?::|$)"), ("function", r"^ *function (\w+)\("), ("id", r"^ *id: (\w+)$")):
        names = re.findall(rx, s, re.M)
        bad += [f"{f.rsplit('/', 1)[-1]}: {kind} {n}" for n in sorted({n for n in names if names.count(n) > 1})]
print("ok" if not bad else "; ".join(bad))
PYEOF
)
  [[ "$dupd" == ok ]] && pass "$n: no property, function or id is declared twice in the pet files (a merge once fused two and the whole shell failed to load)" || fail "$n: duplicate declarations: $dupd"
  if command -v qmllint >/dev/null 2>&1; then
    if qmllint "$PET" "$WIN" "$d/modules/friday/link/PetLiving.qml" "$d/modules/friday/link/PetScarf.qml" 2>&1 | grep -qiE 'syntax error'; then fail "$n: qmllint finds a syntax error in the pet files (pet-living)"; else pass "$n: qmllint: no syntax error in FridayPet.qml, FridayPetWindow.qml, PetLiving.qml and PetScarf.qml (pet-living)"; fi
  fi
done
# The two behaviour blocks are one text.
if diff -q <(sed -n '/pet-living -* begin/,/pet-living -* end/p' "$MQS/modules/friday/FridayPet.qml") <(sed -n '/pet-living -* begin/,/pet-living -* end/p' "$PQS/modules/friday/FridayPet.qml") >/dev/null; then pass "the living block is identical in Material's and Pop's FridayPet.qml"; else fail "the living blocks of Material's and Pop's FridayPet.qml differ"; fi
[[ "$(grep -c 'boxed' "$MQS/modules/ii/screenCorners/ScreenCorners.qml")" == 0 ]] && pass "Material's corner window (the whole screen) is not touched: the pet walks inside it up to 130 px, and nothing is clipped" || fail "Material's ScreenCorners.qml was changed for the pet's walk"
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on the link's PetLiving.qml, PetScarf.qml and FridayFeatures.qml (pet-living)" qmllint -I /usr/lib/qt6/qml "$PLV" "$PSC" "$FF"
else skip "qmllint of PetLiving and PetScarf (not installed)"; fi
grep -qF 'pet-living now works in all three looks' "$REPO_ROOT/docs/USING.md" && grep -qF 'pet-living' "$MQS/../FRIDAY-CHANGES.txt" && grep -qF 'pet-living' "$PQS/../FRIDAY-CHANGES.txt" && pass "USING.md and both FRIDAY-CHANGES.txt files say the living pet works in the Material and Pop pets" || fail "the docs or a FRIDAY-CHANGES.txt do not mention the Material and Pop pets' pet-living"

# Pop's pet at startup: the tint's layer is off on the software renderer (it draws no ShaderEffect, so the sprite
# came up empty whenever the shell drew in software: a virtual machine's graphics or two crashes), and the pet window's
# margin follows the pet-living flag once the window is up (Quickshell drops a margin that changes before the first configure).
echo "Pop's pet draws at startup (tint on the software renderer, margin with pet-living on at start)"
PETQ="$PQS/modules/friday/FridayPet.qml"; PWQ="$PQS/modules/friday/FridayPetWindow.qml"
[[ "$(grep -c 'layer.enabled:' "$PETQ")" == 1 ]] && grep -qF 'layer.enabled: FridayFeatures.on("pet-tint") && GraphicsInfo.api !== GraphicsInfo.Software && GraphicsInfo.api !== GraphicsInfo.Unknown' "$PETQ" && pass "Pop: the pet's tint layer is off on the software renderer (and until the window says which renderer it has)" || fail "Pop: the pet's tint layer is not guarded against the software renderer"
[[ "$(grep -c 'margins\.' "$PWQ")" == 2 ]] && grep -qF 'margins.right: win.settled ? pet.winRight : pet.marginRight' "$PWQ" && grep -qF 'margins.bottom: win.settled ? pet.winBottom : pet.marginBottom' "$PWQ" && grep -qF 'Timer { running: true; interval: 500; onTriggered: win.settled = true }' "$PWQ" && pass "Pop: the pet window's margins follow the pet only once the window has been up (pet-living on at start)" || fail "Pop: the pet window's margins are not set after the window is up"
# The same on the other two looks: whatever a FRIDAY file draws through a shader or a layer effect is off on the
# software renderer (it runs no shader, so the picture vanished there), or falls back to a plain Item.
echo "Material's and Shell's pets and Shell's pictures draw on the software renderer"
MPETQ="$MQS/modules/friday/FridayPet.qml"; SPETQ="$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml"; SHQ="$REPO_ROOT/packaging/linux/shell"
[[ "$(grep -c 'layer.enabled:' "$MPETQ")" == 1 ]] && grep -qF 'layer.enabled: FridayFeatures.on("pet-tint") && GraphicsInfo.api !== GraphicsInfo.Software && GraphicsInfo.api !== GraphicsInfo.Unknown' "$MPETQ" && pass "Material: the pet's tint layer is off on the software renderer (and until the window says which renderer it has)" || fail "Material: the pet's tint layer is not guarded against the software renderer"
[[ "$(grep -c 'layer.enabled:' "$SPETQ")" == 1 ]] && grep -qF 'layer.enabled: Config.featureOn("pet-tint") && GraphicsInfo.api !== GraphicsInfo.Software && GraphicsInfo.api !== GraphicsInfo.Unknown' "$SPETQ" && pass "Shell: the pet's tint layer is off on the software renderer (and until the window says which renderer it has)" || fail "Shell: the pet's tint layer is not guarded against the software renderer"
# ClippingRectangle (a shader) only inside RoundImage, which draws the picture plain on the software renderer.
if grep -rlE '\bClippingRectangle\b' "$SHQ" --include='*.qml' | grep -vqF 'components/RoundImage.qml'; then fail "Shell: a file other than RoundImage.qml uses ClippingRectangle (it draws nothing on the software renderer)"; else pass "Shell: ClippingRectangle is used in RoundImage.qml only"; fi
grep -qF 'readonly property bool plain: GraphicsInfo.api === GraphicsInfo.Software || GraphicsInfo.api === GraphicsInfo.Unknown' "$SHQ/components/RoundImage.qml" && grep -qF 'visible: !root.plain' "$SHQ/components/RoundImage.qml" && grep -qF 'visible: root.plain' "$SHQ/components/RoundImage.qml" && pass "Shell: RoundImage draws the picture without ClippingRectangle on the software renderer" || fail "Shell: RoundImage does not fall back to a plain picture on the software renderer"
# A layer that is always OnDemand is handed the keyboard as it appears, and Hyprland then focuses no new window.
always=$(grep -rnE 'WlrLayershell.keyboardFocus: *WlrKeyboardFocus\.(OnDemand|Exclusive) *$' "$SHQ" --include='*.qml' || true)
[[ -z "$always" ]] && pass "no FRIDAY Shell window holds the keyboard all the time" || fail "a shell window always takes the keyboard: $always"
grep -qF '(askHover.hovered && !askSent) || (ask.focus && ask.Window.active)' "$SHQ/desktop/DesktopWidgets.qml" && grep -qF 'active: ask.focus && !!Quickshell.env("HYPRLAND_INSTANCE_SIGNATURE")' "$SHQ/desktop/DesktopWidgets.qml" \
  && pass "the desktop ask field has the keyboard only while it is used" || fail "the desktop ask field's keyboard rule changed"

[[ "$(grep -rlF 'RoundImage {' "$SHQ" --include='*.qml' | sort | tr '\n' ' ')" == "$SHQ/bar/Island.qml $SHQ/components/NotificationCard.qml $SHQ/desktop/DesktopWidgets.qml $SHQ/drawers/ControlDrawer.qml " ]] && pass "Shell: the cover art and the notification image use RoundImage" || fail "Shell: a picture that used ClippingRectangle no longer uses RoundImage"
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on RoundImage.qml" qmllint -I /usr/lib/qt6/qml -I "$SHQ" "$SHQ/components/RoundImage.qml"
else skip "qmllint of RoundImage.qml (not installed)"; fi
if grep -rqE 'MultiEffect' "$PQS/modules/friday" --include='*.qml'; then fail "Pop: a FRIDAY file uses MultiEffect (the pet's tint is a small shader)"; else pass "Pop: no FRIDAY file uses MultiEffect"; fi
if grep -qE '^import qs\.(common|components|link)$' "$PQS"/modules/friday/*.qml; then fail "Pop: a FRIDAY file imports FRIDAY Shell's modules"; else pass "Pop: no FRIDAY file imports FRIDAY Shell's modules"; fi
# The wallpaper packs: pinned, checked, no picture in the repository.
for m in anime girl manga; do
  f="$POP/wallpaper-packs/$m.manifest"
  commit=$(sed -n 's/^# commit: //p' "$f" | head -1); folder=$(sed -n 's/^# folder: //p' "$f" | head -1)
  if [[ "$commit" =~ ^[0-9a-f]{40}$ && "$folder" == "$m" ]]; then pass "pack $m: pinned to commit ${commit:0:12}"; else fail "pack $m: a bad header (commit '$commit', folder '$folder')"; fi
  badrows=$(grep -v '^#' "$f" | awk -F'\t' 'NF != 3 || $1 !~ /^[0-9a-f]{64}$/ || $2 !~ /^[0-9]+$/ || $3 !~ /^[A-Za-z0-9][A-Za-z0-9._ +()\047-]*$/ || $3 ~ /\.\./ {print NR}' | head -3 | tr '\n' ' ')
  if [[ -z "$badrows" ]]; then pass "pack $m: every row is sha256, size and a plain file name ($(grep -vc '^#' "$f") files)"; else fail "pack $m: bad rows $badrows"; fi
done
pin="$POP/wallpaper-packs/pop-default.pin"
if grep -qE '^# url: https://raw\.githubusercontent\.com/Blapples/SekaiPop/[0-9a-f]{40}/' "$pin" && grep -qE '^# sha256: [0-9a-f]{64}$' "$pin"; then pass "Pop's wallpaper pin is a raw url at a commit with a sha256"; else fail "Pop's wallpaper pin is malformed"; fi
if find "$POP/wallpaper-packs" -type f | grep -vqE '\.(manifest|pin)$'; then fail "Pop: wallpaper-packs holds a file that is not a manifest or a pin"; else pass "Pop: wallpaper-packs holds manifests and a pin only"; fi
contains "the pack command refuses without a terminal" "$(cat "$REPO_ROOT/packaging/linux/friday")" 'downloading needs a person at a terminal'
contains "the pack command checks every file against its pinned sha256" "$(cat "$REPO_ROOT/packaging/linux/friday")" 'does not match its pinned checksum: refused and deleted'
if need luac5.4 || need luac; then
  LC=$(command -v luac5.4 || command -v luac)
  for f in "$POP"/hypr/*.lua; do expect "luac -p ${f#"$REPO_ROOT"/}" "$LC" -p "$f"; done
fi
contains "the package installs FRIDAY Pop" "$(cat "$REPO_ROOT/packaging/arch/PKGBUILD")" 'usr/share/friday/pop'
if need qmllint; then
  # Not gating (a vendored tree this size has warnings of its own): syntax errors among the files FRIDAY wrote.
  pop_err=$(find "$PQS/modules/friday" -maxdepth 1 -name '*.qml' -exec qmllint {} + 2>&1 | grep -ciE 'syntax error' || true)
  if [[ "$pop_err" == 0 ]]; then pass "qmllint: no syntax error in FRIDAY's Pop files"; else fail "qmllint: $pop_err syntax errors in FRIDAY's Pop files"; fi
else skip "qmllint of FRIDAY Pop (no qmllint)"; fi

echo "The suzuha look (installed from upstream; nothing of suzuha is in this repository)"
SZ="$REPO_ROOT/packaging/linux/suzuha"
FR="$REPO_ROOT/packaging/linux/friday"
# suzuha has no licence (all rights reserved): FRIDAY may point at it and pin it, never carry any of it.
if [[ "$(find "$SZ" -type f | sort | tr '\n' ' ')" == "$SZ/niri.kdl $SZ/suzuha.pin " ]]; then pass "suzuha: packaging/linux/suzuha holds only FRIDAY's pin and niri config"; else fail "suzuha: packaging/linux/suzuha holds something besides suzuha.pin and niri.kdl"; fi
if [[ -n "$(git -C "$REPO_ROOT" ls-files 2>/dev/null | head -1)" ]]; then
  szfiles=$(git -C "$REPO_ROOT" ls-files | grep -iE '(^|/)(amane|suzuha)([/._-]|$)' | grep -vE '^(packaging/linux/suzuha/(suzuha\.pin|niri\.kdl)|docs/.*)$' || true)
  if [[ -z "$szfiles" ]]; then pass "suzuha: no file or folder named after suzuha or amane is tracked (apart from the pin, the config and docs)"; else fail "suzuha: tracked files named after suzuha or amane: $(head -3 <<<"$szfiles" | tr '\n' ' ')"; fi
else skip "suzuha: no tracked-file check (not a git checkout)"; fi
if find "$SZ" -type f \( -name '*.rs' -o -name '*.toml' -o -name '*.qml' -o -name '*.lock' -o -name '*.png' -o -name '*.svg' -o -name '*.ttf' \) | grep -q .; then fail "suzuha: source or assets under packaging/linux/suzuha"; else pass "suzuha: no source or assets under packaging/linux/suzuha"; fi
contains "suzuha: the pin has suzuha's commit" "$(cat "$SZ/suzuha.pin")" '# suzuha_commit: c4c03cec9c67ea133d6a07c490fe5c1c9675907f'
contains "suzuha: the pin has amane's commit" "$(cat "$SZ/suzuha.pin")" '# amane_commit: 7c786fca4b42afa08e885b51a1116c4f480bf11c'
contains "suzuha: the pin says suzuha has no licence" "$(cat "$SZ/suzuha.pin")" 'suzuha_licence: none (all rights reserved'
contains "suzuha: the pin says amane is MIT" "$(cat "$SZ/suzuha.pin")" 'amane_licence: MIT'
if grep -qE '^# (suzuha|amane)_url: https://github\.com/MystiaFin/(suzuha|amane)$' "$SZ/suzuha.pin" && [[ "$(grep -c '_url: ' "$SZ/suzuha.pin")" == 2 ]]; then pass "suzuha: both urls are the authors' github.com repositories"; else fail "suzuha: a url in the pin is not MystiaFin's repository"; fi
for k in "Mod+Y " "Mod+Alt+Y " "Mod+Ctrl+Y "; do
  if grep -qF "    $k" "$SZ/niri.kdl" && grep -F "    $k" "$SZ/niri.kdl" | grep -q 'spawn "friday"'; then pass "suzuha: niri config binds ${k% }"; else fail "suzuha: niri config does not bind ${k% }"; fi
done
contains "suzuha: the lock bind is friday lock" "$(cat "$SZ/niri.kdl")" 'spawn "friday" "lock"'
if grep -v '^ *//' "$SZ/niri.kdl" | grep -v 'spawn "friday" "lock"' | grep -qE '"ipc" "call" "lock"'; then fail "suzuha: niri config binds suzuha's own lock (amane ipc call lock)"; else pass "suzuha: niri config binds no other lock screen"; fi
contains "suzuha: niri config starts amane" "$(cat "$SZ/niri.kdl")" 'spawn-at-startup "@AMANE@" "run"'
if grep -q 'spawn-at-startup "friday" "shell"' "$SZ/niri.kdl"; then fail "suzuha: niri config starts FRIDAY Shell beside it"; else pass "suzuha: niri config starts no second shell"; fi
# The switch is in every list the repository requires: the row, the Features comment and the five opt-in case lists.
contains "suzuha-look: has its Features row" "$(cat "$FR")" $'\nsuzuha-look|The suzuha look for niri'
if [[ "$(grep -c '|first-send-preview|wallpaper-packs|suzuha-look)' "$FR")" == 5 ]]; then pass "suzuha-look: is in all five opt-in switch lists"; else fail "suzuha-look: missing from an opt-in switch list (expected 5)"; fi
contains "suzuha-look: is in the Features comment" "$(cat "$FR")" 'suzuha-look also need their own flag file'
contains "suzuha: the shell zsh completion knows it" "$(cat "$REPO_ROOT/packaging/linux/_friday")" 'status install update remove session rollback'
contains "suzuha: the package installs the pin and config" "$(cat "$REPO_ROOT/packaging/arch/PKGBUILD")" 'usr/share/friday/suzuha'
contains "suzuha: CREDITS names it" "$(cat "$REPO_ROOT/CREDITS.md")" 'MystiaFin/suzuha'
contains "suzuha: the install refuses without a terminal" "$(cat "$FR")" 'this downloads and builds software, so it needs a person at a terminal'
contains "suzuha: the install checks the clone is at the pin" "$(cat "$FR")" 'is not what FRIDAY pinned: refused'

echo "FRIDAY Shell is the default desktop"
FSH="$REPO_ROOT/packaging/linux/shell"
expect "packaging/linux/shell/shell.qml" test -s "$FSH/shell.qml"
while IFS= read -r mod; do
  [[ -d "$FSH/$(tr . / <<<"${mod#qs.}")" ]] || fail "FRIDAY Shell module $mod has no directory"
done < <(grep -rhoE '^import qs(\.[A-Za-z0-9_]+)+' "$FSH" --include='*.qml' | awk '{print $2}' | sort -u)
pass "FRIDAY Shell's internal QML modules resolve"
DRAWER="$FSH/drawers/FridayDrawer.qml"
grep -qF 'Config.featureOn("starter-chips")' "$DRAWER" \
  && grep -qF 'input.text === ""' "$DRAWER" \
  && grep -qF "What's on my screen?" "$DRAWER" \
  && grep -qF "Summarize what I selected" "$DRAWER" \
  && grep -qF "Explain this" "$DRAWER" \
  && pass "FRIDAY drawer has the three starter chips when empty (switch: starter-chips)" \
  || fail "FRIDAY drawer lacks the starter chips"
grep -qF 'Config.featureOn("first-hour-card")' "$DRAWER" \
  && grep -qF 'Your first three asks' "$DRAWER" \
  && grep -qF 'command-use.log' "$DRAWER" \
  && grep -qF 'first-hour-done' "$DRAWER" \
  && grep -qF 'Skip' "$DRAWER" \
  && pass "FRIDAY drawer has the one-time first-hour card with ticks and Skip (switch: first-hour-card)" \
  || fail "FRIDAY drawer lacks the first-hour card"
grep -q 'THEME="${THEME:-FRIDAY Shell' "$AIROOTFS/root/installer" \
  && pass "installer defaults to FRIDAY Shell" || fail "installer does not default to FRIDAY Shell"
grep -q '^THEME="FRIDAY Shell' "$AIROOTFS/root/configurator" \
  && pass "configurator defaults to FRIDAY Shell" || fail "configurator does not default to FRIDAY Shell"
grep -q 'Dots-Hyprland' "$AIROOTFS/root/configurator" \
  && pass "end-4 Dots-Hyprland is still offered" || fail "end-4 Dots-Hyprland option is gone"
grep -q 'o.exec_on_start("friday shell")' "$AIROOTFS/etc/skel/.config/hypr/autostart.lua" \
  && pass "Hyprland autostarts FRIDAY Shell" || fail "Hyprland does not start FRIDAY Shell"
# FRIDAY OS owns its Hyprland config; nothing is loaded from Omarchy.
if grep -q '/usr/share/friday/hyprland' "$AIROOTFS/etc/skel/.config/hypr/hyprland.lua" \
   && grep -q 'require("friday.hyprland.defaults")' "$AIROOTFS/etc/skel/.config/hypr/hyprland.lua" \
   && ! grep -qE '/usr/share/omarchy|default\.hypr\.omarchy' "$AIROOTFS/etc/skel/.config/hypr/hyprland.lua"; then
  pass "hyprland.lua loads FRIDAY's base config without Omarchy"
else fail "hyprland.lua still loads Omarchy or misses FRIDAY's base config"; fi
for c in "friday wallpaper show" "friday idle"; do
  grep -q "o.exec_on_start(\"$c\")" "$AIROOTFS/etc/skel/.config/hypr/autostart.lua" \
    && pass "Hyprland autostarts $c" || fail "Hyprland does not start $c"
done
for p in libsecret gnome-keyring; do
  grep -qw "$p" "$AIROOTFS/root/installer" && grep -q "$p:" "$REPO_ROOT/packaging/arch/PKGBUILD" \
    && pass "installer installs $p and the package lists it as optional" || fail "$p is missing from the installer or the PKGBUILD optdepends"
done
grep -q 'gnome-keyring-daemon --start --components=secrets' "$REPO_ROOT/packaging/linux/hyprland/autostart.lua" \
  && pass "Hyprland starts a keyring when no Secret Service is running" || fail "Hyprland does not start a keyring for secret-tool"
grep -q 'o.bind("SUPER + L", "Lock", "friday lock"' "$AIROOTFS/etc/skel/.config/hypr/bindings.lua" \
  && pass "Super+L locks with friday lock" || fail "Super+L doesn't run friday lock"
if grep -n 'omarchy-shell \|omarchy-menu \|omarchy-system-lock' "$AIROOTFS/etc/skel/.config/hypr/bindings.lua"; then
  fail "a key still calls Omarchy's shell, which doesn't run"
else pass "no key calls Omarchy's shell"; fi
for p in hyprlock hypridle swaybg; do
  grep -qw "$p" "$AIROOTFS/root/installer" && pass "installer installs $p" || fail "installer does not install $p"
done
if need jq; then
  # The installer's FRIDAY Shell settings: polkit on, the theme's wallpaper, the pet.
  line=$(grep -A2 'jq -n --arg style "$SHELL_STYLE_ID"' "$AIROOTFS/root/installer" | sed -n "s/^ *'\(.*\)' \\\\$/\1/p")
  out=$(jq -nc --arg style lean --arg palette core --arg wp /usr/share/friday/wallpapers/core/a.jpg --arg pet cookie "$line" 2>&1)
  [[ "$out" == '{"style":"lean","palette":"core","polkit":true,"pet":"cookie","wallpaper":"/usr/share/friday/wallpapers/core/a.jpg"}' ]] \
    && pass "installer turns on FRIDAY's password prompt, wallpaper and pet" || fail "installer's shell.json: $out"
fi
if ! grep -q 'omarchy' <(sed -n '/^  SHELL_PALETTE="core"$/,/^fi$/p' "$AIROOTFS/root/installer" | grep -v '^ *#'); then
  pass "the installer's theme step calls no omarchy command and writes no Omarchy state"
else fail "the installer's theme step still mentions omarchy"; fi
chown_line=$(grep -n 'chown -R "$USERNAME:$USERNAME" "$USER_HOME"' "$AIROOTFS/root/installer" | head -1 | cut -d: -f1)
theme_line=$(grep -n -- '-c "friday theme apply"' "$AIROOTFS/root/installer" | head -1 | cut -d: -f1)
if [[ -n "$chown_line" && -n "$theme_line" ]] && (( chown_line < theme_line )); then
  pass "installer hands the home to the user before friday theme apply"
else
  fail "installer runs friday theme apply before the user owns their home (colours silently not written)"
fi

grep -q '^pacstrap_with_retry /mnt base linux linux-firmware intel-ucode amd-ucode ' "$AIROOTFS/root/installer" \
  && pass "installer installs CPU microcode" || fail "installer installs no CPU microcode"
grep -q '^chmod 700 "/mnt$USER_HOME"' "$AIROOTFS/root/installer" \
  && pass "installer keeps the home folder private" || fail "installer leaves the home folder readable by everyone"
# The live system's SSH: keys only, never an empty or any password.
sshd_live="$AIROOTFS/etc/ssh/sshd_config.d/10-archiso.conf"
if grep -qiE '^\s*(PermitEmptyPasswords\s+yes|PasswordAuthentication\s+yes|PermitRootLogin\s+yes)' "$sshd_live"; then
  fail "the live ISO's sshd takes passwords (anyone on the network can log in as root)"
else pass "the live ISO's sshd takes keys only"; fi
grep -q 'ssh.authorized_keys.root=' "$PROFILE_DIR/test/install-test.sh" \
  && pass "install-test hands the live system its key" || fail "install-test has no way into the live system"


finish

# Setup runs on the Linux console in Terminus: every glyph it draws there must
# be in the font, or it shows as a box (the old wordmark's ╗║═ did). Glyphs
# used only off the console (✓ ✗ ❯, rounded corners, the Braille spinner) are
# exempt.
font="/usr/share/kbd/consolefonts/ter-v24b.psf.gz"
if need psfgettable python3 && [[ -f "$font" ]]; then
  psf=$(mktemp); zcat "$font" >"$psf"
  missing=$(python3 - "$psf" "$AIROOTFS/root" <<'PY'
import re, subprocess, sys
table = subprocess.run(["psfgettable", sys.argv[1]], capture_output=True, text=True).stdout
have = {int(h, 16) for h in re.findall(r"U\+([0-9A-Fa-f]{4,5})", table)}
exempt = set("✓✗❯╭╮╰╯") | {chr(c) for c in range(0x2800, 0x2900)}
seen = {}
for name in ("friday-tui.sh", "configurator", "installer"):
    for n, line in enumerate(open(f"{sys.argv[2]}/{name}", encoding="utf-8"), 1):
        if line.lstrip().startswith("#"):
            continue
        for ch in line:
            if ord(ch) > 127 and ch not in exempt and ord(ch) not in have:
                seen.setdefault(ch, f"{name}:{n}")
print(" ".join(f"{c}({w})" for c, w in seen.items()))
PY
)
  rm -f "$psf"
  if [[ -z "$missing" ]]; then pass "setup draws only glyphs the console font (Terminus) has"
  else fail "setup draws glyphs Terminus lacks: $missing"; fi
else skip "console glyph check (needs psfgettable, python3, terminus-font)"; fi

# FRIDAY's browser extension: Chromium on FRIDAY OS loads it, and the package
# lets every browser find its host with no setup step.
# FRIDAY's own binds, entries, terminal and tool configs call no omarchy-*
# command and read nothing from /usr/share/omarchy or Omarchy's state; Theme.qml
# follows no Omarchy theme. The one exception: comment lines (.zshrc, niri, herdr).
own_left='^[^:]*:[0-9]+:\s*(#|//|--)'
own_hits=$(grep -rnE 'omarchy' "$REPO_ROOT/iso/friday/airootfs/etc/skel" "$REPO_ROOT/iso/friday/airootfs/etc/fastfetch" "$REPO_ROOT/packaging/linux/shell/common/Theme.qml" "$REPO_ROOT/packaging/linux/shell/common/Config.qml" 2>/dev/null | sed "s|$REPO_ROOT/||" | grep -vE "$own_left" || true)
if [[ -z "$own_hits" ]]; then pass "skel, fastfetch, Theme.qml and Config.qml mention no omarchy"
else fail "skel, fastfetch or the shell's Theme/Config still mention omarchy: $own_hits"; fi
for f in kitty/kitty.conf alacritty/alacritty.toml ghostty/config hyprland-preview-share-picker/config.yaml; do
  grep -q '\.local/state/friday/current/theme/' "$AIROOTFS/etc/skel/.config/$f" \
    && pass "skel $f takes its colours from FRIDAY's theme files" || fail "skel $f doesn't include ~/.local/state/friday/current/theme/"
done
if [[ ! -e "$REPO_ROOT/iso/friday/airootfs/etc/skel/.local/share/applications/Docker.desktop" ]]; then pass "no Omarchy webapp or Docker entries in skel"
else fail "an Omarchy desktop entry is back in skel"; fi
contains "FRIDAY OS's Chromium loads FRIDAY's extension" "$(cat "$REPO_ROOT/iso/friday/airootfs/etc/skel/.config/chromium-flags.conf")" "/usr/share/friday/browser-extension"
contains "the package installs the host for Chromium" "$(cat "$REPO_ROOT/packaging/arch/PKGBUILD")" "etc/chromium/native-messaging-hosts"
contains "and for Firefox" "$(cat "$REPO_ROOT/packaging/arch/PKGBUILD")" "usr/lib/mozilla/native-messaging-hosts"
contains "the host manifest allows only FRIDAY's extension" "$(cat "$REPO_ROOT/packaging/browser/org.friday.browser.chromium.json")" "chrome-extension://eiblopljacafgajanhkngbhejpjjmfff/"
contains "and its Edge store copy" "$(cat "$REPO_ROOT/packaging/browser/org.friday.browser.chromium.json")" "chrome-extension://ncbhacgfkbbpmocppmagejakdnkikcpk/"

echo "no usage data leaves (telemetry off by default: there is none)"
# No analytics, crash-reporting or tracing-export SDK in what FRIDAY ships.
# Adding one needs a switch that starts off, and this list updated with it.
# Package names only (a crate's or NuGet package's name, split at - _ .),
# so a word inside another name or a version doesn't count.
TELEMETRY='(^|[-_.])(sentry|posthog|segment-analytics|analytics-rs|mixpanel|amplitude-analytics|applicationinsights|opentelemetry|datadog|bugsnag|rollbar|appcenter)([-_.]|$)'
if [[ -s "$REPO_ROOT/Cargo.lock" ]]; then
  names=$( { sed -nE 's/^name = "([^"]+)"/\1/p' "$REPO_ROOT/Cargo.lock"
             find "$REPO_ROOT/windows-host" "$REPO_ROOT/windows-tray" -name '*.csproj' -not -path '*/obj/*' -not -path '*Tests*' \
               -exec sed -nE 's/.*PackageReference Include="([^"]+)".*/\1/p' {} + ; } | tr 'A-Z' 'a-z')
  if grep -qE "$TELEMETRY" <<<"$names"; then fail "a telemetry SDK is a dependency: $(grep -E "$TELEMETRY" <<<"$names" | head -1)"
  else pass "no telemetry SDK among $(wc -l <<<"$names") shipped packages"; fi
else fail "Cargo.lock is missing: can't check for telemetry SDKs"; fi

echo "task recipes are the same on Linux and Windows"
rs_ids=$(sed -n '/pub const RECIPES/,/^];/p' "$REPO_ROOT/services/mobile/src/standing.rs" | sed -nE 's/.*id: "([^"]+)".*/\1/p' | sort)
cs_ids=$(sed -n '/Recipes =/,/\];/p' "$REPO_ROOT/windows-tray/FridayTray.Core/StandingTasks.cs" | sed -nE 's/.*\("([a-z-]+)",.*/\1/p' | sort)
if [[ -n "$rs_ids" && "$rs_ids" == "$cs_ids" ]]; then pass "both list: $(tr '\n' ' ' <<<"$rs_ids")"
else fail "recipes differ: daemon [$(tr '\n' ' ' <<<"$rs_ids")] tray [$(tr '\n' ' ' <<<"$cs_ids")]"; fi

echo "the shipped runtime needs nothing from Omarchy"
# Nothing the installed system runs may name Omarchy: no omarchy-* command, no
# /usr/share/omarchy, no OMARCHY_PATH. There are no exceptions: the build
# files are scanned too, and the fetch script and patches are gone.
omar_scan=("$AIROOTFS/etc" "$AIROOTFS/root" "$AIROOTFS/usr/lib" "$AIROOTFS/usr/bin" "$REPO_ROOT/packaging/linux" "$REPO_ROOT/services" "$REPO_ROOT/packaging/arch" "$PROFILE_DIR/build-iso.sh" "$PROFILE_DIR/profiledef.sh")
omar_hits=$(grep -rniI omarchy "${omar_scan[@]}" 2>/dev/null | sed "s|$REPO_ROOT/||" || true)
if [[ -z "$omar_hits" ]]; then pass "airootfs/etc, root, packaging/linux, packaging/arch and services never name Omarchy"
else fail "the shipped runtime still names Omarchy:"; echo "$omar_hits" | sed 's/^/        /'; fi
if [[ ! -e "$PROFILE_DIR/fetch-omarchy.sh" && ! -e "$PROFILE_DIR/omarchy-patches" ]]; then pass "no Omarchy fetch script or patches in the ISO profile"
else fail "the Omarchy fetch script or patches are back in the ISO profile"; fi
omar_names=$(find "${omar_scan[@]}" -iname '*omarchy*' 2>/dev/null | sed "s|$REPO_ROOT/||" || true)
if [[ -z "$omar_names" ]]; then pass "no shipped runtime file is named after Omarchy"
else fail "shipped runtime files named after Omarchy: $omar_names"; fi
# The boot hooks keep their exact order (plymouth for the splash, encrypt for the disk prompt).
hooks_conf="$AIROOTFS/etc/mkinitcpio.conf.d/friday_hooks.conf"
if [[ -f "$hooks_conf" ]] && grep -qxF 'HOOKS=(base udev plymouth keyboard autodetect microcode modconf kms keymap consolefont block encrypt filesystems fsck btrfs-overlayfs)' "$hooks_conf"; then
  pass "friday_hooks.conf keeps the boot hooks and their order (plymouth, encrypt)"
else fail "friday_hooks.conf is missing or its HOOKS line changed"; fi
bash -n "$hooks_conf" 2>/dev/null && pass "friday_hooks.conf parses" || fail "friday_hooks.conf does not parse"

echo "the ring and the anchored answer (show me where, point at one control)"
RINGQ="$REPO_ROOT/packaging/linux/friday-link/Ring.qml"
RINGO="$REPO_ROOT/packaging/linux/shell/ring/RingOverlay.qml"
PILLQ="$REPO_ROOT/packaging/linux/shell/answer/AnswerPill.qml"
contains "the ring comes with a reason line" "$(cat "$RINGQ")" 'function point(x: int, y: int, width: int, height: int, label: string, reason: string)'
contains "a new ring replaces the last (show restarts the one fade)" "$(sed -n '/function show(/,/^  }/p' "$RINGQ")" 'fade.restart();'
contains "private mode puts the ring away" "$(cat "$RINGQ")" 'function onPrivateModeChanged() { if (Friday.privateMode) root.shown = false; }'
contains "friday panic puts the ring away" "$(cat "$RINGQ")" 'function onPanickedChanged() { if (Friday.panicked) root.shown = false; }'
contains "another window taking the focus puts the ring away (after the ask that drew it)" "$(sed -n '/function focusChanged/,/^  }/p' "$RINGQ")" 'Date.now() - root.shownAt > 700'
contains "the overlay hears the focus change from the compositor's event" "$(cat "$RINGO")" 'event.name === "activewindowv2"'
[[ "$(grep -c 'Timer {' "$RINGQ")" == 1 && "$(grep -c 'Timer' "$RINGO")" == 0 ]] && pass "the ring has the one fade timer and no other (the overlay has none)" || fail "the ring added a timer"
if grep -qE 'repeat: *true|triggeredOnStart' "$RINGQ" "$RINGO"; then fail "the ring polls"; else pass "the ring's one timer fires once and nothing repeats"; fi
contains "the ring overlay lets every click through (an empty mask)" "$(cat "$RINGO")" 'mask: Region {}'
contains "the ring overlay shows the reason" "$(cat "$RINGO")" 'text: Ring.reason'
contains "an answer's anchor arrives over IPC" "$(cat "$ANSWER_SVC")" 'function anchor(x: int, y: int, width: int, height: int): void'
[[ "$(sed -n '/function show(/,/^  }/p' "$ANSWER_SVC")" == *'root._useAnchor();'* && "$(sed -n '/function sent(/,/^  }/p' "$ANSWER_SVC")" == *'root._useAnchor();'* ]] && pass "an anchor is used by the next receipt or answer only" || fail "an anchor can outlive its ask"
contains "an answer with no anchor stays under the bar" "$(cat "$PILLQ")" ': (Theme.barAtBottom ? parent.height - height : 0)'
contains "only the card takes input, wherever it sits" "$(cat "$PILLQ")" 'mask: Region { item: card }'
contains "the pill goes on the screen that holds the control" "$(cat "$PILLQ")" 'readonly property bool onThisScreen: anchored ? anchorHere : Shell.focusedScreen() === modelData.name'
CLI_ASK=$(sed -n '/^    point_mark() {/,/^    }/p' "$REPO_ROOT/packaging/linux/friday")
contains "a point ask rings the control once (switch show-me)" "$CLI_ASK" 'friday_feature_on show-me'
contains "and hands the pill its place" "$CLI_ASK" 'pill anchor "$x" "$y" "$w" "$h"'
[[ "$CLI_ASK" == *'^-?[0-9]+$'* ]] && pass "the anchor is checked to be numbers before it reaches the shell" || fail "the anchor is passed on unchecked"

echo "the Windows ring and the anchored answer (show me where, point at one control)"
RWO="$WT/Fluent/RingOverlayWindow.cs"
RWH="$WT/ShowMeHost.cs"
RWC="$REPO_ROOT/windows-tray/FridayTray.Core"
contains "Native has the click-through style" "$(cat "$WT/Native.cs")" 'WS_EX_TRANSPARENT = 0x00000020'
contains "the ring window takes no focus, no click and no taskbar or Alt+Tab entry (all four styles)" "$(cat "$RWO")" '| Native.WS_EX_NOACTIVATE | Native.WS_EX_TOOLWINDOW | Native.WS_EX_TRANSPARENT | Native.WS_EX_LAYERED'
contains "the ring window is not activated when shown" "$(cat "$RWO")" 'ShowActivated = false'
contains "the ring window has no taskbar button" "$(cat "$RWO")" 'ShowInTaskbar = false'
contains "the ring window is on top and transparent" "$(cat "$RWO")" 'AllowsTransparency = true'
contains "the ring window is put at a physical place (SetWindowPos, so any monitor and scaling)" "$(cat "$RWO")" 'Native.SetWindowPos(hwnd, Native.HWND_TOPMOST, at.X, at.Y, at.Width, at.Height, Native.SWP_NOACTIVATE)'
contains "the ring pulses only while Windows' animations are on" "$(cat "$RWO")" 'pulse && SystemParameters.ClientAreaAnimation'
if grep -qE 'Timer|Task\.Delay|Thread\.Sleep|while \(' "$RWO" "$RWC/ShowMe.cs" "$RWC/RingLayout.cs"; then fail "the ring window or its rules add a timer or polling loop"; else pass "the ring window and its rules add no timer or loop (the host's one-shot timer and the tray's status tick do the rest)"; fi
[[ "$(grep -c 'Timer' "$RWH" | head -1)" -ge 1 && "$(grep -c 'new() { Interval = ShowMe.RingMs }' "$RWH")" == 1 && "$(grep -cE 'new System\.Windows\.Forms\.Timer|new\(\) \{ Interval' "$RWH")" == 1 ]] && pass "the host has the one timer, the six-second dismissal" || fail "the ring host's timers changed"
contains "the dismissal timer stops itself (it fires once and nothing repeats)" "$(cat "$RWH")" '_gone.Stop();'
contains "a ring hides on the tray's own status tick" "$(sed -n '/private void UpdateStatus/,/^    }/p' "$WT/TrayContext.cs")" '_showMe.Check(state);'
if grep -rqE --include='*.cs' --exclude='TouchHook.cs' --exclude='Native.cs' 'SetWindowsHookEx|SetWinEventHook|WH_KEYBOARD|WH_MOUSE' "$WT" "$RWC"; then fail "a global hook was added (the ring uses none)"; else pass "no global keyboard, mouse or window hook anywhere in the tray but pause-on-touch's own (TouchHook, installed only while FRIDAY drives)"; fi
contains "a ring is drawn only with the switch on and no private mode or panic" "$(cat "$RWC/ShowMe.cs")" 'switchOn && !isPrivate && !panicked'
contains "the host asks the life before it draws anything" "$(sed -n '/public bool Ring(/,/^    }/p' "$RWH")" 'if (!_life.Show('
contains "private mode, panic, the switch and another program's window put a ring away" "$(cat "$RWC/ShowMe.cs")" 'return RingEvent.ForegroundChanged;'
contains "FRIDAY's own windows do not put it away" "$(cat "$RWC/ShowMe.cs")" '!w.ForegroundIsOurs'
contains "the question goes to the daemon on stdin (not on the command line)" "$(cat "$RWH")" '["where", "--json", "-"]'
contains "a miss that is no refusal goes on as an ordinary question" "$(cat "$RWH")" 'if (ShowMe.FallsThrough(found.Reason))'
contains "the ask box asks where only for a plain typed question" "$(cat "$WT/TrayContext.cs")" 'kind == AskKind.Plain && attachedFile is null && context is null && dropText is null && !dropFile'
contains "a point ask's receipt carries the place" "$(cat "$WT/TrayContext.cs")" 'var anchor = ShowMe.AnchorLine(line);'
contains "an answer with no anchor stays above the tray (the corner code is unchanged)" "$(sed -n '/private void Place()/,/^    }/p' "$WT/Fluent/AnswerWindow.xaml.cs")" 'Left = area.Right - ActualWidth + Frame.Margin.Right - 16;'
contains "an answer with an anchor goes beside the control" "$(sed -n '/private void Place()/,/^    }/p' "$WT/Fluent/AnswerWindow.xaml.cs")" 'if (_anchor is { } anchor && PlaceBeside(anchor))'
for shot in 'SaveRing(folder, "ring", atTop: false)' 'SaveRing(folder, "ring-label-below", atTop: true)' 'SaveAnchored(folder, "answer-anchored")'; do
  contains "the ring and the anchored answer are in --screenshots ($shot)" "$(cat "$WT/Screenshots.cs")" "$shot"
done
echo "the riff queue by voice and ask (riff-control)"
MQA="$REPO_ROOT/services/goal-execution/src/music_ask.rs"
MQR="$REPO_ROOT/services/action-runtime/src/adapters/riff.rs"
MQM="$REPO_ROOT/services/mobile/src/music.rs"
MQE="$(sed -n '/^fn queue_edit/,/^}/p' "$MQA")"
contains "remove needs \"from the queue\"" "$MQE" '"from the queue", "from my queue", "from queue"'
contains "move needs \"to the top|front of the queue\"" "$MQE" '["of the queue", "of my queue"]'
contains "clear is only the whole phrase" "$MQE" '"clear the queue",'
if grep -qE 'strip_prefix\("clear' <<<"$MQE"; then fail "clear takes more words than the exact phrase"; else pass "clear never takes a prefix match"; fi
contains "this, it and the next song name no title" "$(cat "$MQA")" 'let pronoun = matches!(rest, "this" | "that" | "these" | "those" | "them" | "one");'
contains "skip to a time or a part of the song is not a title" "$(cat "$MQA")" 'const SEEK_WORDS'
contains "only one queue match is acted on (the rest is asked which)" "$(cat "$MQR")" 'More than one song in the queue matches'
contains "an exact title wins over longer ones, never a coin toss between equals" "$(sed -n '/^pub fn find_in_queue/,/^}/p' "$MQR")" '_ => Found::Many(hits),'
contains "clear tries riff's own clear first and falls back only for a short queue" "$(cat "$MQR")" 'const MAX_ONE_BY_ONE: usize = 10;'
contains "every answer says what was done" "$(cat "$MQR")" '"Removed {} from the queue."'
contains "a searched song put next is an online search (private mode refuses it)" "$(cat "$MQM")" 'Cmd::Play(_) | Cmd::Queue(_) | Cmd::QueueNext(_) => true,'
contains "looking at and editing the queue are not (they work in private mode)" "$(sed -n '/let online = match cmd/,/};/p' "$MQM")" 'Cmd::Pick(_) | Cmd::PickNext(_)'
contains "the CLI lists the queue with no words" "$(sed -n '/^pub fn queue_words/,/^}/p' "$MQM")" 'None | Some("list" | "show") => Some(Cmd::QueueList),'
echo "the song that plays, in the bar and on the pet (now-playing)"
NPP="$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml"
NPC="$REPO_ROOT/packaging/linux/shell/bar/MediaChip.qml"
NPM="$REPO_ROOT/packaging/linux/shell/services/Media.qml"
NPF="$REPO_ROOT/packaging/linux/friday"
NPR="$(grep '^now-playing|' "$NPF")"
[[ -n "$NPR" && "$NPR" != *'Off by default.'* ]] && pass "now-playing is in the catalogue, on by default (silent, reads only the desktop's own media titles)" || fail "now-playing is missing from the catalogue or is off by default"
contains "the quiet preset turns it off (the pet's bubble is something FRIDAY volunteers)" "$(grep '^FRIDAY_QUIET_OFF=' "$NPF")" 'now-playing'
contains "the bar's song line is the existing media chip, behind the switch" "$(cat "$NPC")" 'visible: player !== null && Config.featureOn("now-playing")'
contains "the song comes from the desktop's MPRIS service (no socket of riff's)" "$(cat "$NPM")" 'import Quickshell.Services.Mpris'
contains "the pet's song is the playing player's title and artist" "$(cat "$NPP")" '[Media.player.trackTitle, Media.player.trackArtist].filter(s => s)'
contains "a change of song is the trigger, run once after title and artist settle (no timer)" "$(cat "$NPP")" 'onSongChanged: if (pet.song !== "") Qt.callLater(pet.noteSong)'
NPN="$(sed -n '/^  function noteSong() {/,/^  }/p' "$NPP")"
contains "the reaction needs the switch and animations on" "$NPN" '!Config.featureOn("now-playing") || !Theme.motion'
for q in 'pet.priv' 'Friday.privateMode' 'Friday.panicked' 'pet.away' 'pet.asleep' 'pet.egg' 'pet.hatchHold' 'pet.holding' 'pet.talking' 'pet.askShown' 'pet.cardOpen' 'pet.stageOpen' 'pet.ringShown' 'pet.whyShown' 'pet.denOpen' 'songIdle.isIdle' 'Answer.visible' 'Answer.state === "listening"'; do
  contains "the pet stays quiet when $q" "$NPN" "$q"
done
contains "two minutes without input is away (the lock screen's stand-in)" "$(cat "$NPP")" 'IdleMonitor { id: songIdle; timeout: 120; enabled: Config.featureOn("now-playing") }'
contains "at most one in five minutes" "$NPN" 'if (now - pet.lastSong < 300000) return;'
contains "and none in the first five after the shell starts" "$(cat "$NPP")" 'property double lastSong: Date.now()'
contains "it is a bubble (say), never spoken" "$NPN" 'pet.say("\u266a "'
NPS="$(sed -n '/readonly property string song:/,/^  }/p' "$NPP")"
if grep -qE 'Timer \{|repeat: *true|Process|SocketClient|Launch.run' <<<"$NPS"; then fail "the song reaction polls, runs something or opens a socket"; else pass "the song reaction has no timer, process or socket"; fi
if command -v qmllint >/dev/null 2>&1; then
  expect "qmllint is clean on the pet and the media chip (now-playing)" qmllint -I /usr/lib/qt6/qml -I "$REPO_ROOT/packaging/linux/shell" "$NPP" "$NPC"
else skip "qmllint (not installed)"; fi
echo "riff on Windows: the named-pipe client (riff-control)"
RFR="$REPO_ROOT/services/action-runtime/src/adapters/riff.rs"
RFC="$REPO_ROOT/services/mobile/src/bin/friday-ctl.rs"
contains "Windows connects through tokio's named-pipe client" "$(cat "$RFR")" 'tokio::net::windows::named_pipe::ClientOptions::new().open(path)'
contains "the pipe is riff's own name, \\.\pipe\riff, unless RIFF_PIPE names another" "$(cat "$RFR")" 'None => format!("{PREFIX}riff")'
contains "RIFF_PIPE is read on Windows" "$(cat "$RFR")" 'std::env::var("RIFF_PIPE")'
RFX="$(sed -n '/^async fn exchange</,/^}/p' "$RFR")"
RFL="$(sed -n '/^fn request_line/,/^}/p;/^fn parse_reply/,/^}/p;/^fn connect_error/,/^}/p' "$RFR")"
if grep -q 'cfg(' <<<"$RFX$RFL"; then fail "the shared request and reply layer has platform code in it"; else pass "the request line, the reply read and riff's answer are one platform-neutral layer"; fi
[[ "$(grep -c 'cfg(windows)\|cfg(all(test, windows))' "$RFR")" -le 4 ]] && pass "the Windows-only code in the riff client is small (CI is the only Windows Rust check)" || fail "the riff client grew Windows-only code"
if grep -qE 'adapters::ui|friday_actions::ui|cfg\(target_os = "linux"\)' "$RFR"; then fail "the riff client uses Linux-only code (it also builds on Windows)"; else pass "the riff client uses no Linux-only export"; fi
contains "the Windows tests run the client against a pipe server made in the test" "$(cat "$RFR")" 'ServerOptions::new()'
contains "friday-ctl check carries a riff line on Windows only" "$(cat "$RFC")" 'let riff = if !cfg!(windows) {'
contains "the Windows Features list has riff-control (Settings can turn it off)" "$(cat "$REPO_ROOT/windows-tray/FridayTray.Core/AppSettings.cs")" '("riff-control",'
if grep -q '^riff-control ' "$REPO_ROOT/docs/parity-declared.txt"; then fail "riff-control is still declared a Windows gap"; else pass "riff-control is no longer a declared Windows gap"; fi

echo "the stale-plan guard (switch stale-plan-guard)"
SPG="$REPO_ROOT/services/mobile/src/stale_plan.rs"
SMR="$REPO_ROOT/services/mobile/src/show_me.rs"
DTL="$REPO_ROOT/services/mobile/src/desktop_tool.rs"
if grep -qE 'friday_actions|cfg\(target_os' "$SPG"; then fail "the guard's rule has platform or Linux-only code in it (it also builds on Windows)"; else pass "the guard's rule is platform-neutral (no friday_actions, no cfg)"; fi
contains "a step is checked only where an input verb is about to run" "$(cat "$DTL")" 'is_input_verb(verb))'
contains "the guard reads the switch" "$(cat "$DTL")" 'crate::features::on("stale-plan-guard")'
contains "the Windows control source gives the guard the window's app and title" "$(cat "$REPO_ROOT/services/mobile/src/show_me_uia.rs")" 'title: reply["title"]'
contains "the Linux control source names the window from the compositor" "$(cat "$SMR")" 'fn names() -> Option<(String, String)>'
contains "stale-plan-guard is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("stale-plan-guard",'

echo "panic-pauses-music (opt-in: panic on also pauses the music)"
contains "panic-pauses-music is an opt-in switch in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("panic-pauses-music",'
contains "Settings can turn panic-pauses-music on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or "panic-pauses-music")'
contains "friday-ctl panic on pauses riff only when the opt-in is on" "$(cat "$REPO_ROOT/services/mobile/src/bin/friday-ctl.rs")" 'opt_in_on("panic-pauses-music")'
if grep -q '^panic-pauses-music ' "$REPO_ROOT/docs/parity-declared.txt"; then fail "panic-pauses-music is declared a Windows gap"; else pass "panic-pauses-music is on both sides (no declared gap)"; fi
echo "pause-on-touch (switch pause-on-touch)"
contains "pause-on-touch is an opt-in switch in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pause-on-touch",'
contains "Settings can turn pause-on-touch on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or TouchPause.SwitchName'
contains "the daemon reads pause-on-touch as an opt-in" "$(cat "$DTL")" 'opt_in_on("pause-on-touch")'
contains "the input hook is installed only when the rule wants it" "$(cat "$WT/TouchHost.cs")" 'if (_rule.WantsHook)'
HOOKERS=$(grep -l 'SetWindowsHookExW' "$WT"/*.cs | grep -v 'Native.cs\|TouchHook.cs' || true)
if [[ -n "$HOOKERS" ]]; then fail "something besides TouchHook installs an input hook"; else pass "only TouchHook installs an input hook"; fi
contains "the hook always passes the event on" "$(cat "$WT/TouchHook.cs")" 'return Native.CallNextHookEx(IntPtr.Zero, code, wParam, lParam);'
contains "the hook tells injected input from a person's" "$(cat "$WT/TouchHook.cs")" 'Native.LLMHF_INJECTED'
if grep -q 'VkCode' "$WT/TouchHost.cs" "$CORE/TouchPause.cs"; then fail "the host or the rule reads a key code"; else pass "no key code is read by the host or the rule (the hook reads only whether a key went down and the injected flag)"; fi
contains "friday-ctl pause pauses the goal in flight" "$(cat "$REPO_ROOT/services/mobile/src/bin/friday-ctl.rs")" 'friday_mobile::method::TASK_PAUSE'

echo "the pet leans toward the pointer (switch pet-gaze)"
PGQ="$REPO_ROOT/packaging/linux/friday-link/PetGaze.qml"
PGP="$CORE/PetGaze.cs"
for n in shell material pop; do
  case "$n" in
    shell) PGF="$REPO_ROOT/packaging/linux/shell/desktop/Pet.qml"; PGON='Config.petGaze' ;;
    material) PGF="$REPO_ROOT/packaging/linux/material/quickshell/modules/friday/FridayPet.qml"; PGON='FridayFeatures.petGaze' ;;
    pop) PGF="$REPO_ROOT/packaging/linux/pop/quickshell/modules/friday/FridayPet.qml"; PGON='FridayFeatures.petGaze' ;;
  esac
  contains "$n: the pet's lean is the link's PetGaze rule" "$(cat "$PGF")" 'PetGaze { id: gazeRule }'
  contains "$n: the lean is set only from the pet's own pointer positions (the position event, once the switch is on)" "$(cat "$PGF")" "if ($PGON) pet.gazeTo = gazeRule.lean(m.x, width);"
  [[ "$(grep -c 'gazeRule.lean(' "$PGF")" == 1 ]] && pass "$n: nothing else asks where the pointer is" || fail "$n: the lean is asked for from more than one place"
  contains "$n: it goes upright when the pointer leaves" "$(cat "$PGF")" 'onContainsMouseChanged: if (!containsMouse) pet.gazeTo = 0'
  contains "$n: the lean is a rotation about the pet's feet, eased by one Behavior" "$(cat "$PGF")" 'Behavior on leanShown'
  contains "$n: it is the switch, animations and a still, awake pet only" "$(sed -n '/readonly property int lean:/,/pet.gazeTo : 0/p' "$PGF")" "$PGON && "
  if sed -n '/PetGaze { id: gazeRule }/,/id: body/p' "$PGF" | grep -qE 'Timer|Process|FileView|Hyprland|cursorpos|hyprctl'; then fail "$n: the lean has a timer, a process or reads the compositor"; else pass "$n: the lean adds no timer, process, file read or compositor query"; fi
  if grep -nE '^ *(running|enabled):.*(gaze|lean)' "$PGF" | grep -q .; then fail "$n: something runs on the lean"; else pass "$n: nothing runs on the lean (it is one short ease that ends by itself)"; fi
done
if grep -qE 'Timer|Process|FileView|Connections|hoverEnabled|MouseArea|HoverHandler|Hyprland' "$PGQ"; then fail "PetGaze.qml does more than turn a position into degrees"; else pass "PetGaze.qml only turns a position into degrees (no timer, input, process or compositor)"; fi
contains "pet-gaze is read from its flag file by Shell's Config" "$(cat "$REPO_ROOT/packaging/linux/shell/common/Config.qml")" '/friday/pet-gaze'
contains "pet-gaze is read from its flag file by the link (Material and Pop)" "$(cat "$REPO_ROOT/packaging/linux/friday-link/FridayFeatures.qml")" '/friday/pet-gaze'
if command -v node >/dev/null 2>&1; then
  # The rule, run as written: the function body of PetGaze.qml is plain JavaScript.
  NOUT=$(sed -n '/^  function lean(x, w) {/,/^  }/p' "$PGQ" | sed '1s/^  function lean/function lean/' | { cat; echo 'const w = 112; const r = [lean(56, w), lean(56 + 5, w), lean(56 + 6.2, w), lean(w, w), lean(0, w), lean(-500, w), lean(500, w), lean(NaN, w), lean(10, 0), lean(84, w)]; console.log(r.join(","));' ; } | node 2>&1)
  [[ "$NOUT" == "0,0,1,7,-7,-7,7,0,0,6" ]] && pass "PetGaze.qml's rule gives the expected degrees (middle 0, edges 7, halfway out 6, nothing odd 0)" || fail "PetGaze.qml's rule gave '$NOUT'"
else skip "node (not installed): the lean rule was not run"; fi
contains "pet-gaze is an opt-in switch in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("pet-gaze",'
contains "Settings can turn pet-gaze on (an opt-in switch)" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" 'or PetGaze.SwitchName'
contains "the daemon-less flag is removed by friday feature pet-gaze off (features.rs)" "$(cat "$REPO_ROOT/services/mobile/src/features.rs")" '| "pet-gaze"'
if grep -v '^ *///' "$PGP" | grep -qE 'GetCursorPos|SetWindowsHookEx|SetWinEventHook|DispatcherTimer|System\.Timers|Thread\.Sleep|Task\.Delay|\bTimer\b'; then fail "PetGaze.cs reads the pointer or waits"; else pass "PetGaze.cs is the rule only (no pointer read, hook or timer)"; fi
if grep -qE 'GetCursorPos|Mouse\.GetPosition\(null\)|PointToScreen' "$WT/Fluent/PetWindow.cs" "$WT/PetHost.cs"; then fail "the pet reads the global pointer"; else pass "the Windows pet never reads the global pointer (only its own window's mouse messages)"; fi
contains "the Windows pet leans from its own mouse messages" "$(sed -n '/private void OnMouseMove/,/^    }/p' "$WT/Fluent/PetWindow.cs")" 'LeanToward(e);'
contains "the Windows lean is upright when the pointer leaves" "$(sed -n '/MouseLeave += /,/};/p' "$WT/Fluent/PetWindow.cs")" 'Lean(0);'
contains "the Windows lean is one WPF animation that lets its clock go" "$(sed -n '/private void Lean(int degrees)/,/^    }/p' "$WT/Fluent/PetWindow.cs")" 'BeginAnimation(RotateTransform.AngleProperty, null);'
contains "the host only tells the window whether the switch is on" "$(cat "$WT/PetHost.cs")" '_window.GazeOn = PetGaze.IsOn('

echo "find and launch (switch find-launch)"
FLM="$REPO_ROOT/services/mobile/src/find_launch.rs"
if grep -qE 'friday_actions::(DesktopAdapter|UiAdapter|desktop_risk_of)|cfg\(target_os' "$FLM"; then fail "find_launch.rs has Linux-only code in it (it also builds on Windows)"; else pass "find_launch.rs is platform-neutral (no Linux-only exports, no cfg(target_os))"; fi
if grep -qE 'Command::new|std::process|tokio::process' "$FLM"; then fail "find_launch.rs starts a process itself"; else pass "find_launch.rs starts no process: launch goes through the desktop adapter"; fi
contains "launch starts an app only through the adapter's launch_app" "$(cat "$FLM")" '"launch_app"'
contains "launch focuses a window only through the adapter's focus_window" "$(cat "$FLM")" '"focus_window"'
contains "the loop reads the switch" "$(cat "$DTL")" 'crate::features::on("find-launch")'
contains "friday-ctl find and launch check the switch" "$(cat "$REPO_ROOT/services/mobile/src/bin/friday-ctl.rs")" 'features::on("find-launch")'
contains "find-launch is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("find-launch",'
if grep -q '^find-launch ' "$REPO_ROOT/docs/parity-declared.txt"; then fail "find-launch is declared a Windows gap"; else pass "find-launch is on both sides (no declared gap)"; fi

echo "the exact-label fast path (switch exact-label-fast-path)"
LFP="$REPO_ROOT/services/mobile/src/label_fast_path.rs"
LFA="$REPO_ROOT/services/goal-execution/src/label_ask.rs"
if grep -qE 'friday_actions::|cfg\(target_os|Command::new|std::process|tokio::process' "$LFP" "$LFA"; then fail "label_fast_path.rs or label_ask.rs has Linux-only code or starts a process (they also build on Windows)"; else pass "the label match and grammar are platform-neutral and start no process"; fi
contains "the loop reads the switch" "$(cat "$DTL")" 'crate::label_fast_path::FEATURE'
contains "the switch is named once, in the module" "$(cat "$LFP")" 'pub const FEATURE: &str = "exact-label-fast-path";'
contains "a hit is clicked through the loop's own ui_click, not a second path" "$(cat "$DTL")" '"action": "ui_click"'
contains "exact-label-fast-path is in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("exact-label-fast-path",'
if grep -q '^exact-label-fast-path ' "$REPO_ROOT/docs/parity-declared.txt"; then fail "exact-label-fast-path is declared a Windows gap"; else pass "exact-label-fast-path is on both sides (no declared gap)"; fi

echo "hardware pass"
HPR="$(sed -n '/^friday_report()/,/^}/p' "$REPO_ROOT/packaging/linux/friday")"
HPS="$(sed -n '/section "Hardware (counts and versions only)"/,/section "Doctor"/p' <<<"$HPR")"
contains "friday report has a hardware section before the doctor" "$HPS" 'friday_local_ai_detect'
contains "it says whether there is a battery" "$HPS" 'battery: '
contains "it counts displays and gives their scale, not their names" "$HPS" '"displays: \(length), scale'
contains "it counts audio devices" "$HPS" 'audio: '
contains "it gives the shell's and the daemon's memory" "$HPS" 'quickshell'
if grep -qE '\.name|\.serial|\.model|\.make|description' <<<"$HPS"; then fail "the hardware section reads a device's name, make or serial"; else pass "the hardware section reads no device name, make or serial"; fi
contains "friday-ctl check --pass is the hardware pass block" "$(cat "$RFC")" '"--pass" => {'
contains "the pass block is not in the JSON the tray reads" "$(cat "$RFC")" 'if json && pass {'
HPC="$REPO_ROOT/docs/HARDWARE-PASS-2026-12-15.md"
[[ -f "$HPC" ]] && pass "the current hardware-pass checklist exists" || fail "docs/HARDWARE-PASS-2026-12-15.md is missing"
contains "the old checklist points to the current one" "$(head -n 3 "$REPO_ROOT/docs/HARDWARE-PASS-2026-11-22.md")" 'Superseded by HARDWARE-PASS-2026-12-15.md'
contains "the current checklist tells Windows how to send the pass block" "$(cat "$HPC")" 'friday-ctl check --pass'
contains "and Linux how to send the report" "$(cat "$HPC")" '`friday report`'

echo "agent control is opt-in: nothing writes an agent's config outside the one gated function"
AH="$REPO_ROOT/services/mobile/src/agent_hooks.rs"
RFC_CTL="$REPO_ROOT/services/mobile/src/bin/friday-ctl.rs"
# The hooks are written by install_claude / install_agy, and only `friday-ctl agent-hooks on` calls them.
if grep -rn 'install_claude(\|install_agy(' "$REPO_ROOT/services" "$REPO_ROOT/core" "$REPO_ROOT/planner" --include='*.rs' 2>/dev/null | grep -v '/agent_hooks\.rs:' | grep -v '/friday-ctl\.rs:' | grep -q .; then fail "something other than friday-ctl agent-hooks on writes an agent's settings"; else pass "only friday-ctl agent-hooks on calls install_claude / install_agy"; fi
[[ "$(grep -c '\binstall_claude(' "$RFC_CTL")" == 1 && "$(grep -c '\binstall_agy(' "$RFC_CTL")" == 1 ]] && pass "friday-ctl calls each installer from one place (the agent-hooks on arm)" || fail "friday-ctl calls an installer from more than one place"
contains "and that place is the 'on' arm, after the question" "$(sed -n '/^        "on" => std::env::current_exe/,/^        "off" | "remove"/p' "$RFC_CTL")" 'install_claude(&claude, &ctl)'
contains "the question comes before the write" "$(sed -n '/^        "on" => std::env::current_exe/,/install_claude(&claude/p' "$RFC_CTL")" 'Turn agent control on? [y/N]'
if grep -q 'install_\|set_control' "$REPO_ROOT/services/mobile/src/bin/friday-linux-daemon.rs"; then fail "the daemon installs hooks or flips agent-control"; else pass "the daemon never installs hooks or flips agent-control"; fi
# No installer, package script, image file or the Windows tray writes an agent's config or turns the switch on.
AGENT_WRITERS=$(grep -rIlE 'agent-hooks on|agents hooks on|feature agent-control on|\.claude/settings|\.gemini/config/hooks' "$REPO_ROOT/packaging/arch" "$REPO_ROOT/installer" "$REPO_ROOT/iso/friday" "$REPO_ROOT/windows-tray" --exclude-dir=test --exclude-dir=bin --exclude-dir=obj --exclude-dir='*.Tests' 2>/dev/null || true)
if [[ -z "$AGENT_WRITERS" ]]; then pass "no installer, package script, ISO file or tray source names an agent's settings file or turns agent-control on"; else fail "these name an agent's settings or turn agent-control on: $AGENT_WRITERS"; fi
contains "the Windows tray turns it on only from its Settings switch, through friday-ctl, with a yes" "$(cat "$WT/Fluent/SettingsWindow.xaml.cs")" '["agent-hooks", "on", "--yes"]'
# What reaches into the person's sessions asks the switch first.
contains "the master switch is an opt-in flag file" "$(cat "$AH")" 'crate::features::opt_in_on(CONTROL)'
AHF="$(sed -n '/^fn agent_hook(/,/^}/p' "$RFC_CTL")"
contains "the hook entry point has no opinion while it is off" "$AHF" 'if !friday_mobile::agent_hooks::enabled() {'
[[ "$(grep -n 'agent_hooks::enabled()' <<<"$AHF" | head -1 | cut -d: -f1)" -lt "$(grep -n 'read_to_string' <<<"$AHF" | head -1 | cut -d: -f1)" ]] && pass "and it decides that before it reads stdin" || fail "the hook entry point reads stdin before it checks the switch"
contains "the opencode watcher reads nothing while it is off" "$(sed -n '/^pub async fn watch(/,/^}/p' "$REPO_ROOT/services/mobile/src/agent_opencode.rs")" 'if enabled() {'
contains "agent-control is in features.rs's opt-in list" "$(cat "$REPO_ROOT/services/mobile/src/features.rs")" '| "agent-control"'
[[ "$(grep -c 'private-blocks-installs|pause-on-touch|agent-control|' "$REPO_ROOT/packaging/linux/friday")" == 5 ]] && pass "agent-control is in all five opt-in case lists of the friday script" || fail "agent-control is missing from an opt-in case list in the friday script"
contains "agent-control is an opt-in switch in the Windows Features list" "$(cat "$CORE/AppSettings.cs")" '("agent-control",'
contains "the Windows tray shows no own-session prompt without it" "$(cat "$WT/TrayContext.cs")" 'AgentControl.ForDisplay('
contains "friday doctor says agent control is off (opt-in)" "$(cat "$REPO_ROOT/services/mobile/src/bin/friday-ctl.rs")" '"ok agent control: {}"'
contains "the shell's Agent control switch asks first (its own confirmation) and then runs agents hooks on --yes" "$(cat "$REPO_ROOT/packaging/linux/shell/settings/AgentsPage.qml")" 'onArgs: ["agents", "hooks", "on", "--yes"]'
for gf in "$REPO_ROOT/packaging/linux/shell/settings/FeaturesPage.qml" "$REPO_ROOT/packaging/linux/material/quickshell/modules/friday/pages/FridayFeaturesPage.qml"; do
  contains "$(basename "$gf"): the generic switch for agent-control asks first, then runs with --yes" "$(cat "$gf")" 'modelData.name === "agent-control" ? ["feature", modelData.name, "on", "--yes"]'
  contains "$(basename "$gf"): and the dialog names the two files" "$(grep 'confirmText: modelData.name === "agent-control"' "$gf")" '~/.claude/settings.json (Claude Code) and ~/.gemini/config/hooks.json (agy)'
done
# A process per switch froze the whole shell for 8 s when the page opened (the list has every state).
contains "the Features page asks for no switch's state on its own" "$(cat "$REPO_ROOT/packaging/linux/shell/settings/FeaturesPage.qml")" 'known: true'
contains "and a switch whose state is known starts nothing when it is built" "$(cat "$REPO_ROOT/packaging/linux/shell/settings/Toggle.qml")" 'Component.onCompleted: if (!root.known) refresh()'
contains "friday-ctl says when nobody can say yes" "$(cat "$RFC_CTL")" 'needs your yes: run it in a terminal, or use Settings > Agents'
contains "off drops the switch before it touches any file" "$(sed -n '/^        "off" | "remove" => {/,/Each file on its own/p' "$RFC_CTL")" 'set_control(false)'
contains "USING.md explains agent control" "$(cat "$REPO_ROOT/docs/USING.md")" '**Agent control (off by default).**'

echo "every e2e script that starts a daemon is hermetic (tests/e2e/hermetic.sh)"
# A test must never reach a real model or read real agent config: the shim folder, the off switch
# for the coding-agent CLI route and the end check come from one sourced helper.
[[ -f "$REPO_ROOT/tests/e2e/hermetic.sh" ]] && pass "tests/e2e/hermetic.sh exists" || fail "tests/e2e/hermetic.sh is missing"
for e2e in $(grep -l 'friday-linux-daemon' "$REPO_ROOT"/tests/e2e/*.sh); do
  [[ "$(basename "$e2e")" == hermetic.sh ]] && continue
  if grep -q '^source tests/e2e/hermetic.sh$' "$e2e" && grep -q '^hermetic_setup "\$W"$' "$e2e" && grep -q 'hermetic_check' "$e2e"; then
    pass "$(basename "$e2e") sources hermetic.sh, sets it up and checks it at the end"
  else fail "$(basename "$e2e") starts the daemon but is not hermetic (source tests/e2e/hermetic.sh; hermetic_setup \"\$W\"; hermetic_check)"; fi
done

echo "FRIDAY Shell starts programs only through friday-link/Launch.qml (L-7: software drawing stays the shell's own)"
# When the shell draws in software, quickshell has QT_QUICK_BACKEND=software; a program it starts must not
# inherit that. Launch.run/Launch.entry take it out of the environment; a raw execDetached, a DesktopEntry's
# execute() or Qt.openUrlExternally would pass it on. (Process objects run `friday`, which drops it itself.)
SHELLQ="$REPO_ROOT/packaging/linux/shell"
bad=$(grep -rnE 'execDetached|\.execute\(\)|openUrlExternally' "$SHELLQ" "$REPO_ROOT/packaging/linux/friday-link" --include='*.qml' | grep -v '/Launch\.qml' || true)
[[ -z "$bad" ]] && pass "no QML in FRIDAY Shell starts a program round Launch.qml" || fail "start programs with Launch.run or Launch.entry (friday-link/Launch.qml), not execDetached, execute() or openUrlExternally: $bad"
contains "Launch.qml takes the shell's own Qt backend out of what it starts" "$(cat "$REPO_ROOT/packaging/linux/friday-link/Launch.qml")" 'QT_QUICK_BACKEND: null'
contains "and Launch.qml itself starts them with execDetached (not through itself)" "$(cat "$REPO_ROOT/packaging/linux/friday-link/Launch.qml")" 'Quickshell.execDetached({ command: cmd'
contains "the supervisor marks the backend as the shell's own" "$(cat "$REPO_ROOT/packaging/linux/friday")" 'QT_QUICK_BACKEND=software FRIDAY_SHELL_OWN_BACKEND=1 quickshell'
contains "and friday itself drops it for what it starts" "$(cat "$REPO_ROOT/packaging/linux/friday")" 'unset QT_QUICK_BACKEND FRIDAY_SHELL_OWN_BACKEND'

echo "the AUR package is made from friday-git's PKGBUILD"
# The AUR `friday` package once had its own PKGBUILD: new files (two looks, Hyprland files) never reached it.
AP="$REPO_ROOT/packaging/arch/PKGBUILD"
ap=$(bash "$REPO_ROOT/packaging/arch/aur-bump.sh" --print 9.8.7 2>&1)
if [[ $'\n'"$ap"$'\n' == *$'\npkgname=friday\n'* && "$ap" == *$'\npkgver=9.8.7\n'* && "$ap" == *'project-friday.git#tag=v$pkgver"'* ]]; then pass "aur-bump.sh --print gives the friday package of a tag"; else fail "aur-bump.sh --print: $(head -c 300 <<<"$ap")"; fi
[[ "$(sed -n '/^package() {/,$p' <<<"$ap")" == "$(sed -n '/^package() {/,$p' "$AP")" && "$(sed -n '/^depends=/,/^)/p' <<<"$ap")" == "$(sed -n '/^depends=/,/^)/p' "$AP")" ]] && bash -n <<<"$ap" && pass "it packages the same files with the same dependencies" || fail "the AUR package's files or dependencies differ from friday-git's"

finish

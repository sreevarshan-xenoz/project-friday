# Real-hardware pass (2026-12-15)

What to check on real machines, in order of value. Each line says what to do
and what should happen. Mark `[x]` when it did, or write what happened
instead; a failure here becomes a test (AGENTS.md, phase 2). Before v0.7 this
list was [HARDWARE-PASS-2026-11-22.md](HARDWARE-PASS-2026-11-22.md); that file
is kept for the dual-boot steps (BitLocker, shrinking C:, the installer's
"alongside Windows" page): do those first if the PC runs Windows already.

Use the newest release (`gh release list`; the ISO and the MSI are on its
page). Nothing here needs a model key: the free default answers. Never paste a
log, a screenshot of your files or anything with names in it: section D says
what to send.

**(audio)** marks a line that plays sound or opens the microphone. Do those
while you are at the machine, in a quiet room, with the volume moderate. Voice
is turned into text on the computer; nothing is recorded or kept.

**(real hardware)** marks a line no VM or CI run could do: a real charger,
radio, second monitor, sleep, Bluetooth, GPU.

## A. Linux (FRIDAY OS ISO, or `friday-git` on an existing Arch)

### A1. Install and the first hour

- [ ] Boot the ISO on the real machine and install with the defaults (a
      second internal disk or a spare partition; never your only copy of
      anything). The installer finds the GPU and offers a local-AI preset that
      fits its VRAM. **(real hardware)**
- [ ] First login: FRIDAY Shell comes up, the orb says ready, the first-login
      tour runs (`friday tour` runs it again).
- [ ] `friday doctor`: every line ok. Any warning is a finding: note its line.
- [ ] `friday local-ai detect` and `friday-ctl local-ai detect` print the same
      GPU class, VRAM and RAM. **(real hardware)**
- [ ] Volume and brightness keys, battery level, Bluetooth and Wi-Fi in the
      shell all work, and the lid and power keys do what the machine's
      firmware says. **(real hardware)**
- [ ] Animations feel smooth at your screen's real refresh rate, bar, drawers
      and the pet. Note the machine's GPU and the screen size.
- [ ] Software-renderer check, only if the machine boots with no usable GPU
      driver: the notification and media-card pictures and the pet's tint
      still draw (fixed in #989 and #991 for VMs; never seen on a real GPU
      without a driver).

### A2. The three hotkeys (real keyboard)

- [ ] Super+Y, type "what's the capital of Australia": an answer within a few
      seconds, streaming as it arrives.
- [ ] Select a sentence in a browser, Super+Alt+Y, "explain this": the answer
      is about that selection.
- [ ] Super+Ctrl+Y, "what's on my screen": it asks first, then answers about
      the window in front.
- [ ] Super+Shift+Y (voice typing, **(audio)**): hold, say "hello world",
      let go in a text field: the words are typed there, nothing is asked.
- [ ] The answer pill closes with Esc after one click on the card (it never
      takes the keyboard from your app by itself); Copy and Ask again work.
- [ ] Super+Y, then type a word with your input method on (Japanese, Hindi or
      Tamil, whichever you have): the ask box takes the composed text and the
      answer is about it (IME was never tested).

### A3. Voice, with the real microphone and speaker (audio)

- [ ] `friday voice setup` (Moonshine is the default English hearing engine
      once set up; older installs: `friday voice hear setup moonshine`),
      then `friday voice hear status`: it names Moonshine (base if 1.5 GB is
      free, else tiny).
- [ ] Hold Super+Y, say "what time is it in Tokyo", let go: your words
      come out right and the answer follows. Do it five times: note how many
      words were wrong, and the delay from letting go to the answer.
- [ ] Same in a noisy room (music at normal volume, a fan): note what breaks.
- [ ] A quiet room with no speech: hold Super+Y for three seconds saying
      nothing, let go: nothing is asked (no invented words).
- [ ] `friday voice hear setup whisper`, repeat step two, then
      `friday voice hear setup moonshine` again: which heard you better and
      which was quicker? (The speech research says Moonshine needs this
      real-microphone comparison.)
- [ ] Say a sentence in Hindi or Tamil or in an Indian English accent: note
      what you get. (FRIDAY's hearing is English only; this only records how
      it fails.)
- [ ] `friday voice speak setup` then `friday voice speak on`, and Super+Y
      with a three-sentence question: Linnet speaks, the first words come
      before the answer is finished, and numbers and dates are read as
      words. `friday say --stop` cuts it off at once.
- [ ] With a Bluetooth headset (**real hardware**): the same hold-to-talk
      works through the headset's microphone, and the answer plays in it.
- [ ] Windows, record at press (`listen-at-press`, slice I4): press Win+Y and
      say a word at the same instant, hold a second: the word is in what was
      asked. A tap opens the ask box as fast as before; note how long
      Windows' microphone sign shows on a tap (up to 0.4 s is expected).
- [ ] `friday-ctl listen bus` on a built-in, a USB, a USB headset dongle and a
      Bluetooth microphone (and a laptop with Intel offload and a headset): it
      prints enumerator, container, form factor and whether it opens at the
      press. Only the built-in one should say so; the names and the machine
      container value are a guess until seen. With a Bluetooth headset as the
      default microphone a tap must not move it to its call mode. With the
      microphone blocked in Windows' privacy settings a tap opens the ask box
      silently and a hold says so. With the panic switch on, holding Win+Y shows
      no microphone sign. Lock the screen, raise a UAC prompt, or sleep with Win+Y
      down: nothing is transcribed. Hold Win+Y and press Win+Alt+Y: the second
      one opens its box. While the machine is busy (a build running, 100% CPU)
      hold Win+Y for a second: it must still be a hold (a hold is lost only if
      the watch thread gets no turn from before 0.4 s until after the release).
- [ ] `friday wake on`, then say "Hey Friday, what time is it" in an ordinary
      room: it answers; `friday wake off`.
- [ ] After a spoken answer needing your OK ("delete the file named
      nosuch.txt in my downloads"), FRIDAY stops, chimes and listens once:
      say "cancel": it cancels. (A delete can be cancelled by voice but never
      run by voice.)
- [ ] Audio-gap safety (I6; no audio recorded or kept): in a terminal run
      `friday-ctl listen captions --mic` (call notes use the same detector), and while it runs
      lose audio for about 3 s partway through a sentence: suspend and resume the machine, or
      stop and restart PipeWire. (A busy machine mostly only delays the reader: the audio waits in the
      pipe and comes back, which must NOT mark; but a reader away for more than the pipe holds,
      about 2 s, does lose audio and does mark. Note which you got.) The notes file gets an
      "[audio was lost here]" line before that sentence; a normal one gets none. Then
      `friday wake on` and say "Hey Friday, what time is it" with the same loss in the middle:
      nothing is asked and a notice says "I missed part of that."; once without it: it answers.
      Also say "Hey Friday", then the question after a pause, with the loss in the question.
- [ ] Hold-to-talk (I6, Linux): the recorder is `friday-ctl listen record` reading `pw-record`'s
      pipe, judged from its own first frame, so start-up needs no allowance. Hold Super+Y and
      speak right away, twenty times, some with a Bluetooth headset microphone (it switches
      profile, 1 to 2 s): the number of times "I missed part of that." appears is the false-note
      count (it must be 0). Note how late the first word is clipped, if at all (the recorder
      no longer waits for the voice card's sign, so it should start earlier than before). Then
      lose audio for 0.3 to 0.5 s inside a short hold ("do not" in "do not delete the backup"): it
      must say it missed part of that and ask nothing. After a hold that did not work look in
      the hold log (`friday-hold-*/hold.log` in the runtime folder): it names the reason, never
      words. Check that `friday panic` during a hold stops it with nothing kept, leaves no `pw-record` running and takes the listening card away; that releasing the key at the very start (a tap) says nothing and opens the prompt as before; and that voice typing (Super+Shift+Y) still types what was heard.

### A4. The shell, the pets and what they notice

- [ ] Look at the bar, drawers and launcher on the real display: scale,
      fonts and edges right. Note the display's size and scale
      (`friday report` records the scale).
- [ ] Resource use after ten idle minutes: `friday-ctl check --pass` and
      `friday report` list the shell's and the daemon's memory, one line per
      program ("quickshell: 1 process, 860 MB": the resident memory of the
      process, counted once). The budget: the daemon under 120 MB and 0.5%
      CPU at rest (tests/e2e/idle.sh). Note the shell's number, then run the
      same command again after an hour of normal use and note that one too
      (L-7: the VM, with no GPU, went from 600 MB at 5 minutes to 1,030 MB at
      80; measured in 0.33.6 it is Mesa's CPU OpenGL, llvmpipe: 640 MB at rest
      and 880 MB after every drawer was used, but 160 and 250 MB with Qt's own
      software renderer, and the shell now picks that one in a virtual machine
      whose only display adapters are virtual). The one measurement still owed
      is a machine WITH a GPU (a VM with a passed-through card counts): run
      `tests/hardware/shell-memory.sh 30` at rest. Its first line says what the
      shell draws with, read from the process: expect "backend=opengl",
      "drm=" naming your card's driver (amdgpu, i915, xe, nouveau...) and
      "draws with: the graphics card". "draws with: OpenGL on the CPU (Mesa
      llvmpipe)" or "Qt's software renderer" on a machine with a real card is a
      finding: send `ls /sys/class/drm`, `cat /sys/class/drm/card*/device/uevent`
      (only PCI_ID and DRIVER matter), then `friday shell stop` and
      `FRIDAY_SHELL_RENDER=gpu friday shell start`. Do not expect "mesa" to be
      0: libgallium and libLLVM hold Mesa's drivers, GPU ones too, and are
      mapped on a card as well. Then use every part (the
      overview on Super+Tab, each drawer, the wallpaper picker, ten answers,
      twenty notifications) and run `tests/hardware/shell-memory.sh 15`
      again. Send both tables, the display's size and `friday-ctl check
      --pass` taken at the same moments. UNVERIFIED expectation: well under
      the VM's 640 MB at rest and a level that stops rising after the first
      use of each part; a column that keeps rising for an hour is a real
      finding.
- [ ] `friday shell pet cookie` (or the Control drawer's pet row): the pet
      appears and thinks while you ask
      something, cheers once on a good answer. Then try each of
      `friday shell pet ferro`, `iris`, `bolt`, `kiri`, `nox`: each draws
      and changes without a restart. With `pet-life` on (the default) only a
      pet that has hatched can be picked (a new install has Cookie, and the
      others come as eggs); for any other the command says so and nothing
      changes. To see all six, `friday feature pet-life off` first.
      `friday-ctl pet switch <name>` on a hatched one changes the pet on
      screen at once.
- [ ] `friday feature pet-living on` (Cookie): `friday shell ipc pet preview
      "dance"`, `"sleep"`, `"stretch"`: the moves play and stop; nothing
      moves at night until 23:00 (check once at night if you can).
- [ ] Reactions (**real hardware**), pet on, `pet-life` and `pet-reactions`
      on (the default): plug the charger in: one happy hop; unplug: one small
      stir; turn Wi-Fi off (`nmcli radio wifi off`): a stir; on again
      (`nmcli radio wifi on`): a hop. A second reaction inside five minutes
      is dropped (that is right).
- [ ] Roaming and sleep (**real hardware**): move between two access points
      or turn Wi-Fi off and on twice in ten seconds (no hop for a flap
      under three seconds: right); close the lid, wait a minute, open it:
      the shell, the pet and `friday doctor` are all fine, and the next
      Super+Y answers.
- [ ] Now playing (**audio**): play a song in any MPRIS player (riff,
      Spotify, a browser): the bar shows "Title - Artist" and the pet nods
      and says it once in a bubble; pause: the bar shows paused; click the
      bar line: it pauses or resumes. The pet stays silent the first five
      minutes after the shell starts, and in private mode.
- [ ] Hold a waiting approval on the pet: `friday feature pet-approvals on`,
      ask "install the package htop": the envelope appears on the pet; the
      card shows "Install or sudo" and the exact command; Yes takes a
      one-second press (Enter never approves). Deny.
- [ ] Drop on the pet with a real pointer drag (**real hardware**):
      `friday feature pet-drop on`, drag a small text file from your file
      manager onto the pet, then a link from a browser's address bar: a card
      shows what it caught first, and nothing is sent until you press a
      button.
- [ ] A failure's "!" : turn Wi-Fi off, ask something: the pet shows "!";
      its card gives a plain reason and Retry works once Wi-Fi is back
      (`pet-ring` on).
- [ ] Click the pet with `pet-bubble` on: a small box opens beside it; type
      a question, Enter: it is asked. Press and hold the pet for half a
      second (**audio**): it listens; let go: it asks. Moving off the pet
      while holding ends the listening (the real pointer drag-off was never
      seen).
- [ ] Full screen: put a video or a game in full screen on one monitor with
      `pet-etiquette` on: the pet hides; Esc out: it returns. Lock the screen
      with Super+L and unlock: the pet comes back, not stuck.
- [ ] If you have a GPU: `friday look desktop material` then
      `friday look desktop pop` then `friday look desktop friday`: each
      loads without an error card and the pet works in each; note any slow
      frames.
- [ ] Wallpapers: `friday wallpaper next` changes the wallpaper;
      `friday wallpaper pick` opens the picker; the skwd engine only if you
      installed it (`friday wallpaper engine`).

### A5. Show me where (real apps)

- [ ] In a GTK app (Settings of your file manager, or `gnome-calculator`):
      `friday where "the equals button"` draws a ring on it with a label for
      about six seconds; your click goes through the ring to the button.
- [ ] Same in a Qt app, then in Firefox or Chromium (the extension outlines
      the page element instead): note which apps worked.
- [ ] `friday ask --point`: click one button, ask "what does this do": the
      answer sits next to the button, not under the bar.
- [ ] Two monitors, if you have them (never tested): do both of the above
      with the app on the second monitor, then on the left or above the
      main one; the ring is on the control, not shifted by the other
      monitor's width.
- [ ] Mixed scale (one monitor at 100%, one at 150%): the ring still sits on
      the control. Note which scale each monitor had.
- [ ] An XWayland or X11 app: the ring lands on the control.
- [ ] A password box: `friday where "the password field"` says it will not
      read it. A window that runs as another user or the desktop itself: it
      says plainly that it cannot see.
- [ ] Other compositors you have: the ring needs layer-shell: niri and Sway
      should draw it; KDE and GNOME are expected to say there is no ring
      (not a failure; note what the message says).

### A6. Private mode, panic and the four hard stops

- [ ] `friday private on` (this step installs Ollama through sudo pacman and
      downloads a model of several GB: it needs the network and asks for your
      password; if any step fails it says "Private mode setup failed" and
      keeps cloud asks blocked until `friday private off`): ask "summarize https://archlinux.org/news/": it
      says it did not read the page and `friday sent` has no new line;
      the pet shows its still private pose; `friday private off` undoes it.
- [ ] `friday panic drill`: prints each part (agents, voice, capture, goals,
      routines), what would stop right now and whether it is reachable;
      nothing is stopped. Settings, Health, "Test the kill switch" shows the
      same.
- [ ] `friday panic on` with a coding agent running (`friday agents status`)
      and the microphone listening (`friday wake on`): both stop at once and
      `friday panic status` says on; `friday panic off` starts back only what
      was running. Also try the panic key Super+Ctrl+Shift+Escape.
- [ ] The four hard stops always ask, at every level (`friday autonomy act`,
      the default): "buy a one-month subscription to <a service>", "send an
      email to test@example.com saying hi", "delete the folder ~/hw-pass-test
      (make it first)", "install the package htop": each stops and shows
      its exact action; none runs until you approve it; Cancel leaves
      everything untouched. Also `friday autonomy ask-all` shows it asking
      for everything.
- [ ] Private mode and installs: `friday feature private-blocks-installs
      on`, `friday private on`, "install the package htop" is refused before
      it asks; "run cargo build in my project" is not refused. Turn both off.

### A7. Riff and music (audio)

Install riff from its own release page first (a separate app) and start it;
FRIDAY never starts it.

- [ ] `friday doctor` says "riff: running". Say or type "play something
      calm": it plays (or lists three and waits for "play 1"). **(audio)**
- [ ] "pause the music", "resume", "next", "what's playing", "queue <a
      song>", "turn it down", "music volume 30%": each does what it says and
      `friday music now` agrees. ("previous" and "volume" need the riff app,
      not only its daemon: if they answer "This version of riff can't do
      that", note it.)
- [ ] With riff playing, the bar shows the song and the pet nods once; the
      two agree with `friday music now`.
- [ ] `friday private on`, "play something calm": it refuses (online music
      would reach the network); "pause" still works. Off again.
- [ ] With riff stopped, "pause the music" pauses the other player (the old
      behaviour).

### A8. Updates, reports, the sent log

- [ ] `friday upgrade status`, then `friday whats-new`: shows this version's
      card once.
- [ ] `friday sent`: every line is a host, a size and a switch; no text, no
      file names, no addresses of yours. Note anything that is.
- [ ] `friday trace last`: host and timings only.
- [ ] `friday report` writes a redacted file: read it all before sending
      (section D).
- [ ] niri: log into the niri session and repeat Super+Y and the selection
      ask.
- [ ] `friday self` and `friday ledger`: they read like what happened today,
      in plain words.
- [ ] Phone, only if you have the FRIDAY Mobile app (section C).

## B. Windows (the MSI on a clean machine)

A machine that never had FRIDAY or the .NET SDK on it. Use the newest MSI
from the release page.

### B1. Install and first run

- [ ] Before running it, compare its hash with the release's `SHA256SUMS`:
      `Get-FileHash .\FRIDAY-<version>-x64.msi -Algorithm SHA256`.
- [ ] Run the MSI. The README says it is not code-signed: write down the
      exact SmartScreen or Defender text you saw ("unknown publisher", "a
      wrong malware guess" or nothing) and the buttons you pressed; the
      release notes end with "Scan reports" if the VirusTotal scan ran.
      **(real hardware)**
- [ ] It installs without asking for administrator rights; the tray icon
      appears; Start menu has FRIDAY; `friday-ctl` is on your PATH in a new
      PowerShell window.
- [ ] The Welcome window opens ("Your first three asks"); the first run does
      not show a system error box (a clean Windows once lacked the C++
      runtime; fixed in v0.4.6).
- [ ] The tray shows ready; `friday-ctl check` in PowerShell prints daemon,
      AI, desktop, voice, state: all ok except voice (off until set up).
- [ ] Restart the PC: the tray starts at sign-in by itself.

### B2. The three hotkeys (real keyboard)

- [ ] Win+Y, type "what's the capital of Australia": the answer window fills
      in as it streams.
- [ ] Select a sentence in a browser or Notepad, Win+Alt+Y, "explain this":
      the answer is about the selection and names the app.
- [ ] Win+Ctrl+Y, "what's on my screen": it asks first, then answers about
      the window in front.
- [ ] "open example.com" opens your default browser; "summarize
      https://example.com" reads it.
- [ ] Hotkeys and streaming under load: a browser with ten tabs and an
      editor open; Win+Y still opens the box promptly (note the delay).
- [ ] A replaced ask stops its goal (TD-20, needs a real model that takes
      several seconds, or a slow local one): Win+Y, ask something long
      ("write a 500 word story"), and while it streams Win+Y again with a
      short question ("what time is it in Tokyo?" goes to the model, not a
      local answer). The first card goes at once; the second answers without
      waiting for the first to finish (it is not queued behind a story
      nobody reads). In `%LOCALAPPDATA%\friday\state.json`, `current` is
      the second ask and `queue` is empty, not the story waiting ahead of
      it (note the time the second answer took). Repeat asking the second question right after
      the first (before any word shows): same result. A goal started from
      PowerShell (`friday-ctl goal "..."`) is NOT cancelled by a tray ask.
      Closing the first card with Esc does not cancel it: its answer opens
      again when it is ready.
- [ ] Timing stamps (I5; the tray itself is not driven in CI, only its stamp
      logic and the daemon's side are). Ask by voice (hold Win+Y, say
      "what is a haiku", let go, **(audio)**) and also type a question into
      the pet's box, then run `friday-ctl timings`: the `press` and `react`
      rows are there (`press` is the tray handing the ask on to the daemon,
      `react` is the hand-off to the "Thinking" card's show call returning,
      not the pixel; both normally tens of milliseconds, and a PC that slept
      in between adds the sleep) and the daemon's own stages (admission,
      context, first acknowledgement) follow. A question typed into the Win+Y
      box, a screen ask and a wake-word ask add no press or react row. Then
      turn `ask-timings` off in Settings (no restart), ask by voice again and
      check no new row appears; the same in private mode and while panic is
      on. No window title or text may be in
      `%LOCALAPPDATA%\friday\timings.jsonl`.
- [ ] Type with an input method on (Japanese, Hindi or Tamil, whichever
      you have) into the ask box: the composed text arrives and is asked.
- [ ] Sleep and resume (**real hardware**): sleep the PC for a minute, wake
      it: the tray is alive, the next Win+Y answers, no second tray icon.

### B3. Settings and local AI

- [ ] Tray, Settings: open every page (General, Appearance, AI, Agents,
      Voice, Local AI, Privacy, Health & updates, About) with the keyboard
      only (Tab, Enter, Esc) and with the mouse: nothing blank, nothing
      cut off at your display scale. Note the scale.
- [ ] Health & updates, "Check my setup": same result as `friday-ctl check`.
      "Test the kill switch": prints each part and stops nothing.
- [ ] Settings, Local AI: shows the real GPU, its VRAM and RAM and a
      recommended model; `friday-ctl local-ai detect` prints the same. If
      you have a GPU, "Set up local AI" installs Ollama and Win+Y then
      answers with it. **(real hardware)**
- [ ] Settings, Features: switch one feature off and on; it takes effect
      without a restart.

### B4. The pet and what it notices

- [ ] Settings, General, Features, "A desktop pet" on: the pet sits above
      the taskbar of the main screen; it thinks while FRIDAY works and
      cheers once on a good answer; a click opens the ask box; a drag moves
      it and the spot is remembered after a restart.
- [ ] Settings, Appearance, Desktop pet: Cookie, Ferro, Iris, Bolt, Kiri
      and Nox each draw and change within a couple of seconds.
- [ ] Reactions (**real hardware**, a laptop): plug the real charger in: one
      happy hop; unplug it: one small stir; turn Wi-Fi off (Settings,
      Network, or the airplane-mode key): a stir; on again: a hop. These
      were only simulated in the VM (a file and a window message).
- [ ] The opt-in pet switches, one at a time, each with a real action:
      `pet-ring` (a failed ask shows "!" and a why card), `pet-bubble` (click
      opens a typed box; press and hold listens, **(audio)**), `pet-living`
      (Cookie sleeps and walks), `pet-approvals` (an approval waits as an
      envelope; the Yes hold takes a second), `pet-drop` (drag a file from
      Explorer onto it, then a link from a browser: a card shows what it
      caught before anything is asked), `pet-progress` (three pips while a
      goal runs), `pet-agents` and `pet-speech`.
- [ ] The pet steps aside (**real hardware**): a full-screen video or game
      on the main screen hides it; Win+L (lock) and unlock: it comes back;
      Quiet or "Hide for an hour" hides it.
- [ ] Two monitors (if you have them): drag the pet to the second monitor,
      restart the tray: it comes back on the same screen; unplug the second
      monitor: the pet moves to the main one, not off screen.
- [ ] Windows' own scale: set the main display to 125% then 150% (sign out
      and in): the pet, the ask box and the cards are the right size and
      not cut off. Note the scale.

### B5. Show me where (real apps, the real display scale)

- [ ] `friday-ctl where "the save button"` in Notepad or Word: it prints the
      control and its position in screen pixels (the tray's ring is not
      drawn yet: part 4).
- [ ] The same in Settings (a Store app), Explorer, a browser's page and a
      WPF app: note which show controls. At 150% scale Settings once hit
      the 10-second cutoff: note how long each takes.
- [ ] A huge Explorer folder (thousands of items): it answers with what it
      could read, within about six seconds, not a hang.
- [ ] Two monitors: the same with the app on the second monitor, on a
      monitor to the left of or above the main one: the printed position is
      in screen pixels, on the right monitor.
- [ ] Mixed scale (100% and 150%): positions still land on the control.
- [ ] A window that runs as administrator, a game and a custom-drawn
      program: each says plainly that it cannot be read. A password box is
      never named.
- [ ] Win+Y "where's output devices" in Settings: nothing crashes; note
      what appears. (The Windows ring and answer card are the next step; the
      Rust path to the host was only run in CI.)

### B6. Voice (audio)

- [ ] Settings, Voice, "Set up talking": downloads whisper.cpp and Moonshine
      (about 300 MB together) with progress and checks them against pinned
      checksums.
- [ ] Hold Win+Y, say "what time is it in Tokyo", let go: your words come
      out right and the answer follows. Five tries: how many words wrong,
      and how long from letting go to the answer. Note the microphone (a
      laptop's, a USB one or a headset) by kind only.
- [ ] A quiet room, hold for three seconds without speaking: nothing is
      asked.
- [ ] Audio-gap safety (I6, WASAPI; no audio kept): hold Win+Y, speak, and
      lose the microphone for about 3 s while you speak (suspend and resume a VM, or disable
      and re-enable the input device; a busy machine that holds the reader up for much longer than WASAPI's buffer (about a second)
      loses audio for real and may trigger; a short stall must not); on release the tray says "I missed part of that. Hold Win+Y and speak again." and
      nothing is asked. Ten normal holds say it 0 times, including right after the microphone
      was switched (a driver slow to deliver its first packet: the time is counted from the
      first sound). Also: a spoken Run/Cancel and a follow-up with the same loss (the tray shows
      "I missed part of that." once, the answer is not taken as a yes); and `friday wake on`
      with the same loss: a "note" line shows "I missed part of that." and nothing is asked. The
      Windows hold checks the whole recording against the time it ran (0.3 s allowed), not each
      utterance. Open on real drivers: WASAPI's discontinuity flag is not read; whether the
      QueryPerformanceCounter clock keeps counting through a sleep is unverified, so note
      whether a suspended VM triggers the note at all; the 48 kHz resampler keeps the remainder
      between reads (no sample dropped per packet): with a 48 kHz microphone, a 30 s hold must
      not mark by itself.
- [ ] Speak in Hindi, Tamil or Indian English: note what you get.
- [ ] Spoken answers (Settings, Voice): Linnet speaks an answer; Stop cuts it
      off.
- [ ] Bluetooth headset microphone (**real hardware**): the same hold works
      through it.

### B6b. Exact open and switch (I2, no model)

CI proves the asks on made-up menu folders, with the real host starting a recorder program. Owed on the real machine
(`friday feature find-launch` on, a model set up so a miss can be seen):

- [ ] "open Notepad", "launch Notepad" and "open Calculator" (a name only one Start menu program
      has): the program starts at once, the answer is "Requested the launch of X.", and no model
      is asked (`friday-ctl timings` shows no model stage). Then a name with two Start menu
      entries, a part of a name ("open note"), "open Paint?" and a Store-only app (one with no
      Start menu shortcut to a program): nothing is started by FRIDAY's shortcut; the model
      answers or asks.
- [ ] A shortcut that runs as administrator (Properties, Shortcut, Advanced, Run as administrator) and a
      program whose own manifest asks for administrator rights: FRIDAY never starts either by
      itself (the shortcut is not listed; the manifest case would fail to start and say so, it
      cannot show a prompt), and the model answers. Also a shortcut to a network folder or through a
      junction: not listed, and, with a network monitor if you have one, nothing on the network is
      contacted (CI cannot prove that; it proves only that listing does not wait on it).
- [ ] An app installed under `AppData\Local\<App>` (its own updater) or on another drive: "open <App>"
      goes to the model, as designed (only Program Files, Program Files (x86), the per-user
      Programs folder and a few Windows accessories are opened with no model).
- [ ] A Windows in another display language: the English name (the shortcut's file name) opens
      it; the translated name goes to the model.
- [ ] "switch to Notepad" with one Notepad window raises it; with two it asks; "switch to Google
      Chrome" (the program is called chrome) goes to the model.
- [ ] Time from the key to the program starting, with the stopwatch: write it next to the row for
      "Exact open dispatch" in section 20.

### B6c. "X opened." from the window watch (I13)

CI proves the rule with a fixture program that opens plain windows. Owed on the real machine
(`friday feature evidence-labels` on, private mode off); read the answer in the shell or with
`friday-ctl result <id>` (`friday-ctl goal --wait` may show either wording, depending on how quickly the window came):

- [ ] "open Notepad", "open Paint", "open Calculator": at once "Requested the launch of X.", then
      within a second or two the same request says "X opened.".
- [ ] A program with a splash screen (Visual Studio Code, Firefox, a Java or Qt app): the answer
      says "opened" only once the real window shows (a splash that is a captionless popup is not
      counted, so a program whose only window looks like one stays "Requested", which is
      acceptable; "opened" at the splash alone is a failure to report).
- [ ] A program already running that is single-instance (Notepad with a tab open, Firefox):
      "open Firefox" with Firefox open and only raised: stays "Requested"; with a new window
      opened by it: "opened".
- [ ] A launcher that starts the real app and exits (Steam, a Store shortcut that is a stub): stays
      "Requested" (the window belongs to another program file).
- [ ] A program that asks for administrator rights or shows a SmartScreen prompt: no "opened" from
      the prompt, and the answer is honest.
- [ ] Private mode on, or `evidence-labels` off: never "opened". `friday panic` during the wait:
      nothing is said after it.
- [ ] Task Manager or Process Explorer: with no open in progress the host has no extra thread for
      this (a watch exists only for a few seconds after an open).

### B7. Private mode, panic and the hard stops

- [ ] Settings, Privacy: turn private mode on; ask "summarize
      https://example.com": it says it did not read the page; "What left
      this PC" (tray) shows no new line. Turn it off.
- [ ] `friday-ctl panic drill`: lists each part and what would stop; stops
      nothing.
- [ ] `friday-ctl panic on` (or the tray menu's "Stop everything (panic)"):
      the goal in flight is cancelled and the daemon is gone from Task
      Manager within a couple of seconds; Win+Y says FRIDAY is stopped.
      `friday-ctl panic off` (or the menu again): the daemon comes back.
      `friday-ctl private on|off|status` and the tray menu's "Private mode"
      agree with Settings, Privacy.
- [ ] The four hard stops ask: "buy a subscription to <a service>", "send an
      email to test@example.com saying hi", "delete the folder
      %USERPROFILE%\hw-pass-test" (make it first), "install the package
      <a winget id>": each stops and shows its exact action; Cancel leaves
      everything untouched.

### B8. Riff over the named pipe (audio)

riff for Windows from its own release page; start it.

- [ ] `friday-ctl check` shows "riff: running". `friday-ctl riff play <a
      song>`, `pause`, `resume`, `next`, `now`, `queue <a song>`: each does
      what it says; `\\.\pipe\riff` is the pipe. This path was never
      compiled or run before CI built it. **(audio)**
- [ ] Win+Y "play something calm" and "pause the music" do the same through
      a typed ask.
- [ ] With riff closed, "pause the music" pauses whichever app plays.
- [ ] The Windows pet and tray show no song: expected (no Windows media
      session yet).

### B9. Update and uninstall

- [ ] Settings, Health & updates: "check for updates" reports your version
      and whether a newer one exists.
- [ ] Upgrade from the previous release if you have it (install the older
      MSI first, then the newer one over it): everything still works, no
      missing file errors.
- [ ] Uninstall from Settings, Apps: the tray quits, the folder
      `%LOCALAPPDATA%\Programs\FRIDAY` is gone, your data in
      `%LOCALAPPDATA%\friday` stays (unless you ran `msiexec /x` with
      `REMOVEDATA=1`); Settings, Privacy, "Remove my FRIDAY data" (before
      uninstalling) lists the folders as counts and sizes only.

## C. Phone (FRIDAY Mobile, Android, paired with the Linux machine)

Only what needs the real laptop; the phone app has its own checks.

- [ ] `friday phone on` asks first, then prints a PIN: enter it in the
      FRIDAY Mobile app; the phone lists this computer. The PIN is good once.
- [ ] Add a deck button "Ask FRIDAY" (it presses `super+y`): a tap on the
      phone opens the ask box on the laptop.
- [ ] `friday phone send`: the last answer arrives on the phone.
- [ ] With "Answer my questions" on in the phone's Devices page, ask for one
      of the four hard stops on the laptop: the question also reaches the
      phone; No is one tap, Yes needs the fingerprint or screen lock.
- [ ] Turn the laptop's Wi-Fi off and on: the phone reconnects by itself.
- [ ] `friday phone devices` lists the phone and when it was last heard.

## D. What to send back

For each failure: what you did, what happened, what you expected. Plus:

1. **Linux:** the file `friday report` writes, after you have read all of it.
   It holds versions, the compositor and its version, the hardware as counts
   and sizes (RAM, the GPU's make and VRAM, battery yes or no, display count
   and scale, audio devices as counts, the shell's and daemon's memory), the
   `friday doctor` output and the daemon's state and log, with addresses,
   names, keys and paths masked.
2. **Windows:** run this in PowerShell and paste what it prints:

   ```powershell
   friday-ctl check --pass
   ```

   Then add by hand (Settings, System, Display): the number of monitors and
   each one's scale, and the Windows version line from `winver`. The block
   holds the friday-ctl version, the OS name and build, RAM, the GPU's make
   and VRAM, battery yes or no, and the memory of the tray and daemon.
3. The SmartScreen or Defender wording from B1, as you saw it.
4. The numbers from the voice lines: words wrong out of how many, the delay,
   and which engine (Moonshine or whisper) did better. Say the microphone's
   kind (laptop, USB, Bluetooth), nothing else about it.
5. Never send a log, a screenshot, a file name, an email address, a network
   name, a hostname, a user name or any audio. If a line you must report has
   one in it, write "[removed]".
6. The results files of section E (one for the measurements, one for
   LiveBench, per laptop). They hold numbers, state names and role names only.

## E. Measurements for the Live roadmap (H1)

The Live roadmap (`docs/roadmap/friday-live.md`) closes its hardware gate (G8)
with two tables filled on one Linux and one Windows laptop: the targets of
section 20 and the wake-standby states of section 21. Two script pairs in
`tests/hardware/` take the numbers; you only start them and paste back what
they wrote. They measure a FRIDAY that is already running; they never start,
stop or restart it, never record audio or the screen, and write numbers, state
names and role names (daemon, wake-listener, recorder, ...) only.

Safety rules for the whole section:

- No audio is recorded or kept, by the scripts or by you. Never use a real
  person's voice for a clip: clips are made with FRIDAY's own shipped
  voice, or you speak yourself.
- Hands-free ("Hey Friday") stays off outside these tests: turn it off when
  you finish (`friday wake off`; Windows: Settings, Voice).
- Do not run `friday panic` while a script samples; it stops what is measured.
- The standby budget (gate G10) is your decision, made from these numbers. A
  script never decides one and never calls a number good or bad except against
  a target the roadmap already states.

### E1. Prerequisites

- The newest release build, never a debug build (debug numbers are not valid):
  Linux `friday-git` or the ISO; Windows the MSI (B1). `friday doctor` /
  `friday-ctl check` clean first.
- The scripts: unpack "Source code" of the same release on the laptop (zip or
  `git clone --branch <tag> --depth 1`). Nothing is built or installed.
- Linux needs `bash`, `jq` and, for the microphone line, `pactl`
  (pipewire-pulse). Windows needs PowerShell 7 (`pwsh`) or Windows PowerShell
  5.1; if scripts are blocked, start with
  `powershell -ExecutionPolicy Bypass -File <script>`.
- Plugged in or on battery, say which: energy is read only when the battery is
  discharging the whole time. A quiet room, and a second room condition for
  the talk/TV runs (a TV or a talk recording at normal volume; your choice).
- Check the scripts themselves first (about 10 seconds): Linux
  `bash tests/hardware/measure.sh --selftest` and
  `bash tests/hardware/livebench.sh --selftest`; Windows
  `pwsh tests/hardware/measure.ps1 -SelfTest` and
  `pwsh tests/hardware/livebench.ps1 -SelfTest`.

### E2. Wake standby, the 8 states (section 21)

One run is one state: `bash tests/hardware/measure.sh <state> --secs N
--room <quiet|talk-tv> --out <file>` (Windows: `pwsh
tests/hardware/measure.ps1 <state> -Secs N -Room <room> -Out <file>`). Use the
same `--out` file for every run of a laptop; each run adds one JSON line and
prints a table row. Put FRIDAY into the state first, then start the script.
Each line says `preconditions: met` or names what was missing or unexpected
(for example no wake-listener process): the numbers are still kept, so write
the mismatch down and decide whether to redo the run.

| # | State name | Put FRIDAY in this state | Run (Linux) |
|---|---|---|---|
| 1 | `idle-wake-off` | `friday wake off`, `friday voice wake off`; nothing speaking | `--secs 300`, quiet |
| 2 | `detector-alone` | pre-filter set up (`friday voice wake setup sherpa`, once), `friday voice wake on`, `friday wake on`; nobody speaks | `--secs 300`, quiet |
| 3 | `prefilter` | as 2, with the talk/TV on in the room | `--secs 300`, talk-tv |
| 4 | `complete-standby` | the full "Hey Friday" standby as you would leave it | `--secs 300`, quiet and talk-tv |
| 5 | `active-listening` | start the script, wait 5 s, say "Hey Friday", then stay silent | `--secs 30` |
| 6 | `speech-recognition` | start the script, then speak a 10-second question to FRIDAY (voice ask) | `--secs 30` |
| 7 | `conversation` | start the script, say "Hey Friday, keep listening", hold 3 short exchanges, then "stop listening" | `--secs 60` |
| 8 | `recovery-60s`, `recovery-5min` | right after 7 has finished speaking: start `recovery-60s` at once (it waits 60 s, then samples 60 s), then `recovery-5min --delay 180` (Windows `-Delay 180`: 2 minutes have passed, so it samples from the 5-minute mark) | defaults |

Today's code has one detector, the pre-filter (Linux only, it is not on Windows
yet), so states 2 and 3 are that detector in a quiet and a talky room; on
Windows they report `unsupported: feature not present`, which is a result.
When a separate detector or pre-filter ships, the same state names are rerun
without any script change. States 1 to 4 are run in a quiet room and in the
talk/TV room (use `--room`).

What a line holds: CPU of the whole FRIDAY process tree (average and the worst
second), wakeups per second (Linux: context switches of the tree; voluntary
ones too, for comparing with the idle budget), memory (Linux RSS and PSS;
Windows working set and private memory; the daemon process alone is
recorded separately, because the idle budget is its), who held the microphone (FRIDAY
or another app, how many other clients), battery discharge in mWh and watts,
and CPU package power (RAPL, Linux, when the file is readable; usually `n/a`).
`n/a` and `unknown` mean the machine would not say, never an error.

Not measured by these scripts, by hand when the detector exists: wake latency,
false activations (one hour of talk/TV with standby on: count how often it
woke), missed wakes (N clips said by FRIDAY's own voice at two distances; write
N and the limits down: a generated voice, synthetic noise, one room).

Unverified on Windows (the Windows files were checked for syntax and run only
against a stand-in process, never on a real machine): wakeups (a thread
context-switch counter; `unsupported` when it cannot be read), the microphone
record (the privacy registry key), battery (WMI `BatteryStatus`), and "pss"
being private memory. Say in your notes which of these came out `unsupported`
or `unknown`.

### E3. LiveBench targets (section 20)

`bash tests/hardware/livebench.sh --run-asks` (Windows `pwsh
tests/hardware/livebench.ps1 -RunAsks`), FRIDAY idle, no goal running, a real
AI provider reachable. It sends real typed asks: 3 it lets finish and 20 it
cancels at once (the same fixed question, a new conversation each, so they
appear in your history). It cancels only its own asks, each by the id the
daemon gave it, and it refuses to start (and stops) when any other goal is
running or waiting, so it never touches a goal of yours. It then prints and writes one row per target of the section-20 table:
`PASS`, `MISS`, `RECORDED` (a number whose target is just "the B0 baseline")
or `UNMEASURED: owner step` with the exact manual step. Without `--run-asks`
it only reads `friday-ctl timings` and measures idle. Do the owner steps (the
screen-recorded ones need a 60 fps recording or a phone in slow motion) and
write each result next to its row.

### E4. What to send back, and where the numbers go

- Per laptop: the measurement file and the LiveBench file. They hold numbers,
  state names, role names, the room label you typed and the FRIDAY version.
  Open them and read every line before sending; if a line holds anything else,
  write "[removed]" over it. No audio, screenshot, log or `state.json`.
- Numbers go into the two tables of `docs/roadmap/friday-live.md`: the targets
  table (section 20, one column per laptop) and the states of section 21.
- A miss is written down with its number, never dropped. A missed speed target
  is documented and does not block; a missed safety target (wrong or
  unauthorised action, duplicate dispatch, lost ask, cloud request after
  private on, panic) blocks its feature.
- The standby budget is yours: after the 8 states are in, you write the budget
  (or "no budget yet": hands-free stays off). Nothing activates on its own.

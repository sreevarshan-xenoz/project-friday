#!/usr/bin/env bash
# `friday local-ai`: hardware detection (PCI display devices), budget presets and the model each
# gets, on fake /proc and /sys trees (FRIDAY_HW_ROOT), and the install with
# its downloads and services stubbed.
source "$(dirname "$0")/lib.sh"

F="$REPO_ROOT/packaging/linux/friday"
W="$WORK/localai"; S="$W/stub"
rm -rf "$W"; mkdir -p "$S" "$W/home"
export HOME="$W/home" XDG_CONFIG_HOME="" XDG_STATE_HOME="" PATH="$S:$PATH"

# machine <name> <ram_gb> <avx2 yes|no> [vendor [vram_mb]]: a fake hardware tree.
machine() {
  local r="$W/hw/$1"
  mkdir -p "$r/proc" "$r/sys/bus/pci/devices/0000:00:1f.0"
  echo 0x060100 >"$r/sys/bus/pci/devices/0000:00:1f.0/class"  # not a display device
  echo 0x8086 >"$r/sys/bus/pci/devices/0000:00:1f.0/vendor"
  printf 'MemTotal:       %d kB\nMemAvailable:   %d kB\n' $(($2 * 1024 * 1024)) $(($2 * 512 * 1024)) >"$r/proc/meminfo"
  local flags="fpu sse sse2"; [[ $3 == yes ]] && flags="$flags avx avx2"
  for i in 0 1 2 3 4 5 6 7; do printf 'processor\t: %d\nflags\t\t: %s\n\n' "$i" "$flags"; done >"$r/proc/cpuinfo"
  if [[ -n "${4:-}" ]]; then
    local dev="$r/sys/bus/pci/devices/0000:01:00.0"
    mkdir -p "$dev"
    echo 0x030000 >"$dev/class"
    echo "$4" >"$dev/vendor"
    [[ -n "${5:-}" ]] && echo $(($5 * 1024 * 1024)) >"$dev/mem_info_vram_total"
  fi
  echo "$r"
}
presets() { FRIDAY_HW_ROOT="$1" FRIDAY_DISK_FREE_MB="${2:-100000}" bash "$F" local-ai presets; }
# field <presets output> <preset id> <field number>
field() { awk -F'|' -v id="$2" -v n="$3" '$1 == id { print $n }' <<<"$1"; }

echo "detection"
hw=$(machine amd16 16 yes 0x1002 8192)
d=$(FRIDAY_HW_ROOT="$hw" FRIDAY_DISK_FREE_MB=50000 bash "$F" local-ai detect)
contains "RAM in MB" "$d" "ram_mb=16384"
contains "an AMD GPU" "$d" "gpu=amd"
contains "AMD VRAM from sysfs" "$d" "vram_mb=8192"
contains "AMD with its own VRAM is discrete" "$d" "gpu_discrete=yes"
contains "CPU threads" "$d" "cpu_threads=8"
contains "AVX2" "$d" "avx2=yes"
contains "free disk" "$d" "disk_free_mb=50000"
hw_nv=$(machine nvidia16 16 yes 0x10de)
# No NVIDIA driver here, even on a computer that has one (its nvidia-smi would answer).
nosmi() { printf '#!/bin/sh\nexit 127\n' >"$S/nvidia-smi"; chmod +x "$S/nvidia-smi"; }
nosmi
d=$(FRIDAY_HW_ROOT="$hw_nv" bash "$F" local-ai detect)
contains "NVIDIA without its driver: VRAM unknown" "$d" "vram_mb=unknown"
printf '#!/bin/sh\necho "NVIDIA-SMI has failed" >&2; exit 9\n' >"$S/nvidia-smi"; chmod +x "$S/nvidia-smi"
d=$(FRIDAY_HW_ROOT="$hw_nv" bash "$F" local-ai detect)
contains "nvidia-smi failing (no driver) is not an error" "$d" "vram_mb=unknown"
printf '#!/bin/sh\necho "Unable to determine the device handle for GPU0000:01:00.0: Unknown Error"\n' >"$S/nvidia-smi"
d=$(FRIDAY_HW_ROOT="$hw_nv" bash "$F" local-ai detect)
contains "a lost card's error text is not its memory" "$d" "vram_mb=unknown"
printf '#!/bin/sh\necho 4096\n' >"$S/nvidia-smi"
d=$(FRIDAY_HW_ROOT="$hw_nv" bash "$F" local-ai detect)
contains "NVIDIA VRAM from nvidia-smi" "$d" "vram_mb=4096"
nosmi
hw_none=$(machine none8 8 yes)
contains "no GPU (a non-display PCI device doesn't count)" "$(FRIDAY_HW_ROOT="$hw_none" bash "$F" local-ai detect)" "gpu=none"

echo "presets"
p=$(presets "$hw")
[[ "$(field "$p" gpu 4)" == gemma3:4b ]] && pass "8 GB VRAM: the GPU preset runs gemma3:4b" || fail "GPU preset: $(field "$p" gpu 4)"
[[ "$(field "$p" gpu 7)" == 1 ]] && pass "the GPU preset is fast" || fail "GPU preset not marked fast"
[[ "$(field "$p" most 4)" == gemma3:12b ]] && pass "16 GB, Most (12 GB): gemma3:12b" || fail "Most: $(field "$p" most 4)"
[[ "$(field "$p" most 6)" == 1 ]] && pass "gemma3:12b sees screenshots" || fail "gemma3:12b not vision"
[[ "$(field "$p" light 4)" == qwen3:4b && "$(field "$p" light 6)" == 0 ]] && pass "Light is text only (qwen3:4b)" || fail "Light: $(field "$p" light 4) vision=$(field "$p" light 6)"

hw_small=$(machine small1 1 yes)
p=$(presets "$hw_small")
[[ -z "$(field "$p" balanced 4)" ]] && pass "1 GB, Balanced (512 MB): no model" || fail "1 GB Balanced got $(field "$p" balanced 4)"
contains "too little memory is said in words" "$(field "$p" balanced 9)" "too little memory"
[[ "$(field "$p" most 4)" == "" ]] && pass "1 GB, Most (768 MB): still too little" || fail "1 GB Most got $(field "$p" most 4)"
hw_two=$(machine small2 2 yes)
p=$(presets "$hw_two")
[[ "$(field "$p" balanced 4)" == qwen3:0.6b && "$(field "$p" balanced 6)" == 0 ]] && pass "2 GB, Balanced (1 GB): the Tiny model (qwen3:0.6b), text only" || fail "2 GB Balanced got $(field "$p" balanced 4)"
[[ -z "$(field "$p" light 4)" ]] && pass "2 GB, Light (512 MB): still none" || fail "2 GB Light got $(field "$p" light 4)"

p=$(presets "$hw_nv")
[[ -z "$(field "$p" gpu 1)" ]] && pass "NVIDIA, VRAM unknown: no GPU preset" || fail "a GPU preset without known VRAM"
contains "and the summary says why" "$(FRIDAY_HW_ROOT="$hw_nv" bash "$F" local-ai summary)" "NVIDIA driver is installed"

p=$(presets "$hw" 1500)
[[ "$(field "$p" most 8)" == 0 ]] && pass "not enough disk: the preset is unavailable" || fail "Most available with 1.5 GB free"
contains "and says why" "$(field "$p" most 9)" "disk"

echo "each engine's own models"
hw_3=$(machine small4 4 yes)
pl=$(FRIDAY_HW_ROOT="$hw_3" FRIDAY_DISK_FREE_MB=100000 bash "$F" local-ai presets llamacpp)
po=$(FRIDAY_HW_ROOT="$hw_3" FRIDAY_DISK_FREE_MB=100000 bash "$F" local-ai presets ollama)
[[ "$(field "$pl" most 4)" == lfm3-vl:2b ]] && pass "4 GB on llama.cpp: a small model that sees screenshots (LFM3-VL 2B)" || fail "4 GB llama.cpp Most: $(field "$pl" most 4)"
[[ "$(field "$po" most 4)" == qwen3:1.7b ]] && pass "4 GB on Ollama: a model from Ollama's library" || fail "4 GB Ollama Most: $(field "$po" most 4)"
[[ "$(field "$po" light 4)" == qwen3:0.6b ]] && pass "4 GB, Light (1 GB): the Tiny model, so a low-memory computer still gets local AI" || fail "4 GB Ollama Light: $(field "$po" light 4)"
[[ "$(field "$pl" light 4)" == qwen3:0.6b ]] && pass "and on llama.cpp too" || fail "4 GB llama.cpp Light: $(field "$pl" light 4)"
mo=$(bash "$F" local-ai models ollama); ml=$(bash "$F" local-ai models llamacpp)
[[ "$mo" != *lfm3* && "$mo" == *"qwen3:1.7b|"* && "$mo" == *"gemma3:27b|"* ]] && pass "Ollama lists only models in its library" || fail "Ollama models: $mo"
[[ "$ml" == *"lfm3-vl:2b|2304|1243|1"* && "$ml" != *"qwen3:1.7b|"* && "$ml" == *"gemma3:4b|"* ]] && pass "llama.cpp lists its GGUF models, the small LFM3 one first" || fail "llama.cpp models: $ml"

hw_old=$(machine old8 8 no)
contains "no AVX2 and no GPU: very slow" "$(FRIDAY_HW_ROOT="$hw_old" bash "$F" local-ai summary)" "very slow"
contains "summary: memory, GPU and its memory, threads" "$(FRIDAY_HW_ROOT="$hw" bash "$F" local-ai summary)" "16 GB memory, AMD GPU 8 GB, 8 threads"

echo "install"
LOG="$W/calls.log"; : >"$LOG"
for c in ollama systemctl notify-send; do
  printf '#!/bin/sh\necho "%s $*" >>"%s"\n' "$c" "$LOG" >"$S/$c"
done
# curl: health checks succeed; a download writes a file that isn't the real one.
cat >"$S/curl" <<STUB
#!/bin/bash
echo "curl \$*" >>"$LOG"
all="\$*"
out=""; while (( \$# )); do [[ \$1 == -o ]] && { out=\$2; shift; }; shift; done
[[ -n "\$out" ]] && { [[ \$out == /dev/null ]] || echo "not the model" >"\$out"; }
# The timed answer of the benchmark: 64 tokens.
[[ \$all == *chat/completions* && -z "\$out" ]] && echo '{"usage":{"completion_tokens":64}}'
exit 0
STUB
chmod +x "$S"/*
CONF="$HOME/.config/friday/local-ai.conf" ENV="$HOME/.config/friday/friday.env"
mkdir -p "$HOME/.config/friday"
printf 'engine=ollama\nbudget_mb=6144\nstate=pending\n' >"$CONF"
(umask 077; printf 'GEMINI_API_KEY=k\nLLAMACPP_MODEL=old\n' >"$ENV")
if FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --first-login >"$W/out" 2>&1; then pass "Ollama install succeeds"
else fail "Ollama install failed: $(tail -3 "$W/out")"; fi
contains "pulls the model the budget fits (6 GB: gemma3:4b)" "$(cat "$LOG")" "ollama pull gemma3:4b"
envf=$(cat "$ENV")
contains "keeps the other keys" "$envf" "GEMINI_API_KEY=k"
contains "points FRIDAY at Ollama" "$envf" "LLAMACPP_BASE_URL=http://127.0.0.1:11434/v1"
contains "names the model" "$envf" "LLAMACPP_MODEL=gemma3:4b"
contains "it sees screenshots" "$envf" "LLAMACPP_VISION=1"
contains "a 4B model backs up cloud (auto)" "$envf" "FRIDAY_LOCAL_FIRST=0"
[[ $(grep -c '^LLAMACPP_MODEL=' "$ENV") == 1 ]] && pass "replaces the old model line" || fail "two LLAMACPP_MODEL lines"
[[ "$(stat -c %a "$ENV")" == 600 ]] && pass "friday.env stays private (0600)" || fail "friday.env is $(stat -c %a "$ENV")"
contains "state is ready" "$(cat "$CONF")" "state=ready"
contains "restarts the daemon" "$(cat "$LOG")" "systemctl --user restart friday-linux-daemon"
contains "says local AI is on, and that it sees screenshots" "$(cat "$LOG")" "sees screenshots"
: >"$LOG"
FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --first-login >/dev/null 2>&1
[[ ! -s "$LOG" ]] && pass "first login with the model ready does nothing" || fail "first login re-ran: $(head -2 "$LOG")"
contains "status names the model" "$(bash "$F" local-ai status)" "gemma3:4b"
contains "status says cloud answers first" "$(bash "$F" local-ai status)" "cloud answers first while online"
: >"$LOG"
contains "order local: the local model answers first" "$(bash "$F" local-ai order local)" "gemma3:4b answers first"
contains "and it's written for the daemon" "$(cat "$ENV")" "FRIDAY_LOCAL_FIRST=1"
[[ $(grep -c '^FRIDAY_LOCAL_FIRST=' "$ENV") == 1 ]] && pass "one FRIDAY_LOCAL_FIRST line" || fail "duplicate FRIDAY_LOCAL_FIRST lines"
contains "and the daemon restarts" "$(cat "$LOG")" "systemctl --user restart friday-linux-daemon"
bash "$F" local-ai order cloud >/dev/null
contains "order cloud" "$(cat "$ENV")" "FRIDAY_LOCAL_FIRST=0"
bash "$F" local-ai order auto >/dev/null
refuse "an unknown order is refused" bash "$F" local-ai order sometimes
p=$(presets "$hw")
contains "presets: gemma3:12b answers first" "$(field "$p" most 9)" "answers first"
contains "presets: a 4B model backs up cloud" "$(field "$p" gpu 9)" "backs up cloud"

echo "speed (Auto)"
: >"$LOG"
printf 'engine=ollama\nbudget_mb=10240\nstate=pending\n' >"$CONF"
FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --first-login >"$W/out" 2>&1
contains "install times the model" "$(cat "$LOG")" "chat/completions"
tps=$(sed -n 's/^speed_tps=//p' "$CONF")
[[ "$tps" =~ ^[0-9]+$ ]] && (( tps > 0 )) && pass "and saves its speed ($tps tokens a second)" || fail "no speed saved: '$tps'"
contains "a fast 12B model answers first" "$(cat "$ENV")" "FRIDAY_LOCAL_FIRST=1"
contains "status shows the speed" "$(bash "$F" local-ai status)" "tokens a second"
sed -i 's/^speed_tps=.*/speed_tps=4/' "$CONF"
bash "$F" local-ai order auto >/dev/null
contains "a slow 12B model (4 tokens a second) backs up cloud" "$(cat "$ENV")" "FRIDAY_LOCAL_FIRST=0"
bash "$F" local-ai order local >/dev/null
contains "Local first still wins over speed" "$(cat "$ENV")" "FRIDAY_LOCAL_FIRST=1"
bash "$F" local-ai order auto >/dev/null
: >"$LOG"
contains "bench measures again" "$(bash "$F" local-ai bench)" "Speed: about"
contains "and the fast speed puts it first again" "$(cat "$ENV")" "FRIDAY_LOCAL_FIRST=1"

: >"$LOG"; cp "$ENV" "$W/env.before"
printf 'engine=llamacpp\nbudget_mb=3000\nstate=pending\n' >"$CONF"
if FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --first-login >"$W/out" 2>&1; then fail "a bad download counted as installed"
else pass "llama.cpp: a download that fails its checksum fails the install"; fi
contains "state is failed" "$(cat "$CONF")" "state=failed"
contains "the reason names the checksum" "$(cat "$CONF")" "checksum"
[[ "$(cat "$ENV")" == "$(cat "$W/env.before")" ]] && pass "friday.env is untouched" || fail "friday.env changed after a failed install"
contains "the failure is a notification" "$(cat "$LOG")" "notify-send"
contains "llama.cpp: the GPU build for a machine with a GPU" "$(cat "$LOG")" "ubuntu-vulkan-x64"

: >"$LOG"
printf 'engine=ollama\nbudget_mb=6144\nstate=installing\n' >"$CONF"
FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --first-login >/dev/null 2>&1
contains "a download a reboot cut short resumes at the next login" "$(cat "$LOG")" "ollama pull gemma3:4b"
rm -f "$CONF"; : >"$LOG"
if FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --engine ollama --budget 4096 >"$W/out" 2>&1; then pass "install with no settings file yet works"
else fail "install with no settings file failed: $(tail -2 "$W/out")"; fi

printf 'engine=ollama\nbudget_mb=1000\nstate=pending\n' >"$CONF"
FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --first-login >/dev/null 2>&1
contains "too little memory: failed, in words" "$(cat "$CONF")" "too little memory"

echo "a model picked by name"
: >"$LOG"
printf 'engine=ollama\nbudget_mb=6144\nmodel=qwen3:4b\nstate=pending\n' >"$CONF"
FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --first-login >/dev/null 2>&1
contains "first login installs the model picked in the installer" "$(cat "$LOG")" "ollama pull qwen3:4b"
: >"$LOG"
printf 'engine=ollama\nbudget_mb=6144\nmodel=lfm3-vl:2b\nstate=pending\n' >"$CONF"
FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --first-login >/dev/null 2>&1
contains "a saved model the engine doesn't have: the budget picks" "$(cat "$LOG")" "ollama pull gemma3:4b"
out=$(FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install --engine ollama --budget 6144 --model lfm3-vl:2b 2>&1 || true)
contains "--model the engine doesn't have is refused, with the ones it has" "$out" "isn't a model FRIDAY sets up on ollama"

echo "packages per GPU"
[[ "$(FRIDAY_HW_ROOT="$hw_nv" bash "$F" local-ai packages ollama)" == ollama-cuda ]] && pass "NVIDIA: ollama-cuda" || fail "NVIDIA Ollama package"
[[ "$(FRIDAY_HW_ROOT="$hw" bash "$F" local-ai packages ollama)" == ollama-vulkan ]] && pass "AMD: ollama-vulkan" || fail "AMD Ollama package"
[[ "$(FRIDAY_HW_ROOT="$hw_none" bash "$F" local-ai packages ollama)" == ollama ]] && pass "no GPU: ollama" || fail "CPU Ollama package"
[[ "$(FRIDAY_HW_ROOT="$hw" bash "$F" local-ai packages llamacpp)" == "vulkan-icd-loader vulkan-radeon" ]] && pass "llama.cpp on AMD: Vulkan" || fail "llama.cpp AMD packages"
[[ -z "$(FRIDAY_HW_ROOT="$hw_none" bash "$F" local-ai packages llamacpp)" ]] && pass "llama.cpp with no GPU: nothing extra" || fail "llama.cpp CPU packages"

echo "download progress"
# Ollama's API says how far the download is; status shows it while it runs.
cat >"$S/friday-ctl" <<'STUB'
#!/bin/bash
[ "$1 $2" = "local-ai pull" ] || exit 0
echo "progress 10 300 3000"; echo "progress 100 3000 3000"; echo done
STUB
chmod +x "$S/friday-ctl"
printf 'engine=ollama\nbudget_mb=6144\nstate=pending\n' >"$CONF"; : >"$LOG"
FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install >/dev/null 2>&1
if grep -q "ollama pull" "$LOG"; then fail "progress: fell back to ollama pull"; else pass "progress: the model comes through Ollama's API"; fi
contains "progress: the last progress is kept" "$(cat "$CONF")" "progress=100 3000 3000"
sed -i 's/^state=.*/state=installing/; s/^progress=.*/progress=42 1536 3482/' "$CONF"
contains "progress: status shows how far" "$(bash "$F" local-ai status)" "42% (1.5 GB of 3.4 GB)"
printf '#!/bin/bash\n[ "$1 $2" = "local-ai pull" ] && exit 1\nexit 0\n' >"$S/friday-ctl"
printf 'engine=ollama\nbudget_mb=6144\nstate=pending\n' >"$CONF"; : >"$LOG"
FRIDAY_HW_ROOT="$hw" bash "$F" local-ai install >/dev/null 2>&1
contains "progress: an older friday-ctl falls back to ollama pull" "$(cat "$LOG")" "ollama pull gemma3:4b"
rm -f "$S/friday-ctl"

echo "engines already on this computer"
# friday-ctl local-ai engines: a running Ollama with two models, FRIDAY's llama.cpp with one file.
cat >"$S/friday-ctl" <<'STUB'
#!/bin/bash
[ "$1 $2" = "local-ai engines" ] || exit 0
if [ "${3:-}" = --json ]; then
  printf '%s\n' '[{"engine":"ollama","installed":true,"running":true,"base_url":"http://127.0.0.1:11434/v1","models":[{"name":"qwen3:4b","size_mb":2499,"vision":false},{"name":"gemma3:12b","size_mb":7800,"vision":true}]},{"engine":"llamacpp","installed":true,"running":false,"base_url":"http://127.0.0.1:8080/v1","models":[{"name":"Qwen3-4B-Q4_K_M.gguf","size_mb":2400,"vision":false}]}]'
else
  echo "Ollama: running, qwen3:4b (2.4 GB); gemma3:12b (7.6 GB, sees screenshots)"
  echo "llama.cpp: installed, not running, Qwen3-4B-Q4_K_M.gguf (2.3 GB)"
fi
STUB
chmod +x "$S/friday-ctl"
contains "status lists the engines already here" "$(bash "$F" local-ai status)" "Ollama: running, qwen3:4b"
: >"$LOG"
contains "use: a model Ollama already has, nothing downloaded" "$(bash "$F" local-ai use ollama gemma3:12b)" "nothing downloaded"
envf=$(cat "$ENV")
contains "use: points FRIDAY at Ollama" "$envf" "LLAMACPP_BASE_URL=http://127.0.0.1:11434/v1"
contains "use: names that model" "$envf" "LLAMACPP_MODEL=gemma3:12b"
contains "use: it sees screenshots" "$envf" "LLAMACPP_VISION=1"
contains "use: a 12B model answers first (auto)" "$envf" "FRIDAY_LOCAL_FIRST=1"
if grep -q "ollama pull" "$LOG"; then fail "use downloaded a model"; else pass "use downloads nothing"; fi
contains "use: the state says which" "$(cat "$CONF")" "model=gemma3:12b"
refuse "use: a model the engine doesn't have is refused" bash "$F" local-ai use ollama llama3:70b
refuse "use: an unknown engine is refused" bash "$F" local-ai use lmstudio x
mkdir -p "$HOME/.local/share/friday/llama.cpp/models"; : >"$HOME/.local/share/friday/llama.cpp/models/Qwen3-4B-Q4_K_M.gguf"
: >"$LOG"
contains "use: FRIDAY's own llama.cpp file" "$(FRIDAY_HW_ROOT="$hw_none" bash "$F" local-ai use llamacpp Qwen3-4B-Q4_K_M.gguf)" "nothing downloaded"
contains "use: llama.cpp serves that file" "$(cat "$HOME/.config/friday/llama.env")" "-m $HOME/.local/share/friday/llama.cpp/models/Qwen3-4B-Q4_K_M.gguf"
contains "use: and its server restarts" "$(cat "$LOG")" "systemctl --user restart friday-llama.service"
# The KV cache in 8 bits only where memory is short (switch: small-kv-cache).
FRIDAY_HW_ROOT="$hw_3" bash "$F" local-ai use llamacpp Qwen3-4B-Q4_K_M.gguf >/dev/null
contains "use: a 4 GB computer keeps the KV cache in 8 bits" "$(cat "$HOME/.config/friday/llama.env")" "--cache-type-k q8_0 --cache-type-v q8_0"
FRIDAY_HW_ROOT="$hw_none" bash "$F" local-ai use llamacpp Qwen3-4B-Q4_K_M.gguf >/dev/null
if grep -q "cache-type" "$HOME/.config/friday/llama.env"; then fail "use: an 8 GB computer got the 8-bit KV cache"; else pass "use: an 8 GB computer keeps the full KV cache"; fi
bash "$F" feature small-kv-cache off >/dev/null
FRIDAY_HW_ROOT="$hw_3" bash "$F" local-ai use llamacpp Qwen3-4B-Q4_K_M.gguf >/dev/null
if grep -q "cache-type" "$HOME/.config/friday/llama.env"; then fail "use: small-kv-cache off was ignored"; else pass "use: small-kv-cache off keeps the full KV cache"; fi
bash "$F" feature small-kv-cache on >/dev/null
contains "use: FRIDAY points at llama.cpp" "$(cat "$ENV")" "LLAMACPP_BASE_URL=http://127.0.0.1:8080/v1"
rm -f "$S/friday-ctl"

echo "setup-ai local"
printf '#!/bin/sh\necho "sudo $*" >>"%s"\n' "$LOG" >"$S/sudo"; chmod +x "$S/sudo"
rm -f "$CONF"; : >"$LOG"
if FRIDAY_HW_ROOT="$hw" bash "$F" setup-ai local --engine ollama --preset balanced >"$W/out" 2>&1; then pass "setup-ai local with flags succeeds"
else fail "setup-ai local failed: $(tail -3 "$W/out")"; fi
contains "describes the computer" "$(cat "$W/out")" "This computer: 16 GB memory, AMD GPU 8 GB"
contains "Balanced on 16 GB pulls gemma3:4b" "$(cat "$LOG")" "ollama pull gemma3:4b"
contains "Ollama already installed: no pacman" "$(grep -c pacman "$LOG" || true)" "0"
contains "starts Ollama's service" "$(cat "$LOG")" "sudo systemctl enable --now ollama"
contains "the choice is saved" "$(cat "$CONF")" "budget_mb=8192"
refuse "an unknown preset is refused" env FRIDAY_HW_ROOT="$hw_nv" bash "$F" setup-ai local --engine ollama --preset gpu

echo "graphics cards and their drivers"
# cards <name> [vendor:device:driver ...]: a fake PCI tree (driver "none" = nothing runs it).
cards() {
  local r="$W/gpu/$1" n=0 c dev; shift
  mkdir -p "$r/sys/bus/pci/devices/0000:00:1f.0" "$r/sys/bus/pci/drivers"
  echo 0x040300 >"$r/sys/bus/pci/devices/0000:00:1f.0/class"  # an NVIDIA card's sound part is no display
  echo 0x10de >"$r/sys/bus/pci/devices/0000:00:1f.0/vendor"; echo 0x228e >"$r/sys/bus/pci/devices/0000:00:1f.0/device"
  for c in "$@"; do
    n=$((n + 1)); dev="$r/sys/bus/pci/devices/0000:0$n:00.0"; mkdir -p "$dev"
    echo 0x030000 >"$dev/class"; echo "${c%%:*}" >"$dev/vendor"; c=${c#*:}; echo "${c%%:*}" >"$dev/device"
    if [[ ${c#*:} != none ]]; then mkdir -p "$r/sys/bus/pci/drivers/${c#*:}"; ln -s "../../drivers/${c#*:}" "$dev/driver"; fi
  done
  echo "$r"
}
# pacman: the `linux` kernel is installed, and no NVIDIA driver but the one FAKE_NV says.
cat >"$S/pacman" <<'EOF'
#!/bin/sh
case "$*" in
  "-Qq linux "*) printf '%s\n' ${FAKE_KERNEL:-linux}; exit 1 ;;  # the other names are not installed
  "-T NVIDIA-MODULE") [ -n "${FAKE_NV:-}" ] ;;
  *) exit 1 ;;
esac
EOF
chmod +x "$S/pacman"
gpu() { FRIDAY_HW_ROOT="$1" bash "$F" gpu "$2"; }
same() { [[ "$2" == "$3" ]] && pass "$1" || fail "$1: got '$2', want '$3'"; }
# The laptop of the first hardware report: Radeon graphics and an RTX 3060.
hybrid=$(cards hybrid 0x1002:0x1638:amdgpu 0x10de:0x2520:none)
same "Radeon and RTX 3060: both drivers, and prime-run" "$(gpu "$hybrid" packages)" "vulkan-radeon nvidia-open nvidia-utils nvidia-prime"
same "the same with only the LTS kernel" "$(FAKE_KERNEL=linux-lts gpu "$hybrid" packages)" "vulkan-radeon nvidia-open-lts nvidia-utils nvidia-prime"
same "a kernel Arch builds no module for" "$(FAKE_KERNEL="linux linux-zen" gpu "$hybrid" packages)" "vulkan-radeon nvidia-open-dkms linux-headers linux-zen-headers nvidia-utils nvidia-prime"
same "a newer card whose driver is already there is left alone" "$(FAKE_NV=1 gpu "$hybrid" packages)" "vulkan-radeon"
same "a card handed to a virtual machine is left alone" "$(gpu "$(cards vfio 0x8086:0x46a6:i915 0x10de:0x2520:vfio-pci)" packages)" "vulkan-intel"
same "a desktop RTX card alone" "$(gpu "$(cards rtx 0x10de:0x2684:nouveau)" packages)" "nvidia-open nvidia-utils"
same "a GTX 16 card has the open module" "$(gpu "$(cards gtx16 0x10de:0x2182:nouveau)" packages)" "nvidia-open nvidia-utils"
old=$(cards old 0x8086:0x3e9b:i915 0x10de:0x1c8d:nouveau)
same "a GTX 10 card stays on nouveau" "$(gpu "$old" packages)" "vulkan-intel vulkan-nouveau"
same "an older NVIDIA driver already there is left alone" "$(FAKE_NV=1 gpu "$old" packages)" "vulkan-intel"
same "Intel alone" "$(gpu "$(cards intel 0x8086:0x46a6:i915)" packages)" "vulkan-intel"
same "a virtual machine" "$(gpu "$(cards vm 0x1af4:0x1050:virtio-pci)" packages)" "vulkan-swrast"
same "no card at all" "$(gpu "$(cards nocard)" packages)" "vulkan-swrast"
if out=$(gpu "$hybrid" status); then fail "a card with no driver counted as fine"; else pass "a card with no driver is a problem"; fi
contains "it says which card" "$out" "NVIDIA card: no driver is running it"
contains "and the way out" "$out" "friday gpu repair"
nvok=$(cards nvok 0x1002:0x1638:amdgpu 0x10de:0x2520:nvidia)
printf '#!/bin/sh\nexit 9\n' >"$S/nvidia-smi"
if out=$(gpu "$nvok" status); then fail "a driver that doesn't answer counted as fine"; else contains "a loaded driver that doesn't answer is a problem" "$out" "does not answer"; fi
printf '#!/bin/sh\necho 6144\n' >"$S/nvidia-smi"
if out=$(gpu "$nvok" status); then contains "both cards running" "$out" "NVIDIA card: running on nvidia"; else fail "working cards counted as a problem: $out"; fi
nosmi
contains "friday doctor names the card with no driver" "$(FRIDAY_HW_ROOT="$hybrid" bash "$F" doctor 2>&1 </dev/null || true)" "NVIDIA card: no driver is running it"
inst="$REPO_ROOT/iso/friday/airootfs/root/installer"
g=$(grep -n 'pacstrap_with_retry /mnt "${gpu_pkgs\[@\]}"' "$inst" | cut -d: -f1); a=$(grep -n 'pacstrap_with_retry /mnt "${browser_pkgs\[@\]}"' "$inst" | cut -d: -f1)
[[ -n "$g" && -n "$a" && $g -lt $a ]] && pass "the installer puts the graphics drivers in before any app" || fail "the graphics drivers are not installed before the apps"

echo "what the desktop tells apps about NVIDIA"
if command -v lua >/dev/null 2>&1; then
  envs() { FRIDAY_PCI_DEVICES_PATH="$1/sys/bus/pci/devices" lua -e 'hl = { env = function(k, v) print(k .. "=" .. v) end, config = function() end }' "$REPO_ROOT/packaging/linux/hyprland/envs.lua"; }
  for m in "$hybrid" "$nvok" "$W/gpu/rtx"; do
    [[ "$(envs "$m")" != *GLX_VENDOR* ]] && pass "$(basename "$m"): NVIDIA's OpenGL is not forced" || fail "$(basename "$m"): NVIDIA's OpenGL is forced on every app"
  done
  contains "NVIDIA's driver on the only card: apps use it" "$(envs "$(cards nvonly 0x10de:0x2684:nvidia)")" "__GLX_VENDOR_LIBRARY_NAME=nvidia"
else skip "what the desktop tells apps (needs lua)"; fi
rm -f "$S/pacman"

finish

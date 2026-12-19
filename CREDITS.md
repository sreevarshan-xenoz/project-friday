# Credits

FRIDAY builds on other people's open-source work. Code ported into FRIDAY
keeps its upstream copyright header, and each port is listed here: the
project, its license, the files taken and the upstream commit.

## Ported into FRIDAY

Ideas (look and behaviour, written fresh for FRIDAY Shell):

| Source | License | What FRIDAY took |
|---|---|---|
| [caelestia-dots/shell](https://github.com/caelestia-dots/shell), [snowarch/iNiR](https://github.com/snowarch/iNiR), [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) | GPL-3.0 | the rail bar style: a slim column down the left edge, drawers beside it (`bar/RailBar.qml`) |
| [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) | GPL-3.0 | the bar's small tools: snip, colour picker, microphone (an idea, `bar/ToolButtons.qml`) |
| [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) | GPL-3.0 | the auto-hide bar: it slides off its edge until the pointer reaches it (an idea, `bar/Bar.qml`) |
| [Gakuseei/Ricelin](https://github.com/Gakuseei/Ricelin) | MIT | the keystone bar style: everything in one notch at the top's middle (`bar/Bar.qml`) |
| [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) | GPL-3.0 | CPU and memory readouts in the bar, warning lines at 90% and 95% (`bar/ResourcesChip.qml`, switch `bar-resources`) |
| [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) | GPL-3.0 | app icons in the workspaces (`bar/Workspaces.qml`, Look > Workspace icons) |
| [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) | GPL-3.0 | the dock: pinned and running apps, up when the pointer reaches the bottom edge (`desktop/Dock.qml`) |
| [Deepender25/Edge-Drop](https://github.com/Deepender25/Edge-Drop) | Apache-2.0 | the shelf on the screen edge: drop files or text to keep them (`desktop/Shelf.qml`) |
| [duxlabs-dev/dux-shell](https://github.com/duxlabs-dev/dux-shell), [43PR/dotfiles](https://github.com/43PR/dotfiles) | MIT | the orbit bar style: two floating pills, the middle left clear (an idea, `bar/Bar.qml`) |
| [Trendorin/yami](https://github.com/Trendorin/yami) | MIT | the statusline bar style: one slim line of segments along the bottom, like a terminal's (an idea, `bar/StatuslineBar.qml`) |
| [zDyant/HyprNova](https://github.com/zDyant/HyprNova), [natepayn3/Vitreus](https://github.com/natepayn3/Vitreus) | MIT | the glaze bar style: one floating glass bar with a lit rim (an idea, `bar/Bar.qml`) |
| [saatvik333/niri-dotfiles](https://github.com/saatvik333/niri-dotfiles), [noctalia-dev/noctalia-shell](https://github.com/noctalia-dev/noctalia-shell) | MIT | the blade bar style: a hairline that follows the workspace, sliders that slide open on hover (an idea, `bar/Bar.qml`, `bar/SlideControl.qml`) |
| [liixini/skwd-wall](https://github.com/liixini/skwd-wall) | MIT | the wallpaper fade: the old picture fades out over the new (an idea, `desktop/WallpaperFade.qml`) |
| [fyzugx/DEsk](https://github.com/fyzugx/DEsk) | MIT | the walnut palette: its paper and walnut colours (`common/Theme.qml`) |
| [caelestia-dots/shell](https://github.com/caelestia-dots/shell) | GPL-3.0 | the rose palette, from its default colour scheme (`common/Theme.qml`) |
| [noctalia-dev/noctalia-shell](https://github.com/noctalia-dev/noctalia-shell) | MIT | the nocturne palette, from its default "Noctalia" palette (`common/Theme.qml`) |
| [HyDE-Project/HyDE](https://github.com/HyDE-Project/HyDE), [Catppuccin](https://github.com/catppuccin/catppuccin) | GPL-3.0, MIT | the mauve palette: Catppuccin Mocha, HyDE's default theme (`common/Theme.qml`) |
| [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) | GPL-3.0 | the taskbar bar style, after its Windows-style "waffle" bar: apps and FRIDAY in the middle of a bottom bar (an idea, `bar/TaskbarBar.qml`) |

## Shipped alongside FRIDAY (unchanged, under their own licenses)

| Project | License | Where |
|---|---|---|
| [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) | GPL-3.0 | FRIDAY OS installer option, `iso/friday/airootfs/usr/share/friday/dots-hyprland` |
| [ii-p3drovfx](https://github.com/P3DROVFX/ii-p3drovfx) by P3DROVFX | GPL-3.0 | the FRIDAY Material desktop look: its Quickshell desktop (Material 3 Expressive), copied at commit `3cf4bfe78e67bce8415f65cfac3f4bf5ff582e5e` with small FRIDAY changes, `packaging/linux/material` (what changed: `FRIDAY-CHANGES.txt` beside it) |
| [ii-vynx](https://github.com/vaguesyntax/ii-vynx) by vaguesyntax | GPL-3.0 | the FRIDAY Material desktop look: ii-p3drovfx is a fork of it, so much of that desktop is its work |
| [illogical-impulse](https://github.com/end-4/dots-hyprland) by end-4 | GPL-3.0 | the FRIDAY Material desktop look: ii-vynx is based on it; the rounded-polygon shapes library inside is [end-4/rounded-polygon-qmljs](https://github.com/end-4/rounded-polygon-qmljs) (Apache-2.0, licence kept beside it) |
| [SekaiPop](https://github.com/Blapples/SekaiPop) by Blapples | GPL-3.0 | the FRIDAY Pop desktop look: its Quickshell desktop (keycap blocks, phone panels), copied at commit `da9f4f598d9b28cd3156513c1828feb65e48f1a3` with small FRIDAY changes, `packaging/linux/pop` (what changed: `FRIDAY-CHANGES.txt` beside it; the artwork and the character-unit theme names were left out or renamed) |
| [end-4/dots-hyprland](https://github.com/end-4/dots-hyprland) (Illogical Impulse), [pCtrade](https://github.com/pctrade), [P3DROVFX](https://github.com/P3DROVFX), [ilyamiro](https://github.com/ilyamiro) | GPL-3.0 | the FRIDAY Pop desktop look: SekaiPop is adapted from end-4's dots-hyprland and credits pCtrade (audio visualizers), p3dro (the Discord voice service, off here) and ilyamiro (the equalizer engine and the welcome screen's structure); the Hyprland pieces in `packaging/linux/pop/hypr` are adapted from end-4's config |
| [sreevarshan-xenoz/friday-wallpapers](https://github.com/sreevarshan-xenoz/friday-wallpapers) | CC0 | FRIDAY's own wallpapers: `friday wallpaper pack add` and `friday wallpaper get` download the files its manifest lists, onto the person's computer; none is shipped |
| [suzuha](https://github.com/MystiaFin/suzuha) by MystiaFin, and its framework [amane](https://github.com/MystiaFin/amane) (MIT) | suzuha: no licence (all rights reserved); amane: MIT | `friday look suzuha install`: the person's own computer downloads both from github.com at pinned commits (`packaging/linux/suzuha/suzuha.pin`) and builds them; FRIDAY copies, vendors, ships, mirrors and patches none of either, and shows this credit in `friday look suzuha status`. Optional and off by default |
| [dharmx/walls](https://github.com/dharmx/walls) | no licence (the artists own the images) | `friday wallpaper pack add` (anime, girl or manga): the person's own computer downloads the listed files at a pinned commit; FRIDAY ships none of them (`packaging/linux/pop/wallpaper-packs`) | Third-party and optional: a labelled source, separate from FRIDAY's own. |
| [Omarchy](https://github.com/basecamp/omarchy) | MIT | FRIDAY OS first ran on its Hyprland setup; FRIDAY now ships its own config, system files and CLI and fetches nothing from it. Some desktop defaults (window rules, environment variables) follow its conventions |
| [agent-desktop](https://github.com/vercel-labs/agent-desktop) | Apache-2.0 | `friday-git` and the MSI (`agent-desktop-LICENSE` beside it) |
| [obscura](https://github.com/h4ckf0r0day/obscura) | Apache-2.0 | downloaded on request (`friday obscura install`), a pinned release in `packaging/tools/tools.json` |
| [riff](https://github.com/sreevarshan-xenoz/riff) | GPL-3.0-only AND AGPL-3.0-only | downloaded by FRIDAY OS setup and on request (`friday riff install`), a pinned release in `packaging/tools/tools.json`; a separate app, not part of FRIDAY |
| [anydoc](https://github.com/firecrawl/anydoc) | MIT | linked into friday-ctl and the daemon: documents read as text (`@file`, chosen folders) |
| [llmfit](https://github.com/AlexsJones/llmfit) | MIT | downloaded on request (`friday llmfit install`), a pinned release in `packaging/tools/tools.json`; behind `friday local-ai fit` |
| [Riko](https://github.com/rayenfeng/riko_project) | MIT | downloaded on request (`friday companion install`), pinned commit `3ac7a9253e5da2fc525d98c3ca942c8042b95410` |
| [Project AIRI](https://github.com/moeru-ai/airi) | MIT | downloaded on request (`friday companion install airi`), pinned release `v0.15.4` |
| [Utsuwa](https://github.com/JuiceBoxxGames/utsuwa) | AGPL-3.0 | downloaded on request (`friday companion install utsuwa`), pinned release `v0.22.0` |
| [Open-LLM-VTuber](https://github.com/Open-LLM-VTuber/Open-LLM-VTuber) | see upstream | linked only in `friday companion` (not downloaded or bundled) |
| [tiny-voca](https://github.com/n4ze3m/tiny-voca), [dizione](https://github.com/n4ze3m/dizione) | Apache-2.0 | voice (`services/mobile/src/tinyvoca`, see its NOTICE) |
| [kyutai-labs/pocket-tts](https://github.com/kyutai-labs/pocket-tts) (ONNX export by [KevinAHM](https://github.com/KevinAHM/pocket-tts-onnx-export), packaged by [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)) | weights CC-BY-4.0, code Apache-2.0 | an optional, more natural voice, downloaded on request (`friday voice speak setup pocket`); its two voices are Kyutai's sample recordings (`services/mobile/src/speech.rs`) |
| [gradium-ai/xn-ptts](https://github.com/gradium-ai/xn-ptts) (Phonon runtime), [gradium/phonon-31m-en](https://huggingface.co/gradium/phonon-31m-en) and [phonon-voices](https://huggingface.co/gradium/phonon-voices) | MIT or Apache-2.0 (runtime), Apache-2.0 (weights, voices) | an optional natural voice, downloaded on request (`friday voice speak setup phonon`); the `ptts` program and six voices (`services/mobile/src/speech.rs`) |
| [VoxRT/LinnetTTS](https://github.com/VoxRT/LinnetTTS) (`linnet-en-35m`, by Wiseport Ltd, trading as VoxRT) | Apache-2.0 (code, weights, tokenizer, built-in voices; training data corpora credited in its [model card](https://github.com/VoxRT/LinnetTTS/blob/main/docs/model-card.md)) | an optional, streaming pure-Rust voice, downloaded on request (`friday voice speak setup linnet`), two built-in voices (`f1`, `m1`; `services/mobile/src/speech.rs`) |
| [NVIDIA Parakeet TDT-CTC 110M](https://huggingface.co/nvidia/parakeet-tdt_ctc-110m) and [Moonshine](https://github.com/moonshine-ai/moonshine) base and tiny (both packaged by [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), whose recognizer program is Apache-2.0) | CC-BY-4.0 (Parakeet), MIT (Moonshine English) | the speech-to-text engines, downloaded on request: Moonshine is the default for English (`friday voice hear setup moonshine`), Parakeet the most accurate (`friday voice hear setup parakeet`) (`services/mobile/src/hear.rs`) |
| [OpenMono](https://github.com/anomalyco/openmono) by Anomaly (built on [Iosevka](https://github.com/be5invis/Iosevka)) | SIL OFL 1.1 | the website's code and key font (`site/fonts/`, licence kept beside it) |
| [skwd-wall](https://github.com/liixini/skwd-wall) by liixini | MIT | used unmodified as an optional wallpaper engine; installed from the AUR, nothing copied |

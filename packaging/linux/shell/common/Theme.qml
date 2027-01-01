pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// FRIDAY Shell's look: a palette, a style, one type scale, one motion curve.
//
// Palettes (shell.json "palette"): FRIDAY's own, each with an accent for
// FRIDAY and anything it is doing and a signal colour for system state:
//   core   obsidian, silver and platinum text, core-red accent, steel-blue
//          signal: the colours of FRIDAY's logo (the default)
//   ember  warm near-black, ember accent, teal signal
//   polar  Nord's arctic blue-greys, frost-cyan accent, aurora purple signal
//   frost  cool slate, ice-blue accent, lilac signal
//   moss   dark olive, lichen-green accent, amber signal
//   dawn   light: warm paper, rust accent, deep-teal signal
//   walnut light: paper and walnut, after DEsk
//   rose   plum-dark with a soft rose accent, after Caelestia
//   nocturne  night blue with a pale-gold accent, after Noctalia
//   mauve  Catppuccin Mocha, HyDE's default
//   neon   graphite, a muted cyan accent, soft magenta signal: quiet
//          cyberpunk, not a light show
//   eclipse  near-black and white with the logo's core red, after FRIDAY's
//          Eclipse design
//   contrast  high contrast: black, white text and edges, yellow accent,
//          no see-through glass
// The terminal and tool colours (kitty, alacritty, ghostty, btop) follow the
// active palette too: `friday theme apply` writes them.
//
// Styles (shell.json "style") change where the bar sits and its shape:
//   aperture  the default: a floating glass capsule at the top's middle with
//           the workspaces as the logo's blades and the clock, angled corners,
//           a small cluster at each corner and an accent power block
//   ember   flush with the top edge, flowing into the screen through
//           concave corners; drawers grow out of it
//   lean    the ember bar with windows kept plain: thin borders, small gaps,
//           no blur (FRIDAY OS's default)
//   island  three floating pills along the top; drawers are floating cards
//   dock    one floating bar along the bottom; drawers rise from it
//   rail    one slim column down the left edge; drawers open beside it
//   orbit   two floating pills, apps and workspaces at the top left, FRIDAY
//           and the status at the top right; the middle stays clear
//   blade   flush, with a hairline under it that follows the active
//           workspace; volume and brightness slide open on hover
//   taskbar one bar along the bottom laid out the way Windows does: apps,
//           FRIDAY and the running apps in the middle
//   glaze   one floating glass bar along the top with a lit rim; a band of
//           FRIDAY's colours sweeps along it while it works
//   statusline  one slim solid line along the bottom, in terminal-style
//           segments; no glass, no motion in it
//   keystone  no bar across the screen: one notch hangs from the middle of
//           the top edge with the workspaces, FRIDAY and the status in it
//   neon    a slim bar flush with the top, square-cut, with one hairline of
//           accent along its foot; drawers drop as sharp panels with small
//           corner brackets (best with the neon palette)
//   eclipse  one quiet line of monospace text along the bottom, square
//           windows with a thin border, answers in a panel across the foot of
//           the screen; no glass, no blur (best with the eclipse palette)
//   monolith  one solid square-cut slab along the top, like a HUD: no glass,
//           "//" between its parts, a solid line along its foot
Singleton {
  id: root

  readonly property var core: ({
    bg: "#111318",
    surface: "#181b21",
    raised: "#20232a",
    overlay: "#2a2e36",
    outline: "#343842",
    text: "#dde0e6",
    subtext: "#b8bbc3",
    faint: "#9498a2",
    accent: "#d42d51",
    onAccent: "#fff4f6",
    signal: "#8ea4c8",
    error: "#ff5d6c",
    warn: "#e8b04f",
    ok: "#6fbf8a"
  })

  readonly property var ember: ({
    bg: "#0d0f13",
    surface: "#16191f",
    raised: "#1e222a",
    overlay: "#272c36",
    outline: "#323844",
    text: "#ece8e2",
    subtext: "#a39e96",
    faint: "#6c6862",
    accent: "#ff8f4c",
    onAccent: "#1d0f05",
    signal: "#5fd3bc",
    error: "#ff5d6c",
    warn: "#f5c451",
    ok: "#8bd17c"
  })

  readonly property var frost: ({
    bg: "#0e141b",
    surface: "#151d27",
    raised: "#1c2633",
    overlay: "#243142",
    outline: "#2c3a4d",
    text: "#e6eef6",
    subtext: "#9fb0c2",
    faint: "#64748a",
    accent: "#7cc4ff",
    onAccent: "#04121f",
    signal: "#b29cff",
    error: "#ff6b7a",
    warn: "#f2c86b",
    ok: "#7fd6a4"
  })

  readonly property var moss: ({
    bg: "#0f120e",
    surface: "#171b15",
    raised: "#1f251c",
    overlay: "#283024",
    outline: "#323b2d",
    text: "#e9ecdf",
    subtext: "#a7ad99",
    faint: "#6b715f",
    accent: "#a8d46f",
    onAccent: "#11190a",
    signal: "#e0b458",
    error: "#ef6a5a",
    warn: "#e8c35a",
    ok: "#8fd18a"
  })

  readonly property var dawn: ({
    bg: "#f7f3ee",
    surface: "#efe9e2",
    raised: "#e6dfd6",
    overlay: "#dcd3c8",
    outline: "#d2c7ba",
    text: "#2a2521",
    subtext: "#5e554d",
    faint: "#8d837a",
    accent: "#d9622b",
    onAccent: "#fff7f0",
    signal: "#1f8f7a",
    error: "#c8364a",
    warn: "#b98100",
    ok: "#3f8f3a"
  })

  readonly property var polar: ({
    bg: "#2e3440",
    surface: "#3b4252",
    raised: "#434c5e",
    overlay: "#4c566a",
    outline: "#4c566a",
    text: "#eceff4",
    subtext: "#d8dee9",
    faint: "#7b88a1",
    accent: "#88c0d0",
    onAccent: "#242933",
    signal: "#b48ead",
    error: "#bf616a",
    warn: "#ebcb8b",
    ok: "#a3be8c"
  })

  readonly property var neon: ({
    bg: "#0b0c10",
    surface: "#111319",
    raised: "#171a22",
    overlay: "#1e222c",
    outline: "#282d38",
    text: "#dfe4ea",
    subtext: "#a3abb8",
    faint: "#6c7584",
    accent: "#4fd1dc",
    onAccent: "#041417",
    signal: "#e0457b",
    error: "#ff5f7a",
    warn: "#e9b44c",
    ok: "#5fd39a"
  })

  readonly property var contrast: ({
    bg: "#000000",
    surface: "#0a0a0a",
    raised: "#1c1c1c",
    overlay: "#333333",
    outline: "#ffffff",
    text: "#ffffff",
    subtext: "#f2f2f2",
    faint: "#cccccc",
    accent: "#ffd60a",
    onAccent: "#000000",
    signal: "#5ac8fa",
    error: "#ff6b6b",
    warn: "#ffb000",
    ok: "#5ee36a"
  })

  // After DEsk's paper-and-walnut desk (fyzugx/DEsk, see CREDITS.md): light.
  readonly property var walnut: ({
    bg: "#f3ecdd",
    surface: "#efe6d3",
    raised: "#e7dcc4",
    overlay: "#e0cca5",
    outline: "#c4ad86",
    text: "#2b2116",
    subtext: "#5c4a36",
    faint: "#8a7a62",
    accent: "#85592a",
    onAccent: "#fffaf0",
    signal: "#2f5d7c",
    error: "#b23a2a",
    warn: "#a86f00",
    ok: "#4d7a3a"
  })

  // After caelestia-dots/shell's default scheme (see CREDITS.md).
  readonly property var rose: ({
    bg: "#191114",
    surface: "#22191c",
    raised: "#2b2124",
    overlay: "#3c3235",
    outline: "#514347",
    text: "#efdfe2",
    subtext: "#d5c2c6",
    faint: "#9e8c91",
    accent: "#ffb0ca",
    onAccent: "#541d34",
    signal: "#f0bc95",
    error: "#ffb4ab",
    warn: "#e8c07d",
    ok: "#9fd49a"
  })

  // After noctalia-shell's default "Noctalia" palette (see CREDITS.md).
  readonly property var nocturne: ({
    bg: "#15162e",
    surface: "#20213d",
    raised: "#292b49",
    overlay: "#33355a",
    outline: "#3e4166",
    text: "#ece9f4",
    subtext: "#a5a7c6",
    faint: "#8487ab",
    accent: "#f7e9a8",
    onAccent: "#302c1e",
    signal: "#a0ddc0",
    error: "#ed8296",
    warn: "#f3c98b",
    ok: "#a5d19c"
  })

  // Catppuccin Mocha, HyDE's default theme (see CREDITS.md).
  readonly property var mauve: ({
    bg: "#1e1e2e",
    surface: "#262637",
    raised: "#313244",
    overlay: "#45475a",
    outline: "#45475a",
    text: "#cdd6f4",
    subtext: "#bac2de",
    faint: "#9399b2",
    accent: "#cba6f7",
    onAccent: "#1e1e2e",
    signal: "#94e2d5",
    error: "#f38ba8",
    warn: "#f9e2af",
    ok: "#a6e3a1"
  })

  // FRIDAY's Eclipse design: near-black, white, and core red for what needs you.
  readonly property var eclipse: ({
    bg: "#0b0c0e",
    surface: "#101215",
    raised: "#191b1f",
    overlay: "#26282d",
    outline: "#26282d",
    text: "#f2f3f5",
    subtext: "#aeb4c0",
    faint: "#8b8f98",
    accent: "#d42d51",
    onAccent: "#fff4f6",
    signal: "#aeb4c0",
    error: "#ff6a86",
    warn: "#e8b04f",
    ok: "#8fcf9f"
  })

  readonly property var own: ({ core: core, ember: ember, polar: polar, frost: frost, moss: moss, dawn: dawn, contrast: contrast,
    walnut: walnut, rose: rose, nocturne: nocturne, mauve: mauve, neon: neon, eclipse: eclipse })
  // High contrast: the contrast palette, the Appearance page's switch, or the
  // desktop's own setting (org.freedesktop.appearance contrast, read once).
  property bool desktopContrast: false
  readonly property bool highContrast: Config.palette === "contrast" || Config.highContrast || desktopContrast
  // The strongest text colour on this background, used when high contrast is
  // on in a palette that is not the contrast one.
  readonly property color strongest: bg.hslLightness > 0.5 ? "#000000" : "#ffffff"
  readonly property int borderWidth: highContrast ? 2 : 1
  readonly property int focusWidth: highContrast ? 4 : 2
  Process {
    command: ["busctl", "--user", "call", "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
      "org.freedesktop.portal.Settings", "ReadOne", "ss", "org.freedesktop.appearance", "contrast"]
    running: true
    stdout: StdioCollector { onStreamFinished: root.desktopContrast = /u 1\s*$/.test(text.trim()) }
  }
  readonly property var palette: own[Config.palette] || core

  function c(key) {
    return root.palette[key];
  }

  readonly property color bg: c("bg")
  readonly property color surface: c("surface")
  readonly property color raised: c("raised")
  readonly property color overlay: c("overlay")
  readonly property color outline: highContrast ? strongest : c("outline")
  readonly property color text: highContrast ? strongest : c("text")
  readonly property color subtext: highContrast ? strongest : c("subtext")
  readonly property color faint: highContrast ? strongest : c("faint")
  // The wallpaper's own accent (`friday wallpaper` works it out; switch:
  // wallpaper-accent), else the palette's. Text on it is dark or light by
  // its brightness.
  readonly property string wallpaperAccent: {
    const v = Config.pick("wallpaperAccent", "");
    return Config.featureOn("wallpaper-accent") && !highContrast && /^#[0-9a-fA-F]{6}$/.test(v) ? v : "";
  }
  readonly property color accent: wallpaperAccent || c("accent")
  readonly property color onAccent: wallpaperAccent
    ? (0.2126 * accent.r + 0.7152 * accent.g + 0.0722 * accent.b > 0.5 ? "#111318" : "#fff4f6")
    : c("onAccent")
  readonly property color signal: c("signal")
  readonly property color error: c("error")
  readonly property color warn: c("warn")
  readonly property color ok: c("ok")

  function alpha(col, a) { return Qt.rgba(col.r, col.g, col.b, a); }

  // Frosted glass: the bar, drawers, answer card, notifications and OSD let
  // the desktop show through, blurred where the compositor can (Hyprland:
  // the layer rules in hypr-look.lua). Opaque enough to read without blur.
  readonly property bool light: bg.hslLightness > 0.5
  readonly property bool solidGlass: highContrast || eclipseStyle || Config.reduceTransparency || Perf.tier === "low"
  readonly property color glass: solidGlass ? bg : alpha(bg, light ? 0.8 : 0.72)
  // For surfaces that are always up and so get no blur behind them (the
  // desktop cards, the dock, the shelf): fuller, so they read without it.
  readonly property color glassSolid: solidGlass ? bg : alpha(bg, light ? 0.93 : 0.9)
  readonly property color glassWell: alpha(text, highContrast ? 0.14 : light ? 0.07 : 0.06)
  readonly property color glassEdge: highContrast ? text : alpha(text, light ? 0.16 : 0.11)

  // Type: Noto Sans for words, JetBrains Mono for numbers and glyphs.
  // FRIDAY's type (packaging/linux/fonts, OFL): Space Grotesk for text,
  // Michroma for the FRIDAY wordmark, JetBrains Mono for numbers and icons.
  readonly property string sans: "Space Grotesk"
  readonly property string display: "Michroma"
  readonly property string mono: "JetBrainsMono Nerd Font Propo"
  // Text size: one of four steps (Config.textSize 1-4), applied here only.
  readonly property real fontScale: [1.0, 1.15, 1.3, 1.5][Config.textSize - 1]
  function px(n) { return Math.round(n * fontScale); }
  readonly property int fontS: px(12)
  readonly property int fontM: px(13)
  readonly property int fontL: px(16)
  readonly property int fontXL: px(22)

  // Style. `floating` styles keep the bar off the screen edge by `barInset`.
  readonly property string style: Config.style
  readonly property bool floating: style === "aperture" || style === "island" || style === "dock" || style === "orbit" || style === "glaze"
  // Square-cut: no rounded corners anywhere, no concave shoulders.
  readonly property bool sharp: style === "neon" || monolith || eclipseStyle
  // The eclipse: a line of text along the bottom, everything solid and square
  // (`eclipse` is the palette's name here).
  readonly property bool eclipseStyle: style === "eclipse"
  // The monolith: one solid square slab along the top, a HUD with "//"
  // between its parts; no glass, no blur.
  readonly property bool monolith: style === "monolith"
  // The aperture: a floating capsule at the top's middle (bar/ApertureBar.qml).
  readonly property bool aperture: style === "aperture"
  // The rail: a column down the left edge instead of a bar along the top.
  readonly property bool rail: style === "rail"
  readonly property int railWidth: 46
  // How far from the left edge windows and desktop things start.
  readonly property int leftReach: rail ? railWidth : 0
  // The keystone: everything in one notch at the top's middle.
  readonly property bool keystone: style === "keystone"
  // The statusline: one slim solid line along the bottom, in segments.
  readonly property bool statusline: style === "statusline"
  // The taskbar: one bar along the bottom, laid out the way Windows does.
  readonly property bool taskbar: style === "taskbar"
  readonly property bool barAtBottom: style === "dock" || statusline || taskbar || eclipseStyle
  readonly property int barInset: floating ? 10 : 0
  // How far from its screen edge the bar's far side is (windows start there).
  readonly property int barReach: rail ? 0 : barHeight + barInset

  // Geometry. In the ember style the bar is flush with the top edge and
  // flows into the screen through two concave corners; drawers grow out of
  // it the same way.
  readonly property int barHeight: statusline ? 24 : taskbar ? 48 : aperture ? 44 : eclipseStyle ? px(32) : sharp ? 32 : 36
  readonly property int fillet: sharp ? 0 : 16
  readonly property int radius: sharp ? 3 : 20
  readonly property int radiusS: sharp ? 2 : 10
  // How far the aperture style cuts the corners of its cards (ChamferShape),
  // scaled with the text size; 0 in every other style, where those cards stay
  // plain rounded rectangles.
  readonly property int chamfer: aperture ? px(14) : 0
  // A pill's rounding: fully round, or square-cut in the neon style.
  function round(h) { return sharp ? 2 : h / 2; }
  readonly property int gap: 8
  readonly property int pad: 16

  // Motion: one decelerating curve, three durations. With motion switched
  // off (friday feature motion off) everything changes at once and nothing
  // pulses or loops.
  readonly property bool motion: Config.featureOn("motion")
  readonly property int fast: motion ? 140 : 0
  readonly property int medium: motion ? 260 : 0
  readonly property int slow: motion ? 420 : 0
  readonly property int easing: Easing.OutCubic
  // For one-off durations that no fast/medium/slow fits: scaled, so motion
  // off makes them instant. (Loops don't use it; they don't run with motion off.)
  readonly property real speedScale: motion ? 1.0 : 0
  // The aperture style's answer card and drawers unfold from the top centre
  // (one scale and fade, unfoldMs long, both ways). Off with the switch
  // card-unfold, with motion off, or on the low performance tier: then the
  // card keeps its plain motion (instant with motion off).
  readonly property bool unfold: aperture && motion && Perf.tier !== "low" && Config.featureOn("card-unfold")
  readonly property int unfoldMs: fast + 40
  readonly property bool reduceMotion: !motion
  // Things that appear spring in: past their mark a little, then settle.
  readonly property int spring: motion ? Easing.OutBack : Easing.OutCubic
}

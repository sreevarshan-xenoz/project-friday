namespace FridayTray.Core;

public enum ThemeKind
{
    Palette,
    SystemHighContrast,
}

public sealed record ThemeDecision(ThemeKind Kind, string PaletteName);

/// <summary>
/// A dark palette's colours as "#rrggbb" strings, matching FRIDAY Shell on Linux.
/// </summary>
public sealed record PaletteColors(
    string Bg,
    string Surface,
    string Text,
    string Subtext,
    string Faint,
    string Accent,
    string Signal,
    string Warn,
    string Error);

/// <summary>
/// The on/off settings kept in friday.env, read and written the way the daemon
/// reads them (so the Settings window and `friday.env` never disagree):
/// `FRIDAY_DESKTOP=0` turns desktop control off, `FRIDAY_SCREEN_TEXT=0` turns
/// reading a window's text (instead of a screenshot) off. Only a value that differs from the default is
/// written, so a default install keeps an empty file.
/// </summary>
public static class AppSettings
{
    public const string Palette = "FRIDAY_PALETTE";
    public static readonly string[] Palettes = ["core", "ember", "polar", "frost", "moss"];
    public static readonly string[] PaletteNames = Palettes;

    private static readonly Dictionary<string, PaletteColors> AllPalettes = new(StringComparer.OrdinalIgnoreCase)
    {
        ["core"] = new("#111318", "#181b21", "#dde0e6", "#b8bbc3", "#9498a2", "#d42d51", "#8ea4c8", "#e8b04f", "#ff5d6c"),
        ["ember"] = new("#0d0f13", "#16191f", "#ece8e2", "#a39e96", "#6c6862", "#ff8f4c", "#5fd3bc", "#f5c451", "#ff5d6c"),
        ["polar"] = new("#2e3440", "#3b4252", "#eceff4", "#d8dee9", "#7b88a1", "#88c0d0", "#b48ead", "#ebcb8b", "#bf616a"),
        ["frost"] = new("#0e141b", "#151d27", "#e6eef6", "#9fb0c2", "#64748a", "#7cc4ff", "#b29cff", "#f2c86b", "#ff6b7a"),
        ["moss"] = new("#0f120e", "#171b15", "#e9ecdf", "#a7ad99", "#6b715f", "#a8d46f", "#e0b458", "#e8c35a", "#ef6a5a"),
    };

    /// <summary>The active palette name from the environment ("core" if missing or unknown).</summary>
    public static string PaletteName(IReadOnlyDictionary<string, string> env)
    {
        if (env.TryGetValue(Palette, out var v))
        {
            var name = v.Trim().ToLowerInvariant();
            if (Palettes.Contains(name))
                return name;
        }
        return "core";
    }

    /// <summary>Colours for <paramref name="name"/> ("core" if unknown).</summary>
    public static PaletteColors PaletteColours(string name) =>
        AllPalettes.TryGetValue(name.Trim(), out var p) ? p : AllPalettes["core"];

    public static PaletteColors PaletteColours(IReadOnlyDictionary<string, string> env) =>
        PaletteColours(PaletteName(env));

    public static PaletteColors PaletteColors(string name) => PaletteColours(name);

    public static PaletteColors PaletteColors(IReadOnlyDictionary<string, string> env) => PaletteColours(env);

    public static string WithPalette(string existing, string palette) =>
        EnvFile.WithSetting(existing, Palette, palette is "ember" or "polar" or "frost" or "moss" ? palette : null);

    public const string HighContrastFollow = "FRIDAY_HIGH_CONTRAST";

    /// <summary>Follow Windows high contrast by default unless explicitly off ("0" or "false").</summary>
    public static bool HighContrastFollowOn(IReadOnlyDictionary<string, string> env) =>
        !env.TryGetValue(HighContrastFollow, out var v) || v.Trim() is not ("0" or "false");

    public static string WithHighContrastFollow(string existing, bool on) =>
        EnvFile.WithSetting(existing, HighContrastFollow, on ? null : "0");

    /// <summary>Which palette the tray uses for the given Windows high-contrast
    /// flag, follow preference and chosen palette.</summary>
    public static ThemeDecision ResolveTheme(string chosenPalette, bool systemHighContrast, bool followHighContrast = true)
    {
        if (systemHighContrast && followHighContrast)
            return new ThemeDecision(ThemeKind.SystemHighContrast, "high-contrast");
        var normalized = chosenPalette.Trim().ToLowerInvariant();
        return new ThemeDecision(ThemeKind.Palette, Palettes.Contains(normalized) ? normalized : "core");
    }

    public static ThemeDecision ResolveTheme(IReadOnlyDictionary<string, string> env, bool systemHighContrast) =>
        ResolveTheme(PaletteName(env), systemHighContrast, HighContrastFollowOn(env));

    public const string TextScale = "FRIDAY_TEXT_SCALE";
    public static readonly int[] TextScaleSteps = [100, 115, 130, 150];

    /// <summary>Returns <paramref name="percent"/> if it is one of the four steps (100, 115, 130, 150); otherwise 100.</summary>
    public static int NormalizeTextScale(int percent) =>
        Array.IndexOf(TextScaleSteps, percent) >= 0 ? percent : 100;

    public static int TextScalePercent(string? raw) =>
        int.TryParse(raw?.Trim(), System.Globalization.NumberStyles.Integer, System.Globalization.CultureInfo.InvariantCulture, out var v)
            ? NormalizeTextScale(v)
            : 100;

    public static int TextScalePercent(IReadOnlyDictionary<string, string> env) =>
        env.TryGetValue(TextScale, out var v) ? TextScalePercent(v) : 100;

    public static double TextScaleFactor(int percent) =>
        NormalizeTextScale(percent) / 100.0;

    public static double ScaleFontSize(double baseSize, int percent) =>
        Math.Round(baseSize * TextScaleFactor(percent), 1);

    public static string WithTextScale(string existing, int percent)
    {
        var normalized = NormalizeTextScale(percent);
        return EnvFile.WithSetting(existing, TextScale, normalized == 100 ? null : normalized.ToString(System.Globalization.CultureInfo.InvariantCulture));
    }

    public const string DesktopControl = "FRIDAY_DESKTOP";
    public const string ScreenText = "FRIDAY_SCREEN_TEXT";
    public const string Agents = "FRIDAY_AGENTS";

    /// <summary>On unless explicitly "0" (the daemon's rule for settings that default on).</summary>
    public static bool DesktopControlOn(IReadOnlyDictionary<string, string> env) =>
        !env.TryGetValue(DesktopControl, out var v) || v != "0";

    /// <summary>On unless explicitly "0" (the daemon's rule for settings that default on).</summary>
    public static bool AgentsOn(IReadOnlyDictionary<string, string> env) =>
        !env.TryGetValue(Agents, out var v) || v != "0";

    public const string AgentCheck = "FRIDAY_AGENT_CHECK";

    /// <summary>Off unless "1": FRIDAY runs the project's tests when an agent says it's done.</summary>
    public static bool AgentCheckOn(IReadOnlyDictionary<string, string> env) =>
        env.TryGetValue(AgentCheck, out var v) && v == "1";

    public const string AgentWorktree = "FRIDAY_AGENT_WORKTREE";

    /// <summary>Off unless "1": each agent run in a git folder works in its own worktree.</summary>
    public static bool AgentWorktreeOn(IReadOnlyDictionary<string, string> env) =>
        env.TryGetValue(AgentWorktree, out var v) && v == "1";

    /// <summary>On unless "0" or "false" (the daemon's rule for screen text).</summary>
    public static bool ScreenTextOn(IReadOnlyDictionary<string, string> env) =>
        !env.TryGetValue(ScreenText, out var v) || v is not ("0" or "false");

    /// <summary>No key or agent account in friday.env: FRIDAY is on the free models.</summary>
    public static bool UsingFreeModels(IReadOnlyDictionary<string, string> env) =>
        !env.Any(kv => !string.IsNullOrWhiteSpace(kv.Value)
            && (kv.Key.EndsWith("_API_KEY", StringComparison.Ordinal) || kv.Key == "FRIDAY_AGENT_CLIS"));

    /// <summary>The model each job tries first, as "provider/model" (the
    /// usual ranking covers it when it fails); unset routes as always. Same
    /// variables as `friday model` on Linux.</summary>
    public static readonly (string Job, string Var, string What)[] ModelJobs =
    [
        ("Asks", "FRIDAY_MODEL_ASK", "Answers to what you ask, typed or spoken"),
        ("Screen", "FRIDAY_MODEL_SCREEN", "Questions about what's on the screen"),
        ("Chores", "FRIDAY_MODEL_CHORES", "Steps FRIDAY plans behind the scenes: desktop, agents, standing tasks"),
    ];

    /// <summary>Empty or "auto" (routed as always), or provider/model.</summary>
    public static bool IsModelPick(string pick)
    {
        var p = pick.Trim();
        if (p.Length == 0 || p == "auto")
            return true;
        var slash = p.IndexOf('/');
        return slash > 0 && slash < p.Length - 1 && !p.Any(char.IsWhiteSpace);
    }

    public static string WithModelPick(string existing, string variable, string pick)
    {
        var p = pick.Trim();
        return EnvFile.WithSetting(existing, variable, p.Length == 0 || p == "auto" ? null : p);
    }

    public static string WithDesktopControl(string existing, bool on) =>
        EnvFile.WithSetting(existing, DesktopControl, on ? null : "0");

    public static string WithAgents(string existing, bool on) =>
        EnvFile.WithSetting(existing, Agents, on ? null : "0");

    public static string WithScreenText(string existing, bool on) =>
        EnvFile.WithSetting(existing, ScreenText, on ? null : "0");

    /// <summary>How much FRIDAY may do on its own (`friday autonomy` on Linux):
    /// "ask-all" asks before every desktop action, "ask-risky" (the default)
    /// only before commands, files, launches and what can't be undone, "act"
    /// runs what it would have asked about and says so afterwards.</summary>
    public const string Autonomy = "FRIDAY_AUTONOMY";

    public static string AutonomyMode(IReadOnlyDictionary<string, string> env) =>
        env.TryGetValue(Autonomy, out var v) && v is "ask-all" or "act" ? v : "ask-risky";

    public static string WithAutonomy(string existing, string mode) =>
        EnvFile.WithSetting(existing, Autonomy, mode is "ask-all" or "act" ? mode : null);

    /// <summary>Whether the tray runs an action the daemon asked to confirm
    /// without asking: only in "act", only on the first answer (never one that
    /// was already a confirmed run, so it can't loop), and never for a screen
    /// ask (it carries no confirmation). What can't be taken back still asks,
    /// as on Linux.</summary>
    public static bool AutoConfirm(string mode, bool screenAsk, bool alreadyConfirming, string action = "") =>
        mode == "act" && !screenAsk && !alreadyConfirming && !Listening.Irreversible(action);

    /// <summary>The tray's features that can be switched off one by one, as
    /// (name, what it does). Off ones are listed in FRIDAY_FEATURES_OFF.</summary>
    public const string FeaturesOff = "FRIDAY_FEATURES_OFF";
    public static readonly (string Name, string What)[] Features =
    [
        ("data-removal", "Settings can list what FRIDAY keeps on this PC and remove it, after you type yes; the installer leaves it alone"),
        ("win-watch", "Every ten minutes, note apps that crashed and services that stopped unexpectedly (program name only; friday-ctl incidents lists them)"),
        ("mentions", "@file <path> in a question sends that file's text with it (a document, a PDF or a text file)"),
        ("screen-secret-check", "No screenshot leaves when the window shows a key or password (its text is checked here first)"),
        ("update-check", "Tell me when a newer FRIDAY is out (asks GitHub once a minute after sign-in)"),
        ("hedged-first-answer", "A slow typed question (no first words in 1.5 s) is also asked of the next free or local model, and the faster answer wins; that second model also sees the question; never for private mode, the screen, a selection, a page or a question with attached text; on by default"),
        ("fast-fail-chain", "Bound each ask to a time budget, skip providers in cool-down, and back off on repeated or rate-limit errors; on by default"),
        ("update-rollback", "Go back to the version I had when an update doesn't start properly"),
        ("staged-update-check", "Unpack and check a new FRIDAY update in a temp folder before installing it"),
        ("wrong-button", "\"That was wrong\" on answers (keeps how it was asked and answered, no text)"),
        ("couldnt-check", "Say when an answer comes from general knowledge, with nothing on this computer checked"),
        ("agent-resume", "A follow-up to a coding agent goes on in its session (\"tell opencode to also add tests\")"),
        ("self-docs", "Questions about FRIDAY are answered from its own guide"),
        ("sensitive-warn", "Mail and chat apps: the ask box says their text goes to your AI provider"),
        ("hold-to-talk", "Hold the ask key and speak (speech becomes text on this PC); a tap still opens the ask box"),
        ("listen-at-press", "With voice set up, the microphone opens the moment you press the ask key, before FRIDAY knows whether it is a tap or a hold, so the first word of a hold is heard. A tap keeps nothing (what was heard stays in memory), but the microphone, and Windows' own microphone sign, is on for up to 0.4 s on every tap. Only a microphone that is clearly built into the PC is opened at the press; any other (an external USB, Bluetooth, or one FRIDAY cannot identify) is opened after 0.4 s as before, so a headset does not switch to its call mode on a tap. Off: the first 0.4 s of a hold are lost; on by default"),
        ("voice-confirm", "Asked by voice: say run or cancel after the sound to answer a confirmation"),
        ("voice-followup", "Asked by voice: after a spoken answer and a sound, a follow-up needs no key"),
        ("which-this", "\"Explain this\" with nothing picked: ask whether it means the window in front"),
        ("dictation-cleanup", "Speech drops \"um\" and \"uh\" and uses your own words (dictionary in %APPDATA%\\friday)"),
        ("propose-memories", "\"I use fish …\" in a question: offer to remember it (nothing is kept unless you say so)"),
        ("memory-file", "Every ask carries what you asked FRIDAY to remember (memory.md in %APPDATA%\\friday)"),
        ("live-web", "Questions about the weather, news, scores or prices search the web without \"search\" first"),
        ("mcp-tools", "Tools from MCP servers you switch on and grant (friday mcp grant): granted reads run, anything that changes, deletes, shares or comments asks"),
        ("backup", "Back up settings, memory and history, and restore one after checking it"),
        ("risk-table", "Settings shows what FRIDAY may do on its own, what asks first and what never runs"),
        ("offline-proof", "Settings proves what went off this PC lately and what FRIDAY is connected to now"),
        ("big-output-file", "A very long output is kept whole in a file named under the answer"),
        ("task-recipes", "Ready-made standing tasks in one click (Settings > Tasks)"),
        ("undo-file-writes", "What a file held before FRIDAY wrote it is kept for undo"),
        ("day-summary", "A short summary of a day by project, from FRIDAY's own logs, kept on this computer"),
        ("thread-compaction", "In a long conversation, older turns ride along as one short line each"),
        ("routine-offer", "After the same desktop steps three times, offer to keep them as a routine (Linux)"),
        ("event-tasks", "Standing tasks that start when a download finishes, a file changes or an app opens"),
        ("capture-receipt", "Before the first word, the answer card says what was sent: the app, its text and size or a screenshot, what was masked"),
        ("dictation-latch", "Tap the voice typing key twice to keep recording without holding it (Linux)"),
        ("past-answers", "\"What did you tell me about X last week\": past answers with their dates"),
        ("answer-cards", "Answers show tables and steps, and each code block gets its own Copy"),
        ("blank-secret-fields", "Password and card fields are painted over before a screenshot leaves"),
        ("config-import", "friday import: keys and a model from other assistants, previewed first (Linux)"),
        ("watch-until", "Tell me when a command works or a window closes, checked less often over time (Linux)"),
        ("upgrade-restore", "When an upgrade is undone, settings and memory go back too (Linux)"),
        ("first-hour-card", "The Welcome window shows three first questions to try, ticked off as you ask them, with a Skip"),
        ("mask-history", "Keys and passwords are masked in the questions and answers FRIDAY keeps"),
        ("key-pools", "A rate-limited provider is left alone a while; several keys for one provider (k1,k2) take turns"),
        ("log-chain", "Each action in the action log is chained to the one before, so a changed line shows"),
        ("standing-reversible", "A standing task runs only what can be undone; anything that would ask first is refused and logged"),
        ("memory-tidy", "When memory is fuller than an ask carries, offer a shorter list to approve"),
        ("activity", "One list of agent steps waiting for you, runs going now, standing tasks and runs finished lately"),
        ("model-per-job", "A model picked for asks, screen questions or chores (AI page) is tried first"),
        ("battery-model", "On battery, a local model you picked for asks or chores gives way to a smaller one of its family you already have"),
        ("status-orb", "The answer card's orb shows listening, thinking and speaking"),
        ("screen-ocr", "A window with no text of its own is asked about with its words read off the screen here, not its picture"),
        ("usage-page", "Settings shows calls, failures, free-limit hits and speed per AI provider"),
        ("memory-changes", "A changed fact (\"I moved to Pune\") closes the old one with a date in the memory file"),
        ("brief", "\"What did I miss?\" answered from FRIDAY's own records (agents, standing tasks, reminders)"),
        ("instant-answers", "The time, the date, arithmetic and percentages worked out here at once, with no AI model (on Linux also unit conversions, media keys and screen brightness)"),
        ("call-pause", "\"Hey Friday\" rests while a call or meeting app uses the microphone"),
        ("action-check", "Before a risky action, say what will change; after it, check and say done, partly or failed"),
        ("extension-autoinstall", "Settings installs the browser extension for you (Developer mode, Load unpacked)"),
        ("speak-as-it-comes", "Spoken answers start with the first sentence while the rest is still coming"),
        ("tree-trim", "A window's text leaves out what the app marks hidden, repeated controls and icon glyphs, so asks are smaller"),
        ("this-window", "\"Close this window\" acts on the window in front when you asked, even if you switch while FRIDAY thinks"),
        ("voice-preview", "With \"Show what was heard first\" on (Voice page), what you said opens in the ask box to edit or drop"),
        ("point-ask", "A click instead of a drag in the area picker asks about that one control; only it and its neighbours go, as text"),
        ("find-launch", "When FRIDAY opens an app or switches to a window for you, it searches one ranked list of installed apps and open windows and opens exactly one row of it, instead of guessing a program name; nothing that removes, shuts down, locks, installs or runs as administrator is ever in the list, and private mode shows no window titles"),
        ("exact-label-fast-path", "A short click command (click Export as PDF, press Save, toggle Dark mode, select Settings) whose label matches exactly one enabled control in the window in front is done on this computer with no AI model, so it works offline and in private mode; two matches, none, or anything longer goes to the model as before; a label that means send, pay, delete, install, share or the like still asks first"),
        ("show-me", "friday where <what>: FRIDAY rings that control in the window in front; only control names and what they sit in are read (never values, text fields, passwords or private windows), and the model is asked only when the words don't settle it"),
        ("riff-control", "FRIDAY controls riff, your music player, over its own local pipe (friday-ctl riff play <what>, pause, next, volume, now; or just ask: play something calm, pause the music, what's playing); it only acts when you ask and riff is running; private mode and friday panic keep riff on your own files: they refuse searching or playing online music and stop an online stream (pause, volume and your own files still work; next, previous and resume only for your own files); off: FRIDAY leaves riff alone and the media keys go to whichever app is playing"),
        ("panic-pauses-music", "Off until you turn it on. By default friday panic (and private mode) leave your music playing. With this on, friday-ctl panic on (the tray's Stop everything) also pauses riff once, after everything else is stopped; panic off does not start it again, and a riff that will not pause never stops panic. Private mode is unchanged"),
        ("ledger", "friday ledger lists what FRIDAY did without asking at autonomy act, and the morning brief says how many"),
        ("missions", "friday mission <goal> --until 7d: a goal FRIDAY keeps working on for days, looking every few hours, doing only what can be undone and keeping notes"),
        ("guard", "friday guard <command> --every 10m: when your own check (a build, a test) starts failing FRIDAY says so once and starts on it, doing only what can be undone; the command is yours, typed by you, and FRIDAY's models cannot add one"),
        ("self-card", "friday self is one page in the first person built only from FRIDAY's own records: the model that answered last, how much it may do alone, what it did without asking this week, what went wrong, how many things it remembers and what it cannot see; nothing is invented and it only reads"),
        ("research", "friday research <topic> lists what Hacker News and GitHub say about it lately, with links (a typed command, never in private mode)"),
        ("research-inbox", "friday look-into <topic> starts a background look that leaves one report (the short answer first, what it rests on, what it could not confirm) in friday research inbox; nothing pops up, the morning brief has one quiet line, a report goes after seven days unless you save it, five looks a day at most, never in private mode"),
        ("week-look-back", "friday week sums up the last seven days: questions answered, agent runs, standing tasks, thoughts, AI calls"),
        ("presence", "FRIDAY knows coarsely what you are doing (the app in front, on a call, away) from window and microphone events, never a title or content, and keeps it on this computer"),
        ("question-card", "When a coding agent needs your OK, the notification has Allow and Deny buttons, says what happens if you leave it, and the phone is asked too"),
        ("quiet-delivery", "While you are on a call or quiet is on, FRIDAY holds back telling you about a waiting question until it ends; the question itself keeps waiting"),
        ("escalation-ladder", "A waiting agent step shows on screen first and reaches your phone two minutes later if you are at the computer; when you are away the phone is asked at once"),
        ("agent-holds-phone", "A coding agent run waiting for your OK asks your phone too (FRIDAY Mobile, with Answer my questions on); the first answer counts"),
        ("task-failure-alerts", "A standing task that fails without an answer (would not start, crashed, ran 10 minutes) still tells you"),
        ("stale-plan-guard", "Before a click, typed text or key press FRIDAY chose, it checks the window and its controls still look as they did when it chose it; if another window is in front, the control is gone, a dialog appeared or the contents changed, it stops and says so instead of acting, and plans again once (it never does anything the check stops)"),
        ("pause-on-touch", "Off until you turn it on. While FRIDAY drives an app for a task you asked for, grabbing the mouse or pressing a key yourself pauses it at once (a keyboard and mouse hook is installed only while FRIDAY is acting, and FRIDAY's own input is told apart from yours); say 'continue' to go on"),
        ("ui-recovery", "A step that failed isn't tried again; a click that finds nothing names the closest safe control; three failures stop"),
        ("monthly-limit", "A monthly cap on tokens used on paid providers (friday limit); once it is reached they are skipped until next month, free and local ones go on"),
        ("free-tiers", "Public free models you turned on (friday free-tiers) can answer (off: none of them is used)"),
        ("free-tiers-everywhere", "Public free models you turned on answer every ask, the screen and selections too (off: only plain typed questions with nothing added)"),
        ("free-training-ok", "Allow fast keyless free models (Kilo router and stealth models) that may log prompts and train on them; off until you choose Yes at first run or in Settings > AI"),
        ("mcp-tools-on-demand", "With many MCP tools on, the model first picks one by name and only then sees what it takes (fewer tokens per question)"),
        ("voice-dynamic-pace", "Spoken answers vary their pace like a person: quick for a short yes, slower for long or number-heavy sentences, a little slower for a question, drifting toward how fast you talk, with the rests between sentences set by how each ends (about a quarter of a second, not the voice's own padding)"),
        ("voice-vad", "A small speech detector checks a piece has a voice in it before whisper runs"),
        ("hear-engines", "Choose what turns your speech into text: Moonshine hears English by default once it is set up (friday voice hear setup moonshine), Parakeet is the most accurate (friday voice hear setup parakeet) and whisper.cpp is the fallback (friday voice hear whisper); each is downloaded only when you set it up"),
        ("quick-transforms", "A selection that is a JWT, a timestamp, a colour, base64, JSON, a cron line or percent-encoded text is decoded on your computer with no model (a quick action in friday ask --selection)"),
        ("wish-list", "friday wishes lists at most two things FRIDAY could use (a local model, your own key), each tied to a count from its own log, the free way first and what it needs; the brief (what did I miss) says one a week at most, never within an hour of a failure, never on a call, and a no is kept 30 days; it never asks for money and cannot buy anything"),
        ("retention", "Finished agent runs, the agent hooks log and wrong-answer reports go after 30 days"),
        ("state-sounds", "With Quiet sounds on (Voice page): soft cues for listening, an answer done and one that failed"),
        ("screen-quote", "An answer about a window shows the exact line it relied on, checked against what was sent"),
        ("forget-everywhere", "Forgetting a fact also removes every copy of it: the journal, conversations, day summaries, screen recall and answers"),
        ("app-instructions", "Your instructions for each app (app-instructions in the config folder) go with asks from it"),
        ("suggestions", "Asks that fit the app in front (a page, an email, a chat) are offered first in the ask box"),
        ("explain-error-chip", "When the window in front is an error or alert dialog, offer \"Explain this error\" in the ask box"),
        ("starter-chips", "Three starter chips in an empty ask box when no app suggestion applies"),
        ("clipboard-expiry", "A clipboard copied over 10 minutes ago is not used as context for a new question"),
        ("ask-timings", "How long each stage of an ask takes is kept on this computer (friday-ctl timings)"),
        ("spoken-length", "Spoken answers say two, six or all sentences (Voice page); the card shows all"),
        ("screen-what-changed", "\"What changed?\" about the same window sends only the lines that changed since the last ask"),
        ("agent-compare", "Two agents on the same task, each in its own copy, compared before you keep one"),
        ("backup-new-home", "A backup restored on another computer points saved folders at the new home"),
        ("hotkey-recovery", "When another program owns a FRIDAY key, a notice says so and Settings lets you pick another one"),
        ("agent-control", "Off until you turn it on. FRIDAY does nothing about the coding agents you start yourself (Claude Code, agy, opencode): no hook in their settings, no prompt, badge or notification. Turning it on writes FRIDAY's hook lines into Claude Code's settings (.claude\\settings.json in your home folder) and agy's hooks (.gemini\\config\\hooks.json), leaving everything else in them as it is, after it asks; turning it off removes only FRIDAY's own lines. Agents you ask FRIDAY to run work without it and always ask per step"),
        ("agent-firewall", "Only while agent-control is on (on inside it): a coding agent running on its own still stops for you before something FRIDAY never runs, or your keys and passwords"),
        ("agent-firewall-strict", "Stricter agent firewall: also holds an admin command, a script run from the internet, startup files and agents' own settings (off until you turn it on)"),
        ("spending-allowance", "A spending allowance: FRIDAY may pay a known one-off purchase inside the limits you set without asking (off until you turn it on; signing up, subscriptions and anything over the limit always ask; no payment provider is connected yet)"),
        ("reply-in-os-language", "Answers come back in the language you asked in, or your OS locale's language when that is unclear and not English"),
        ("wrong-retry-button", "After \"That was wrong\" on an answer, offer a \"Try a better model\" button to ask a stronger model the same way"),
        ("simple-mode", "Simple mode: plain-language answers without coding-agent, MCP, mission or trace surfaces (off until you turn it on)"),
        ("quiet-preset", "FRIDAY stops volunteering: suggestion chips, routine offers, the wish list, memory offers and quiet sounds are turned off, asks still work; turning it off puts back only what it turned off (off until you turn it on)"),
        ("setup-check", "Check whether FRIDAY is set up to work (friday-ctl check, and Check my setup in Settings)"),
        ("panic-drill", "Test the kill switch reports what the panic switch would stop and whether each part is reachable, without stopping anything"),
        ("drop-file", "Drop one text file onto the ask box to ask about it"),
        ("auto-disable-features", "If a feature that was working starts failing right after an update, turn that one feature off and say so once; safety features are never turned off this way"),
        ("desktop-pet", "A desktop pet: Cookie sits in the bottom-right corner, thinks while FRIDAY works and cheers when an answer is ready; click it to ask, drag it where you like, right-click to hide it (off until you turn it on; it steps aside in private mode, after panic, behind a full-screen app and while the PC is locked)"),
        ("private-blocks-installs", "Private mode (or the panic switch) also blocks installs: FRIDAY refuses to install or update packages, or run a package-manager command that fetches from a mirror (like pip install or npm install) from a terminal step, before it asks; builds, runs and read-only queries still work (off until you turn it on; installs contact download servers)"),
        ("pet-ring", "Off until you turn it on, and the desktop pet must be on too. After an ask or goal fails, the pet holds a small ! until you click it: a card says in plain words why, with Retry and Close. A right click opens a small ring of actions: What's on screen, Summarise selection, Hide for an hour and Turn the pet off, each with where else to find it; Esc or a click away closes it"),
        ("pet-bubble", "Off until you turn it on, and the desktop pet must be on too. A click on the pet opens a small box beside it: type a question and press Enter to ask it, Esc or a click away closes it. Pressing and holding the pet for about half a second listens while you hold it, like holding Win+Y: let go and what you said is asked; Esc, private mode, panic or hiding the pet stop it and throw the words away"),
        ("pet-gaze", "Off until you turn it on, and the desktop pet must be on too. The whole pet leans a few degrees toward your pointer while the pointer is over it, and eases back upright when the pointer leaves (the pets are flat pictures with no separate head, so the whole picture leans). It looks only at the pointer over the pet itself: there is no tracking of the pointer anywhere else on the screen, nothing is read, kept or sent, and nothing runs at rest. Not in the private pose, as an egg, while it walks, does a trick or sleeps, waits for your OK or listens, and not with Windows' animations off"),
        ("pet-living", "Off until you turn it on, and the desktop pet must be on too. Cookie grows up and lives: a baby at first, a teen once your bond has grown (a stroke or a good answer is a bond point). It sleeps at night or when you have been away, wakes with a stretch, now and then walks a little way along the bottom, and plays, dances and wears a red scarf as the bond grows. It stays still in private mode, after panic, behind a full-screen app, while a card is open or it listens, and when Windows animations are off"),
        ("pet-approvals", "Off until you turn it on, and the desktop pet must be on too. While a coding agent waits for your OK on a step, the pet stops and holds a small envelope; a click on it opens a card with the step exactly as the agent gave it and what kind of step it is (Install or sudo, Delete or overwrite, Send as you, or Asks first). Deny says no. Yes is a hold, never a click: greyed for a moment after the card opens, then pressed for one full second; letting go starts it over, and it approves only the step shown. Esc or a click away closes the card and decides nothing. The pet offers no spoken answer and no always-allow, and holds nothing in private mode or after panic; the agent's own prompt window still opens as before"),
        ("pet-etiquette", "Off until you turn it on, and the desktop pet must be on too. In private mode the pet stays on screen in a still, dimmed pose with its eyes closed and a small lock instead of stepping aside, and does nothing: it asks nothing, plays nothing and holds nothing. Panic, a full-screen app, the lock screen and Hide for an hour still hide it. (The pet already steps aside for a full-screen app on Windows; the call and screen-share checks of the Linux pet are not here yet)"),
        ("pet-drop", "Off until you turn it on, and the desktop pet must be on too. What you drop on the pet (a file or several, text, or a web link) is not read or sent: the pet shows a small card with exactly what it caught (the file names, the first 80 characters of the text, or the link's host and path) and what it can do with it (Summarise, Explain, Ask..., and What is this? for a file). Only a click on one of those asks FRIDAY, through the same path as the pet's typed box. Cancel, Esc or a click away drops it. Private mode, panic, a full-screen window and a held talk refuse a drop. With it off, the pet takes no drop"),
        ("pet-progress", "Off until you turn it on, and the desktop pet must be on too. While a goal runs, three small pips on the pet show the stage FRIDAY reports (thinking, working, checking) and move only when it changes stage; hover them for the phase name. When a goal finishes well, a small parcel appears on the pet: a click opens the last answer. It disappears on a click, on your next ask, or after about a minute. Private mode, panic, a full-screen window and a waiting approval hide both. With it off, nothing changes"),
        ("pet-agents", "When the desktop pet is on: a small badge on it shows a coding agent FRIDAY runs for you that is going or waits for your OK (a ! and its name when it waits, a number when several), and it says once when a run ends (\"opencode is done\"). It only reads the run's own record: the agent's name and whether it runs, waits or ended, never its work"),
        ("pet-speech", "When the desktop pet is on and lives (pet-living): it speaks now and then in a small bubble, a few lines a day by its mood and how close you are, from fixed lines; a click on a bubble dismisses it and it speaks less. Never in private mode, after panic, behind a full-screen app or while a card is open"),
        ("pet-reactions", "When the desktop pet is on: it notices the machine, never your content. A happy hop when the charger is plugged in, a small stir when it is unplugged or the network drops, and a happy hop when the network comes back after a drop it saw (not when the app starts online, not for a link that flaps within seconds), at most one reaction in five minutes (the return has its own five). Never while FRIDAY works or a card is open, in private mode, after panic, behind a full-screen app or while the screen is locked"),
        ("pet-life", "When the desktop pet is on and lives (pet-living): the pet's family is the engine's: a new install starts with a random pet as an egg that hatches in about three days (an install that already shows a pet keeps it), the pet out is the one the family says (middle-click the pet for the den, a shelf of everyone, to bring another out), a mood that follows how you treat it, one pet at a time. It never reads your content. Off: the pet you pick in Settings, Appearance, as before"),
        ("pet-eggs", "The pet may gift you another egg after weeks of good care, up to six pets (off: you keep the pets you have). The den shows eggs: put one aside with later, take it out again, or turn it once into another pet"),
        ("trace", "Ask trace shows what the last ask sent, to whom (host only), byte sizes and stage timings (Copy last ask trace in Health & updates)"),
    ];

    public const string Private = "FRIDAY_PRIVATE";

    /// <summary>On when FRIDAY_PRIVATE is "1" or "true" (local models only).</summary>
    public static bool PrivateModeOn(IReadOnlyDictionary<string, string> env) =>
        env.TryGetValue(Private, out var v) && (v == "1" || v.Equals("true", StringComparison.OrdinalIgnoreCase));

    /// <summary>friday.env with private mode on (FRIDAY_PRIVATE=1) or off (the line removed); what `friday-ctl private on|off` writes too.</summary>
    public static string WithPrivate(string existing, bool on)
    {
        // A hand-written `export FRIDAY_PRIVATE=true` goes too, or "off" would not be off.
        var kept = string.Join('\n', existing.Split('\n').Where(l =>
            !(l.Trim().StartsWith("export ", StringComparison.Ordinal) && l.Trim()[7..].Split('=', 2)[0].Trim() == Private)));
        return EnvFile.WithSetting(kept, Private, on ? "1" : null);
    }

    public static bool ExtensionAutoinstallOn(IReadOnlyDictionary<string, string> env) =>
        FeatureOn(env, "extension-autoinstall");

    /// <summary>The strict agent firewall switch: off until its flag file exists in the config folder (the daemon reads that file).</summary>
    public const string AgentFirewallStrict = "agent-firewall-strict";

    /// <summary>The spending allowance switch: off until its flag file exists (the daemon reads it; limits are set with friday spending).</summary>
    public const string SpendingAllowance = "spending-allowance";

    /// <summary>The switch that makes private mode block package installs: off until its flag file exists (the daemon reads that file).</summary>
    public const string PrivateBlocksInstalls = "private-blocks-installs";

    public static string SpendingAllowanceFlag(Paths p) => Path.Combine(p.ConfigDir, SpendingAllowance);

    public static string AgentFirewallStrictFlag(Paths p) => Path.Combine(p.ConfigDir, AgentFirewallStrict);

    public static bool FeatureOn(IReadOnlyDictionary<string, string> env, string name) =>
        !env.TryGetValue(FeaturesOff, out var v)
        || !v.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).Contains(name);

    public static string WithFeature(string existing, string name, bool on)
    {
        var env = EnvFile.Parse(existing);
        var off = (env.TryGetValue(FeaturesOff, out var v) ? v : "")
            .Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .Where(n => n != name)
            .ToList();
        if (!on)
            off.Add(name);
        return EnvFile.WithSetting(existing, FeaturesOff, off.Count == 0 ? null : string.Join(",", off));
    }
}

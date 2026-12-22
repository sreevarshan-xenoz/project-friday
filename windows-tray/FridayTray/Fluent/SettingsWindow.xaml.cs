using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using FridayTray.Core;
using Wpf.Ui.Controls;
using Brush = System.Windows.Media.Brush;
using Button = System.Windows.Controls.Button;
using Color = System.Windows.Media.Color;
using ComboBox = System.Windows.Controls.ComboBox;
using Control = System.Windows.Controls.Control;
using HorizontalAlignment = System.Windows.HorizontalAlignment;
using Brushes = System.Windows.Media.Brushes;
using FontFamily = System.Windows.Media.FontFamily;
using MessageBox = System.Windows.MessageBox;
using MessageBoxButton = System.Windows.MessageBoxButton;
using MessageBoxResult = System.Windows.MessageBoxResult;
using Orientation = System.Windows.Controls.Orientation;
using TextBlock = System.Windows.Controls.TextBlock;
using TextBox = System.Windows.Controls.TextBox;
using VerticalAlignment = System.Windows.VerticalAlignment;

namespace FridayTray.Fluent;

/// <summary>What the Settings window asks the tray to do (it owns the daemon and the other windows).</summary>
internal sealed record SettingsActions(
    Action RestartDaemon,
    Action QuitForUpdate,
    Action ChooseProvider,
    Action ConnectAccounts,
    Action ShowEgress,
    Action ForgetSavedData,
    Action RemoveMyData,
    Action OpenLogs,
    Action OpenDataFolder,
    Action RestartIntoAdministrator,
    Action<string> AskText,
    Action ShowWelcome,
    Action WakeChanged,
    Action LocalAiChanged,
    Action StopLlama,
    Func<TimeSpan> LlamaUptime,
    IReadOnlyDictionary<AskKind, string> Hotkeys,
    Func<AskKind, Chord, bool> SetHotkey);

/// <summary>
/// FRIDAY's settings: sections on the left, cards on the right. A switch takes
/// effect as soon as it is flipped (friday.env is rewritten and the daemon
/// restarted when that is what it changes); nothing here is a second copy of a
/// setting, so the tray menu and friday.env always agree with it.
/// </summary>
internal sealed partial class SettingsWindow : FluentWindow
{
    private static readonly (string Name, SymbolRegular Icon)[] Sections =
    [
        ("Home", SymbolRegular.Home24),
        ("General", SymbolRegular.Settings24),
        ("Appearance", SymbolRegular.Color24),
        ("Privacy", SymbolRegular.ShieldLock24),
        ("AI", SymbolRegular.BrainCircuit24),
        ("Local AI", SymbolRegular.HardDrive24),
        ("Voice", SymbolRegular.Speaker224),
        ("Desktop control", SymbolRegular.Cursor24),
        ("Agents", SymbolRegular.Bot24),
        ("Tasks", SymbolRegular.CalendarClock24),
        ("Reflexes", SymbolRegular.Flash24),
        ("Shortcuts", SymbolRegular.Keyboard24),
        ("Browser", SymbolRegular.Globe24),
        ("Health & updates", SymbolRegular.HeartPulse24),
        ("About", SymbolRegular.Info24),
    ];

    private readonly Install _install;
    private readonly SettingsActions _do;
    private readonly Dictionary<string, Button> _nav = new();
    private string _current = "";

    /// <summary>Closed; the tray makes a new one when asked again.</summary>
    public bool IsClosed { get; private set; }

    public SettingsWindow(Install install, SettingsActions actions, string? section = null)
    {
        InitializeComponent();
        _install = install;
        _do = actions;
        foreach (var (name, icon) in Sections)
        {
            var b = NavButton(name, icon);
            _nav[name] = b;
            Nav.Children.Add(b);
        }
        void OnThemeChanged() => Dispatcher.BeginInvoke(() =>
        {
            if (!IsClosed && _current.Length > 0)
                Show(_current, animate: false);
        });
        FluentApp.ThemeChanged += OnThemeChanged;
        Closed += (_, _) =>
        {
            IsClosed = true;
            FluentApp.ThemeChanged -= OnThemeChanged;
        };
        // Every card as wide as the page, up to a comfortable reading width.
        Scroll.SizeChanged += (_, _) => Page.Width = Math.Max(300, Math.Min(760, Scroll.ActualWidth - 72));
        Loaded += (_, _) =>
        {
            Show(section is not null && _nav.ContainsKey(section) ? section : "Home", animate: false);
            _nav[_current].Focus(); // the keyboard starts in the sidebar (arrows move, Enter opens)
        };
    }

    /// <summary>Opens <paramref name="name"/>: the marker glides to it and its cards rise in.</summary>
    public void Show(string name, bool animate = true)
    {
        var index = Array.FindIndex(Sections, s => s.Name == name);
        if (index < 0)
            return;
        var y = index * 38.0;
        if (animate)
            MarkerMove.BeginAnimation(TranslateTransform.YProperty,
                new DoubleAnimation(y, TimeSpan.FromMilliseconds(460)) { EasingFunction = new Spring { Damping = 0.7 } });
        else
        {
            MarkerMove.BeginAnimation(TranslateTransform.YProperty, null);
            MarkerMove.Y = y;
        }
        foreach (var (n, b) in _nav)
            b.SetResourceReference(Control.ForegroundProperty, n == name ? "Text" : "Subtext");

        var same = name == _current;
        _current = name;
        Page.Children.Clear();
        var title = StyledText(new TextBlock
        {
            Text = name,
            FontFamily = (FontFamily)FindResource("DisplayFont"),
            FontWeight = FontWeights.SemiBold,
            Margin = new Thickness(0, 0, 0, 18),
        }, "FontSizeHeading");
        Page.Children.Add(title);
        foreach (var e in Group(name switch
        {
            "Home" => Home(),
            "General" => General(),
            "Appearance" => Appearance(),
            "Privacy" => Privacy(),
            "AI" => Ai(),
            "Local AI" => LocalAiSection(),
            "Voice" => Voice(),
            "Desktop control" => Desktop(),
            "Agents" => Agents(),
            "Tasks" => Tasks(),
            "Reflexes" => ReflexesSection(),
            "Shortcuts" => Shortcuts(),
            "Browser" => Browser(),
            "Health & updates" => HealthAndUpdates(),
            _ => About(),
        }))
            Page.Children.Add(e);
        if (!same)
        {
            Scroll.ScrollToTop();
            for (var i = 0; i < Page.Children.Count; i++)
                Motion.RiseIn(Page.Children[i], dy: 12, delayMs: Math.Min(i, 8) * 30, ms: 460);
        }
    }

    // ---- pages ----

    private IEnumerable<UIElement> Home()
    {
        var env = EnvFile.Load(_install.Paths.EnvFile);
        yield return Pair("FRIDAY", DaemonState.Read(_install.Paths.StateFile).Detail);
        yield return Pair("AI", AppSettings.UsingFreeModels(env)
            ? "Free models (they may keep what you send)"
            : "Your own account or key");
        yield return Pair("Voice", !Speaking.Installed(_install.Paths) ? "Not set up"
            : Speaking.Enabled(_install.Paths) ? "On" : "Off");
        yield return Note("Press " + (_do.Hotkeys.TryGetValue(AskKind.Plain, out var k) ? k : "the tray icon") + " any time to ask FRIDAY anything.");
        yield return Row(Pill("Ask FRIDAY something", SymbolRegular.Sparkle24, primary: true), () => _do.AskText(""));
        yield return Row(Pill("How is my computer doing?", SymbolRegular.HeartPulse24), () => _do.AskText("How is my computer doing?"));
        yield return Row(Pill("Show the welcome again", SymbolRegular.HandWave24), _do.ShowWelcome);
    }

    private IEnumerable<UIElement> Browser()
    {
        yield return Note("With FRIDAY's extension in your browser, asking about your screen while a page is in front sends the page's text (title, address, selection) instead of a screenshot. " +
            "The browser starts FRIDAY itself and talks to it over a private pipe: no port, nothing from the web can reach it. It reads the tab only when you ask, and never in a private window.");
        var any = false;
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var autoInstall = AppSettings.FeatureOn(env, "extension-autoinstall");
        foreach (var b in BrowserSetup.Installed())
        {
            any = true;
            var browser = b;
            yield return Pair(b.Name, BrowserSetup.Connected(b) ? "Connected" : "Not connected");
            var auto = !b.Firefox && autoInstall;
            var label = auto ? $"Install in {b.Name}" : $"Connect {b.Name}";
            yield return Row(Pill(label, SymbolRegular.PlugConnected24, primary: !BrowserSetup.Connected(b)), async () =>
            {
                if (auto)
                {
                    var folder = BrowserSetup.ExtensionDir(_install);
                    var msg = $"FRIDAY will open {browser.Name}'s extensions page, turn on Developer mode and load its extension from {folder}. Don't touch the mouse for a few seconds. Go ahead?";
                    if (MessageBox.Show(this, msg, "FRIDAY", MessageBoxButton.YesNo, MessageBoxImage.Question) != MessageBoxResult.Yes)
                        return;
                    // The folder on the clipboard first (here, on the window's thread), for any
                    // step it can't do by itself.
                    Selection.TrySetText(folder);
                    var result = await Task.Run(() => ExtensionInstaller.InstallAsync(browser, _install, CancellationToken.None));
                    MessageBox.Show(this, result, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Information);
                    Show("Browser");
                }
                else
                {
                    var steps = BrowserSetup.Connect(browser, _install);
                    MessageBox.Show(this, steps, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Information);
                    Show("Browser");
                }
            });
        }
        if (!any)
            yield return Note("No browser FRIDAY knows was found (Chrome, Edge, Brave, Vivaldi, Firefox).");

        yield return Caption("Page reader");
        yield return Note("A small headless browser (obscura) FRIDAY uses to read web pages for questions that name a link. It runs on this PC and refuses local and private addresses.");
        var pageReaderInstalled = ObscuraInstaller.IsInstalled(_install.Paths);
        yield return Pair("Obscura", pageReaderInstalled ? "Installed" : "Not installed");
        yield return Row(Pill(pageReaderInstalled ? "Reinstall page reader" : "Install page reader", SymbolRegular.ArrowDownload24, primary: !pageReaderInstalled), InstallPageReader);
    }

    private async void InstallPageReader()
    {
        try
        {
            Said("Downloading page reader…");
            var (ok, error) = await Task.Run(() => ObscuraInstaller.InstallAsync(_install.Paths));
            if (!ok)
            {
                MessageBox.Show(this, "The page reader wasn't installed:\n\n" + error, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
            }
            else
            {
                Said("Page reader installed.");
                Show("Browser");
            }
        }
        catch (Exception ex)
        {
            MessageBox.Show(this, "The page reader wasn't installed:\n\n" + ex.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    private IEnumerable<UIElement> HealthAndUpdates()
    {
        yield return Pair("This version", Version());
        yield return Note("When you sign in, FRIDAY asks GitHub whether a newer version is out. Updating downloads the new installer, checks it against the release's checksum and opens it; your settings and data are kept.");
        yield return Row(Pill("Check for updates", SymbolRegular.ArrowDownload24, primary: true), CheckForUpdates);
        yield return Row(Pill("Check my computer's health", SymbolRegular.HeartPulse24), () => _do.AskText("How is my computer doing?"));
        var env = EnvFile.Load(_install.Paths.EnvFile);
        if (AppSettings.FeatureOn(env, "setup-check"))
            yield return Row(Pill("Check my setup", SymbolRegular.CheckmarkCircle24), CheckSetup);
        if (PanicDrill.Enabled(env))
            yield return Row(Pill("Test the kill switch", SymbolRegular.Shield24), TestKillSwitch);
        yield return Row(Pill("Restart FRIDAY", SymbolRegular.ArrowSync24), () => { _do.RestartDaemon(); Said("FRIDAY restarted."); });
        yield return Note("Something wrong? Save a short report to your desktop to send to whoever is helping. It has versions and which switches are on; no questions, answers, logs or keys.");
        yield return Row(Pill("Save a support report", SymbolRegular.DocumentSave24), SaveReport);
        if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), AskTrace.SwitchName))
            yield return Row(Pill("Copy last ask trace", SymbolRegular.Copy24), CopyLastAskTrace);
    }

    private async void CopyLastAskTrace()
    {
        try
        {
            Said("Reading last ask trace…");
            var (ok, output, _) = await Ctl.RunAsync(_install, AskTrace.CtlArgs, TimeSpan.FromSeconds(15));
            var result = AskTrace.Interpret(ok, output);
            if (!result.CanCopy)
            {
                if (ok)
                    Said(result.Message);
                else
                    MessageBox.Show(this, result.Message, "Copy last ask trace", MessageBoxButton.OK, MessageBoxImage.Warning);
                return;
            }
            if (Selection.TrySetText(result.TraceText))
                Said(result.Message);
            else
                MessageBox.Show(this, "The clipboard is busy, so the trace couldn't be copied.", "Copy last ask trace", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            MessageBox.Show(this, e.Message, "Copy last ask trace", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    private async void TestKillSwitch()
    {
        try
        {
            Said("Testing the kill switch…");
            var (ok, output, exitCode) = await Ctl.RunAsync(_install, PanicDrill.CtlArgs, TimeSpan.FromSeconds(15));
            var (success, text) = PanicDrill.FormatOutcome(ok, output, exitCode);
            var icon = success ? MessageBoxImage.Information : MessageBoxImage.Warning;
            MessageBox.Show(this, text, "Test the kill switch", MessageBoxButton.OK, icon);
        }
        catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            MessageBox.Show(this, e.Message, "Test the kill switch", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    private async void CheckSetup()
    {
        try
        {
            Said("Checking setup…");
            var (ok, output, exitCode) = await Ctl.RunAsync(_install, ["check", "--json"], TimeSpan.FromSeconds(15));
            var items = SetupCheck.Parse(output);
            if (items.Count == 0)
            {
                var fallback = string.IsNullOrWhiteSpace(output) ? SetupCheck.Format(output) : output.Trim();
                MessageBox.Show(this, fallback, "Check my setup", MessageBoxButton.OK, MessageBoxImage.Warning);
                return;
            }
            var icon = ok && exitCode == 0 ? MessageBoxImage.Information : MessageBoxImage.Warning;
            MessageBox.Show(this, SetupCheck.Format(output), "Check my setup", MessageBoxButton.OK, icon);
        }
        catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            MessageBox.Show(this, e.Message, "Check my setup", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    private async void CheckForUpdates()
    {
        // async void: anything unexpected is shown here instead of ending the tray.
        try
        {
            await CheckForUpdatesAsync();
        }
        catch (Exception e)
        {
            MessageBox.Show(this, "FRIDAY wasn't updated:\n\n" + e.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    private async Task CheckForUpdatesAsync()
    {
        Said("Checking for a newer FRIDAY…");
        var (r, reached) = await Updater.CheckAsync();
        if (r is null)
        {
            Said(Updates.NothingNewer(reached, Version()));
            return;
        }
        if (MessageBox.Show(this, $"FRIDAY {r.Version} is out (you have {Version()}). Download and install it now?\n\nFRIDAY closes while the installer runs and starts again when it finishes.",
                "FRIDAY", MessageBoxButton.YesNo, MessageBoxImage.Question) != MessageBoxResult.Yes)
            return;
        Said($"Downloading FRIDAY {r.Version}… (this can take a minute)");
        var keep = AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "update-rollback") ? _install.Paths : null;
        var problem = await Updater.InstallAsync(r, keep, Said, Elevation.StartCommand(_install), _install.Paths);
        if (problem is not null)
        {
            Said("FRIDAY wasn't updated.");
            MessageBox.Show(this, "FRIDAY wasn't updated:\n\n" + problem, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
            return;
        }
        // Long enough to read the line above, then FRIDAY quits so the installer can replace its files.
        await Task.Delay(TimeSpan.FromSeconds(2));
        _do.QuitForUpdate();
    }

    private void SaveReport()
    {
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var voice = !Speaking.Installed(_install.Paths) ? "not set up" : Speaking.Enabled(_install.Paths) ? "on" : "off";
        var text = SupportReport.Build(Version(), Environment.OSVersion.VersionString,
            DaemonState.Read(_install.Paths.StateFile).Detail, AppSettings.UsingFreeModels(env),
            AppSettings.DesktopControlOn(env), AppSettings.ScreenTextOn(env), voice);
        var file = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "FRIDAY support report.txt");
        try
        {
            File.WriteAllText(file, text);
            Said("Saved to your desktop: FRIDAY support report.txt");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            MessageBox.Show(this, "Couldn't save the report: " + e.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    private IEnumerable<UIElement> General()
    {
        var admin = Elevation.Enabled();
        yield return Switch(
            "Start FRIDAY when I sign in",
            admin
                ? "Administrator start-up (below) is on, so Windows starts FRIDAY at sign-in through its task scheduler."
                : "FRIDAY waits in the tray so Win+Y works right away.",
            _install.StartsAtLogin || admin,
            on => _install.StartsAtLogin = on,
            enabled: !admin);
        yield return Switch(
            "Start with administrator rights",
            "Lets FRIDAY control apps that run as administrator (an app like that ignores keys and clicks from a normal program). " +
            "Everything FRIDAY does then runs with those rights, so only turn it on if you need it. " +
            "Windows asks for permission once, now; after that FRIDAY starts at every sign-in without asking. " +
            "It runs a copy of FRIDAY kept under Program Files, which only administrators can change; after FRIDAY updates, turn this off and on again to update the copy. " +
            (Elevation.IsElevated() ? "FRIDAY is running as administrator now." : "Takes effect the next time FRIDAY starts."),
            admin,
            SetAdministrator);

        var env = EnvFile.Load(_install.Paths.EnvFile);
        yield return Switch(
            "Simple mode",
            "Plain-language answers with short sentences and everyday words, and developer switches (MCP tools, coding-agent cards, missions, traces) turned off. Turning it off puts your switches back as they were.",
            SimpleMode.IsOn(_install.Paths, env),
            SetSimpleMode);
        yield return Caption("Proxy");
        yield return ProxyRow(EnvFile.Load(_install.Paths.EnvFile));

        // Features, each with its switch (all on to start). The daemon reads the list live from friday.env
        // (live_env), so a switch counts from the next request; only the seven in the restart list below are
        // read once at start (a daemon environment variable or a started helper), so turning those restarts it.
        yield return Caption("Features");
        foreach (var (name, what) in AppSettings.Features)
        {
            if (name is SimpleMode.SwitchName or FreeTraining.SwitchName)
                continue;
            if (name == AgentControl.SwitchName)
            {
                // Writes into your agents' settings, so it asks first and goes through friday-ctl.
                yield return AgentHooksSwitch();
                continue;
            }
            if (name == QuietPreset.SwitchName)
            {
                yield return Switch(what, "Switch off if you don't want it.", QuietPreset.IsOn(env, File.Exists(QuietPreset.FlagFile(_install.Paths))), SetQuietPreset);
                continue;
            }
            if (name is AppSettings.AgentFirewallStrict or AppSettings.SpendingAllowance or AppSettings.PrivateBlocksInstalls or DesktopPet.SwitchName or PetRing.SwitchName or PetBubble.SwitchName or PetLiving.SwitchName or PetApprovals.SwitchName or PetEtiquette.SwitchName or PetDrop.SwitchName or PetProgress.SwitchName or PetGaze.SwitchName or TouchPause.SwitchName or "panic-pauses-music")
            {
                var flag = Path.Combine(_install.Paths.ConfigDir, name);
                yield return Switch(what, "Off unless you turn it on.", File.Exists(flag) && AppSettings.FeatureOn(env, name), on =>
                {
                    if (on)
                    {
                        Directory.CreateDirectory(_install.Paths.ConfigDir);
                        File.WriteAllText(flag, "");
                    }
                    else if (File.Exists(flag))
                    {
                        File.Delete(flag);
                    }
                    ChangeEnv(e => AppSettings.WithFeature(e, name, true), restart: false);
                });
                continue;
            }
            yield return Switch(what, "Switch off if you don't want it.", AppSettings.FeatureOn(env, name),
                on => ChangeEnv(e => AppSettings.WithFeature(e, name, on), restart: name is "couldnt-check" or "agent-resume" or "memory-file" or "screen-secret-check" or "live-web" or "model-per-job" or "screen-ocr"));
        }
        yield return Row(Pill("Restart FRIDAY", SymbolRegular.ArrowSync24), () => { _do.RestartDaemon(); Said("FRIDAY restarted."); });
        yield return Row(Pill("Open logs", SymbolRegular.DocumentBulletList24), _do.OpenLogs);
    }

    private IEnumerable<UIElement> Appearance()
    {
        var env = EnvFile.Load(_install.Paths.EnvFile);

        yield return Caption("Text size");
        var textScale = AppSettings.TextScalePercent(env);
        var sizes = new WrapPanel { Orientation = Orientation.Horizontal };
        foreach (var step in AppSettings.TextScaleSteps)
        {
            var pick = Pill($"{step}%", primary: step == textScale);
            pick.Margin = new Thickness(0, 0, 8, 8);
            var chosen = step;
            pick.Click += (_, _) =>
            {
                ChangeEnv(e => AppSettings.WithTextScale(e, chosen), restart: false);
                FluentApp.ApplyTheme();
                Show("Appearance", animate: false);
            };
            sizes.Children.Add(pick);
        }
        yield return sizes;
        yield return Note("Scales text across FRIDAY's windows (100%, 115%, 130%, or 150%).");

        yield return Caption("High contrast");
        yield return Switch(
            "Follow Windows high contrast",
            "When Windows high contrast is on, FRIDAY uses your Windows high-contrast colours instead of its dark palette.",
            AppSettings.HighContrastFollowOn(env),
            on =>
            {
                ChangeEnv(e => AppSettings.WithHighContrastFollow(e, on), restart: false);
                FluentApp.ApplyTheme();
                Show("Appearance", animate: false);
            });
        yield return Pair("Windows high contrast", SystemParameters.HighContrast ? "On" : "Off");

        yield return Caption("Colours");
        var palette = AppSettings.PaletteName(env);
        var colours = new WrapPanel { Orientation = Orientation.Horizontal };
        foreach (var p in AppSettings.Palettes)
        {
            var label = char.ToUpperInvariant(p[0]) + p[1..];
            var pick = Pill(label, primary: p == palette);
            pick.Margin = new Thickness(0, 0, 8, 8);
            var chosen = p;
            pick.Click += (_, _) =>
            {
                ChangeEnv(e => AppSettings.WithPalette(e, chosen), restart: false);
                FluentApp.ApplyPalette(chosen);
                Show("Appearance", animate: false);
            };
            colours.Children.Add(pick);
        }
        yield return colours;
        yield return Note("Windows you open from now on use it; restart the tray for the menu and icon colours.");

        // Which character the desktop pet is (FRIDAY Shell's Control drawer has the same row): off, then the six, Cookie unless picked.
        yield return Caption("Desktop pet");
        var petPick = PetChoice.Pick(env);
        var pets = new WrapPanel { Orientation = Orientation.Horizontal };
        foreach (var p in PetChoice.Choices)
        {
            var pick = Pill(PetChoice.Label(p), primary: p == petPick);
            pick.Margin = new Thickness(0, 0, 8, 8);
            var chosen = p;
            pick.Click += (_, _) =>
            {
                ChangeEnv(e => PetChoice.WithPick(e, chosen), restart: false);
                Show("Appearance", animate: false);
            };
            pets.Children.Add(pick);
        }
        yield return pets;
        yield return Note("Which of FRIDAY's pets sits on your desktop: Cookie, Ferro, Iris, Bolt, Kiri or Nox. The pet itself is switched on under General, Features; it changes within a couple of seconds. Only Cookie grows up and lives. With the living pet (pet-living and pet-life on) FRIDAY's family decides which pet you see: middle-click the pet to open the den and bring another out; this pick is used when that is off.");
    }

    private IEnumerable<UIElement> Privacy()
    {
        yield return Switch(
            "Private mode",
            "Nothing leaves this PC to a hosted AI model, and no window title is told to any model. Needs a local model to answer (Local AI). Turning it on or off restarts FRIDAY.",
            PrivateMode.On(_install.Paths),
            on => _ = TurnPrivateAsync(on));
        yield return Switch(
            "Stop everything (panic)",
            "Stops what FRIDAY does on its own: the goal in flight, agents, standing tasks, voice and reflexes, until you turn it off. The same switch is in the tray menu.",
            PanicSwitch.On(_install.Paths),
            on => SetPanic(on));
        yield return Switch(
            "Name the app when asking about a selection",
            "A question about selected text says which app (and window title) it came from, so answers fit. Off: only the text is sent.",
            SourceApp.Enabled(_install.Paths),
            on => SourceApp.SetEnabled(_install.Paths, on));
        yield return Switch(
            "Read a window's text for screen questions",
            "When you ask about your screen, FRIDAY may send the window's text instead of a screenshot, if the app offers enough of it. " +
            "That text can include words you can't see and goes to the AI provider you use. Password fields are skipped; key-like secrets are masked. Off by default.",
            AppSettings.ScreenTextOn(EnvFile.Load(_install.Paths.EnvFile)),
            on =>
            {
                if (on && MessageBox.Show(this,
                        "FRIDAY would send a window's text (it can include words that are not on screen) to your AI provider instead of a screenshot.\n\nTurn it on?",
                        "Read a window's text", MessageBoxButton.YesNo, MessageBoxImage.Question, MessageBoxResult.No) != MessageBoxResult.Yes)
                {
                    Show("Privacy");
                    return;
                }
                ChangeEnv(env => AppSettings.WithScreenText(env, on));
            });
        yield return Row(Pill("What left this PC…", SymbolRegular.ArrowUpload24), _do.ShowEgress);
        if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "offline-proof"))
            yield return Row(Pill("Prove what left today…", SymbolRegular.ShieldCheckmark24), OfflineProof);
        if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "backup"))
        {
            yield return Row(Pill("Back up FRIDAY…", SymbolRegular.Archive24), BackUp);
            yield return Row(Pill("Restore from a backup…", SymbolRegular.ArrowReset24), RestoreBackup);
        }
        if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "risk-table"))
            yield return Row(Pill("What FRIDAY may do on its own…", SymbolRegular.ShieldCheckmark24), ShowRisks);
        yield return Row(Pill("Check the action log…", SymbolRegular.DocumentCheckmark24), VerifyLog);
        if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "usage-page"))
            yield return Row(Pill("Usage and speed…", SymbolRegular.TopSpeed24), ShowUsage);
        yield return Row(Pill("What FRIDAY remembers about you…", SymbolRegular.Bookmark24), OpenMemoryFile);
        yield return Row(Pill("Bring in notes from another assistant…", SymbolRegular.ArrowImport24), ImportMemory);
        if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "memory-tidy"))
            yield return Row(Pill("Tidy what FRIDAY remembers…", SymbolRegular.Broom24), TidyMemory);
        yield return Row(Pill("Forget saved data…", SymbolRegular.Delete24), _do.ForgetSavedData);
        if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "data-removal"))
        {
            yield return Note("My FRIDAY data: uninstalling FRIDAY keeps its folders. This lists them and removes them after you type yes.");
            yield return Row(Pill("Remove my FRIDAY data…", SymbolRegular.Delete24), _do.RemoveMyData);
        }
    }

    private async void SetPanic(bool on)
    {
        var (_, said) = await Ctl.RunAsync(_install, ["panic", on ? "on" : "off"], TimeSpan.FromSeconds(20));
        Said(said.Trim());
    }

    /// <summary>A checked backup of settings, memory and history, in "FRIDAY backups" in the user folder.</summary>
    private async void BackUp()
    {
        var (_, said) = await Ctl.RunAsync(_install, ["backup"], TimeSpan.FromSeconds(120));
        MessageBox.Show(this, said.Trim(), "Back up FRIDAY", MessageBoxButton.OK, MessageBoxImage.Information);
    }

    /// <summary>Restores a backup folder: checked first; what it replaces is kept aside.</summary>
    private async void RestoreBackup()
    {
        var pick = new Microsoft.Win32.OpenFolderDialog { Title = "Choose a FRIDAY backup folder" };
        if (pick.ShowDialog(this) != true)
            return;
        if (MessageBox.Show(this,
                "FRIDAY checks the backup first. Your current settings, memory and history are kept aside (before-restore), and your API keys stay. Restore it?",
                "Restore from a backup", MessageBoxButton.YesNo, MessageBoxImage.Question, MessageBoxResult.No) != MessageBoxResult.Yes)
            return;
        var (_, said) = await Ctl.RunAsync(_install, ["backup", "restore", pick.FolderName], TimeSpan.FromSeconds(120));
        MessageBox.Show(this, said.Trim(), "Restore from a backup", MessageBoxButton.OK, MessageBoxImage.Information);
    }

    /// <summary>Every tool action and whether it runs, is watched, asks first or never runs.</summary>
    private async void VerifyLog()
    {
        var (ok, said) = await Ctl.RunAsync(_install, ["verify-log"], TimeSpan.FromSeconds(15));
        MessageBox.Show(this, said.Trim(), "Check the action log", MessageBoxButton.OK,
            ok ? MessageBoxImage.Information : MessageBoxImage.Warning);
    }

    /// <summary>What went off this PC in the last day, and what FRIDAY is connected to now.</summary>
    private async void OfflineProof()
    {
        var (_, said) = await Ctl.RunAsync(_install, ["offline-proof", "24"], TimeSpan.FromSeconds(20));
        MessageBox.Show(this, said.Trim(), "What left this PC", MessageBoxButton.OK, MessageBoxImage.Information);
    }

    private async void ShowRisks()
    {
        var (_, said) = await Ctl.RunAsync(_install, ["risks"], TimeSpan.FromSeconds(15));
        MessageBox.Show(this, said.Trim(), "What FRIDAY may do on its own", MessageBoxButton.OK, MessageBoxImage.Information);
    }

    /// <summary>Agent steps waiting for an answer, runs going now, standing tasks and runs finished lately.</summary>
    private async void ShowActivity()
    {
        var (_, said) = await Ctl.RunAsync(_install, ["activity"], TimeSpan.FromSeconds(15));
        MessageBox.Show(this, said.Trim(), "Everything running", MessageBoxButton.OK, MessageBoxImage.Information);
    }

    /// <summary>What a read-only friday-ctl command prints, in a box.</summary>
    private async void ShowCtl(string title, params string[] args)
    {
        var (_, said) = await Ctl.RunAsync(_install, args, TimeSpan.FromSeconds(15));
        MessageBox.Show(this, said.Trim(), title, MessageBoxButton.OK, MessageBoxImage.Information);
    }

    /// <summary>Calls, failures, free-limit hits and speed per provider, from this PC's egress log.</summary>
    private async void ShowUsage()
    {
        var (_, said) = await Ctl.RunAsync(_install, ["usage"], TimeSpan.FromSeconds(15));
        MessageBox.Show(this, said.Trim(), "Usage and speed", MessageBoxButton.OK, MessageBoxImage.Information);
    }

    /// <summary>The memory file in Notepad (made first, with a line saying how).</summary>
    private void OpenMemoryFile()
    {
        var file = _install.Paths.MemoryFile;
        try
        {
            if (!File.Exists(file))
            {
                Directory.CreateDirectory(Path.GetDirectoryName(file)!);
                File.WriteAllText(file, "# What FRIDAY remembers about you. Edit freely: one \"- \" line each.\n");
            }
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("notepad.exe", $"\"{file}\"") { UseShellExecute = false });
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.ComponentModel.Win32Exception)
        {
            MessageBox.Show(this, e.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    /// <summary>Another assistant's notes (a CLAUDE.md, an exported memory list) into the
    /// memory file: friday-ctl shows what would be added, and adds it only on Yes.</summary>
    /// <summary>A shorter list of what FRIDAY remembers, proposed by the AI
    /// provider and put in place only on a yes.</summary>
    private async void TidyMemory()
    {
        Said("Asking your AI provider for a shorter list…");
        var (ok, said) = await Ctl.RunAsync(_install, ["memory", "tidy"], TimeSpan.FromSeconds(90));
        if (!ok || !said.Contains("tidy apply", StringComparison.Ordinal))
        {
            MessageBox.Show(this, said.Trim(), "Tidy memory", MessageBoxButton.OK, ok ? MessageBoxImage.Information : MessageBoxImage.Warning);
            return;
        }
        var shown = said.Replace("Nothing changed yet. friday memory tidy apply puts this in place.", "").Trim();
        if (MessageBox.Show(this, shown + "\n\nUse this list?", "Tidy memory", MessageBoxButton.YesNo,
                MessageBoxImage.Question, MessageBoxResult.No) != MessageBoxResult.Yes)
            return;
        var (_, applied) = await Ctl.RunAsync(_install, ["memory", "tidy", "apply"], TimeSpan.FromSeconds(15));
        MessageBox.Show(this, applied.Trim(), "Tidy memory", MessageBoxButton.OK, MessageBoxImage.Information);
    }

    private async void ImportMemory()
    {
        var pick = new Microsoft.Win32.OpenFileDialog
        {
            Title = "Notes from another assistant",
            Filter = "Notes (*.md;*.txt)|*.md;*.txt|All files (*.*)|*.*",
        };
        if (pick.ShowDialog(this) != true)
            return;
        var (ok, preview) = await Ctl.RunAsync(_install, ["memory", "import", pick.FileName], TimeSpan.FromSeconds(15));
        if (!ok || !preview.StartsWith("Would add", StringComparison.Ordinal))
        {
            MessageBox.Show(this, preview.Trim(), "FRIDAY", MessageBoxButton.OK, ok ? MessageBoxImage.Information : MessageBoxImage.Warning);
            return;
        }
        var lines = preview.Trim().Split('\n').Where(l => !l.StartsWith("Nothing was added", StringComparison.Ordinal)).ToList();
        var shown = string.Join("\n", lines.Take(21)) + (lines.Count > 21 ? $"\n… and {lines.Count - 21} more" : "");
        if (MessageBox.Show(this, shown + "\n\nAdd them?", "Bring in notes", MessageBoxButton.YesNo, MessageBoxImage.Question, MessageBoxResult.No) != MessageBoxResult.Yes)
            return;
        var (added, said) = await Ctl.RunAsync(_install, ["memory", "import", pick.FileName, "--apply"], TimeSpan.FromSeconds(15));
        MessageBox.Show(this, said.Trim(), "FRIDAY", MessageBoxButton.OK, added ? MessageBoxImage.Information : MessageBoxImage.Warning);
    }

    private IEnumerable<UIElement> Ai()
    {
        yield return Note("FRIDAY thinks with a language model. Free models work with no account; for anything private use your own key or account. Your key is stored only on this PC, in your profile.");
        yield return Row(Pill("Choose a provider and key…", SymbolRegular.Key24, primary: true), _do.ChooseProvider);
        yield return Row(Pill("Connect an account…", SymbolRegular.PersonAccounts24), _do.ConnectAccounts);
        var env = EnvFile.Load(_install.Paths.EnvFile);
        yield return FreeTrainingRow(env);
        yield return Note("Model per job: name a model as provider/model (groq/llama-3.3-70b-versatile) and that job tries it first; the usual order covers it when it fails. Empty is automatic. The card under an answer names the model that gave it.");
        foreach (var (job, variable, what) in AppSettings.ModelJobs)
            yield return ModelPickRow(job, variable, what, env.GetValueOrDefault(variable, ""));
    }

    private UIElement FreeTrainingRow(IReadOnlyDictionary<string, string> env)
    {
        var current = FreeTraining.ReadLocal(_install.Paths, env);
        var updating = false;
        var toggle = new ToggleSwitch
        {
            IsChecked = FreeTraining.IsAllowed(current),
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(16, 0, 0, 0),
        };
        AutomationProperties.SetName(toggle, "Allow free models that may train on prompts");

        var stateText = StyledText(new TextBlock
        {
            Text = FreeTraining.DescribeState(current),
            FontWeight = FontWeights.SemiBold,
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 4, 0, 0),
        }, "FontSizeSmall", "Text", "LineHeightSmall");

        var disclaimerText = StyledText(new TextBlock
        {
            Text = FreeTraining.Disclaimer,
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 4, 0, 0),
        }, "FontSizeSmall", "Subtext", "LineHeightSmall");

        var text = new StackPanel();
        text.Children.Add(StyledText(new TextBlock
        {
            Text = "Allow free models that may train on prompts",
            FontWeight = FontWeights.SemiBold,
            TextWrapping = TextWrapping.Wrap,
        }, "FontSizeBody", "Text"));
        text.Children.Add(stateText);
        text.Children.Add(disclaimerText);

        async Task ApplyToggleAsync(bool allow)
        {
            if (updating)
                return;
            toggle.IsEnabled = false;
            try
            {
                var (ok, output, _) = await Ctl.RunAsync(_install, FreeTraining.CtlArgsFor(allow), TimeSpan.FromSeconds(10));
                if (!ok)
                {
                    updating = true;
                    toggle.IsChecked = !allow;
                    updating = false;
                    var msg = string.IsNullOrWhiteSpace(output) ? "Could not update free model training setting." : output.Trim();
                    MessageBox.Show(this, msg, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
                    return;
                }
                var updated = FreeTraining.ParseStatus(output) ?? (allow ? FreeTrainingChoice.Yes : FreeTrainingChoice.No);
                stateText.Text = FreeTraining.DescribeState(updated);
                _do.RestartDaemon();
                Said("Saved. FRIDAY restarted.");
            }
            catch (Exception e)
            {
                updating = true;
                toggle.IsChecked = !allow;
                updating = false;
                MessageBox.Show(this, e.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
            }
            finally
            {
                toggle.IsEnabled = true;
            }
        }

        toggle.Checked += (_, _) => _ = ApplyToggleAsync(true);
        toggle.Unchecked += (_, _) => _ = ApplyToggleAsync(false);

        async Task RefreshStatusAsync()
        {
            var (ok, output, _) = await Ctl.RunAsync(_install, FreeTraining.StatusCtlArgs, TimeSpan.FromSeconds(5));
            if (!ok || IsClosed || _current != "AI")
                return;
            if (FreeTraining.ParseStatus(output) is { } parsed)
            {
                updating = true;
                toggle.IsChecked = FreeTraining.IsAllowed(parsed);
                updating = false;
                stateText.Text = FreeTraining.DescribeState(parsed);
            }
        }
        _ = RefreshStatusAsync();

        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(toggle, 1);
        grid.Children.Add(text);
        grid.Children.Add(toggle);
        return Surface(grid);
    }

    private UIElement ProxyRow(IReadOnlyDictionary<string, string> env)
    {
        var current = ProxySetting.Current(env);
        var row = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 4, 0, 4) };
        var box = new TextBox
        {
            Text = current is null ? "" : ProxySetting.Mask(current),
            Width = 320,
            Padding = new Thickness(8, 5, 8, 5),
            Margin = new Thickness(0, 0, 8, 0),
            VerticalContentAlignment = VerticalAlignment.Center,
        };
        box.SetResourceReference(Control.FontSizeProperty, "FontSizePair");
        box.SetResourceReference(Control.ForegroundProperty, "Text");
        box.SetResourceReference(System.Windows.Controls.Primitives.TextBoxBase.CaretBrushProperty, "Ember");
        box.SetResourceReference(Control.BackgroundProperty, "Well");
        box.SetResourceReference(Control.BorderBrushProperty, "Hairline");
        AutomationProperties.SetName(box, "Proxy for FRIDAY's own requests");
        var save = Pill("Save", SymbolRegular.Checkmark24);
        save.Click += (_, _) =>
        {
            var text = box.Text.Trim();
            if (text.Length > 0 && !ProxySetting.Valid(text))
            {
                Said("A proxy starts with http://, https:// or socks5:// and has a host. Empty removes it.");
                return;
            }
            // The box shows the masked address; saving it unchanged keeps the stored one.
            if (current is not null && text == ProxySetting.Mask(current))
            {
                Said("Saved.");
                return;
            }
            ChangeEnv(e => ProxySetting.With(e, text));
        };
        row.Children.Add(box);
        row.Children.Add(save);
        return row;
    }

    private UIElement ModelPickRow(string job, string variable, string what, string current)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 4, 0, 4) };
        var label = StyledText(new TextBlock
        {
            Text = job,
            ToolTip = what,
            MinWidth = 84,
            Margin = new Thickness(0, 0, 12, 0),
            VerticalAlignment = VerticalAlignment.Center,
        }, "FontSizeNav");
        var box = new TextBox
        {
            Text = current,
            Width = 280,
            Padding = new Thickness(8, 5, 8, 5),
            Margin = new Thickness(0, 0, 8, 0),
            VerticalContentAlignment = VerticalAlignment.Center,
        };
        box.SetResourceReference(Control.FontSizeProperty, "FontSizePair");
        box.SetResourceReference(Control.ForegroundProperty, "Text");
        box.SetResourceReference(System.Windows.Controls.Primitives.TextBoxBase.CaretBrushProperty, "Ember");
        box.SetResourceReference(Control.BackgroundProperty, "Well");
        box.SetResourceReference(Control.BorderBrushProperty, "Hairline");
        AutomationProperties.SetName(box, $"Model for {job.ToLowerInvariant()}: {what}");
        var save = Pill("Save", SymbolRegular.Checkmark24);
        save.Click += (_, _) =>
        {
            if (!AppSettings.IsModelPick(box.Text))
            {
                Said("Name the model as provider/model, or leave it empty for automatic.");
                return;
            }
            ChangeEnv(e => AppSettings.WithModelPick(e, variable, box.Text));
        };
        row.Children.Add(label);
        row.Children.Add(box);
        row.Children.Add(save);
        return row;
    }

    private IEnumerable<UIElement> LocalAiSection()
    {
        yield return Note("Local AI runs on this computer: it works offline, but it uses your computer's memory and processor. Sized to what your machine can handle.");
        yield return BuildLocalAiCard();
    }

    private UIElement BuildLocalAiCard()
    {
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var (isOn, currentModel) = LocalAi.GetCurrentState(env);

        LocalAiInfo? recommendedInfo = null;

        var machineVal = StyledText(new TextBlock
        {
            Text = "Detecting...",
            TextWrapping = TextWrapping.Wrap,
        }, "FontSizePair");
        var modelVal = StyledText(new TextBlock
        {
            Text = "Checking presets...",
            TextWrapping = TextWrapping.Wrap,
        }, "FontSizePair");
        var stateVal = StyledText(new TextBlock
        {
            Text = isOn ? $"on: {currentModel}" : "not set up",
            TextWrapping = TextWrapping.Wrap,
        }, "FontSizePair");
        var progressText = StyledText(new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 8, 0, 0),
            Visibility = Visibility.Collapsed,
        }, "FontSizeSmall", "Subtext", "LineHeightSmall");
        var progressBar = new System.Windows.Controls.ProgressBar
        {
            Minimum = 0,
            Maximum = 100,
            Height = 6,
            Margin = new Thickness(0, 6, 0, 0),
            Visibility = Visibility.Collapsed,
        };
        AutomationProperties.SetName(progressBar, "Download progress");
        var errorText = StyledText(new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 8, 0, 0),
            Visibility = Visibility.Collapsed,
        }, "FontSizeSmall", "Ember", "LineHeightSmall");

        // Which engine runs the model: Ollama (its own app and service) or
        // llama.cpp (its release build, run by FRIDAY itself).
        var engine = env.TryGetValue("LLAMACPP_BASE_URL", out var curUrl) && curUrl.TrimEnd('/') == LocalAi.LlamaBaseUrl ? "llamacpp" : "ollama";
        var useOllama = Pill("Ollama", SymbolRegular.Box24);
        var useLlama = Pill("llama.cpp", SymbolRegular.Box24);
        useLlama.Margin = new Thickness(10, 0, 0, 0);
        var engineNote = StyledText(new TextBlock { TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 6, 0, 0) }, "FontSizeSmall", "Subtext");
        void ShowEngine()
        {
            useOllama.SetResourceReference(FrameworkElement.StyleProperty, engine == "ollama" ? "PrimaryPill" : "Pill");
            useLlama.SetResourceReference(FrameworkElement.StyleProperty, engine == "llamacpp" ? "PrimaryPill" : "Pill");
            engineNote.Text = engine == "ollama"
                ? "Ollama: installed with winget if it isn't here; it keeps running in the background and other apps can use it too."
                : "llama.cpp: its official build (pinned, checked) runs inside FRIDAY only while local AI is on, and sleeps after five idle minutes.";
        }
        useOllama.Click += (_, _) => { engine = "ollama"; ShowEngine(); };
        useLlama.Click += (_, _) => { engine = "llamacpp"; ShowEngine(); };
        ShowEngine();

        var setupBtn = Pill("Set up local AI", SymbolRegular.ArrowDownload24, primary: true);
        var turnOffBtn = Pill("Turn off", SymbolRegular.Power24);
        turnOffBtn.Visibility = isOn ? Visibility.Visible : Visibility.Collapsed;
        turnOffBtn.Margin = new Thickness(10, 0, 0, 0);

        turnOffBtn.Click += (_, _) =>
        {
            errorText.Visibility = Visibility.Collapsed;
            progressText.Visibility = Visibility.Collapsed;
            ChangeEnv(LocalAi.TurnOffLocalAi);
            _do.LocalAiChanged();
            stateVal.Text = "not set up";
            turnOffBtn.Visibility = Visibility.Collapsed;
        };

        setupBtn.Click += async (_, _) =>
        {
            if (recommendedInfo == null || string.IsNullOrEmpty(recommendedInfo.RecommendedModel))
            {
                errorText.Text = recommendedInfo?.Note ?? "No recommended local model fits this computer.";
                errorText.Visibility = Visibility.Visible;
                return;
            }

            var model = recommendedInfo.RecommendedModel;
            var vision = recommendedInfo.Vision;

            setupBtn.IsEnabled = false;
            turnOffBtn.IsEnabled = false;
            errorText.Visibility = Visibility.Collapsed;
            progressText.Text = "Starting local AI setup...";
            progressText.Visibility = Visibility.Visible;

            var chosen = engine;
            var gpu = recommendedInfo.VramMb is > 0;
            var (success, errorMsg) = await Task.Run<(bool Success, string? Error)>(async () =>
            {
                try
                {
                    if (chosen == "llamacpp")
                    {
                        await Dispatcher.InvokeAsync(() => { progressText.Text = $"Downloading llama.cpp and {model}..."; progressBar.Visibility = Visibility.Visible; });
                        var vis = vision;
                        // A running llama-server would lock the build being replaced.
                        await Dispatcher.InvokeAsync(_do.StopLlama);
                        var (llOk, llOut) = await Ctl.RunAsync(_install, ["local-ai", "install-llamacpp", model, gpu ? "--gpu" : "--cpu"],
                            TimeSpan.FromMinutes(90),
                            line =>
                            {
                                if (LocalAi.ParseProgress(line) is var (p, d, t))
                                    Dispatcher.InvokeAsync(() => { progressBar.Value = p; progressText.Text = $"Downloading: {LocalAi.FormatProgress(p, d, t)}"; });
                                else if (line.StartsWith("done vision="))
                                    vis = line.EndsWith('1');
                            });
                        await Dispatcher.InvokeAsync(() => progressBar.Visibility = Visibility.Collapsed);
                        if (!llOk)
                            return (false, "Could not set up llama.cpp: " + llOut.Trim().Split('\n').LastOrDefault());
                        var (lfOk, lfOut) = await Ctl.RunAsync(_install, ["local-ai", "local-first", model, "auto"], TimeSpan.FromSeconds(15));
                        await Dispatcher.InvokeAsync(() =>
                        {
                            ChangeEnv(e => LocalAi.WithLocalAi(e, model, vis, lfOk && lfOut.Trim() == "1", LocalAi.LlamaBaseUrl));
                            _do.LocalAiChanged();
                            progressText.Text = "Starting llama.cpp...";
                        });
                        return await LlamaReadyAsync() switch
                        {
                            LlamaStart.Ready => (true, null),
                            LlamaStart.Loading => (true, LlamaLoading),
                            _ => (false, LlamaNotReady),
                        };
                    }
                    if (!ProcessRunner.IsOllamaInstalled(out var ollamaExe))
                    {
                        await Dispatcher.InvokeAsync(() => progressText.Text = "Installing Ollama (via winget)...");
                        // winget is an app alias in WindowsApps, which a tray started at sign-in may not have on PATH.
                        var winget = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Microsoft", "WindowsApps", "winget.exe");
                        var (wingetOk, wingetOut) = await ProcessRunner.RunAsync(File.Exists(winget) ? winget : "winget",
                            ["install", "--id", "Ollama.Ollama", "-e", "--disable-interactivity", "--accept-source-agreements", "--accept-package-agreements"],
                            TimeSpan.FromMinutes(10),
                            line => Dispatcher.InvokeAsync(() => progressText.Text = line));
                        // An installer can end non-zero (say, a reboot is wanted) and still have installed it.
                        if (!wingetOk && !ProcessRunner.IsOllamaInstalled(out _))
                        {
                            var last = wingetOut.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).LastOrDefault() ?? "";
                            return (false, "Could not install Ollama with winget" + (last.Length > 0 ? $": {last}" : ".") + " You can install it from ollama.com, then press Set up local AI again.");
                        }

                        if (!ProcessRunner.IsOllamaInstalled(out ollamaExe))
                            ollamaExe = "ollama";
                    }

                    await Dispatcher.InvokeAsync(() => progressText.Text = "Starting Ollama...");
                    if (!await ProcessRunner.EnsureOllamaRunningAsync(ollamaExe))
                        return (false, "Ollama is installed but didn't start. Open Ollama once from the Start menu, then try again.");

                    // Through Ollama's own API, which says how far it is; `ollama
                    // pull` if that can't be had.
                    await Dispatcher.InvokeAsync(() => { progressText.Text = $"Downloading {model}..."; progressBar.Visibility = Visibility.Visible; });
                    var (pullOk, _) = await Ctl.RunAsync(_install, ["local-ai", "pull", model], TimeSpan.FromMinutes(60),
                        line =>
                        {
                            if (LocalAi.ParseProgress(line) is var (p, d, t))
                                Dispatcher.InvokeAsync(() =>
                                {
                                    progressBar.Value = p;
                                    progressText.Text = $"Downloading {model}: {LocalAi.FormatProgress(p, d, t)}";
                                });
                        });
                    if (!pullOk)
                        (pullOk, _) = await ProcessRunner.RunAsync(ollamaExe,
                            ["pull", model],
                            TimeSpan.FromMinutes(30),
                            line => Dispatcher.InvokeAsync(() => progressText.Text = line));
                    await Dispatcher.InvokeAsync(() => progressBar.Visibility = Visibility.Collapsed);
                    if (!pullOk)
                        return (false, $"Could not download {model} with Ollama.");

                    await Dispatcher.InvokeAsync(() => progressText.Text = "Configuring model priority...");
                    var (ctlOk, ctlOut) = await Ctl.RunAsync(_install, ["local-ai", "local-first", model, "auto"], TimeSpan.FromSeconds(15));
                    var localFirst = ctlOk && ctlOut.Trim() == "1";

                    await Dispatcher.InvokeAsync(() =>
                    {
                        ChangeEnv(e => LocalAi.WithLocalAi(e, model, vision, localFirst));
                        _do.LocalAiChanged();
                    });

                    return (true, null);
                }
                catch (Exception ex)
                {
                    return (false, "Local AI setup failed: " + ex.Message);
                }
            });

            setupBtn.IsEnabled = true;
            turnOffBtn.IsEnabled = true;

            if (success)
            {
                // Still loading: on, and says so until it answers.
                progressText.Text = errorMsg ?? "";
                progressText.Visibility = errorMsg is null ? Visibility.Collapsed : Visibility.Visible;
                errorText.Visibility = Visibility.Collapsed;
                stateVal.Text = errorMsg is null ? $"on: {model}" : $"on: {model} (still loading)";
                if (errorMsg is not null)
                    WhenLlamaReady(() => { stateVal.Text = $"on: {model}"; progressText.Visibility = Visibility.Collapsed; });
                turnOffBtn.Visibility = Visibility.Visible;
            }
            else
            {
                progressText.Visibility = Visibility.Collapsed;
                errorText.Text = errorMsg ?? "Local AI setup failed.";
                errorText.Visibility = Visibility.Visible;
            }
        };

        var stack = new StackPanel();
        stack.Children.Add(PairRow("This computer", machineVal));
        stack.Children.Add(HairlineDivider());
        stack.Children.Add(PairRow("Recommended model", modelVal));
        stack.Children.Add(HairlineDivider());
        stack.Children.Add(PairRow("Current state", stateVal));
        stack.Children.Add(progressText);
        stack.Children.Add(progressBar);
        stack.Children.Add(errorText);

        stack.Children.Add(Caption("Engine"));
        var engineRow = new StackPanel { Orientation = Orientation.Horizontal };
        engineRow.Children.Add(useOllama);
        engineRow.Children.Add(useLlama);
        stack.Children.Add(engineRow);
        stack.Children.Add(engineNote);

        var btnPanel = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 14, 0, 4) };
        btnPanel.Children.Add(setupBtn);
        btnPanel.Children.Add(turnOffBtn);
        stack.Children.Add(btnPanel);

        // Already on this PC: Ollama or llama.cpp with models downloaded
        // before; "Use" answers with one, nothing downloaded.
        var found = new StackPanel { Margin = new Thickness(0, 10, 0, 0) };
        stack.Children.Add(found);
        var busy = false;
        async Task UseAsync(LocalEngine engine, LocalModel m, Button button)
        {
            // One at a time: two would write the same files.
            if (busy)
                return;
            busy = true;
            try
            {
                await UseOneAsync(engine, m, button);
            }
            finally
            {
                busy = false;
            }
        }
        async Task UseOneAsync(LocalEngine engine, LocalModel m, Button button)
        {
            button.IsEnabled = false;
            errorText.Visibility = Visibility.Collapsed;
            if (engine.Engine == "ollama" && !engine.Running
                && !(ProcessRunner.IsOllamaInstalled(out var exe) && await ProcessRunner.EnsureOllamaRunningAsync(exe)))
            {
                errorText.Text = "Ollama didn't start. Open Ollama once from the Start menu, then try again.";
                errorText.Visibility = Visibility.Visible;
                button.IsEnabled = true;
                return;
            }
            // FRIDAY's own llama.cpp file: its llama-server gets that model
            // (also when it is already serving another one).
            var ownLlama = engine.Engine == "llamacpp"
                && File.Exists(Path.Combine(LocalAi.LlamaDir(_install.Paths), "models", m.Name));
            if (ownLlama)
            {
                var (llOk, llOut) = await Ctl.RunAsync(_install, ["local-ai", "install-llamacpp", m.Name], TimeSpan.FromMinutes(5));
                if (!llOk)
                {
                    errorText.Text = "Couldn't use it: " + llOut.Trim().Split('\n').LastOrDefault();
                    errorText.Visibility = Visibility.Visible;
                    button.IsEnabled = true;
                    return;
                }
            }
            var (ok, outText) = await Ctl.RunAsync(_install, ["local-ai", "local-first", m.Name, "auto"], TimeSpan.FromSeconds(15));
            if (!ok)
            {
                errorText.Text = "Couldn't turn it on: " + outText.Trim();
                errorText.Visibility = Visibility.Visible;
                button.IsEnabled = true;
                return;
            }
            ChangeEnv(e => LocalAi.WithLocalAi(e, m.Name, m.Vision, outText.Trim() == "1", engine.BaseUrl));
            _do.LocalAiChanged();
            var start = ownLlama ? await LlamaReadyAsync() : LlamaStart.Ready;
            if (start == LlamaStart.Failed)
            {
                errorText.Text = LlamaNotReady;
                errorText.Visibility = Visibility.Visible;
                button.IsEnabled = true;
                return;
            }
            var on = $"on: {m.Name} ({(engine.Engine == "ollama" ? "Ollama" : "llama.cpp")}, already on this PC";
            stateVal.Text = on + (start == LlamaStart.Loading ? ", still loading)" : ")");
            if (start == LlamaStart.Loading)
            {
                progressText.Text = LlamaLoading;
                progressText.Visibility = Visibility.Visible;
                WhenLlamaReady(() => { stateVal.Text = on + ")"; progressText.Visibility = Visibility.Collapsed; });
            }
            turnOffBtn.Visibility = Visibility.Visible;
            button.IsEnabled = true;
        }
        _ = Task.Run(async () =>
        {
            var (ok, json) = await Ctl.RunAsync(_install, ["local-ai", "engines", "--json"], TimeSpan.FromSeconds(15));
            var engines = ok ? LocalAi.ParseEngines(json).Where(e => e.Installed).ToList() : [];
            await Dispatcher.InvokeAsync(() =>
            {
                if (engines.Count == 0)
                    return;
                found.Children.Add(Caption("Already on this PC"));
                foreach (var engine in engines)
                {
                    found.Children.Add(StyledText(new TextBlock { Text = engine.Title, Margin = new Thickness(0, 4, 0, 4) }, "FontSizeSmall", "Subtext"));
                    if (engine.Models.Count == 0)
                        found.Children.Add(StyledText(new TextBlock { Text = "No models downloaded yet." }, "FontSizeSmall", "Subtext"));
                    var row = new WrapPanel();
                    foreach (var m in engine.Models)
                    {
                        var use = Pill("Use " + m.Label, SymbolRegular.CheckmarkCircle24);
                        use.Margin = new Thickness(0, 0, 8, 8);
                        // FRIDAY runs its own llama-server for its files; another server must be running.
                        use.IsEnabled = engine.Engine == "ollama" || engine.Running
                            || File.Exists(Path.Combine(LocalAi.LlamaDir(_install.Paths), "models", m.Name));
                        use.Click += async (_, _) => await UseAsync(engine, m, use);
                        row.Children.Add(use);
                    }
                    found.Children.Add(row);
                }
            });
        });

        _ = Task.Run(async () =>
        {
            try
            {
                var (detectOk, detectOut) = await Ctl.RunAsync(_install, ["local-ai", "detect"], TimeSpan.FromSeconds(10));
                var (presetsOk, presetsOut) = await Ctl.RunAsync(_install, ["local-ai", "presets", "--json"], TimeSpan.FromSeconds(10));
                if (detectOk && presetsOk)
                {
                    var info = LocalAi.Parse(detectOut, presetsOut);
                    recommendedInfo = info;
                    await Dispatcher.InvokeAsync(() =>
                    {
                        machineVal.Text = info.MachineSummary;
                        if (!string.IsNullOrEmpty(info.RecommendedModel))
                            modelVal.Text = $"{info.RecommendedModel} ({info.VisionSummary})";
                        else
                            modelVal.Text = info.Note ?? "No local model fits this PC.";
                    });
                }
                else
                {
                    await Dispatcher.InvokeAsync(() =>
                    {
                        machineVal.Text = "Could not detect machine hardware.";
                        modelVal.Text = "Could not load presets.";
                    });
                }
            }
            catch (Exception ex)
            {
                await Dispatcher.InvokeAsync(() =>
                {
                    errorText.Text = "Could not inspect hardware: " + ex.Message;
                    errorText.Visibility = Visibility.Visible;
                });
            }
        });

        return Surface(stack);
    }

    private Grid PairRow(string name, TextBlock valueBlock)
    {
        var grid = new Grid { Tag = PairTag, Margin = new Thickness(0, 9, 0, 9) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(210) });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        Grid.SetColumn(valueBlock, 1);
        grid.Children.Add(StyledText(new TextBlock { Text = name, TextTrimming = TextTrimming.CharacterEllipsis }, "FontSizePair", "Subtext"));
        grid.Children.Add(valueBlock);
        return grid;
    }

    private Button Download(string text, bool primary, string[] setup)
    {
        var button = Pill(text, SymbolRegular.ArrowDownload24, primary);
        button.Click += async (_, _) =>
        {
            button.IsEnabled = false;
            Said("Downloading the voice…");
            var (ok, output) = await Ctl.RunAsync(_install, setup, TimeSpan.FromMinutes(15));
            if (ok)
                Show("Voice");
            else
            {
                button.IsEnabled = true;
                MessageBox.Show(this, "The voice wasn't installed:\n\n" + output.Trim(), "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
            }
        };
        return button;
    }

    private IEnumerable<UIElement> Voice()
    {
        var paths = _install.Paths;
        // Talking to FRIDAY: hold the ask key and speak.
        var key = _do.Hotkeys.TryGetValue(AskKind.Plain, out var k) ? k : "Win+Y";
        yield return Caption("Talk to FRIDAY");
        if (!Listening.Installed(paths))
        {
            yield return Note($"Hold {key} and speak; let go and FRIDAY answers. Your speech becomes text on this PC (Moonshine, with whisper.cpp as the fallback) and only the text is asked, like a typed question. " +
                "It downloads once (about 300 MB, checked against fixed checksums). A tap still opens the ask box.");
            yield return Download("Set up talking", primary: true, setup: ["listen", "setup"]);
        }
        else
        {
            yield return Note($"Hold {key} and speak; let go and FRIDAY answers. A tap opens the ask box. " +
                "Your speech becomes text on this PC and is never kept. Switch it off under Features (hold-to-talk).");
            if (!Listening.HearingInstalled(paths))
            {
                yield return Note("Moonshine hears English more accurately and faster than whisper.cpp. It downloads once (about 150 MB, checked against fixed checksums) and whisper.cpp stays as the fallback.");
                yield return Download("Set up Moonshine hearing", primary: false, setup: ["listen", "hear", "install"]);
            }
            yield return Switch(
                "Listen for \"Hey Friday\"",
                "No key at all: say \"Hey Friday, what's the weather?\" (\"Hey Friday, keep listening\" for a conversation; \"Hey Friday, stop\" while it talks). " +
                "The microphone is on all the time while this is on, and uses some processor time whenever someone speaks; what is heard stays on this PC and only your question is asked. " +
                "The tray icon says when it is listening.",
                Listening.WakeOn(paths),
                on => { Listening.SetWake(paths, on); _do.WakeChanged(); });
            yield return Switch(
                "Show what was heard first",
                "What you said opens in the ask box before it is asked: fix a word and press Enter, or Esc to drop it.",
                Listening.PreviewOn(paths),
                on => Listening.SetPreview(paths, on));
        }
        yield return Switch(
            "Quiet sounds",
            "A soft sound when FRIDAY starts listening, when an answer is done, and when one fails (Windows' own sounds).",
            Sounds.On(paths),
            on => Sounds.Set(paths, on));
        yield return Caption("Spoken answers");
        if (!Speaking.Installed(paths))
        {
            yield return Note("FRIDAY can read its answers out loud in a voice that is made on this PC: nothing is sent anywhere to speak. " +
                "It downloads once (about 85 MB, checked against a fixed checksum) and runs on the CPU. The voice (Linnet, f1 or m1) is fast and natural, and starts speaking at once.");
            yield return Download("Download FRIDAY's voice", primary: true, setup: ["say", "--setup"]);
            yield return Note("Prefer a more expressive voice? Kokoro (Bella, and seven more to choose from) is about 150 MB, takes a few seconds before the first words and about 1 GB of memory while it speaks.");
            yield return Download("Download the Kokoro voice", primary: false, setup: ["say", "--setup", "kokoro"]);
            yield break;
        }
        yield return Switch(
            "Read answers out loud",
            "FRIDAY reads each answer as it appears, a sentence at a time. Closing the answer stops it. Code is skipped.",
            Speaking.Enabled(paths),
            on => Speaking.SetEnabled(paths, on));
        var picker = new ComboBox { Width = 240, HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(0, 0, 0, 12) };
        AutomationProperties.SetName(picker, "Voice");
        for (var i = 0; i < Speaking.Voices; i++)
            picker.Items.Add($"Voice {i + 1}");
        picker.SelectedIndex = Speaking.Speaker(paths);
        var loading = false;
        picker.SelectionChanged += (_, _) =>
        {
            if (loading || picker.SelectedIndex < 0)
                return;
            Speaking.SetSpeaker(paths, picker.SelectedIndex);
            Ctl.Say(_install, "Hi, I'm FRIDAY. This is how I sound.");
        };
        // The installed voice's own names (Bella, Heart, ...) replace "Voice 1, 2, ...".
        _ = Task.Run(async () =>
        {
            var (ok, output) = await Ctl.RunAsync(_install, ["say", "--voices"], TimeSpan.FromSeconds(15));
            var names = ok ? Speaking.ParseVoices(output) : [];
            if (names.Count == 0)
                return;
            await picker.Dispatcher.InvokeAsync(() =>
            {
                loading = true;
                var keep = Math.Min(Speaking.Speaker(paths), names.Count - 1);
                picker.Items.Clear();
                foreach (var n in names)
                    picker.Items.Add(n);
                picker.SelectedIndex = keep;
                loading = false;
            });
        });
        yield return Caption("Voice");
        yield return picker;
        yield return Row(Pill("Hear it", SymbolRegular.Play24), () => Ctl.Say(_install, "Hi, I'm FRIDAY. This is how I sound."));
        yield return Row(Pill("Stop", SymbolRegular.Stop24), () => Ctl.StopSaying(_install));
        // How much of an answer is said; the card always shows all of it.
        var length = new ComboBox { Width = 240, HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(0, 0, 0, 12) };
        AutomationProperties.SetName(length, "How much is said");
        foreach (var (_, label) in Speaking.Lengths)
            length.Items.Add(label);
        length.SelectedIndex = Math.Max(0, Speaking.Lengths.ToList().FindIndex(l => l.Value == Speaking.Length(paths)));
        length.SelectionChanged += (_, _) =>
        {
            if (length.SelectedIndex >= 0)
                Speaking.SetLength(paths, Speaking.Lengths[length.SelectedIndex].Value);
        };
        yield return Caption("How much is said");
        yield return length;
    }

    private IEnumerable<UIElement> Desktop()
    {
        yield return Switch(
            "Let FRIDAY control my desktop when I ask",
            "Say \"focus Notepad\", \"open Brave\", \"set the volume to 30\", \"pause the music\", \"switch to desktop 2\". " +
            "FRIDAY only does this when you ask; closing a window always asks first and shows the exact action. Off: FRIDAY answers questions but does not act.",
            AppSettings.DesktopControlOn(EnvFile.Load(_install.Paths.EnvFile)),
            on => ChangeEnv(env => AppSettings.WithDesktopControl(env, on)));
        // How much it may do without asking: one of three, the current one highlighted.
        yield return Caption("How much FRIDAY may do on its own");
        var mode = AppSettings.AutonomyMode(EnvFile.Load(_install.Paths.EnvFile));
        var modes = new StackPanel { Orientation = Orientation.Horizontal };
        foreach (var (m, label, icon) in new[]
        {
            ("ask-all", "Ask before every action", SymbolRegular.HandRight24),
            ("ask-risky", "Ask only for risky ones", SymbolRegular.Shield24),
            ("act", "Act, then tell me", SymbolRegular.Flash24),
        })
        {
            var pick = Pill(label, icon, primary: m == mode);
            pick.Margin = new Thickness(0, 0, 8, 0);
            pick.Click += (_, _) =>
            {
                ChangeEnv(env => AppSettings.WithAutonomy(env, m));
                Show("Desktop control");
            };
            modes.Children.Add(pick);
        }
        yield return modes;
        yield return Note(mode switch
        {
            "ask-all" => "FRIDAY asks before every action, a window or the volume too.",
            "act" => "FRIDAY does what it would have asked about, then a notification says what it did. The daemon still runs only that exact action.",
            _ => "FRIDAY asks before running a command, writing a file, opening an app or anything that can't be undone, like closing a window.",
        });
        // What FRIDAY did lately, so a window that moved or a program that opened has an explanation.
        var done = ActionLog.ReadNewestFirst(_install.Paths.ActionsFile, 8);
        yield return Caption("What FRIDAY did");
        if (done.Count == 0)
            yield return Pair("Lately", "Nothing yet");
        foreach (var a in done)
            yield return Pair(EgressLog.FormatLocalTime(a.Ts), ActionLog.Describe(a));
    }

    private UIElement AgentFirewallStrictSwitch(string title, IReadOnlyDictionary<string, string> env)
    {
        var flag = AppSettings.AgentFirewallStrictFlag(_install.Paths);
        return Switch(title, "Off unless you turn it on.", File.Exists(flag) && AppSettings.FeatureOn(env, AppSettings.AgentFirewallStrict), on =>
        {
            if (on)
            {
                Directory.CreateDirectory(_install.Paths.ConfigDir);
                File.WriteAllText(flag, "");
            }
            else if (File.Exists(flag))
            {
                File.Delete(flag);
            }
            ChangeEnv(e => AppSettings.WithFeature(e, AppSettings.AgentFirewallStrict, true), restart: false);
        });
    }

    private IEnumerable<UIElement> Agents()
    {
        var env = EnvFile.Load(_install.Paths.EnvFile);
        yield return Switch(
            "Let FRIDAY run coding agents",
            "Run coding agents (such as opencode, agy, or Claude Code) to carry out tasks. Routine steps are approved automatically; risky steps wait for you.",
            AppSettings.AgentsOn(env),
            on => ChangeEnv(e => AppSettings.WithAgents(e, on)));

        yield return Switch(
            "Check an agent's work",
            "When an agent says it's done, FRIDAY runs the project's tests (cargo, npm, go, pytest or make) and says what they show. They run code the agent just wrote.",
            AppSettings.AgentCheckOn(env),
            on => ChangeEnv(e => EnvFile.WithSetting(e, AppSettings.AgentCheck, on ? "1" : null)));

        yield return Switch(
            "Keep an agent's changes apart",
            "In a git folder, each run works on its own branch; you bring its changes in (staged) or drop them from the run below.",
            AppSettings.AgentWorktreeOn(env),
            on => ChangeEnv(e => EnvFile.WithSetting(e, AppSettings.AgentWorktree, on ? "1" : null)));

        yield return AgentHooksSwitch();

        yield return Caption("Agent firewall");
        yield return Switch(
            "Agent firewall",
            "A coding agent running on its own still stops for you before something FRIDAY never runs, or anything that reads or sends your keys and passwords.",
            AppSettings.FeatureOn(env, "agent-firewall"),
            on => ChangeEnv(e => AppSettings.WithFeature(e, "agent-firewall", on), restart: false));
        yield return AgentFirewallStrictSwitch(
            "Strict mode: also holds a command run as another user, a script piped in from the internet, and changes to your login files and to what an agent may do",
            env);
        yield return Caption("Held lately");
        yield return Note("Secrets are hidden. Only the newest step can be let through; the agent then tries it again.");
        var heldList = new StackPanel();
        yield return heldList;
        yield return Caption("Always allowed");
        var rulesList = new StackPanel();
        yield return rulesList;
        LoadHeldAndRules(heldList, rulesList);

        if (AppSettings.FeatureOn(env, "activity"))
            yield return Row(Pill("Everything running…", SymbolRegular.TaskListLtr24), ShowActivity);
        if (AppSettings.FeatureOn(env, "ledger"))
            yield return Row(Pill("What FRIDAY did without asking…", SymbolRegular.DocumentCheckmark24), () => ShowCtl("What FRIDAY did without asking", "ledger"));
        if (AppSettings.FeatureOn(env, "self-card"))
            yield return Row(Pill("About FRIDAY…", SymbolRegular.Info24), () => ShowCtl("About FRIDAY", "self"));
        if (AppSettings.FeatureOn(env, "research-inbox"))
            yield return Row(Pill("Research reports…", SymbolRegular.Bookmark24), () => ShowCtl("Research reports", "research", "inbox"));

        var approved = AgentRuns.HooksApprovedSince(_install.Paths.AgentsDir, DateTimeOffset.UtcNow.AddDays(-1).ToUnixTimeSeconds());
        var steps = approved == 1 ? "1 routine step" : $"{approved} routine steps";
        yield return Note($"FRIDAY approved {steps} in your own sessions in the last day.");

        var runs = AgentRuns.Load(_install.Paths.AgentsDir);
        var recent = runs.Take(10).ToList();
        yield return Caption("Recent runs");
        if (recent.Count == 0)
            yield return Pair("Recent runs", "None yet");
        foreach (var r in recent)
        {
            var status = r.Status == "waiting_for_you" ? "waiting for you" : r.Status;
            var title = $"{r.Agent} · {r.Folder} · {status}";
            var detail = r.Status == "waiting_for_you" && r.Pending is not null
                ? $"{r.Pending.Step} ({r.Pending.Why})"
                : (r.Request ?? "");
            var buttons = new List<Button>();
            if (r.Worktree is not null && r.IsFinished)
            {
                var bring = Pill("Bring changes in", SymbolRegular.ArrowDownload24);
                bring.Click += (_, _) => AgentWorktreeCtl(r.Id, "accept");
                var drop = Pill("Drop changes", SymbolRegular.Delete24);
                drop.Click += (_, _) => AgentWorktreeCtl(r.Id, "discard");
                buttons.Add(bring);
                buttons.Add(drop);
            }
            yield return Card(title, detail, r.IsFinished, [.. buttons]);
        }
    }

    /// <summary>Fills the held-steps and allow-rules lists from friday-ctl (once per page load, and again after each button).</summary>
    private void LoadHeldAndRules(StackPanel held, StackPanel rules)
    {
        _ = Task.Run(async () =>
        {
            var (_, heldJson) = await Ctl.RunAsync(_install, ["agent-held", "--json"], TimeSpan.FromSeconds(10));
            var (_, ruleText) = await Ctl.RunAsync(_install, ["agent-allow", "--list"], TimeSpan.FromSeconds(10));
            var steps = AgentHeld.ParseHeld(heldJson);
            var list = AgentHeld.ParseRules(ruleText);
            await Dispatcher.InvokeAsync(() =>
            {
                held.Children.Clear();
                if (steps.Count == 0)
                    held.Children.Add(Pair("Held lately", "Nothing"));
                for (var i = 0; i < steps.Count; i++)
                {
                    var step = steps[i];
                    var buttons = new List<Button>();
                    if (step.CanAllow(i))
                    {
                        var once = Pill("Allow once", SymbolRegular.Checkmark24);
                        once.Click += (_, _) => AgentAllowCtl(["agent-allow"]);
                        var always = Pill("Always allow", SymbolRegular.CheckmarkCircle24);
                        always.Click += (_, _) => AgentAllowCtl(["agent-allow", "--always"]);
                        buttons.Add(once);
                        buttons.Add(always);
                    }
                    var when = DateTimeOffset.FromUnixTimeSeconds(step.Ts).ToLocalTime().ToString("g");
                    var detail = $"{step.Agent} · {when} · it {step.Why}" + (step.Never ? " · FRIDAY never runs this, so it can't be allowed" : "");
                    held.Children.Add(Card(step.Command.Length > 0 ? step.Command : "(not a command)", detail, false, [.. buttons]));
                }
                rules.Children.Clear();
                if (list.Count == 0)
                    rules.Children.Add(Pair("Rules", "None yet"));
                foreach (var r in list)
                {
                    var remove = Pill("Remove", SymbolRegular.Delete24);
                    var number = r.Number;
                    remove.Click += (_, _) => AgentAllowCtl(["agent-allow", "--remove", number.ToString()]);
                    rules.Children.Add(Card(r.Rule, "", false, remove));
                }
            });
        });
    }

    /// <summary>Runs one friday-ctl allow command, says what it printed, and reloads the page.</summary>
    private async void AgentAllowCtl(string[] args)
    {
        try
        {
            var (ok, output) = await Ctl.RunAsync(_install, args, TimeSpan.FromSeconds(10));
            if (ok)
                Said(output.Trim());
            else
                MessageBox.Show(this, output.Trim(), "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            MessageBox.Show(this, e.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        Show("Agents", animate: false);
    }

    /// <summary>Brings a run's separate changes in ("accept") or drops them ("discard"), then says what happened.</summary>
    private async void AgentWorktreeCtl(string id, string verb)
    {
        try
        {
            var (ok, output) = await Ctl.RunAsync(_install, ["agents", verb, id], TimeSpan.FromSeconds(60));
            if (ok)
                Said(output.Trim());
            else
                MessageBox.Show(this, output.Trim(), "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            MessageBox.Show(this, e.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        Show("Agents", animate: false);
    }

    private bool _updatingHooks;

    private UIElement AgentHooksSwitch()
    {
        const string title = "Agent control: watch the coding agents I start myself";
        const string detail = "Off until you turn it on. Then FRIDAY answers routine permissions in the Claude Code, agy and opencode sessions you start yourself (risky actions still wait for you, and the agent firewall is on). Turning it on writes FRIDAY's hook lines into Claude Code's settings and agy's hooks file; turning it off removes only those lines.";
        var toggle = new ToggleSwitch
        {
            IsEnabled = false,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(16, 0, 0, 0),
        };
        AutomationProperties.SetName(toggle, title);

        toggle.Checked += (_, _) =>
        {
            if (_updatingHooks) return;
            var sure = MessageBox.Show(this,
                "Turning this on writes FRIDAY's hook lines into:\n\n  " + Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".claude", "settings.json") + "  (Claude Code)\n  " + Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".gemini", "config", "hooks.json") + "  (agy)\n\nFRIDAY also follows opencode's background service (it only reads opencode's files). Everything else in those files stays as it is, and turning it off removes only FRIDAY's own lines.\n\nTurn it on?",
                "FRIDAY", MessageBoxButton.OKCancel, MessageBoxImage.Question);
            if (sure != MessageBoxResult.OK)
            {
                _updatingHooks = true;
                toggle.IsChecked = false;
                _updatingHooks = false;
                return;
            }
            SetAgentHooks(toggle, true);
        };
        toggle.Unchecked += (_, _) =>
        {
            if (_updatingHooks) return;
            SetAgentHooks(toggle, false);
        };

        _ = Task.Run(async () =>
        {
            var (ok, output) = await Ctl.RunAsync(_install, ["agent-hooks", "status"], TimeSpan.FromSeconds(5));
            var isOn = ok && output.Contains("agent control: on");
            await Dispatcher.InvokeAsync(() =>
            {
                _updatingHooks = true;
                toggle.IsChecked = isOn;
                _updatingHooks = false;
                toggle.IsEnabled = true;
            });
        });

        var text = new StackPanel();
        text.Children.Add(StyledText(new TextBlock { Text = title, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap }, "FontSizeBody"));
        text.Children.Add(StyledText(new TextBlock { Text = detail, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 4, 0, 0) }, "FontSizeSmall", "Subtext", "LineHeightSmall"));
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(toggle, 1);
        grid.Children.Add(text);
        grid.Children.Add(toggle);
        return Surface(grid);
    }

    private void SetAgentHooks(ToggleSwitch toggle, bool on)
    {
        toggle.IsEnabled = false;
        _ = Task.Run(async () =>
        {
            var (ok, output) = await Ctl.RunAsync(_install, on ? ["agent-hooks", "on", "--yes"] : ["agent-hooks", "off"], TimeSpan.FromSeconds(5));
            await Dispatcher.InvokeAsync(() =>
            {
                toggle.IsEnabled = true;
                if (ok)
                {
                    Said(on ? "Agent control turned on." : "Agent control turned off: FRIDAY's own hook lines are removed.");
                }
                else
                {
                    _updatingHooks = true;
                    toggle.IsChecked = !on;
                    _updatingHooks = false;
                    MessageBox.Show(this, "Couldn't update FRIDAY's agent hooks:\n\n" + output.Trim(), "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
                }
            });
        });
    }

    private IEnumerable<UIElement> Tasks()
    {
        yield return Note("Things FRIDAY does again and again. Make one by asking, like \"every morning at 8 tell me the weather\" " +
            "or \"when the battery is under 20% tell me\". Each one runs like your own ask: the answer opens, and anything risky still asks first. " +
            "They run while FRIDAY is running.");
        var path = _install.Paths.StandingFile;
        yield return Switch(
            "Quiet at night",
            "From 22:00 to 07:00 tasks that repeat wait until morning; reminders and battery alerts still come. At most 50 task runs a day either way.",
            StandingTasks.Quiet(path) is not null,
            on => { StandingTasks.SetQuiet(path, on); Show("Tasks"); });
        var tasks = StandingTasks.Load(path);
        if (tasks.Count == 0)
            yield return Pair("Standing tasks", "None yet");
        foreach (var t in tasks)
        {
            var pause = Pill(t.Paused ? "Resume" : "Pause", t.Paused ? SymbolRegular.Play24 : SymbolRegular.Pause24);
            pause.Click += (_, _) =>
            {
                StandingTasks.SetPaused(path, t.Id, !t.Paused);
                Show("Tasks");
                Said(t.Paused ? "Resumed." : "Paused: it won't run until you resume it.");
            };
            var delete = Pill("Delete", SymbolRegular.Delete24);
            delete.Click += (_, _) =>
            {
                StandingTasks.Delete(path, t.Id);
                Show("Tasks");
                Said("Deleted.");
            };
            yield return Card(t.Goal, t.When + (t.Paused ? " · paused" : ""), t.Paused, pause, delete);
        }
        if (!AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "task-recipes"))
            yield break;
        yield return Note("Ready-made: one click sets it up.");
        foreach (var (id, what) in StandingTasks.Recipes)
            yield return Row(Pill(what, SymbolRegular.Add24), () => AddRecipe(id));
    }

    private async void AddRecipe(string id)
    {
        var (_, said) = await Ctl.RunAsync(_install, ["tasks", "recipe", id], TimeSpan.FromSeconds(15));
        Show("Tasks");
        Said(said.Trim());
    }

    private IEnumerable<UIElement> ReflexesSection()
    {
        yield return Note(Reflexes.WindowsIntro);
        yield return Note("Reflexes: your rules tell you or prepare something on this computer. They never send, spend, delete or install, and private mode silences them. " +
            "Goals: a rule may hand FRIDAY a goal to work on, with a standing task's limits (reads and reversible steps run, everything else is refused and logged).");
        var body = new StackPanel();
        yield return body;
        LoadReflexes(body);
        yield return Row(Pill("Check again", SymbolRegular.ArrowClockwise24), () => Show("Reflexes", animate: false));
        yield return Caption("Events and pauses");
        yield return Row(Pill("Recent events…", SymbolRegular.TaskListLtr24), () => ShowCtl("Recent events", Reflexes.EventsArgs));
        yield return Row(Pill("What ends by itself…", SymbolRegular.Timer24), () => ShowCtl("What ends by itself", Reflexes.PausesArgs));
        yield return Caption("Sources and the morning digest");
        yield return Pair("Forge and watched folders", "not on Windows yet");
        yield return Pair("Morning digest", "not on Windows yet");
    }

    /// <summary>Fills the switches and the rules from friday-ctl (once per page load, and again after each button).</summary>
    private void LoadReflexes(StackPanel body)
    {
        _ = Task.Run(async () =>
        {
            var (_, json) = await Ctl.RunAsync(_install, Reflexes.ListArgs, TimeSpan.FromSeconds(10));
            var list = Reflexes.Parse(json);
            await Dispatcher.InvokeAsync(() =>
            {
                body.Children.Clear();
                if (list is null)
                {
                    body.Children.Add(Note("Couldn't read the rules: " + json.Trim()));
                    return;
                }
                body.Children.Add(ReflexSwitchCard("Reflexes", Reflexes.SwitchState(list),
                    list.On && !list.Stopped, Reflexes.TurnOffArgs, Reflexes.TurnOnArgs));
                body.Children.Add(ReflexSwitchCard("Let a rule start a goal", list.Goals ? "on" : "off",
                    list.Goals, Reflexes.GoalsOffArgs, Reflexes.GoalsOnArgs));
                if (list.Problem is not null)
                    body.Children.Add(Note("The rules file has a problem: " + list.Problem));
                else if (list.Rules.Count == 0)
                    body.Children.Add(Note("No rules yet. Add one in a console: friday-ctl reflex add --when mail.needs-you --then tell"));
                foreach (var r in list.Rules)
                    body.Children.Add(ReflexRuleCard(r));
            });
        });
    }

    /// <summary>A switch as a card: its state and one button. Turning it off runs here; turning it on opens a console.</summary>
    private UIElement ReflexSwitchCard(string title, string state, bool on, string[] offArgs, string[] onArgs)
    {
        var button = on ? Pill("Turn off") : Pill("Turn on…");
        button.Click += (_, _) =>
        {
            if (on)
                ReflexCtl(offArgs);
            else
                ReflexInConsole(onArgs);
        };
        return Card(title, state, !on, button);
    }

    private UIElement ReflexRuleCard(ReflexRule r)
    {
        var (pause, turnOff, turnOn) = Reflexes.Buttons(r);
        var buttons = new WrapPanel { Margin = new Thickness(-6, 10, 0, 0) };
        void Add(Button b, Action click)
        {
            b.Margin = new Thickness(6, 0, 0, 6);
            b.Click += (_, _) => click();
            buttons.Children.Add(b);
        }
        // Narrowing: these run right here.
        if (pause)
            Add(Pill("Pause 1 day"), () => ReflexCtl(Reflexes.PauseArgs(r.Id)));
        if (turnOff)
            Add(Pill("Turn off"), () => ReflexCtl(Reflexes.DisableArgs(r.Id)));
        Add(Pill("Why"), () => ShowCtl("Why " + r.Id, Reflexes.WhyArgs(r.Id)));
        Add(Pill("Shadow report"), () => ShowCtl("Shadow report " + r.Id, Reflexes.ShadowReportArgs(r.Id)));
        // Widening: these open a console, where you type it yourself.
        if (turnOn)
            Add(Pill("Turn on…"), () => ReflexInConsole(Reflexes.EnableArgs(r.Id)));
        Add(Pill("Remove…"), () => ReflexInConsole(Reflexes.RemoveArgs(r.Id)));
        var text = new StackPanel();
        text.Children.Add(StyledText(new TextBlock { Text = r.Id + " · " + r.StateText, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap }, "FontSizeBody"));
        text.Children.Add(StyledText(new TextBlock { Text = Reflexes.Describe(r), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 4, 0, 0) }, "FontSizeSmall", "Subtext", "LineHeightSmall"));
        text.Children.Add(buttons);
        return Surface(text);
    }

    /// <summary>Runs a command that only narrows, says what it printed, and reloads the page.</summary>
    private async void ReflexCtl(string[] args)
    {
        if (!Reflexes.RunsHere(args))
            return; // anything that widens goes to a console
        try
        {
            var (ok, output) = await Ctl.RunAsync(_install, args, TimeSpan.FromSeconds(15));
            if (ok)
                Said(output.Trim());
            else
                MessageBox.Show(this, output.Trim(), "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            MessageBox.Show(this, e.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        Show("Reflexes", animate: false);
    }

    /// <summary>Opens a console running a command that needs a person at a terminal; friday-ctl's own guard decides there.</summary>
    private void ReflexInConsole(string[] args)
    {
        try
        {
            var comspec = Environment.GetEnvironmentVariable("ComSpec") ?? "cmd.exe";
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(comspec, Reflexes.ConsoleCommandLine(_install.Ctl, args)) { UseShellExecute = true });
            Said("A console opened: it is typed there. Press Check again when you are done.");
        }
        catch (Exception e) when (e is ArgumentException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            MessageBox.Show(this, "Couldn't open a console: " + e.Message, "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    private IEnumerable<UIElement> Shortcuts()
    {
        yield return Note("The keys FRIDAY answers to. If another program already owns a key, FRIDAY picks the next free one and shows it here.");
        foreach (var (kind, label) in new[]
        {
            (AskKind.Plain, "Ask FRIDAY"),
            (AskKind.Selection, "Ask about the selected text"),
            (AskKind.Screen, "Ask about the screen"),
        })
        {
            yield return Pair(label, _do.Hotkeys.TryGetValue(kind, out var key) ? key : "not available (taken by another program)");
            if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), HotkeyChords.Feature))
            {
                var change = Pill("Pick another key");
                yield return Row(change, () => RecordChord(kind, change));
            }
        }
        yield return Note("To change a key, click Pick another key and press the new keys (Esc cancels). It needs Ctrl, Alt or Win and a letter or number. Windows keeps some Win combinations for itself; use Ctrl+Alt if one doesn't register.");
    }

    /// <summary>The chord picker: the next key press with modifiers becomes the new key, if it is free.</summary>
    private void RecordChord(AskKind kind, Button button)
    {
        button.Content = new TextBlock { Text = "Press the new keys…" };
        System.Windows.Input.KeyEventHandler? handler = null;
        handler = (_, e) =>
        {
            var key = e.Key == System.Windows.Input.Key.System ? e.SystemKey : e.Key;
            e.Handled = true;
            if (key is System.Windows.Input.Key.LeftCtrl or System.Windows.Input.Key.RightCtrl or System.Windows.Input.Key.LeftAlt
                or System.Windows.Input.Key.RightAlt or System.Windows.Input.Key.LeftShift or System.Windows.Input.Key.RightShift
                or System.Windows.Input.Key.LWin or System.Windows.Input.Key.RWin)
                return;
            PreviewKeyDown -= handler;
            if (key == System.Windows.Input.Key.Escape)
            {
                Show("Shortcuts");
                return;
            }
            var m = System.Windows.Input.Keyboard.Modifiers;
            uint mods = (m.HasFlag(System.Windows.Input.ModifierKeys.Windows) ? HotkeyChords.Win : 0)
                | (m.HasFlag(System.Windows.Input.ModifierKeys.Control) ? HotkeyChords.Ctrl : 0)
                | (m.HasFlag(System.Windows.Input.ModifierKeys.Alt) ? HotkeyChords.Alt : 0)
                | (m.HasFlag(System.Windows.Input.ModifierKeys.Shift) ? HotkeyChords.Shift : 0);
            var ch = key is >= System.Windows.Input.Key.A and <= System.Windows.Input.Key.Z ? (char)('A' + (key - System.Windows.Input.Key.A))
                : key is >= System.Windows.Input.Key.D0 and <= System.Windows.Input.Key.D9 ? (char)('0' + (key - System.Windows.Input.Key.D0))
                : '\0';
            var chord = new Chord(mods, ch);
            Show("Shortcuts");
            if (!HotkeyChords.Valid(chord))
                Said("That needs Ctrl, Alt or Win and a letter or number.");
            else if (!_do.SetHotkey(kind, chord))
                Said(chord.Label + " is used by another program. Try another key.");
            else
            {
                ChangeEnv(env => HotkeyChords.WithChord(env, kind, chord), restart: false);
                Show("Shortcuts");
            }
        };
        PreviewKeyDown += handler;
    }

    private IEnumerable<UIElement> About()
    {
        yield return Pair("FRIDAY", Version());
        yield return Pair("Installed in", _install.Dir.TrimEnd('\\'));
        yield return Pair("Your data", _install.Paths.EnvFile.Replace("\\friday.env", ""));
        yield return Row(Pill("Open the data folder", SymbolRegular.FolderOpen24), _do.OpenDataFolder);
    }

    // ---- building blocks ----

    private static string Version()
    {
        var v = typeof(SettingsWindow).Assembly.GetName().Version;
        return $"{v?.Major}.{v?.Minor}.{v?.Build}";
    }

    private static TextBlock StyledText(TextBlock tb, string sizeKey, string foregroundKey = "Text", string? lineHeightKey = null)
    {
        tb.SetResourceReference(TextBlock.FontSizeProperty, sizeKey);
        tb.SetResourceReference(TextBlock.ForegroundProperty, foregroundKey);
        if (lineHeightKey is not null)
            tb.SetResourceReference(TextBlock.LineHeightProperty, lineHeightKey);
        return tb;
    }

    private static Border HairlineDivider()
    {
        var border = new Border { Height = 1, Opacity = 0.6 };
        border.SetResourceReference(Border.BackgroundProperty, "Hairline");
        return border;
    }

    private Button NavButton(string name, SymbolRegular icon)
    {
        var content = new StackPanel { Orientation = Orientation.Horizontal };
        var sym = new SymbolIcon { Symbol = icon, Margin = new Thickness(0, 0, 12, 0), VerticalAlignment = VerticalAlignment.Center };
        sym.SetResourceReference(Control.FontSizeProperty, "FontSizeIcon");
        content.Children.Add(sym);
        var label = new TextBlock { Text = name, VerticalAlignment = VerticalAlignment.Center };
        label.SetResourceReference(TextBlock.FontSizeProperty, "FontSizeNav");
        content.Children.Add(label);
        // NamedButton: the icon glyph inside is a private-use character a screen reader reads as "?"; the name below is what is announced.
        var b = new NamedButton
        {
            Content = content,
            Height = 36,
            Margin = new Thickness(0, 0, 0, 2),
            Padding = new Thickness(14, 0, 10, 0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Background = Brushes.Transparent,
            BorderThickness = new Thickness(0),
            Cursor = System.Windows.Input.Cursors.Hand,
        };
        b.SetResourceReference(Control.ForegroundProperty, "Subtext");
        b.SetResourceReference(FrameworkElement.StyleProperty, "NavItem");
        AutomationProperties.SetName(b, name);
        b.Click += (_, _) => Show(name);
        return b;
    }

    private Button Pill(string text, SymbolRegular icon, bool primary = false)
    {
        var content = new StackPanel { Orientation = Orientation.Horizontal };
        var sym = new SymbolIcon { Symbol = icon, Margin = new Thickness(0, 0, 7, 0), VerticalAlignment = VerticalAlignment.Center };
        sym.SetResourceReference(Control.FontSizeProperty, "FontSizeBody");
        content.Children.Add(sym);
        content.Children.Add(new TextBlock { Text = text, VerticalAlignment = VerticalAlignment.Center });
        var b = new Button { Content = content };
        b.SetResourceReference(FrameworkElement.StyleProperty, primary ? "PrimaryPill" : "Pill");
        AutomationProperties.SetName(b, text);
        return b;
    }

    private Button Pill(string text, bool primary = false)
    {
        var b = new Button
        {
            Content = new TextBlock { Text = text, VerticalAlignment = VerticalAlignment.Center },
        };
        b.SetResourceReference(FrameworkElement.StyleProperty, primary ? "PrimaryPill" : "Pill");
        AutomationProperties.SetName(b, text);
        return b;
    }

    /// <summary>A setting: what it is and what it does, and its switch.</summary>
    private UIElement Switch(string title, string detail, bool on, Action<bool> set, bool enabled = true)
    {
        var toggle = new ToggleSwitch { IsChecked = on, IsEnabled = enabled, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(16, 0, 0, 0) };
        AutomationProperties.SetName(toggle, title);
        toggle.Checked += (_, _) => set(true);
        toggle.Unchecked += (_, _) => set(false);
        var text = new StackPanel();
        text.Children.Add(StyledText(new TextBlock { Text = title, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap }, "FontSizeBody", enabled ? "Text" : "Subtext"));
        text.Children.Add(StyledText(new TextBlock { Text = detail, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 4, 0, 0) }, "FontSizeSmall", "Subtext", "LineHeightSmall"));
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(toggle, 1);
        grid.Children.Add(text);
        grid.Children.Add(toggle);
        return Surface(grid);
    }

    /// <summary>A card with a title, a line under it, and buttons on the right.</summary>
    private UIElement Card(string title, string detail, bool dim, params Button[] buttons)
    {
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(StyledText(new TextBlock { Text = title, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap }, "FontSizeBody", dim ? "Subtext" : "Text"));
        text.Children.Add(StyledText(new TextBlock { Text = detail, Margin = new Thickness(0, 3, 0, 0) }, "FontSizeSmall", "Subtext"));
        var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        foreach (var b in buttons)
            row.Children.Add(b);
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(row, 1);
        grid.Children.Add(text);
        grid.Children.Add(row);
        return Surface(grid);
    }

    private Border Surface(UIElement child)
    {
        var b = new Border
        {
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(16, 13, 16, 13),
            Margin = new Thickness(0, 0, 0, 10),
            Child = child,
        };
        b.SetResourceReference(Border.BackgroundProperty, "Well");
        b.SetResourceReference(Border.BorderBrushProperty, "Hairline");
        return b;
    }

    private UIElement Note(string text) => StyledText(new TextBlock
    {
        Text = text,
        TextWrapping = TextWrapping.Wrap,
        Margin = new Thickness(2, 4, 0, 14),
    }, "FontSizeSmall", "Subtext", "LineHeightSmall");

    private UIElement Caption(string text) => StyledText(new TextBlock
    {
        Text = text.ToUpperInvariant(),
        FontWeight = FontWeights.SemiBold,
        Margin = new Thickness(2, 10, 0, 8),
    }, "FontSizeMicro", "Faint");

    private static Button Row(Button button, Action click)
    {
        button.Click += (_, _) => click();
        return button;
    }

    /// <summary>A label and its value; neighbouring pairs share one card, divided by hairlines.</summary>
    private UIElement Pair(string name, string value)
    {
        var grid = new Grid { Tag = PairTag, Margin = new Thickness(0, 9, 0, 9) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(210) });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        var v = StyledText(new TextBlock { Text = value, TextWrapping = TextWrapping.Wrap }, "FontSizePair");
        Grid.SetColumn(v, 1);
        grid.Children.Add(StyledText(new TextBlock { Text = name, TextTrimming = TextTrimming.CharacterEllipsis }, "FontSizePair", "Subtext"));
        grid.Children.Add(v);
        return grid;
    }

    private static readonly object PairTag = new();

    /// <summary>Neighbouring pairs into one card; neighbouring buttons into one row.</summary>
    private IEnumerable<UIElement> Group(IEnumerable<UIElement> items)
    {
        StackPanel? pairs = null;
        WrapPanel? buttons = null;
        foreach (var e in items)
        {
            if (e is Grid { Tag: var tag } && ReferenceEquals(tag, PairTag))
            {
                buttons = null;
                if (pairs is null)
                {
                    pairs = new StackPanel();
                    var card = Surface(pairs);
                    card.Padding = new Thickness(16, 4, 16, 4);
                    yield return card;
                }
                else
                    pairs.Children.Add(HairlineDivider());
                pairs.Children.Add(e);
                continue;
            }
            pairs = null;
            if (e is Button b)
            {
                if (buttons is null)
                {
                    buttons = new WrapPanel { Margin = new Thickness(-6, 0, 0, 6) };
                    yield return buttons;
                }
                b.Margin = new Thickness(6, 0, 0, 8); // room between wrapped rows
                buttons.Children.Add(b);
                continue;
            }
            buttons = null;
            yield return e;
        }
    }

    /// <summary>"Saved. FRIDAY restarted.": a toast that rises in, waits, and fades.</summary>
    private void Said(string text)
    {
        ToastText.Text = text;
        var move = new TranslateTransform(0, 10);
        Toast.RenderTransform = move;
        move.BeginAnimation(TranslateTransform.YProperty, new DoubleAnimation(0, TimeSpan.FromMilliseconds(420)) { EasingFunction = new Spring { Damping = 0.7 } });
        var fade = new DoubleAnimationUsingKeyFrames();
        fade.KeyFrames.Add(new EasingDoubleKeyFrame(1, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(200))));
        fade.KeyFrames.Add(new LinearDoubleKeyFrame(1, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(2600))));
        fade.KeyFrames.Add(new EasingDoubleKeyFrame(0, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(3000))));
        Toast.BeginAnimation(OpacityProperty, fade);
    }

    private const string LlamaNotReady =
        "llama.cpp didn't start answering. Another program may be using port 8080, or the model doesn't fit this PC's memory; FRIDAY's logs say more.";

    private const string LlamaLoading =
        "llama.cpp is still loading the model (slow on this PC); FRIDAY uses it as soon as it's ready and the free models until then.";

    private enum LlamaStart { Ready, Loading, Failed }

    private static readonly string LlamaHealth =
        LocalAi.LlamaBaseUrl[..LocalAi.LlamaBaseUrl.LastIndexOf("/v1", StringComparison.Ordinal)] + "/health";

    private static async Task<bool> LlamaHealthyAsync(System.Net.Http.HttpClient http)
    {
        try
        {
            return (await http.GetAsync(LlamaHealth)).IsSuccessStatusCode;
        }
        catch (Exception e) when (e is System.Net.Http.HttpRequestException or TaskCanceledException)
        {
            return false;
        }
    }

    /// <summary>Runs <paramref name="ready"/> on the UI thread once llama-server answers (up to 30 minutes).</summary>
    private void WhenLlamaReady(Action ready) => _ = Task.Run(async () =>
    {
        using var http = new System.Net.Http.HttpClient { Timeout = TimeSpan.FromSeconds(3) };
        for (var deadline = DateTime.UtcNow.AddMinutes(30); DateTime.UtcNow < deadline; await Task.Delay(5000))
            if (await LlamaHealthyAsync(http))
            {
                await Dispatcher.InvokeAsync(ready);
                return;
            }
    });

    /// <summary>Whether FRIDAY's llama-server answers its health check within 3 minutes (a big model loads
    /// slowly); FRIDAY's own still running after that, and for over 90 s (not crash-looping), is loading.</summary>
    private async Task<LlamaStart> LlamaReadyAsync()
    {
        using var http = new System.Net.Http.HttpClient { Timeout = TimeSpan.FromSeconds(3) };
        for (var deadline = DateTime.UtcNow.AddMinutes(3); DateTime.UtcNow < deadline; await Task.Delay(1000))
            if (await LlamaHealthyAsync(http))
                return LlamaStart.Ready;
        return _do.LlamaUptime() > TimeSpan.FromSeconds(90) ? LlamaStart.Loading : LlamaStart.Failed;
    }

    /// <summary>
    /// The Private mode switch, through the same steps as the tray menu (the marker, then the ask in
    /// flight is cancelled, then the restart), with the same guard against a second toggle.
    /// </summary>
    private async Task TurnPrivateAsync(bool on)
    {
        try
        {
            var turn = await PrivateMode.TurnAsync(
                _install.Paths.EnvFile,
                on,
                async () => await Ctl.RunAsync(_install, PrivateMode.CancelInFlightArgs(true)!, TimeSpan.FromSeconds(3)),
                _do.RestartDaemon);
            if (turn.State is PrivateTurnState.Ignored or PrivateTurnState.NotWritten)
            {
                // The switch must show what the file says.
                Show("Privacy");
                if (turn.State == PrivateTurnState.NotWritten)
                    Said(turn.Message(on));
                return;
            }
            Ctl.KeepRiffLocal(_install, on);
            Said(turn.Message(on));
        }
        catch (Exception e)
        {
            Said($"Private mode: {e.Message}");
        }
    }

    /// <summary>Rewrites friday.env with <paramref name="change"/>; the daemon
    /// restarts to read it unless the setting is only the tray's
    /// (<paramref name="restart"/> false).</summary>
    private void ChangeEnv(Func<string, string> change, bool restart = true)
    {
        var path = _install.Paths.EnvFile;
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        var tmp = path + ".tmp";
        File.WriteAllText(tmp, EnvFile.ForWrite(change(File.Exists(path) ? File.ReadAllText(path) : "")));
        File.Move(tmp, path, overwrite: true);
        if (!restart)
        {
            Said("Saved.");
            return;
        }
        _do.RestartDaemon();
        Said("Saved. FRIDAY restarted.");
    }

    private void SetSimpleMode(bool on)
    {
        var paths = _install.Paths;
        var flagFile = SimpleMode.FlagFile(paths);
        var plainFile = SimpleMode.PlainLanguageFile(paths);
        var existingSaved = File.Exists(flagFile) ? File.ReadAllText(flagFile) : null;
        var plainOn = File.Exists(plainFile);
        var currentEnv = File.Exists(paths.EnvFile) ? File.ReadAllText(paths.EnvFile) : "";
        var result = on
            ? SimpleMode.Apply(currentEnv, plainOn, existingSaved)
            : SimpleMode.Restore(currentEnv, plainOn, existingSaved);
        Directory.CreateDirectory(paths.ConfigDir);
        if (result.PlainLanguageFlag)
        {
            var tmp = plainFile + ".tmp";
            File.WriteAllText(tmp, "");
            File.Move(tmp, plainFile, overwrite: true);
        }
        else if (File.Exists(plainFile))
        {
            File.Delete(plainFile);
        }
        if (result.SavedText is not null)
        {
            var tmp = flagFile + ".tmp";
            File.WriteAllText(tmp, result.SavedText);
            File.Move(tmp, flagFile, overwrite: true);
        }
        else if (File.Exists(flagFile))
        {
            File.Delete(flagFile);
        }
        ChangeEnv(_ => result.EnvText, restart: true);
        Show("General", animate: false);
    }

    // The flag file holds what the preset turned off (as simple-mode's does), so off puts back only that.
    private void SetQuietPreset(bool on)
    {
        var paths = _install.Paths;
        var flagFile = QuietPreset.FlagFile(paths);
        var saved = File.Exists(flagFile) ? File.ReadAllText(flagFile) : null;
        var currentEnv = File.Exists(paths.EnvFile) ? File.ReadAllText(paths.EnvFile) : "";
        string envText;
        if (on)
        {
            (envText, var savedText) = QuietPreset.Apply(currentEnv, saved);
            Directory.CreateDirectory(paths.ConfigDir);
            File.WriteAllText(flagFile, savedText);
        }
        else
        {
            envText = QuietPreset.Restore(currentEnv, saved);
            if (File.Exists(flagFile))
                File.Delete(flagFile);
        }
        ChangeEnv(_ => envText, restart: true);
        Show("General", animate: false);
    }

    private void SetAdministrator(bool on)
    {
        if (on && MessageBox.Show(this,
                "FRIDAY will start with administrator rights at every sign-in, so it can control apps that run as administrator.\n\n" +
                "Everything FRIDAY does will then run with administrator rights. FRIDAY acts on what an AI model decides, so a misread request, " +
                "or text on your screen that tricks it, would act with those rights too. Closing a window and anything that deletes or sends still asks you first.\n\n" +
                "Only turn this on if you need to control administrator apps. Windows will ask for permission once now; you can turn it off here any time.\n\nContinue?",
                "Start with administrator rights", MessageBoxButton.OKCancel, MessageBoxImage.Information) != MessageBoxResult.OK)
        {
            Show("General");
            return;
        }
        if (!Elevation.Apply(_install, on))
        {
            MessageBox.Show(this, "Windows didn't allow the change (the prompt was declined, or this account can't approve it). Nothing was changed.",
                "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Warning);
            Show("General");
            return;
        }
        // The task now starts FRIDAY at sign-in (or the Run entry does again).
        _install.StartsAtLogin = !on;
        Show("General");
        if (!on && Elevation.RunningFromCopy())
        {
            // The administrator copy can't be removed while it runs.
            MessageBox.Show(this, "FRIDAY will start normally from now on. It restarts now to finish.",
                "FRIDAY", MessageBoxButton.OK, MessageBoxImage.Information);
            _do.RestartIntoAdministrator();
            return;
        }
        if (MessageBox.Show(this, on ? "FRIDAY will start as administrator from now on. Restart it now?" : "FRIDAY will start normally from now on. Restart it now?",
                "FRIDAY", MessageBoxButton.YesNo, MessageBoxImage.Question) == MessageBoxResult.Yes)
            _do.RestartIntoAdministrator();
    }
}

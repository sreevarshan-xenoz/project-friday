using Microsoft.Win32;
using FridayTray.Core;
using FridayTray.Fluent;
using SymbolRegular = Wpf.Ui.Controls.SymbolRegular;

namespace FridayTray;

/// <summary>
/// The running tray app: the icon and its menu, the hotkeys, the ask flow,
/// and the two supervised programs (friday-daemon, friday-windows-host).
/// </summary>
internal sealed class TrayContext : ApplicationContext
{
    private readonly Install _install;
    private readonly AnswerLog _log;
    private readonly NotifyIcon _icon;
    private readonly Hotkeys _hotkeys = new();
    private readonly ClipboardAge _clipAges = new();
    private DateTime _ownClipboardUntil = DateTime.MinValue;
    private readonly Supervised _daemon;
    private readonly Supervised _host;
    // FRIDAY's own llama-server, when llama.cpp is the local engine (Settings, Local AI).
    private readonly Supervised _llama;
    private readonly System.Windows.Forms.Timer _poll = new() { Interval = 2000 };
    // The desktop pet (switch: desktop-pet); it rides the status timer above.
    private readonly PetHost _pet;
    private readonly TouchHost _touch;
    private readonly ShowMeHost _showMe;
    private string _mode = "";
    // The ask being answered by the model, and whether an ask box is open (one owner: AskRun).
    private readonly AskRun _run;
    // Who is being read aloud now: a card that is replaced or closed stops speech only if it is the speaker.
    private readonly SpeechOwner _speech = new();

    public TrayContext(Install install)
    {
        _install = install;
        _run = new AskRun(CancelGoal);

        // Last-resort unhandled exception handlers so an unexpected UI or background
        // exception is logged and keeps the tray alive rather than terminating.
        Application.ThreadException += (_, e) => LogUnhandledException("ThreadException", e.Exception);
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
        {
            if (e.ExceptionObject is Exception ex)
                LogUnhandledException("UnhandledException", ex);
        };
        // The windows are WPF: their exceptions go to WPF's dispatcher, not to
        // ThreadException above, and unhandled there they ended the tray.
        System.Windows.Threading.Dispatcher.CurrentDispatcher.UnhandledException += (_, e) =>
        {
            LogUnhandledException("DispatcherUnhandledException", e.Exception);
            e.Handled = true;
        };

        _log = new AnswerLog(install.Paths, text =>
            AppSettings.FeatureOn(EnvFile.Load(install.Paths.EnvFile), "mask-history") ? Ctl.Mask(install, text) : text);
        ApplyInstallerChoices();
        MigrateSecrets();
        _daemon = new Supervised("friday-daemon", install.Daemon, install.ChildEnvironment, install.Paths.LogDir);
        _host = new Supervised("friday-windows-host", install.Host, install.ChildEnvironment, install.Paths.LogDir);
        _llama = new Supervised("llama-server", LocalAi.LlamaExe(install.Paths), install.ChildEnvironment, install.Paths.LogDir,
            () => LocalAi.LlamaArgs(install.Paths));
        // GaveUp fires on the exited process's thread; the tray icon belongs to this one.
        var ui = SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
        void GaveUp(string name) => ui.Post(_ => Notify("FRIDAY keeps crashing", $"Stopped restarting {name}. Logs: {install.Paths.LogDir}", ToolTipIcon.Error), null);
        _daemon.GaveUp += GaveUp;
        _host.GaveUp += GaveUp;
        // Administrator start-up runs a copy; after an update it's the old FRIDAY.
        if (Elevation.CopyIsOld())
            ui.Post(_ => Notify("FRIDAY's administrator copy is out of date",
                "FRIDAY was updated, but administrator start-up still runs the old copy. Settings → General: turn \"Start with administrator rights\" off and on again.",
                ToolTipIcon.Warning), null);

        // One microphone at a time, and the newest press wins: a recording that is still open is ended
        // and waited for (bounded, no poll) before the new press runs, so it is not dropped against it.
        _hotkeys.Pressed += kind => _ = OnHotkeyAsync(kind, _hotkeys.PressMs);
        // A lock, a disconnect or a sleep ends an open recording with nothing asked (events, no poll).
        SystemEvents.SessionSwitch += OnSessionSwitch;
        SystemEvents.PowerModeChanged += OnPowerMode;
        _hotkeys.RegisterAll(EnvFile.Load(install.Paths.EnvFile));
        // When each clipboard text was copied: an old one isn't used as context.
        // FRIDAY's own copy and put-back while reading a selection don't
        // count, nor does a password manager's copy (it is never read).
        _hotkeys.ClipboardChanged += () =>
        {
            if (DateTime.UtcNow < _ownClipboardUntil)
                return;
            // Only for clipboard-expiry: with it off, the clipboard isn't read at all.
            if (!AppSettings.FeatureOn(EnvFile.Load(install.Paths.EnvFile), "clipboard-expiry"))
                return;
            try
            {
                if (Clipboard.ContainsText() && !Selection.MarkedPrivate())
                {
                    var text = Clipboard.GetText();
                    if (!Asking.LooksLikeSecret(text))
                        _clipAges.Seen(text, DateTime.UtcNow);
                }
            }
            catch (System.Runtime.InteropServices.ExternalException) { }
        };
        _hotkeys.WatchClipboard();
        _icon = new NotifyIcon { Visible = true, Text = "FRIDAY" };
        _icon.MouseUp += (_, e) => { if (e.Button == MouseButtons.Right) ShowMenu(); };
        // Opening FRIDAY again (the Start menu entry) opens its window instead of doing nothing.
        var openWindow = new System.Threading.EventWaitHandle(false, System.Threading.EventResetMode.AutoReset, Program.OpenEventName);
        var uiContext = SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
        new System.Threading.Thread(() =>
        {
            while (openWindow.WaitOne())
                uiContext.Post(_ => OpenSettings(), null);
        }) { IsBackground = true, Name = "FRIDAY open-window listener" }.Start();
        _icon.MouseClick += (_, e) => { if (e.Button == MouseButtons.Left) _ = AskAsync(AskKind.Plain); };
        _pet = new PetHost(install, (kind, prefill, target) => _ = AskFromPetAsync(kind, prefill, target),
            kind => _hotkeys.Labels.TryGetValue(kind, out var l) ? l : null,
            (question, target) => _ = AskFromPetAsync(AskKind.Plain, null, target, typed: question),
            press => _ = PetPressAsync(press),
            (drop, target) => _ = AskPetDropAsync(drop),
            ExitThread,
            () => Open(_install.Paths.LastAnswerFile));
        _showMe = new ShowMeHost(install);
        _touch = new TouchHost(install, text => Notify("FRIDAY", text, ToolTipIcon.Info));
        UpdateStatus();
        WakeChanged();
        _poll.Tick += (_, _) => { UpdateStatus(); ApplyPanic(); _ = RunDueTasksAsync(); CheckAgentRuns(); };
        _poll.Start();

        _host.Start();
        LocalAiChanged();
        // Before the daemon starts: its first write must count as "since this start".
        var stateBefore = File.Exists(install.Paths.StateFile) ? File.GetLastWriteTimeUtc(install.Paths.StateFile) : DateTime.MinValue;
        // Panic stays on across a restart: the daemon waits until it is turned off.
        if (PanicSwitch.On(install.Paths))
            _stoppedByPanic = true;
        else
            _daemon.Start();

        if (_askForAdministrator && !Elevation.Enabled())
            AskForAdministrator();
        else
        {
            var taken = AppSettings.FeatureOn(EnvFile.Load(install.Paths.EnvFile), HotkeyChords.Feature)
                ? HotkeyChords.Taken(EnvFile.Load(install.Paths.EnvFile), _hotkeys.Labels) : [];
            var (notice, welcome) = Welcome.AtStart(taken.Count > 0, _hotkeys.Labels.ContainsKey(AskKind.Plain), Welcome.Pending(install.Paths));
            switch (notice)
            {
                case Welcome.Notice.KeyTaken:
                    // Click the balloon: Settings opens on Shortcuts, where a new key can be picked.
                    void Open(object? s, EventArgs e) { _icon.BalloonTipClicked -= Open; OpenSettings("Shortcuts"); }
                    _icon.BalloonTipClicked += Open;
                    Notify("FRIDAY", HotkeyChords.TakenMessage(taken[0].Wanted) + " (click here).", ToolTipIcon.Warning);
                    break;
                case Welcome.Notice.NoHotkeys:
                    Notify("FRIDAY", "Another program owns FRIDAY's hotkeys. Click the tray icon to ask.", ToolTipIcon.Warning);
                    break;
                case Welcome.Notice.Running:
                    Notify("FRIDAY is running", $"Press {_hotkeys.Labels[AskKind.Plain]} to ask anything.", ToolTipIcon.Info);
                    break;
            }
            // Even with a key taken: the welcome shows the key that is in use.
            if (welcome)
                ShowWelcome();
        }

        _ = TellAboutUpdateAsync();
        if (!_stoppedByPanic)
            _ = CheckUpdateAsync(stateBefore);
    }

    /// <summary>After an update: the new version's daemon has <see cref="Rollback.Grace"/>
    /// to say it is running, or the version before goes back on (a bad update reverts itself).</summary>
    private async Task CheckUpdateAsync(DateTime before)
    {
        var ui = SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
        var paths = _install.Paths;
        // A stopwatch, not the clock: a clock set right after sign-in mustn't cut the wait short.
        var waited = System.Diagnostics.Stopwatch.StartNew();
        DateTime Written() => File.Exists(paths.StateFile) ? File.GetLastWriteTimeUtc(paths.StateFile) : DateTime.MinValue;
        var plan = Rollback.Read(paths.RollbackFile);
        bool? healthy = null;
        try
        {
            while (true)
            {
                switch (Rollback.Decide(plan, Updater.Current, healthy, DateTime.UtcNow))
                {
                    case RollbackStep.None:
                        return;
                    case RollbackStep.Clear:
                        TryDelete(paths.RollbackDir);
                        return;
                    case RollbackStep.TellReverted:
                        // The task can't delete itself while it runs: gone now.
                        await Task.Run(() => System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("schtasks.exe", $"/delete /tn \"{Rollback.TaskName}\" /f") { UseShellExecute = false, CreateNoWindow = true })?.WaitForExit(15000));
                        // The plan first: a folder something still holds mustn't bring this back at every start.
                        try { File.Delete(paths.RollbackFile); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
                        ui.Post(_ => Notify("FRIDAY went back", $"FRIDAY {plan!.To} didn't start properly, so FRIDAY {plan.From} is back. Updates stay offered.", ToolTipIcon.Warning), null);
                        TryDelete(paths.RollbackDir);
                        return;
                    case RollbackStep.Revert:
                        // Files and schtasks: off the UI thread.
                        await Task.Run(() => Revert(plan!, ui));
                        return;
                    case RollbackStep.Wait:
                        // Running: the daemon has written state.json since this start, and says so.
                        if (Written() != before && DaemonState.Read(paths.StateFile).Mode is "ready" or "working")
                            healthy = true;
                        else if (waited.Elapsed > Rollback.Grace)
                            healthy = false;
                        else
                            await Task.Delay(TimeSpan.FromSeconds(5));
                        break;
                }
            }
        }
        catch (Exception e)
        {
            ui.Post(_ => Notify("FRIDAY couldn't check its update", e.Message, ToolTipIcon.Warning), null);
        }
    }

    /// <summary>Puts the version before back on: its MSI and this one's checked again, then
    /// the script runs as a task of its own, since taking this version off closes this tray.</summary>
    private void Revert(RollbackPlan plan, SynchronizationContext ui)
    {
        var paths = _install.Paths;
        if (!AppSettings.FeatureOn(EnvFile.Load(paths.EnvFile), "update-rollback"))
        {
            TryDelete(paths.RollbackDir);
            return;
        }
        // Both: msiexec runs each (the new one to take it off, or to put it back).
        if (!Rollback.Verified(paths.RollbackDir, plan.OldMsi) || !Rollback.Verified(paths.RollbackDir, plan.NewMsi))
        {
            ui.Post(_ => Notify("FRIDAY didn't go back", $"FRIDAY {plan.To} didn't start properly, but the kept copy of {plan.From} no longer checks out. Reinstall FRIDAY from its releases page.", ToolTipIcon.Warning), null);
            TryDelete(paths.RollbackDir);
            return;
        }
        var script = Path.Combine(paths.RollbackDir, "revert.cmd");
        File.WriteAllText(script, Rollback.RevertScript(plan, Path.Combine(_install.Dir, "friday-tray.exe")));
        var xml = Path.Combine(paths.RollbackDir, "revert.xml");
        File.WriteAllText(xml, Rollback.TaskXml(script), System.Text.Encoding.Unicode);
        // Marked first: taking this version off closes this tray at once.
        Rollback.Write(paths.RollbackFile, plan with { Reverted = true });
        try
        {
            // A revert cut short (a shutdown between the two installers) runs again at sign-in.
            using (var runOnce = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\RunOnce"))
                runOnce.SetValue(Rollback.TaskName, $"\"{script}\"");
            var started = Run("schtasks.exe", $"/create /f /tn \"{Rollback.TaskName}\" /xml \"{xml}\"")
                && Run("schtasks.exe", $"/run /tn \"{Rollback.TaskName}\"");
            if (!started)
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("cmd.exe", $"/d /s /c \"\"{script}\"\"") { UseShellExecute = false, CreateNoWindow = true });
        }
        catch
        {
            Rollback.Write(paths.RollbackFile, plan);
            throw;
        }
        ui.Post(_ => Notify("FRIDAY is going back", $"FRIDAY {plan.To} didn't start properly; putting FRIDAY {plan.From} back.", ToolTipIcon.Warning), null);

        static bool Run(string exe, string args)
        {
            try
            {
                using var p = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(exe, args) { UseShellExecute = false, CreateNoWindow = true })!;
                return p.WaitForExit(15000) && p.ExitCode == 0;
            }
            catch (System.ComponentModel.Win32Exception)
            {
                return false;
            }
        }
    }

    private static void TryDelete(string dir)
    {
        try
        {
            if (Directory.Exists(dir))
                Directory.Delete(dir, recursive: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
        }
    }

    /// <summary>Once per start, a minute in: a balloon when a newer FRIDAY is out.</summary>
    private async Task TellAboutUpdateAsync()
    {
        var ui = SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
        await Task.Delay(TimeSpan.FromMinutes(1));
        if (!AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "update-check"))
            return;
        var r = await Updater.NewerAsync();
        if (r is not null)
            ui.Post(_ => Notify($"FRIDAY {r.Version} is out", "Settings, Health & updates, Check for updates installs it.", ToolTipIcon.Info), null);
    }

    /// <summary>The tray menu, built as it opens so every check mark says what is true now.</summary>
    private void ShowMenu()
    {
        string? Key(AskKind kind) => _hotkeys.Labels.TryGetValue(kind, out var l) ? l : null;
        var paths = _install.Paths;
        TrayMenu.Open(
        [
            new("Ask FRIDAY", SymbolRegular.Sparkle24, () => _ = AskAsync(AskKind.Plain), Key(AskKind.Plain), Bold: true),
            new("Ask about selection", SymbolRegular.TextQuote24, () => _ = AskAsync(AskKind.Selection), Key(AskKind.Selection)),
            new("Ask about the screen", SymbolRegular.Desktop24, () => _ = AskAsync(AskKind.Screen), Key(AskKind.Screen)),
            new("Ask about an area…", SymbolRegular.Crop24, () => _ = AskAsync(AskKind.Screen, pickArea: true)),
            null,
            new("Last answer", SymbolRegular.ChatBubblesQuestion24, () => Open(paths.LastAnswerFile)),
            new("All answers", SymbolRegular.History24, () => Open(paths.AnswersFile)),
            new("What left this PC…", SymbolRegular.ArrowUpload24, ShowEgress),
            new("Forget saved data…", SymbolRegular.Delete24, ForgetSavedData),
            new("Name the app when asking about a selection", SymbolRegular.AppGeneric24, ToggleAppContext, Checked: SourceApp.Enabled(paths)),
            new("Read a window's text for screen asks", SymbolRegular.DocumentText24, ToggleScreenText, Checked: ScreenTextOn()),
            null,
            new("Private mode", SymbolRegular.LockClosed24, TogglePrivate, Checked: PrivateMode.On(paths)),
            new("Stop everything (panic)", SymbolRegular.HandRight24, TogglePanic, Checked: PanicSwitch.On(paths)),
            null,
            new("Welcome…", SymbolRegular.HandWave24, ShowWelcome),
            new("Settings…", SymbolRegular.Settings24, () => OpenSettings()),
            new("AI provider…", SymbolRegular.BrainCircuit24, ChooseProvider),
            new("Start at login", SymbolRegular.Power24, ToggleStartAtLogin, Checked: _install.StartsAtLogin),
            new("Restart FRIDAY", SymbolRegular.ArrowSync24, RestartChildren),
            new("Open logs", SymbolRegular.DocumentBulletList24, () => Open(paths.LogDir)),
            null,
            new("Quit FRIDAY", SymbolRegular.Dismiss24, ExitThread),
        ]);
    }

    private WelcomeWindow? _welcome;
    private bool _freeTrainingDismissed;

    private void ShowWelcome()
    {
        if (_welcome is { IsClosed: false })
        {
            _welcome.Activate();
            return;
        }
        Welcome.MarkShown(_install.Paths);
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var rows = FirstHour.Rows(AppSettings.FeatureOn(env, "first-hour-card"), FirstHour.Skipped(_install.Paths), _log.History());
        var showFreeTraining = FreeTraining.ShouldShowPrompt(FreeTraining.ReadLocal(_install.Paths, env), _freeTrainingDismissed);
        var win = new WelcomeWindow(
            _hotkeys.Labels,
            ChooseProvider,
            () => OpenSettings(),
            () => _ = AskAsync(AskKind.Plain),
            () => OpenSettings("Browser"),
            rows,
            q => _ = AskAsync(AskKind.Plain, prefill: q),
            () => FirstHour.Skip(_install.Paths),
            showFreeTraining,
            ApplyFreeTrainingChoiceAsync,
            () => _freeTrainingDismissed = true);
        _welcome = win;
        _welcome.Closed += (_, _) => _welcome = null;
        FluentApp.Show(_welcome);

        if (showFreeTraining)
            _ = SyncWelcomeFreeTrainingAsync(win);
    }

    private async Task SyncWelcomeFreeTrainingAsync(WelcomeWindow win)
    {
        var (ok, output, _) = await Ctl.RunAsync(_install, FreeTraining.StatusCtlArgs, TimeSpan.FromSeconds(5));
        if (!ok || win.IsClosed)
            return;
        if (FreeTraining.ParseStatus(output) is { } choice && !FreeTraining.ShouldShowPrompt(choice, _freeTrainingDismissed))
            await win.Dispatcher.InvokeAsync(win.HideFreeTrainingPrompt);
    }

    private async Task<bool> ApplyFreeTrainingChoiceAsync(FreeTrainingPromptButton button)
    {
        if (FreeTraining.CtlArgsFor(button) is not { } args)
        {
            _freeTrainingDismissed = true;
            return true;
        }
        var (ok, _, _) = await Ctl.RunAsync(_install, args, TimeSpan.FromSeconds(10));
        if (!ok)
            return false;
        _freeTrainingDismissed = false;
        _daemon.Restart();
        return true;
    }

    /// <summary>
    /// The pet's asks. A card of the pet's took the focus, so the window the ask is about (the one
    /// that was in front when the menu opened) is brought back first, and "Type it" and a screen
    /// ask use it; the taskbar or this app is no such window.
    /// </summary>
    private async Task AskFromPetAsync(AskKind kind, string? prefill, IntPtr target, string? typed = null)
    {
        if (target != IntPtr.Zero
            && !string.Equals(Native.ProcessNameOf(target), "friday-tray", StringComparison.OrdinalIgnoreCase)
            && Native.GetClassName(target) is not ("Shell_TrayWnd" or "NotifyIconOverflowWindow" or "Shell_SecondaryTrayWnd"))
        {
            _askTarget = target;
            Native.RestoreForeground(target);
            await FocusWait.WaitForForegroundAsync(target, Native.GetForegroundWindow);
        }
        await AskAsync(kind, prefill: prefill, typed: typed);
    }

    /// <summary>
    /// A confirmed drop on the pet (switch pet-drop): asked through the typed box's own path, the file as the
    /// question's @file, the link as its address and text as the quoted context; or the reason it cannot be.
    /// </summary>
    private async Task AskPetDropAsync(PetDropBuilt built)
    {
        if (built.Ask is not { } ask)
        {
            if (built.Refusal is { } why)
                Notify("FRIDAY", why, ToolTipIcon.Warning);
            return;
        }
        await AskAsync(AskKind.Plain, typed: ask.Question, dropText: ask.Text, dropFile: ask.IsFile);
    }

    /// <param name="typed">A question already typed (into the pet's box): asked through the rest of this path as the ask box's Send would, without opening the box.</param>
    private async Task AskAsync(AskKind kind, bool pickArea = false, string? prefill = null, string? typed = null, string? dropText = null, bool dropFile = false)
    {
        // One ask box at a time. A running ask is left alone: a new question replaces it only once it is
        // really sent to the model (RunRequestAsync begins a new AskRun token), never by opening this box,
        // pressing Esc or getting a local answer.
        var stage = _run.TryEnterStage();
        if (stage is null)
            return;
        try
        {
            // The window in front, read before anything of ours opens. "Ask
            // again" from an answer card means the window asked about before;
            // the taskbar or tray is no window to look at or type into.
            var targetWindow = Native.GetForegroundWindow();
            if (string.Equals(Native.ProcessNameOf(targetWindow), "friday-tray", StringComparison.OrdinalIgnoreCase))
                targetWindow = _askTarget;
            if (Native.GetClassName(targetWindow) is "Shell_TrayWnd" or "NotifyIconOverflowWindow" or "Shell_SecondaryTrayWnd")
                targetWindow = IntPtr.Zero;
            _askTarget = targetWindow;
            // The window's app, title and class at the keypress, read once.
            var keyApp = targetWindow == IntPtr.Zero ? null : Native.ProcessNameOf(targetWindow);
            var keyTitle = targetWindow == IntPtr.Zero ? null : Native.GetWindowTitle(targetWindow);
            var keyClass = targetWindow == IntPtr.Zero ? null : Native.GetClassName(targetWindow);
            // Drag out the area first: only that part of the screen is captured.
            PickedRegion? area = null;
            if (pickArea)
            {
                using var picker = new RegionForm { AllowPoint = AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "point-ask") };
                if (picker.ShowDialog() != DialogResult.OK)
                    return;
                area = picker.Picked;
            }
            // A password manager, a private browser window, a bank: neither a
            // screenshot of it nor text selected in it is sent anywhere.
            if (kind is AskKind.Screen or AskKind.Selection
                && PrivateWindows.Match(_install.Paths, Native.ProcessNameOf(targetWindow), Native.GetWindowTitle(targetWindow)) is { } privateBy)
            {
                Notify("FRIDAY", $"This window looks private (\"{privateBy}\"), so nothing from it was sent. " +
                    $"Your own list: {_install.Paths.PrivateWindowsFile}", ToolTipIcon.Info);
                return;
            }
            // A mail or chat app: the box says its text, mostly someone
            // else's words, goes to the AI provider.
            var sensitiveBy = kind is AskKind.Screen or AskKind.Selection
                && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "sensitive-warn")
                ? SensitiveWindows.Match(_install.Paths, Native.ProcessNameOf(targetWindow), Native.GetWindowTitle(targetWindow))
                : null;
            // Asks that fit the app in front (a page, an email, a chat), and
            // the person's own instruction for it: never for a private window.
            var env = EnvFile.Load(_install.Paths.EnvFile);
            var frontApp = Native.ProcessNameOf(targetWindow);
            var frontPrivate = targetWindow == IntPtr.Zero
                || PrivateWindows.Match(_install.Paths, frontApp, Native.GetWindowTitle(targetWindow)) is not null;
            IReadOnlyList<AppSuggestions.Suggestion> offered =
                kind == AskKind.Plain && area is null && !frontPrivate && AppSettings.FeatureOn(env, "suggestions")
                    ? AppSuggestions.ForWindow(
                        frontApp,
                        keyTitle,
                        keyClass,
                        explainErrorEnabled: AppSettings.FeatureOn(env, "explain-error-chip"))
                    : [];
            // Picking one is the consent, so each says what goes.
            if (offered.Count > 0)
            {
                var goes = AppSettings.FeatureOn(env, "sensitive-warn")
                    && SensitiveWindows.Match(_install.Paths, frontApp, Native.GetWindowTitle(targetWindow)) is { } chatApp
                    ? $"{chatApp}, so someone else's words, goes to your AI"
                    : "this window goes to your AI";
                offered = offered.Select(s => s with { Label = $"{s.Label} · {goes}" }).ToList();
            }
            string? context = null;
            string? preview = null;
            string? appLine = null;
            var selected = false;
            if (kind == AskKind.Selection)
            {
                _ownClipboardUntil = DateTime.MaxValue;
                Selection.Result sel;
                try { sel = await Selection.CaptureAsync(); }
                finally { _ownClipboardUntil = DateTime.UtcNow.AddMilliseconds(500); }
                if (sel.Problem != null)
                {
                    Notify("FRIDAY", sel.Problem, ToolTipIcon.Info);
                    return;
                }
                if (sel.Source == "Clipboard" && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "clipboard-expiry")
                    && _clipAges.TooOld(sel.Text!, DateTime.UtcNow) is { } old)
                {
                    Notify("FRIDAY", old, ToolTipIcon.Info);
                    return;
                }
                context = sel.Text!;
                selected = sel.Source == "Selected";
                preview = $"{sel.Source}: {context.ReplaceLineEndings(" ")}";
                preview = preview.Length > 60 ? preview[..60] : preview;
                // Read now, while the window the text came from is still in front.
                if (SourceApp.Enabled(_install.Paths))
                    appLine = SourceApp.Line(Native.ProcessNameOf(targetWindow), Native.GetWindowTitle(targetWindow), PrivateModeOn());
            }

            // A text dropped on the pet and confirmed: its own text is the context (never the selection or the clipboard).
            if (dropText is not null)
            {
                context = dropText;
                preview = "Dropped text";
            }
            var form = typed is not null ? null : new AskWindow(kind, preview, sensitiveBy, kind switch
            {
                AskKind.Plain => offered.Select(s => s.Label).Concat(_log.History()).ToList(),
                AskKind.Selection => QuickActions.All(_install.Paths.PromptsFile, selected),
                _ => [],
            })
            {
                Folders = kind == AskKind.Plain && AppSettings.AgentsOn(EnvFile.Load(_install.Paths.EnvFile))
                    ? AgentFolders.Load(_install.Paths.AgentsDir, Environment.GetFolderPath(Environment.SpecialFolder.UserProfile))
                    : null,
                OfferWindow = kind == AskKind.Plain && targetWindow != IntPtr.Zero
                    && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "which-this")
                    && PrivateWindows.Match(_install.Paths, Native.ProcessNameOf(targetWindow), Native.GetWindowTitle(targetWindow)) is null
                    && SensitiveWindows.Match(_install.Paths, Native.ProcessNameOf(targetWindow), Native.GetWindowTitle(targetWindow)) is null,
                Suggested = offered.Select(s => s.Label).ToList(),
                Initial = prefill ?? "",
            };
            if (form is not null && form.ShowDialog() != true)
                return;
            var question = form?.Question ?? typed!;
            var attachedFile = form?.AttachedFilePath;
            // A dropped file goes in as the question's @file: with mentions off it would only be its name.
            if (dropFile && !AppSettings.FeatureOn(env, "mentions"))
            {
                Notify("FRIDAY", PetDrop.NoMentions, ToolTipIcon.Warning);
                return;
            }
            // A suggestion asks about the window in front, with the usual consent.
            if (kind == AskKind.Plain && attachedFile is null && dropText is null && !dropFile && AppSuggestions.Picked(offered, question) is { } chip)
            {
                question = chip.Question;
                kind = AskKind.Screen;
            }
            // Not while the panic switch is on: FRIDAY is stopped, and as on Linux nothing is kept.
            if (!PanicSwitch.On(_install.Paths))
                _log.Remember(question);
            if (attachedFile is null && form?.AboutWindow == true)
                kind = AskKind.Screen;

            // "Rewrite: …" on selected text: the rewrite replaces the selection.
            if (selected && context != null && Rewrite.How(question) is { } how)
            {
                if (context.Length > Rewrite.MaxChars)
                {
                    Notify("FRIDAY", "That's too long to rewrite in one go (up to 4,000 characters). Nothing was changed: select a smaller part.", ToolTipIcon.Info);
                    return;
                }
                await RewriteAsync(targetWindow, question, how, context);
                return;
            }

            // The battery, a timer, a settings page, the time, a sum: answered here, nothing sent.
            // Only when nothing is attached: a selection, the screen, a dropped text or file, a file in the box
            // all mean the question is about that, and go to the model.
            if (LocalCommands.NothingAttached(kind == AskKind.Plain, context is not null, attachedFile is not null, dropText is not null, dropFile)
                && await TryLocalAsync(question))
                return;

            // "Where's …" / "show me …": a ring round that control in the window in front (switch show-me). When FRIDAY
            // can't see inside that app or nothing fits, the question goes on and is answered in words, as on Linux.
            if (kind == AskKind.Plain && attachedFile is null && context is null && dropText is null && !dropFile
                && ShowMe.Query(question) is { } whereQuery
                && await _showMe.WhereAsync(whereQuery, targetWindow, said => Notify("FRIDAY", said, ToolTipIcon.Info)))
                return;

            if (kind == AskKind.Screen && targetWindow != IntPtr.Zero)
            {
                Native.RestoreForeground(targetWindow);
                await FocusWait.WaitForForegroundAsync(targetWindow, Native.GetForegroundWindow);
            }

            // A browser in front with FRIDAY's extension: the page's text
            // instead of a screenshot (an area dragged out stays a screenshot).
            if (kind == AskKind.Screen && area is null && BrowserLink.All.Any(b =>
                    string.Equals(Path.GetFileNameWithoutExtension(b.Exe), Native.ProcessNameOf(targetWindow), StringComparison.OrdinalIgnoreCase)))
            {
                var tab = await Ctl.RunAsync(_install, ["browser", "tab"], TimeSpan.FromSeconds(8));
                if (tab.Ok && BrowserLink.PageContext(tab.Output, Native.GetWindowTitle(targetWindow) ?? "", PrivateModeOn()) is { } page)
                {
                    kind = AskKind.Plain;
                    context = page;
                }
            }

            // Dropped text file attached to the ask box: read only on Send, passed
            // as quoted context (same mechanism as selected text).
            var isFileMention = false;
            if (attachedFile is not null && AppSettings.FeatureOn(env, "drop-file"))
            {
                var (fileContext, readError) = DroppedFile.ReadForAsk(attachedFile);
                if (readError != null)
                {
                    Notify("FRIDAY", readError, ToolTipIcon.Warning);
                    return;
                }
                context = fileContext;
                isFileMention = true;
            }

            // @file mentions in question
            if (AppSettings.FeatureOn(env, "mentions"))
            {
                var (cleanedQuestion, mentionPath, mentionError) = FileMention.Parse(question);
                if (mentionError != null)
                {
                    Notify("FRIDAY", mentionError, ToolTipIcon.Warning);
                    return;
                }
                if (mentionPath != null)
                {
                    if (kind != AskKind.Plain || context != null)
                    {
                        Notify("FRIDAY", "@clip and @file go on their own: not together, and not with the screen, a selection or a follow-up.", ToolTipIcon.Warning);
                        return;
                    }
                    var (fileContext, readError) = await ReadFileMentionAsync(mentionPath);
                    if (readError != null)
                    {
                        Notify("FRIDAY", readError, ToolTipIcon.Warning);
                        return;
                    }
                    context = fileContext;
                    question = cleanedQuestion;
                    isFileMention = true;
                }
            }

            // "search ..." and "look up ..." ask for a web search, and only they do.
            var (asked, web) = Asking.WebQuestion(question);
            var maxContext = isFileMention ? FileMention.MaxContextChars : Asking.MaxContextChars;
            if (!isFileMention && context?.Length > maxContext)
                Notify("FRIDAY", "That text is long: only its first 12,000 characters go with the question.", ToolTipIcon.Info);
            var request = SourceApp.Append(Asking.BuildRequest(asked, context, maxContext), appLine);
            // "Close this window": the one in front at the keypress, never
            // one switched to while FRIDAY thinks (not a private one).
            // Only with no quoted context after it (as on Linux).
            if (kind == AskKind.Plain && context is null && keyApp is not null && ThisWindow.Matches(asked)
                && SourceApp.Enabled(_install.Paths)
                && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "this-window")
                && PrivateWindows.Match(_install.Paths, keyApp, keyTitle) is null
                && ThisWindow.Block(keyApp, keyTitle, PrivateModeOn()) is { } frozen)
                request += frozen;
            if (kind != AskKind.Screen && !frontPrivate && AppSettings.FeatureOn(env, "app-instructions")
                && AppInstructions.For(_install.Paths.AppInstructionsFile, frontApp) is { } rule)
                request = AppInstructions.Append(request, frontApp!, rule);
            // "How do I … in FRIDAY?": FRIDAY's guide goes with the question.
            if (kind == AskKind.Plain && context is null && !web && Asking.AboutFriday(asked))
            {
                var docs = await Ctl.RunAsync(_install, ["docs", "--", "-"], TimeSpan.FromSeconds(3), input: asked);
                if (docs.Ok)
                    request = Asking.WithDocs(request, docs.Output);
            }
            // The box phase is over: a newer ask may open its own box while this one is answered.
            stage.Dispose();
            // A question typed into the pet's box (or a confirmed drop) is stamped now, with the tray's own reading and
            // lookups done: the time from here is FRIDAY's (timings press). A question typed into the ask box is not:
            // the person's typing is no stage of FRIDAY's. A screen ask is no goal.
            var pressMs = typed is not null && kind == AskKind.Plain ? TakePress() : null;
            await RunRequestAsync(kind, asked, context, request, confirm: null, answer: null, new AskOptions(Web: web, Region: area?.Arg, PressMs: pressMs));
        }
        finally
        {
            stage.Dispose();
        }
    }

    private async Task<(string? Text, string? Error)> ReadFileMentionAsync(string mentionPath)
    {
        var resolved = FileMention.ExpandTilde(mentionPath);
        try
        {
            resolved = Path.GetFullPath(resolved);
        }
        catch (Exception)
        {
            return (null, "@file needs a text file, a PDF or a document (Word, PowerPoint, Excel, OpenDocument, RTF, EPUB) I can read.");
        }

        if (FileMention.IsPicture(resolved))
            return (null, "I can't read a picture from a file yet: open it, then ask about the screen.");

        if (FileMention.IsKeyOrPasswordFile(resolved))
            return (null, "That file holds keys or passwords, so it isn't sent.");

        if (!File.Exists(resolved))
            return (null, "@file needs a text file, a PDF or a document (Word, PowerPoint, Excel, OpenDocument, RTF, EPUB) I can read.");

        if (FileMention.IsDocument(resolved))
        {
            var res = await Ctl.RunAsync(_install, ["doc-text", resolved, "8000"], TimeSpan.FromSeconds(20));
            if (!res.Ok)
                return (null, "That file has no text I can read (a scanned PDF has only pictures; a document may be damaged or locked).");
            return FileMention.ValidateDocumentText(res.Output, FileMention.MaxContextChars);
        }

        return FileMention.ReadTextFile(resolved, FileMention.MaxContextChars);
    }

    /// <summary>
    /// Asks for the rewrite and pastes it over the selection; into a terminal
    /// (whose selection can't be replaced) or a window that went away, it is
    /// left on the clipboard instead.
    /// </summary>
    private async Task RewriteAsync(IntPtr target, string question, string how, string text)
    {
        Notify("FRIDAY", $"Rewriting: {how}…", ToolTipIcon.Info);
        var rewriteRequest = Rewrite.Request(how, text);
        var r = await Ctl.RunAsync(_install, Asking.CtlArguments(AskKind.Plain, question, rewriteRequest), TimeSpan.FromMinutes(3), input: rewriteRequest);
        var outcome = Asking.Interpret(AskKind.Plain, question, r.ExitCode, r.Output);
        var rewritten = outcome.Ok ? Rewrite.Clean(outcome.Answer) : "";
        if (rewritten.Length == 0)
        {
            Notify("FRIDAY", "Couldn't rewrite it: " + outcome.Answer, ToolTipIcon.Warning);
            return;
        }
        if (Terminals.IsTerminalClass(Native.GetClassName(target)) || !await Selection.PasteAsync(target, rewritten))
            Notify("FRIDAY", Selection.TrySetText(rewritten)
                ? "The rewrite is on your clipboard: paste it with Ctrl+V."
                : "The clipboard is busy, so the rewrite couldn't be put there.", ToolTipIcon.Info);
    }

    /// <summary>
    /// Asks what the daemon queued from a standing task, one goal at a time,
    /// the way the person's own ask runs (so it gets the same answer window,
    /// questions before anything risky, history and egress log). Waits while
    /// another ask is on screen.
    /// </summary>
    private async Task RunDueTasksAsync()
    {
        if (_run.Busy || _runningDue)
            return;
        _runningDue = true;
        try
        {
            var goals = StandingTasks.TakeDue(_install.Paths.StandingDueFile);
            var waited = System.Diagnostics.Stopwatch.StartNew();
            for (var i = 0; i < goals.Count; i++)
            {
                try
                {
                    while (_run.Busy)
                    {
                        // Never for ever: after 10 minutes (or at exit) what is left goes back for the next sweep.
                        if (waited.Elapsed >= StandingTasks.MaxWait)
                        {
                            StandingTasks.Requeue(_install.Paths.StandingDueFile, goals.Skip(i));
                            return;
                        }
                        await Task.Delay(1000, _exit.Token);
                    }
                }
                catch (OperationCanceledException)
                {
                    StandingTasks.Requeue(_install.Paths.StandingDueFile, goals.Skip(i));
                    return;
                }
                await AskTextAsync(goals[i], scheduled: true);
            }
        }
        catch (IOException e)
        {
            Notify("FRIDAY", "Couldn't run a standing task: " + e.Message, ToolTipIcon.Warning);
        }
        finally
        {
            _runningDue = false;
        }
    }

    private bool _runningDue;
    // Cancelled when the tray exits: ends the standing tasks' wait.
    private readonly CancellationTokenSource _exit = new();
    private readonly HashSet<string> _knownFinishedRunIds = new(StringComparer.Ordinal);
    /// <summary>The step each waiting run last showed, so a new one opens a new window.</summary>
    private readonly Dictionary<string, string> _shownStep = new(StringComparer.Ordinal);
    private readonly Dictionary<string, AgentPromptWindow> _waitingWindows = new(StringComparer.Ordinal);
    private bool _agentsInitialized;

    /// <summary>
    /// Checks for agent runs waiting for person approval or questions, and
    /// notifies when an agent run finishes.
    /// </summary>
    private void CheckAgentRuns()
    {
        var agentsDir = _install.Paths.AgentsDir;
        // Without agent control (off by default) a step held in a session you started yourself shows nothing.
        var runs = AgentControl.ForDisplay(
            AgentRuns.Load(agentsDir),
            AgentControl.IsOn(
                EnvFile.Load(_install.Paths.EnvFile),
                File.Exists(AgentControl.FlagFile(_install.Paths)),
                File.Exists(AgentControl.FeaturesOffFile(_install.Paths)) ? File.ReadAllText(AgentControl.FeaturesOffFile(_install.Paths)) : ""));
        _pet.Approvals(runs);
        if (!_agentsInitialized)
        {
            // Runs that ended before the tray started aren't announced again.
            foreach (var run in runs.Where(r => r.IsFinished))
                _knownFinishedRunIds.Add(run.Id);
            _agentsInitialized = true;
        }

        foreach (var run in runs)
        {
            if (run.IsWaiting)
            {
                // A second step can follow the first between two polls, so
                // what counts is the step, not just "waiting".
                var step = (run.Pending?.Step ?? "") + "\n" + (run.Pending?.Why ?? "");
                if (!_shownStep.TryGetValue(run.Id, out var shown) || shown != step)
                {
                    _shownStep[run.Id] = step;
                    if (_waitingWindows.Remove(run.Id, out var old) && !old.IsClosed)
                        old.Close();
                    OpenWaitingWindow(agentsDir, run);
                }
            }
            else
            {
                if (_waitingWindows.TryGetValue(run.Id, out var openWin))
                {
                    if (!openWin.IsClosed)
                        openWin.Close();
                    _waitingWindows.Remove(run.Id);
                }
            }

            if (run.Status is "done" or "failed")
            {
                if (_knownFinishedRunIds.Add(run.Id))
                {
                    var folderName = "";
                    if (!string.IsNullOrEmpty(run.Folder))
                    {
                        folderName = Path.GetFileName(run.Folder.TrimEnd('\\', '/'));
                        if (string.IsNullOrEmpty(folderName))
                            folderName = run.Folder;
                    }
                    var firstLine = "";
                    if (!string.IsNullOrEmpty(run.Summary))
                        firstLine = run.Summary.Split('\n', 2)[0].TrimEnd('\r');
                    var text = string.IsNullOrWhiteSpace(firstLine) ? "Done." : firstLine;
                    var ended = run.Status == "failed" ? "stopped" : "finished";
                    Notify($"{run.Agent} {ended} in {folderName}", text,
                        run.Status == "failed" ? ToolTipIcon.Warning : ToolTipIcon.Info);
                }
            }
        }
    }

    private void OpenWaitingWindow(string agentsDir, AgentRun run)
    {
        if (_waitingWindows.TryGetValue(run.Id, out var existing) && !existing.IsClosed)
        {
            existing.Activate();
            return;
        }
        var win = new AgentPromptWindow(agentsDir, run);
        win.Closed += (_, _) => _waitingWindows.Remove(run.Id);
        _waitingWindows[run.Id] = win;
        FluentApp.Show(win);
    }

    /// <summary>Asks a ready-made question (from a button) and shows the answer like any other.</summary>
    /// <summary>
    /// The ask key: a tap opens the ask box; held (with voice set up), it
    /// listens until let go and asks what was said.
    /// </summary>
    private async Task OnHotkeyAsync(AskKind kind, uint pressMs)
    {
        // Of several fast presses only the newest runs.
        var mine = Interlocked.Increment(ref _pressSeq);
        var ended = await _open.CancelAndWaitAsync(TimeSpan.FromSeconds(2));
        if (Volatile.Read(ref _pressSeq) != mine)
            return;
        if (!ended)
        {
            Notify("FRIDAY", "The last recording is still being closed. Press again in a moment.", ToolTipIcon.Info);
            return;
        }
        if (kind == AskKind.Plain)
            await AskOrTalkAsync(pressMs);
        else
            await AskAsync(kind);
    }

    // Called on the system's own thread, and ended there at once (not posted to the UI thread, which may be busy,
    // or asleep before it runs): OpenPress.Cancel and PressRecorder.Cancel touch no UI and are thread-safe.
    private void OnSessionSwitch(object? sender, SessionSwitchEventArgs e)
    {
        if (e.Reason is SessionSwitchReason.SessionLock or SessionSwitchReason.ConsoleDisconnect or SessionSwitchReason.RemoteDisconnect)
            _open.Cancel();
    }

    private void OnPowerMode(object? sender, PowerModeChangedEventArgs e)
    {
        if (e.Mode == PowerModes.Suspend)
            _open.Cancel();
    }

    private readonly OpenPress _open = new();
    private int _pressSeq;

    /// <summary>The key the ask chord is really bound to (a key picked in Settings is not Y).</summary>
    private uint AskKey() =>
        _hotkeys.Labels.TryGetValue(AskKind.Plain, out var label) && HotkeyChords.TryParse(label, out var chord) ? chord.Key : 'Y';

    private bool AskKeyHeld() => KeyDown(AskKey());

    private static bool KeyDown(uint key) => (Native.GetAsyncKeyState((int)key) & 0x8000) != 0;

    private async Task AskOrTalkAsync(uint pressMs)
    {
        await StopForTheKeyAsync();
        var env = EnvFile.Load(_install.Paths.EnvFile);
        if (_run.StageOpen || !Listening.Installed(_install.Paths) || !AppSettings.FeatureOn(env, "hold-to-talk"))
        {
            await AskAsync(AskKind.Plain);
            return;
        }
        var key = _hotkeys.Labels.TryGetValue(AskKind.Plain, out var l) ? l : "the ask key";
        if (PressDecision.OpensAtPress(AppSettings.FeatureOn(env, "listen-at-press"), PanicSwitch.On(_install.Paths), true))
        {
            // The key is read once here: the watch runs on a thread of its own and must not read the live settings.
            var askKey = AskKey();
            await AskOrTalkFromPressAsync(new PressRecorder(ListenStart(atPress: true), pressMs, () => KeyDown(askKey)), key);
            return;
        }
        // The old order: nothing listens until the delay is over. It is the open press too, so a lock, sleep, panic
        // or a new press ends it the same way, and nothing heard meanwhile is worked out.
        // Not disposed: a lock or sleep on the system's own thread may still cancel it as this press ends.
        var discard = new CancellationTokenSource();
        var entry = _open.Begin(discard.Cancel);
        try
        {
            try { await Task.Delay(Listening.HoldDelay, discard.Token); }
            catch (OperationCanceledException) { return; }
            // Ended in the very moment the delay was over.
            if (discard.IsCancellationRequested)
                return;
            if (!AskKeyHeld())
            {
                entry.End();
                await AskAsync(AskKind.Plain);
                return;
            }
            // Panic wins: a held key opens no microphone, and says why.
            if (PanicSwitch.On(_install.Paths))
            {
                NotifyStopped();
                return;
            }
            await TalkAsync(AskKeyHeld, discard.Token, key, () => AskAsync(AskKind.Plain), closed: entry.Closed);
        }
        finally
        {
            entry.End();
        }
    }

    private void NotifyStopped() =>
        Notify("FRIDAY is stopped", "The panic switch is on. Turn FRIDAY back on from the tray menu (Stop everything).", ToolTipIcon.Info);

    /// <summary>
    /// Record at press: the listener starts now, and the release or the delay says what this was
    /// (<see cref="PressDecision"/>). A tap ends the listener at once and opens the ask box without waiting for it.
    /// </summary>
    private async Task AskOrTalkFromPressAsync(PressRecorder press, string key)
    {
        var entry = _open.Begin(press.Cancel);
        press.Closed = entry.Closed;
        try
        {
            var outcome = await press.DecideAsync();
            if (outcome == PressOutcome.Discard)
                return;
            if (outcome == PressOutcome.Tap)
            {
                press.Kill();
                // The press is over before the box opens, so the next press is not held up by it.
                entry.End();
                await AskAsync(AskKind.Plain);
                return;
            }
            // A new press or panic ended it while the verdict was awaited.
            if (press.Discard.IsCancellationRequested)
                return;
            // A hold: card, sound and the rest come now, not at the press.
            if (PanicSwitch.On(_install.Paths))
            {
                press.Kill();
                NotifyStopped();
                return;
            }
            press.SayHold();
            await TalkAsync(AskKeyHeld, press.Discard.Token, key, () => AskAsync(AskKind.Plain), press);
        }
        finally
        {
            // Whatever happened, the microphone does not outlive the press.
            press.Kill();
            entry.End();
            press.Dispose();
        }
    }

    private System.Diagnostics.ProcessStartInfo ListenStart(bool atPress)
    {
        var psi = new System.Diagnostics.ProcessStartInfo(_install.Ctl)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = System.Text.Encoding.UTF8,
        };
        psi.ArgumentList.Add("listen");
        psi.ArgumentList.Add("hold");
        if (atPress)
            psi.ArgumentList.Add("--at-press");
        foreach (var (k, v) in _install.ChildEnvironment())
            psi.Environment[k] = v;
        return psi;
    }

    /// <summary>
    /// A press on the pet (switch: pet-bubble). After the same hold time as Win+Y's hold, and only
    /// while the button is still down and the pet allows it, it listens through <see cref="TalkAsync"/>,
    /// the very path Win+Y's hold uses; the pet ends it on release, Esc, private mode, panic, the
    /// switch going off, the pet hiding, the lock screen, a second press, the tray quitting and the
    /// time limit. Only a release (or the time limit, as with Win+Y) asks what was said.
    /// </summary>
    private async Task PetPressAsync(int press)
    {
        await Task.Delay(PetBubble.HoldTime);
        // Ignored while a talk key is held: one microphone at a time.
        if (_run.StageOpen || _open.IsOpen || !_pet.StillPressed(press))
            return;
        _run.OnStep(AskStep.PetPressed);
        await StopForTheKeyAsync();
        // The press may have ended, or an ask box opened, while FRIDAY was stopped.
        if (_run.StageOpen)
            return;
        switch (_pet.TalkStart(press))
        {
            case PetTalkStart.NotSetUp:
                Notify("FRIDAY", Listening.Problem(3, PetBubble.Key)!, ToolTipIcon.Info);
                return;
            case PetTalkStart.Go:
                try { await TalkAsync(_pet.TalkHeld, _pet.TalkDiscard, PetBubble.Key, onTap: null); }
                finally { _pet.TalkEnded(); }
                return;
        }
    }

    /// <summary>A talk key stops FRIDAY talking at once, tap or hold, and ends a wait for a spoken follow-up or run/cancel (the key is the answer now).</summary>
    private async Task StopForTheKeyAsync()
    {
        if (Speaking.Enabled(_install.Paths))
            StopAllSpeech();
        StopWaitingListener();
        // The key stops talking and listening only: the answer on its way is replaced only by a question
        // that is really sent (AskRun.Begin in RunRequestAsync), not by the key, the box or a local answer.
        _run.OnStep(AskStep.HotkeyPressed);
        await Task.CompletedTask;
    }

    /// <summary>The person's own stop, panic, or the talk key: all speech ends.</summary>
    private void StopAllSpeech()
    {
        _speech.StopAll();
        Ctl.StopSaying(_install);
    }

    /// <summary>Ends a reading begun for <paramref name="card"/>; the global stop is sent only if that card is the one speaking.</summary>
    private void StopSpeechOf(AnswerWindow? card, SayStream? saying = null)
    {
        var mine = card is not null && _speech.Stop(card);
        if (saying is not null)
        {
            if (mine)
                saying.Stop();
            else
                saying.Release();
        }
        else if (mine)
            Ctl.StopSaying(_install);
    }

    // The `friday-ctl listen hold` running now, if any (the tray quitting ends it).
    private System.Diagnostics.Process? _talker;

    /// <summary>
    /// Listens while <paramref name="held"/> says so (polled every 30 ms), then asks what was said.
    /// If <paramref name="discard"/> is cancelled the listener is killed and nothing is asked. A tap
    /// that was over almost at once is <paramref name="onTap"/>. The one place `listen hold` starts.
    /// </summary>
    private async Task TalkAsync(Func<bool> held, CancellationToken discard, string key, Func<Task>? onTap, PressRecorder? early = null, Action? closed = null)
    {
        string text;
        int code;
        // A hold begun at the press may be let go right at the delay: it is still a hold, and heard.
        if (early is null && !held())
            return;
        var listening = _run.TryEnterStage();
        if (listening is null)
            return;
        try
        {
            _icon.Text = "FRIDAY: listening…";
            Cue("listening");
            // From the press (record at press), or started now.
            using var p = early is null ? System.Diagnostics.Process.Start(ListenStart(atPress: false)) : await early.ProcessAsync();
            if (p is null)
                return;
            _talker = p;
            var output = p.StandardOutput.ReadToEndAsync();
            _ = p.StandardError.ReadToEndAsync();
            // friday-ctl stops by itself after 30 s.
            while (held() && !p.HasExited && !discard.IsCancellationRequested)
                await Task.Delay(30);
            // Let go on the lock screen or a secure desktop: the release was never seen, and nothing heard there is used.
            if (!discard.IsCancellationRequested && !Native.InputDesktopIsUsers())
                discard = new CancellationToken(true);
            if (discard.IsCancellationRequested)
            {
                // Thrown away: nothing is transcribed or asked.
                try { if (!p.HasExited) p.Kill(entireProcessTree: true); } catch (InvalidOperationException) { }
                return;
            }
            if (early is not null)
                early.InputClosed();
            else
            {
                // Its input is closed: it is being worked out, and a new press no longer ends it.
                closed?.Invoke();
                try { p.StandardInput.Close(); } catch (IOException) { }
            }
            _icon.Text = "FRIDAY: working out what you said…";
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(90));
            try
            {
                await p.WaitForExitAsync(cts.Token);
            }
            catch (OperationCanceledException)
            {
                try { p.Kill(entireProcessTree: true); } catch (InvalidOperationException) { }
            }
            text = (await output).Trim();
            code = p.HasExited ? p.ExitCode : -1;
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or IOException)
        {
            text = "";
            code = -1;
        }
        finally
        {
            _talker = null;
            listening.Dispose();
            UpdateStatus();
        }
        // Let go almost at once: that was a tap after all.
        if (code == 5)
        {
            if (onTap is not null)
                await onTap();
            return;
        }
        if (code != 0 || text.Length == 0)
        {
            Notify("FRIDAY", Listening.Problem(code == 0 ? 1 : code, key)!, ToolTipIcon.Info);
            return;
        }
        // What was heard, to edit or drop first (Voice page: show what was heard first).
        if (Listening.PreviewOn(_install.Paths) && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "voice-preview"))
        {
            // Busy while it's open: no other box opens meanwhile.
            using var preview = _run.TryEnterStage();
            if (preview is null)
                return;
            var box = new AskWindow(AskKind.Plain, "What was heard", null, []) { Initial = text };
            var use = box.ShowDialog() == true && box.Question.Length > 0;
            if (use)
                text = box.Question;
            if (!use)
                return;
        }
        // Spoken like typed: "set a timer for 5 minutes" is answered here too.
        if (await TryLocalAsync(text, remember: true))
            return;
        await AskTextAsync(text, spoken: true);
    }

    private async Task AskTextAsync(string question, bool spoken = false, bool scheduled = false)
    {
        // A standing task never replaces a person's ask; any other question is the newest and replaces it.
        if (scheduled && _run.Busy)
            return;
        // Asked from the tray or a standing task: no window to type into.
        _askTarget = IntPtr.Zero;
        // Not while the panic switch is on: nothing is kept, as on Linux.
        if (!PanicSwitch.On(_install.Paths))
            _log.Remember(question);
        var (asked, web) = Asking.WebQuestion(question);
        // The talk key's words are ready and this is the hand-off: from here the time is FRIDAY's (timings press). Not a standing task.
        var pressMs = spoken && !scheduled ? TakePress() : null;
        await RunRequestAsync(AskKind.Plain, asked, null, Asking.BuildRequest(asked, null), confirm: null, answer: null, new AskOptions(Web: web, Spoken: spoken, Scheduled: scheduled, PressMs: pressMs));
    }

    /// <summary>
    /// The timing stamp for an ask being handed on now (<see cref="PressStamp"/>): a number, and none when
    /// <c>ask-timings</c> is off, private mode is on, panic is on or <c>friday.env</c> cannot be read.
    /// </summary>
    private long? TakePress() => PressStamp.TakeFor(_install.Paths, PressStamp.Now());

    /// <summary>
    /// Answers a question this PC can answer itself, before anything is sent. The time, a sum, the battery,
    /// a timer and a settings page do not touch the daemon (so they show at once while a goal runs); the
    /// brief reads FRIDAY's own records through friday-ctl. The panic switch stops it as it stops every ask;
    /// a switch that is off sends the question on to the model. False: not a local question.
    /// </summary>
    private async Task<bool> TryLocalAsync(string question, bool remember = false)
    {
        if (LocalCommands.Parse(question) is not { } local)
            return false;
        var env = LocalCommands.SafeEnv(_install.Paths);
        switch (LocalCommands.Gate(local, PanicSwitch.On(_install.Paths), name => AppSettings.FeatureOn(env, name)))
        {
            case LocalGate.Model:
                return false;
            case LocalGate.Stopped:
                Notify("FRIDAY is stopped", "The panic switch is on. Turn FRIDAY back on from the tray menu (Stop everything).", ToolTipIcon.Info);
                return true;
        }
        if (remember)
            _log.Remember(question);
        if (local.Kind == LocalKind.Brief)
            await RunBriefAsync(question);
        else
            RunLocal(question, local);
        return true;
    }

    /// <summary>"What did I miss?": friday-ctl brief reads FRIDAY's own records (nothing is
    /// sent), shown and read aloud like any answer.</summary>
    private async Task RunBriefAsync(string question)
    {
        // Read aloud the way any answer is (the spoken-answers setting), not here too.
        var (ok, said) = await Ctl.RunAsync(_install, ["brief"], TimeSpan.FromSeconds(60));
        var outcome = new AskOutcome(ok, ok ? said.Trim() : "Couldn't put the brief together: " + said.Trim(), null, false, Local: true);
        _log.Save(question, null, outcome, DateTime.Now);
        var answer = NewAnswerWindow(AskKind.Plain, question, "");
        answer.CanAskAnother = false;
        answer.FollowUp += () => _ = FollowUpAsync(outcome.Answer);
        ShowAnswer(answer, outcome);
        answer.Activate();
    }

    /// <summary>Does a <see cref="LocalCommand"/> and shows what it did, like any answer.</summary>
    private void RunLocal(string question, LocalCommand cmd)
    {
        string text;
        try
        {
            switch (cmd.Kind)
            {
                case LocalKind.Battery:
                    var power = SystemInformation.PowerStatus;
                    var noBattery = power.BatteryChargeStatus.HasFlag(BatteryChargeStatus.NoSystemBattery)
                        || power.BatteryLifePercent > 1;
                    text = LocalCommands.BatteryAnswer(
                        noBattery ? null : (int)Math.Round(power.BatteryLifePercent * 100),
                        power.PowerLineStatus == PowerLineStatus.Online,
                        power.BatteryChargeStatus.HasFlag(BatteryChargeStatus.Charging));
                    break;
                case LocalKind.Clock:
                    text = LocalCommands.ClockAnswer(cmd, DateTime.Now, System.Globalization.CultureInfo.CurrentCulture);
                    break;
                case LocalKind.Calc:
                    text = LocalCommands.CalcAnswer(cmd);
                    break;
                case LocalKind.Timer:
                    var label = cmd.Label;
                    var ui = SynchronizationContext.Current;
                    _ = Task.Delay(TimeSpan.FromSeconds(cmd.Seconds)).ContinueWith(
                        _ => ui?.Post(_ => Notify("Timer", $"{label} is up.", ToolTipIcon.Info), null),
                        TaskScheduler.Default);
                    text = LocalCommands.TimerAnswer(cmd);
                    break;
                default:
                    System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(cmd.Uri) { UseShellExecute = true });
                    text = LocalCommands.SettingsAnswer(cmd);
                    break;
            }
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            text = "Couldn't do that: " + e.Message;
        }
        var outcome = new AskOutcome(!text.StartsWith("Couldn't"), text, null, false, Local: true);
        _log.Save(question, null, outcome, DateTime.Now);
        var answer = NewAnswerWindow(AskKind.Plain, question, "");
        answer.CanAskAnother = false;
        answer.FollowUp += () => _ = FollowUpAsync(outcome.Answer);
        ShowAnswer(answer, outcome);
        answer.Activate();
    }

    /// <summary>
    /// TD-20: a newer question replaced an ask the tray started, so the daemon's goal for it is cancelled by
    /// its request id (the one friday-ctl printed for it), so the new ask does not queue behind it. Fire
    /// and forget: the new ask never waits for this, and a refused cancel or a daemon that is down says
    /// nothing (the new ask goes on its own way and the daemon ends the old goal with its own record).
    /// </summary>
    private void CancelGoal(string id)
    {
        _ = Task.Run(async () =>
        {
            try
            {
                await Ctl.RunAsync(_install, ["cancel", "--id", id], TimeSpan.FromSeconds(10));
            }
            catch (Exception)
            {
                // Best effort.
            }
        });
    }

    private async Task RunRequestAsync(AskKind kind, string question, string? context, string request, string? confirm, AnswerWindow? answer, AskOptions options, string? actedNotice = null)
    {
        // The answer window opens now and fills in while the answer
        // streams (state.json's current.partial). Not for a screen ask:
        // FRIDAY captures the focused window, which must still be the one
        // asked about, so that window opens with the first words.
        // This question is the current one now: the one before it (if any) is cancelled at once, and only
        // this token can end this ask (a late finish of the old one never touches it).
        using var ask = _run.Begin();
        using var poll = new System.Windows.Forms.Timer { Interval = 250 };
        string? shown = null;
        long? shownMs = null;
        // Spoken answers start with the first sentence while the rest streams
        // in; the reading stops if the answer fails or is replaced.
        SayStream? saying = null;
        var speakEarly = Speaking.Enabled(_install.Paths)
            && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "speak-as-it-comes");
        void SpeakSoFar(string partial)
        {
            if (!speakEarly)
                return;
            // Only the current ask speaks: a replaced one is silent from the moment it is replaced.
            if (!ask.IsCurrent || ask.IsCancelled || answer is null)
                return;
            if (saying is null)
            {
                saying = Ctl.StartSaying(_install);
                _speech.Start(answer);
            }
            saying?.Feed(partial);
        }
        if (kind == AskKind.Screen)
        {
            Notify("FRIDAY", "Looking at your screen: " + question, ToolTipIcon.None);
        }
        else
        {
            // What goes with the question, before the first word.
            var waiting = Asking.SelectionReceipt(kind, context) is { } sent && ReceiptOn()
                ? "Thinking… · Sent: " + sent
                : "Thinking…";
            if (answer is null || answer.IsClosed)
                answer = NewAnswerWindow(kind, question, waiting);
            else
                answer.ShowWaiting(waiting);
            // The first card FRIDAY drew for this ask (its show call has returned; not the pixel): the second timing stamp.
            if (options.PressMs is not null)
                shownMs = PressStamp.Now();

            poll.Tick += (_, _) =>
            {
                // A replaced or ended ask does nothing more: its late ticks never touch the newer ask's card or voice.
                if (ask.IsCancelled || !ask.IsCurrent)
                {
                    poll.Stop();
                    return;
                }
                var partial = ReadPartial(request);
                if (partial != null && partial != shown && !answer.IsClosed)
                {
                    answer.ShowPartial(partial);
                    shown = partial;
                    SpeakSoFar(partial);
                }
            };
            poll.Start();
        }
        // A screen answer streams through friday-ctl's own output; its
        // window opens with the first words (the capture is done by then).
        var ui = SynchronizationContext.Current;
        // Where the control of a point ask is (its receipt says), and whether it has been ringed already.
        PhysicalRect? pointAt = null;
        var ringed = false;
        Action<string>? onLine = kind != AskKind.Screen || ui is null ? null : line =>
        {
            // What left for the model: the card opens with it, before the
            // first word (the capture is done by then).
            if (Asking.ReceiptLine(line) is { } receipt)
            {
                // A point ask's receipt says where the control is: ring it once, and the card sits next to it.
                var anchor = ShowMe.AnchorLine(line);
                pointAt = anchor ?? pointAt;
                ui.Post(_ =>
                {
                    if (ask.IsCancelled)
                        return;
                    // The latest: a screenshot after the text got no answer
                    // replaces what the card said (no word was shown yet).
                    if (answer is null || answer.IsClosed)
                        answer = NewAnswerWindow(kind, question, "Thinking… · Sent: " + receipt, anchor);
                    else
                        answer.ShowWaiting("Thinking… · Sent: " + receipt);
                    if (anchor is { } a)
                    {
                        answer.Anchor = a;
                        if (!ringed)
                        {
                            ringed = true;
                            _showMe.Ring(a, null, null);
                        }
                    }
                }, null);
                return;
            }
            if (Asking.PartialLine(line) is not { } partial)
                return;
            ui.Post(_ =>
            {
                // Replaced by a newer question: its late lines open nothing.
                if (ask.IsCancelled)
                    return;
                if (answer is null || answer.IsClosed)
                    answer = NewAnswerWindow(kind, question, "", pointAt);
                answer.ShowPartial(partial);
                SpeakSoFar(partial);
            }, null);
        };
        // A plain ask reads the daemon's goal id from friday-ctl's first lines (TD-20); a screen ask is no goal.
        if (kind != AskKind.Screen)
            onLine = ask.Goal.SawLine;
        // A replaced ask's card and voice go the moment it is replaced, not when its friday-ctl ends: that can
        // wait a moment for the goal's id (TD-20). Removed when this ask ends.
        using var closeOnReplace = ask.Cancel.Register(() => ui?.Post(_ =>
        {
            StopSpeechOf(answer, saying);
            if (answer is { IsClosed: false })
                answer.Close();
        }, null));
        _pet.Asking(true);
        CtlResult run;
        try
        {
            run = await Ctl.RunAsync(
                _install,
                Asking.CtlArguments(kind, question, request, confirm, options),
                TimeSpan.FromSeconds(240),
                onLine,
                ask.Cancel,
                kind == AskKind.Screen ? null : request,
                // A replaced goal is named by its id before friday-ctl is stopped.
                kind == AskKind.Screen ? null : ask.Goal.Kill,
                // The timing stamps (numbers only); a screen ask is no goal and has none.
                kind == AskKind.Screen ? null : PressStamp.ForCtl(options.PressMs, shownMs, PressStamp.Now()));
        }
        catch (Exception e)
        {
            // Never leave the "Thinking" card or a half-read answer behind: say what went wrong.
            poll.Stop();
            if (ask.IsCurrent)
                _pet.Asking(false, failed: true);
            StopSpeechOf(answer, saying);
            if (!ask.IsCancelled)
            {
                if (answer is { IsClosed: false })
                    answer.ShowOutcome(new AskOutcome(false, "Couldn't ask: " + e.Message, null, false));
                else
                    Notify("FRIDAY", "Couldn't ask: " + e.Message, ToolTipIcon.Warning);
            }
            else if (answer is { IsClosed: false })
                answer.Close();
            return;
        }
        var (ok, output, exitCode) = run;
        // friday-ctl ended by itself: the goal is over, there is nothing left to cancel.
        if (!ask.IsCancelled)
            ask.Goal.Ended();
        poll.Stop();
        // A newer question replaced this one: its card goes, nothing is shown.
        if (ask.IsCancelled)
        {
            // The pet and the voice belong to the current ask: a replaced one leaves them alone.
            if (ask.IsCurrent)
                _pet.Asking(false, failed: true);
            StopSpeechOf(answer, saying);
            if (answer is { IsClosed: false })
                answer.Close();
            return;
        }
        var outcome = Asking.Interpret(kind, question, exitCode, output);
        if (ask.IsCurrent)
            _pet.Asking(false, failed: !outcome.Ok);
        _log.Save(question, context, outcome, DateTime.Now, kind == AskKind.Screen && outcome.Ok);
        // "Act, then tell me": said only once the daemon took the automatic yes (it did not
        // ask again), never for one it refused.
        if (actedNotice is not null && outcome.Ok && outcome.Confirmation is null)
            Notify("FRIDAY acted on its own", actedNotice + "\n(Settings, Desktop control: How much FRIDAY may do)", ToolTipIcon.Info);

        // A point ask's place, when the receipt was missed: the finished answer carries it too.
        if (kind == AskKind.Screen && options.Region is not null)
            pointAt ??= ShowMe.AnchorIn(output);
        if (pointAt is { } place && !ringed)
        {
            ringed = true;
            _showMe.Ring(place, null, null);
        }

        // A screen ask, or closed while it was on its way: show it now.
        if (answer is null || answer.IsClosed)
            answer = NewAnswerWindow(kind, question, "", pointAt);
        else if (pointAt is { } at)
            answer.Anchor = at;

        // "Act, then tell me" (Settings, Desktop control): what FRIDAY would
        // have asked about runs now, once, and a balloon says what it did. The
        // daemon still runs only that exact action.
        if (outcome.Confirmation is { } autoConf
            && AppSettings.AutoConfirm(AppSettings.AutonomyMode(EnvFile.Load(_install.Paths.EnvFile)),
                screenAsk: kind == AskKind.Screen, alreadyConfirming: confirm is not null, autoConf.Action))
        {
            StopSpeechOf(answer, saying);
            // This ask is over: the confirmed one is the next model question.
            ask.Dispose();
            // This is the app's own answer, not a person's: the daemon refuses it for a hard
            // stop, a changed plan, a step with no undo and the like. The notice waits for it.
            await RunRequestAsync(kind, question, context, request, autoConf.Action, answer,
                options with { ConfirmId = autoConf.ApprovalId, ConfirmByAct = true, PressMs = null },
                actedNotice: outcome.Answer);
            return;
        }
        if (outcome.Confirmation is { } nextConf)
        {
            Action<string>? onConfirm = null;
            onConfirm = action =>
            {
                if (_run.Running)
                {
                    Notify("FRIDAY", "Still answering. Press Run again in a moment.", ToolTipIcon.Info);
                    return;
                }
                answer.ConfirmRun -= onConfirm;
                // A person pressed Run (or said run): the yes carries the card's id.
                _ = ExecuteConfirmedAsync(kind, question, context, request, action, answer,
                    options with { ConfirmId = nextConf.ApprovalId, ConfirmByAct = false, PressMs = null });
            };
            answer.ConfirmRun += onConfirm;
        }

        answer.CanAskAnother = kind != AskKind.Screen && confirm is null && !PrivateModeOn();
        if (outcome.Ok)
        {
            // Another model, told to take more care and not the one that just answered.
            answer.TryAnother += () => _ = RunAgainAsync(() =>
                RunRequestAsync(kind, question, context, request, confirm: null, answer: null,
                    options with { Thorough = true, Avoid = Asking.AvoidFor(outcome.ServedBy), PressMs = null }));
            answer.FollowUp += () => _ = FollowUpAsync(outcome.Answer);
        }
        ShowAnswer(answer, outcome, options.Spoken, saying);
        answer.Activate();
        if (outcome.Confirmation is { } spokenConf && options.Spoken && Listening.Installed(_install.Paths)
            && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "voice-confirm"))
            _ = ListenForAnswerAsync(answer, spokenConf.Action);
    }

    /// <summary>
    /// Asked by voice: after a sound, a spoken "run" or "cancel" answers the
    /// step on screen, heard while it is there only. What can't be undone is
    /// cancelled by voice but needs a click to run.
    /// </summary>
    private async Task ListenForAnswerAsync(AnswerWindow answer, string action)
    {
        var irreversible = Listening.Irreversible(action);
        StopAllSpeech();
        var said = Listening.YesNo(await ListenOnceAsync(answer,
            irreversible ? "After the sound, say cancel. Run needs a click." : "After the sound, say run or cancel."));
        if (answer.Waiting && (said == "cancel" || (said == "run" && !irreversible)))
            answer.AnswerByVoice(said == "run");
    }

    /// <summary>
    /// Asked by voice and read aloud to the end (not stopped, the card still
    /// open): after a sound, a follow-up needs no key.
    /// </summary>
    private async Task SayThenListenAsync(AnswerWindow answer, string said, SayStream? saying = null)
    {
        // With "Hey Friday" on, its own conversation hears the follow-up.
        var read = await SpeakOnCard(answer, saying is null ? Ctl.SayAsync(_install, said) : saying.EndAsync(said));
        if (read != 0 || answer.IsClosed || _wake is not null)
            return;
        var heard = await ListenOnceAsync(answer, "After the sound, ask a follow-up, or say stop.");
        if (string.IsNullOrWhiteSpace(heard) || Listening.EndsConversation(heard))
            return;
        await RunAgainAsync(() =>
        {
            if (!PanicSwitch.On(_install.Paths))
                _log.Remember(heard);
            return RunRequestAsync(AskKind.Plain, heard, null, Asking.BuildFollowUp(heard, said, LastAnswerWasLocal()),
                confirm: null, answer: null, new AskOptions(Spoken: true));
        });
    }

    // The voice listener waiting now, if any (the ask key and panic end it).
    private System.Diagnostics.Process? _listener;

    private void StopWaitingListener()
    {
        if (_listener is { } waiting)
            KillListening(waiting);
    }

    /// <summary>Ends a listening friday-ctl with the recognizer it may be running, and deletes the recording that one reads.</summary>
    private static void KillListening(System.Diagnostics.Process p)
    {
        try
        {
            if (p.HasExited)
                return;
            var id = p.Id;
            p.Kill(entireProcessTree: true);
            _ = Task.Run(() => PressRecorder.RemoveRecordings(id));
        }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception or AggregateException) { }
    }

    /// <summary>
    /// One short spoken answer while <paramref name="answer"/> is on screen
    /// (`friday-ctl listen answer`: a sound when it listens, about six
    /// seconds); null when nothing was said or the card closed.
    /// </summary>
    private async Task<string?> ListenOnceAsync(AnswerWindow answer, string hint)
    {
        // No microphone opens while panic is on.
        if (PanicSwitch.On(_install.Paths))
            return null;
        var psi = new System.Diagnostics.ProcessStartInfo(_install.Ctl)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = System.Text.Encoding.UTF8,
        };
        psi.ArgumentList.Add("listen");
        psi.ArgumentList.Add("answer");
        foreach (var (k, v) in _install.ChildEnvironment())
            psi.Environment[k] = v;
        System.Diagnostics.Process? p;
        try { p = System.Diagnostics.Process.Start(psi); }
        catch (System.ComponentModel.Win32Exception) { return null; }
        if (p is null)
            return null;
        _listener = p;
        void Stop() => KillListening(p);
        // Answered by a click (Run goes on to work in the same card) or closed:
        // the microphone closes too.
        EventHandler closed = (_, _) => Stop();
        Action<string> clicked = _ => Stop();
        answer.Closed += closed;
        answer.ConfirmRun += clicked;
        answer.ShowVoiceHint(hint);
        try
        {
            _ = p.StandardError.ReadToEndAsync();
            while (await p.StandardOutput.ReadLineAsync() is { } line)
            {
                if (line != "listening")
                    return answer.IsClosed ? null : line;
                if (!answer.IsClosed)
                {
                    System.Media.SystemSounds.Asterisk.Play();
                    answer.ShowListening(true);
                }
            }
            // No words: the exit code says whether audio went missing (once).
            using (var done = new CancellationTokenSource(TimeSpan.FromSeconds(2)))
            {
                try { await p.WaitForExitAsync(done.Token); }
                catch (OperationCanceledException) { }
            }
            if (p.HasExited && !answer.IsClosed && Listening.AnswerProblem(p.ExitCode) is { } missed)
                Notify("FRIDAY", missed, ToolTipIcon.Info);
            return null;
        }
        catch (IOException)
        {
            return null;
        }
        finally
        {
            if (!answer.IsClosed)
                answer.ShowListening(false);
            answer.Closed -= closed;
            answer.ConfirmRun -= clicked;
            Stop();
            if (_listener == p)
                _listener = null;
            p.Dispose();
        }
    }

    /// <summary>A card's "Try another" and a follow-up are new model questions: the newest wins, as any ask.</summary>
    private static Task RunAgainAsync(Func<Task> run) => run();

    /// <summary>The last answer was made on this computer: its follow-up does not carry it to a model.</summary>
    private bool LastAnswerWasLocal()
    {
        try { return AnswerLog.IsLocal(File.ReadAllText(_install.Paths.LastAnswerFile)); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return false; }
    }

    private Task FollowUpAsync(string previousAnswer) => RunAgainAsync(async () =>
    {
        string question;
        var preview = previousAnswer.ReplaceLineEndings(" ");
        var form = new AskWindow(AskKind.Plain, "Follow up on: " + (preview.Length > 50 ? preview[..50] : preview), null, []);
        using (var box = _run.TryEnterStage())
        {
            if (box is null || form.ShowDialog() != true)
                return;
        }
        question = form.Question;
        if (!PanicSwitch.On(_install.Paths))
            _log.Remember(question);
        await RunRequestAsync(AskKind.Plain, question, null, Asking.BuildFollowUp(question, previousAnswer, LastAnswerWasLocal()),
            confirm: null, answer: null, new AskOptions());
    });

    private async Task ExecuteConfirmedAsync(AskKind kind, string question, string? context, string request, string confirmAction, AnswerWindow answer, AskOptions options)
    {
        await RunRequestAsync(kind, question, context, request, confirmAction, answer, options);
    }

    /// <summary>
    /// Shows the answer, and reads a good one aloud when spoken answers are
    /// on; asked by voice, a follow-up can be spoken after it.
    /// </summary>
    /// <summary>A soft state sound, when sounds are on (Voice page).</summary>
    private void Cue(string cue)
    {
        if (!Sounds.On(_install.Paths) || !AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "state-sounds"))
            return;
        var media = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "Media");
        if (Sounds.FileFor(media, cue) is not { } file)
            return;
        try { new System.Media.SoundPlayer(file).Play(); }
        catch (Exception e) when (e is IOException or InvalidOperationException or UnauthorizedAccessException) { }
    }

    private void ShowAnswer(AnswerWindow form, AskOutcome outcome, bool spoken = false, SayStream? saying = null)
    {
        form.ShowOutcome(outcome);
        if (outcome.Confirmation is null)
            Cue(outcome.Ok ? "done" : "failed");
        if (!outcome.Ok || outcome.Confirmation is not null || string.IsNullOrWhiteSpace(outcome.Answer)
            || !Speaking.Enabled(_install.Paths))
        {
            // Begun while it streamed, but not an answer to read: stop.
            StopSpeechOf(form, saying);
            return;
        }
        if (spoken && Listening.Installed(_install.Paths)
            && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "voice-followup"))
            _ = SayThenListenAsync(form, outcome.Answer, saying);
        else if (saying is not null)
            _ = SpeakOnCard(form, saying.EndAsync(outcome.Answer));
        else
            _ = SpeakOnCard(form, Ctl.SayAsync(_install, outcome.Answer));
    }

    /// <summary>The card's orb pulses while <paramref name="reading"/> is read aloud.</summary>
    private async Task<int> SpeakOnCard(AnswerWindow card, Task<int> reading)
    {
        // This card is the one speaking now (a new reading replaces the one before it).
        _speech.Start(card);
        if (!card.IsClosed)
            card.ShowSpeaking(true);
        try
        {
            return await reading;
        }
        finally
        {
            // Read to the end: nobody is speaking for this card any more.
            _speech.Stop(card);
            if (!card.IsClosed)
                card.ShowSpeaking(false);
        }
    }

    private bool PrivateModeOn() =>
        PrivateMode.On(_install.Paths);

    private bool ReceiptOn() =>
        AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "capture-receipt");

    private AnswerWindow NewAnswerWindow(AskKind kind, string question, string waiting, PhysicalRect? anchor = null)
    {
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var form = new AnswerWindow(question, waiting)
        {
            Anchor = anchor,
            OrbOn = AppSettings.FeatureOn(env, "status-orb"),
            CardsOn = AppSettings.FeatureOn(env, "answer-cards"),
            WrongRetryOn = AppSettings.FeatureOn(env, "wrong-retry-button"),
        };
        // Closing the card (or asking again) ends the reading.
        form.Closed += (_, _) => { if (Speaking.Enabled(_install.Paths)) StopSpeechOf(form); };
        form.CanAskAnother = kind != AskKind.Screen && !PrivateModeOn();
        // "I use fish …": the card offers to remember it; kept only on a yes.
        if (kind == AskKind.Plain && AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "propose-memories"))
        {
            form.Proposal = MemoryProposal.From(question);
            form.Remember += proposal => _ = Ctl.RunAsync(_install,
                ["goal", "--wait", "-"], TimeSpan.FromSeconds(60), input: $"remember that {MemoryProposal.InOwnWords(proposal)}");
        }
        form.AskAgain += () => _ = AskAsync(kind);
        // "That was wrong" shows only while its switch is on (Settings, General).
        if (AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), "wrong-button"))
        {
            form.Wrong += outcome =>
            {
                try
                {
                    var version = typeof(TrayContext).Assembly.GetName().Version?.ToString(3) ?? "";
                    Repro.Save(_install.Paths, kind, outcome, question.Length, "Wrong", version);
                }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            };
        }
        // This card's own window: a later ask doesn't move where it types.
        var target = _askTarget;
        form.TypeIt += text => _ = TypeItAsync(target, text);
        form.StartFriday += RestartChildren;
        FluentApp.Show(form);
        form.Activate();
        return form;
    }

    /// <summary>The window the last question was asked from ("Type it" puts the answer there).</summary>
    private IntPtr _askTarget;

    private async Task TypeItAsync(IntPtr target, string text)
    {
        if (target != IntPtr.Zero && await Selection.PasteAsync(target, text))
            return;
        Notify("FRIDAY", Selection.TrySetText(text)
            ? "The answer is on your clipboard: paste it with Ctrl+V."
            : "The clipboard is busy, so the answer couldn't be put there. Use Copy on the answer.", ToolTipIcon.Info);
    }

    /// <summary>The streaming answer to <paramref name="request"/> so far, if any.</summary>
    private string? ReadPartial(string request)
    {
        try
        {
            using var fs = new FileStream(_install.Paths.StateFile, FileMode.Open, FileAccess.Read,
                FileShare.ReadWrite | FileShare.Delete);
            using var reader = new StreamReader(fs);
            return Asking.PartialAnswer(reader.ReadToEnd(), request);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    private void UpdateStatus()
    {
        var state = DaemonState.Read(_install.Paths.StateFile);
        _pet.Refresh(state);
        _showMe.Check(state);
        _touch.Check();
        var text = _wake is null ? state.Detail : "Hey Friday: listening · " + state.Detail;
        _icon.Text = text.Length > 60 ? text[..60] : text;
        if (state.Mode == _mode)
            return;
        _mode = state.Mode;
        var old = _icon.Icon;
        _icon.Icon = Theme.Orb(state.Mode);
        old?.Dispose();
    }

    private void ChooseProvider()
    {
        var form = new ProviderWindow(_install.Paths.EnvFile, () => _daemon.Restart());
        // Owned by Settings when it's open: the dialog stays above it, and
        // minimizing or restoring Settings brings it along (an unowned modal
        // dialog could end up hidden while Settings stays blocked).
        if (_settings is { IsClosed: false } owner)
            form.Owner = owner;
        if (form.ShowDialog() == true)
        {
            _daemon.Restart();
            Notify("FRIDAY", "Saved. FRIDAY restarted with the new provider.", ToolTipIcon.Info);
        }
    }

    private void ForgetSavedData()
    {
        var c = SavedData.Count(_install.Paths);
        if (!c.Any)
        {
            MessageBox.Show("FRIDAY has nothing saved on this PC.", "FRIDAY", MessageBoxButtons.OK, MessageBoxIcon.Information);
            return;
        }
        var ask = $"FRIDAY keeps {c.Answers} saved answers, {c.Questions} remembered questions, " +
            $"{c.Sent} entries in the log of what was sent, and {c.Memory} things it remembered between questions.\n\n" +
            "Delete all of it? This can't be undone.";
        if (MessageBox.Show(ask, "Forget saved data", MessageBoxButtons.YesNo, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) != DialogResult.Yes)
            return;
        // The daemon holds its memory open: stop it while it is deleted.
        _daemon.Stop();
        var failed = SavedData.Forget(_install.Paths);
        _daemon.Start();
        Notify("FRIDAY", failed.Count == 0 ? "Deleted." : "Couldn't delete: " + string.Join(", ", failed), failed.Count == 0 ? ToolTipIcon.Info : ToolTipIcon.Warning);
    }

    private void RemoveMyData()
    {
        var p = _install.Paths;
        var ask = "FRIDAY keeps these folders (uninstalling leaves them):\n\n" +
            string.Join("\n", DataFolders.List(p.StateDir, p.ConfigDir)) +
            $"\n\nTo delete both folders for good, type {DataFolders.Word}. This can't be undone.";
        var typed = TypedWord(ask);
        if (typed != DataFolders.Word)
            return;
        // The daemon holds its files open: stop it first, and refuse if one is still running.
        _daemon.Stop();
        if (System.Diagnostics.Process.GetProcessesByName("friday-daemon").Length > 0)
        {
            _daemon.Start();
            MessageBox.Show("FRIDAY's background program is still running. Quit FRIDAY from the tray menu and try again.", "FRIDAY", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        var failed = DataFolders.Remove(p.StateDir, p.ConfigDir, typed)!;
        Notify("FRIDAY", failed.Count == 0 ? "Deleted. FRIDAY's background program is stopped; quit FRIDAY and uninstall it, or restart it from the tray." : "Couldn't delete: " + string.Join(", ", failed), failed.Count == 0 ? ToolTipIcon.Info : ToolTipIcon.Warning);
    }

    private static string TypedWord(string text)
    {
        using var form = new Form { Text = "Remove my FRIDAY data", StartPosition = FormStartPosition.CenterScreen, ClientSize = new System.Drawing.Size(520, 300), FormBorderStyle = FormBorderStyle.FixedDialog, MaximizeBox = false, MinimizeBox = false };
        var label = new Label { Text = text, Left = 12, Top = 12, Width = 496, Height = 190 };
        var box = new TextBox { Left = 12, Top = 212, Width = 496 };
        var ok = new Button { Text = "Remove", Left = 340, Top = 250, DialogResult = DialogResult.OK };
        var cancel = new Button { Text = "Cancel", Left = 428, Top = 250, DialogResult = DialogResult.Cancel };
        form.Controls.AddRange([label, box, ok, cancel]);
        form.AcceptButton = ok;
        form.CancelButton = cancel;
        return form.ShowDialog() == DialogResult.OK ? box.Text : "";
    }

    private EgressWindow? _egress;

    private void ShowEgress()
    {
        if (_egress is { IsClosed: false })
        {
            _egress.Activate();
            return;
        }
        _egress = new EgressWindow(_install.Paths);
        FluentApp.Show(_egress);
    }

    private void ToggleAppContext()
    {
        SourceApp.SetEnabled(_install.Paths, !SourceApp.Enabled(_install.Paths));
    }

    private bool ScreenTextOn() => AppSettings.ScreenTextOn(EnvFile.Load(_install.Paths.EnvFile));

    /// <summary>
    /// On by default: a screen ask sends the window's text when the app
    /// offers enough of it (faster, and less than a screenshot). It can
    /// include words that are not on screen, so it can be turned off here.
    /// </summary>
    private void ToggleScreenText()
    {
        var turnOn = !ScreenTextOn();
        WriteScreenText(turnOn);
        _daemon.Restart();
        Notify("FRIDAY", turnOn ? "Screen asks send a window's text when the app offers it." : "Screen asks send one screenshot.", ToolTipIcon.Info);
    }

    private bool _stoppedByPanic;
    private bool _panicSeen;

    /// <summary>
    /// While the panic marker is there the daemon stays stopped (it runs the agents and
    /// standing tasks), and it starts again once the marker is gone.
    /// </summary>
    private void ApplyPanic()
    {
        var panicOn = PanicSwitch.On(_install.Paths);
        // A microphone that is open from a press ends with panic.
        if (panicOn)
        {
            _open.Cancel();
            StopWaitingListener();
        }
        // So does "hey Friday"; it listens again, if it was on, once panic is off.
        if (panicOn != _panicSeen)
        {
            _panicSeen = panicOn;
            WakeChanged();
        }
        switch (PanicSwitch.Decide(panicOn, _daemon.Running, _stoppedByPanic))
        {
            case PanicSwitch.Step.StopDaemon:
                StopAllSpeech();
                // A replaced ask still waiting for its goal's id starts no cancel while the daemon is going.
                _run.StopReplaced();
                _daemon.Stop();
                _stoppedByPanic = true;
                Notify("FRIDAY is stopped", "Agents, standing tasks, voice and reflexes are off until you turn panic off in the tray menu.", ToolTipIcon.Warning);
                break;
            case PanicSwitch.Step.StartDaemon:
                _stoppedByPanic = false;
                _daemon.Start();
                Notify("FRIDAY is back", "What was running is running again.", ToolTipIcon.Info);
                break;
        }
    }

    /// <summary>Panic on or off, the way `friday-ctl panic` does it (it cancels what is running first).</summary>
    private async void TogglePanic()
    {
        var on = !PanicSwitch.On(_install.Paths);
        var (_, said) = await Ctl.RunAsync(_install, ["panic", on ? "on" : "off"], TimeSpan.FromSeconds(20));
        if (!on)
            Notify("FRIDAY", said.Trim(), ToolTipIcon.Info);
        ApplyPanic();
    }

    /// <summary>
    /// Private mode on or off: the FRIDAY_PRIVATE line first (the daemon reads it live, so nothing new
    /// leaves from now on), then the ask in flight is cancelled, then the daemon starts again so it follows.
    /// A second toggle while one runs is ignored; a failure is told, and turning it on never leaves it half done.
    /// </summary>
    private async void TogglePrivate()
    {
        try
        {
            var turnOn = !PrivateMode.On(_install.Paths);
            var turn = await PrivateMode.TurnAsync(
                _install.Paths.EnvFile,
                turnOn,
                // Nothing running is fine: friday-ctl says so and stops.
                async () => await Ctl.RunAsync(_install, PrivateMode.CancelInFlightArgs(true)!, TimeSpan.FromSeconds(3)),
                RestartDaemonUnlessPanic);
            if (turn.State == PrivateTurnState.Ignored)
                return;
            if (turn.State != PrivateTurnState.NotWritten)
                Ctl.KeepRiffLocal(_install, turnOn);
            Notify("FRIDAY", turn.Message(turnOn), turn.State == PrivateTurnState.Done ? ToolTipIcon.Info : ToolTipIcon.Warning);
        }
        catch (Exception e)
        {
            // async void: nothing may escape. TurnAsync itself does not throw; this is for the rest.
            Notify("FRIDAY", $"Private mode: {e.Message}", ToolTipIcon.Warning);
        }
    }

    /// <summary>A restart a setting asks for: not while panic has the daemon stopped.</summary>
    private void RestartDaemonUnlessPanic()
    {
        if (!_stoppedByPanic)
            _daemon.Restart();
    }

    private bool _askForAdministrator;

    /// <summary>
    /// The installer's "start with administrator rights": one Windows prompt,
    /// then FRIDAY restarts the way it will start at every sign-in. Declining
    /// leaves everything as it was.
    /// </summary>
    private void AskForAdministrator()
    {
        Notify("FRIDAY", "Windows will ask once for permission to start FRIDAY as administrator.", ToolTipIcon.Info);
        var ui = SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
        Task.Run(() => Elevation.Apply(_install, true)).ContinueWith(t => ui.Post(_ =>
        {
            if (t.IsCompletedSuccessfully && t.Result)
            {
                _install.StartsAtLogin = false;
                RestartTray();
            }
            else
                Notify("FRIDAY", "Administrator start-up was not turned on. You can turn it on in Settings.", ToolTipIcon.Warning);
        }, null));
    }

    private void WriteScreenText(bool on)
    {
        var path = _install.Paths.EnvFile;
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        var tmp = path + ".tmp";
        File.WriteAllText(tmp, EnvFile.ForWrite(AppSettings.WithScreenText(File.Exists(path) ? File.ReadAllText(path) : "", on)));
        File.Move(tmp, path, overwrite: true);
    }

    /// <summary>Once per start: keys still written in friday.env move to Credential Manager.</summary>
    private void MigrateSecrets()
    {
        try
        {
            var path = _install.Paths.EnvFile;
            if (!File.Exists(path))
                return;
            var text = File.ReadAllText(path);
            var migrated = Keyring.Migrate(text, (n, v) => CredentialStore.Write(n, v) && CredentialStore.Read(n) == v);
            if (migrated == text)
                return;
            var tmp = path + ".tmp";
            File.WriteAllText(tmp, migrated);
            File.Move(tmp, path, overwrite: true);
        }
        catch (IOException)
        {
        }
        catch (UnauthorizedAccessException)
        {
        }
    }

    /// <summary>
    /// The installer's "read a window's text" option (off unless ticked, with
    /// the same explanation as the tray's own toggle) leaves a one-shot marker
    /// in the registry; apply it once, before the daemon starts, and remove it
    /// so the tray's toggle stays the only switch afterwards.
    /// </summary>
    private void ApplyInstallerChoices()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(@"Software\FRIDAY\Options", writable: true);
            // Screen text is on by default: the installer ran without it ticked means off.
            if (key?.GetValue("ScreenText") is 1)
            {
                WriteScreenText(true);
                key.DeleteValue("ScreenText");
            }
            else if (key?.GetValue("ScreenTextAsked") is 1)
                WriteScreenText(false);
            if (key?.GetValue("ScreenTextAsked") is 1)
                key.DeleteValue("ScreenTextAsked");
            // The administrator choice needs a Windows prompt, so it waits until
            // the tray is up (see AskForAdministrator); once is enough.
            if (key?.GetValue("AdminAccess") is 1)
            {
                key.DeleteValue("AdminAccess");
                _askForAdministrator = true;
            }
        }
        catch (Exception e)
        {
            LogUnhandledException("InstallerChoices", e);
        }
    }

    private void ToggleStartAtLogin()
    {
        _install.StartsAtLogin = !_install.StartsAtLogin;
    }

    private SettingsWindow? _settings;

    private void OpenSettings(string? section = null)
    {
        if (_settings is { IsClosed: false })
        {
            if (section is not null)
                _settings.Show(section);
            _settings.Activate();
            return;
        }
        _settings = new SettingsWindow(_install, new SettingsActions(
            RestartDaemon: RestartDaemonUnlessPanic,
            QuitForUpdate: ExitThread,
            ChooseProvider: ChooseProvider,
            ConnectAccounts: () =>
            {
                var accounts = new AccountsWindow(_install.Paths.EnvFile, () => _daemon.Restart());
                if (_settings is { IsClosed: false } owner)
                    accounts.Owner = owner;
                accounts.ShowDialog();
            },
            ShowEgress: ShowEgress,
            ForgetSavedData: ForgetSavedData,
            RemoveMyData: RemoveMyData,
            OpenLogs: () => Open(_install.Paths.LogDir),
            OpenDataFolder: () => Open(Path.GetDirectoryName(_install.Paths.EnvFile)!),
            RestartIntoAdministrator: RestartTray,
            AskText: text => _ = string.IsNullOrWhiteSpace(text) ? AskAsync(AskKind.Plain) : AskTextAsync(text),
            ShowWelcome: ShowWelcome,
            WakeChanged: WakeChanged,
            LocalAiChanged: LocalAiChanged,
            StopLlama: () => _llama.Stop(),
            LlamaUptime: () => _llama.Uptime,
            Hotkeys: _hotkeys.Labels,
            SetHotkey: (kind, chord) => _hotkeys.Rebind(kind, chord)), section);
        FluentApp.Show(_settings);
    }

    /// <summary>Starts FRIDAY again the way it will start at sign-in (through its task when administrator start-up is on) and quits this one.</summary>
    private void RestartTray()
    {
        Elevation.RestartSoon(_install);
        ExitThread();
    }

    private void RestartChildren()
    {
        _host.Restart();
        _daemon.Restart();
        Notify("FRIDAY", "Restarted.", ToolTipIcon.Info);
    }

    private static void Open(string path)
    {
        if (!File.Exists(path) && !Directory.Exists(path))
            Directory.CreateDirectory(Path.GetDirectoryName(path) ?? path);
        try
        {
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(path) { UseShellExecute = true });
        }
        catch (System.ComponentModel.Win32Exception) { }
    }

    private void Notify(string title, string text, ToolTipIcon icon) =>
        _icon.ShowBalloonTip(5000, title, text.Length > 250 ? text[..250] : text, icon);

    private void LogUnhandledException(string source, Exception ex)
    {
        try
        {
            Directory.CreateDirectory(_install.Paths.LogDir);
            var logPath = Path.Combine(_install.Paths.LogDir, "friday-tray.log");
            File.AppendAllText(logPath, $"[{DateTime.UtcNow:O}] [{source}] {ex}{Environment.NewLine}");
        }
        catch
        {
        }
    }

    /// <summary>llama-server runs while llama.cpp is the local engine; a new model restarts it.</summary>
    private void LocalAiChanged()
    {
        _llama.Stop();
        if (LocalAi.LlamaWanted(EnvFile.Load(_install.Paths.EnvFile), _install.Paths))
            _llama.Start();
    }

    // "Hey Friday" (Settings, Voice; off unless turned on): friday-ctl listens
    // on this PC and says what it heard; the tray asks it. Restarted if it
    // stops, until switched off.
    private CancellationTokenSource? _wake;

    private void WakeChanged()
    {
        _wake?.Cancel();
        _wake = null;
        if (Listening.WakeListens(_install.Paths))
        {
            _wake = new CancellationTokenSource();
            _ = WakeLoopAsync(_wake.Token);
        }
        UpdateStatus();
    }

    private async Task WakeLoopAsync(CancellationToken stop)
    {
        while (!stop.IsCancellationRequested)
        {
            var psi = new System.Diagnostics.ProcessStartInfo(_install.Ctl)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardOutputEncoding = System.Text.Encoding.UTF8,
            };
            psi.ArgumentList.Add("listen");
            psi.ArgumentList.Add("wake");
            foreach (var (k, v) in _install.ChildEnvironment())
                psi.Environment[k] = v;
            try
            {
                using var p = System.Diagnostics.Process.Start(psi);
                if (p is null)
                    return;
                using var kill = stop.Register(() => KillListening(p));
                _ = p.StandardError.ReadToEndAsync();
                while (await p.StandardOutput.ReadLineAsync() is { } line)
                {
                    if (stop.IsCancellationRequested)
                        break;
                    if (Listening.WakeLine(line) is not { } heard)
                        continue;
                    var (kind, text) = heard;
                    // Hearing the wake word replaces nothing: only a question really sent does.
                    _run.OnStep(AskStep.WakeHeard);
                    if (kind == "note")
                        Notify("FRIDAY", text, ToolTipIcon.None);
                    else if (kind == "ask")
                        _ = AskSpokenAsync(text);
                    else
                        _ = WakeFollowUpAsync(text);
                }
            }
            catch (Exception e) when (e is System.ComponentModel.Win32Exception or IOException)
            {
            }
            try { await Task.Delay(TimeSpan.FromSeconds(5), stop); }
            catch (TaskCanceledException) { return; }
        }
    }

    /// <summary>A question said after the wake word: "what time is it" or a sum is answered here, like a held key's.</summary>
    private async Task AskSpokenAsync(string text)
    {
        if (await TryLocalAsync(text, remember: true))
            return;
        await AskTextAsync(text);
    }

    /// <summary>In a hands-free conversation: the question follows on from the last answer.</summary>
    private Task WakeFollowUpAsync(string question)
    {
        string last;
        try { last = File.ReadAllText(_install.Paths.LastAnswerFile); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return AskTextAsync(question); }
        return RunAgainAsync(() =>
        {
            if (!PanicSwitch.On(_install.Paths))
                _log.Remember(question);
            return RunRequestAsync(AskKind.Plain, question, null, Asking.BuildFollowUp(question, last, AnswerLog.IsLocal(last)),
                confirm: null, answer: null, new AskOptions());
        });
    }

    protected override void ExitThreadCore()
    {
        _pet.Shutdown();
        _touch.Dispose();
        _showMe.Dispose();
        try { if (_talker is { HasExited: false } talker) talker.Kill(entireProcessTree: true); } catch (InvalidOperationException) { }
        SystemEvents.SessionSwitch -= OnSessionSwitch;
        SystemEvents.PowerModeChanged -= OnPowerMode;
        _open.Cancel();
        _wake?.Cancel();
        _exit.Cancel();
        _run.StopAll();
        _poll.Stop();
        _hotkeys.Dispose();
        _daemon.Dispose();
        _llama.Dispose();
        _host.Dispose();
        _icon.Visible = false;
        _icon.Dispose();
        base.ExitThreadCore();
    }
}

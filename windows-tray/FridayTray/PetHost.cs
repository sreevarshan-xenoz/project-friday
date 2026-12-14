using FridayTray.Core;
using FridayTray.Fluent;
using Microsoft.Win32;

namespace FridayTray;

/// <summary>What the tray does once the hold time on the pet has passed.</summary>
internal enum PetTalkStart { No, NotSetUp, Go }

/// <summary>
/// Keeps the desktop pet (switch: desktop-pet) in step with the tray: it is
/// asked once on every tick of the tray's own 2-second status timer and when
/// an ask starts or ends, shows or hides the window by the etiquette rules,
/// picks the sprite, and remembers where it was dragged. With <c>pet-ring</c>
/// on it also holds the failure mark, opens the why card from it and offers the
/// right-click ring. With <c>pet-bubble</c> on, a click opens a small typed-ask box and
/// pressing and holding the pet listens while it is held (the tray's own hold-to-talk,
/// which also runs the wait: this class has no timer or loop). The lock and monitor events
/// are listened to only while the pet is on screen.
/// </summary>
internal sealed class PetHost
{
    private readonly Install _install;
    private readonly Action<AskKind, string?, IntPtr> _ask;
    private readonly Func<AskKind, string?> _key;
    private readonly Action<string, IntPtr> _send;
    private readonly Action<int> _press;
    private readonly PetMood _mood = new();
    private readonly PetHold _hold = new();
    private readonly PetFailMark _fail = new();
    private readonly SynchronizationContext _ui;
    private PetWindow? _window;
    private PetWhyWindow? _why;
    private PetMenuWindow? _menu;
    private PetAskWindow? _bubble;
    private int _polls;
    private DaemonState _state = new("offline", "");
    private bool _asking, _failed, _locked, _listening;
    private DateTime _quietUntil = DateTime.MinValue;

    /// <param name="ask">Opens the ask box of that kind with the question filled in (when given); the window is the one it is about (zero: the one in front).</param>
    /// <param name="key">The hotkey label of an ask kind, or null.</param>
    /// <param name="send">Asks a question typed into the pet's box, through the same path as the ask box; the window is the one that was in front.</param>
    /// <param name="press">A press on the pet that may become a held talk: the tray waits the hold time and asks back (<see cref="TalkStart"/>).</param>
    public PetHost(Install install, Action<AskKind, string?, IntPtr> ask, Func<AskKind, string?> key, Action<string, IntPtr> send, Action<int> press)
    {
        _install = install;
        _ask = ask;
        _key = key;
        _send = send;
        _press = press;
        _ui = SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
    }

    /// <summary>From the tray's status tick, with the state.json it just read.</summary>
    public void Refresh(DaemonState state)
    {
        _state = state;
        Apply();
    }

    /// <summary>A typed ask is on its way (the pet thinks) or ended (a cheer, unless it failed).</summary>
    public void Asking(bool busy, bool failed = false)
    {
        _asking = busy;
        _failed = failed;
        Apply();
    }

    private void Apply()
    {
        var paths = _install.Paths;
        // Off: one file check per tick, nothing else.
        if (!File.Exists(DesktopPet.FlagFile(paths)))
        {
            Close();
            return;
        }
        var env = EnvFile.Load(paths.EnvFile);
        var around = Surroundings(env, _state);
        var visible = DesktopPet.Visible(around);
        // A held talk ends the moment the pet is hidden or the switch goes (private mode and panic first).
        var bubble = BubbleOn(env);
        if (PetBubble.Blocker(around, bubble) is { } blocked)
            EndHold(blocked);
        if (!bubble)
            CloseBubble();
        var pose = _mood.Update(_asking || _state.Mode == "working", DateTime.UtcNow, _failed);
        _failed = false;
        // The failure mark follows state.json's last goal (switch: pet-ring); the Linux pet's rules.
        var ring = PetRing.IsOn(env, File.Exists(PetRing.FlagFile(paths)));
        _fail.Update(new PetFailInput(ring, _state.Mode != "offline", _asking || _state.Mode == "working",
            _state.Private || AppSettings.PrivateModeOn(env), _state.LastCompletedMs, _state.LastOutcome));
        if (!ring)
            CloseCards(menu: false);
        if (!visible)
        {
            CloseCards(menu: true);
            CloseBubble();
            _window?.Conceal();
            return;
        }
        if (_window is null)
        {
            Listen(true);
            _window = new PetWindow(OnClick, OpenMenu, Moved);
            _window.Pressed += Pressed;
            _window.Released += () => EndHold(PetHoldEnd.Release);
        }
        _window.SetMark(_fail.Marked);
        if (!_window.IsVisible)
        {
            Reposition();
            FluentApp.Show(_window);
        }
        _window.SetPose(pose);
    }

    private PetSurroundings Surroundings(IReadOnlyDictionary<string, string> env, DaemonState state)
    {
        var paths = _install.Paths;
        var screen = Native.NotificationState();
        return new PetSurroundings(
            DesktopPet.IsOn(env, File.Exists(DesktopPet.FlagFile(paths))),
            state.Private || AppSettings.PrivateModeOn(env),
            File.Exists(DesktopPet.PanicFile(paths)),
            DesktopPet.FullScreen(screen),
            _locked || DesktopPet.Locked(screen),
            DateTime.UtcNow < _quietUntil);
    }

    private bool BubbleOn(IReadOnlyDictionary<string, string> env) =>
        PetBubble.IsOn(env, File.Exists(PetBubble.FlagFile(_install.Paths)));

    /// <summary>
    /// A click asks, as the tray icon does; while the pet holds the failure mark it opens the why card
    /// instead; with <c>pet-bubble</c> on it opens the typed box.
    /// </summary>
    private void OnClick()
    {
        switch (PetBubble.Click(BubbleOn(EnvFile.Load(_install.Paths.EnvFile)), _fail.Marked))
        {
            case PetClick.Why: ToggleWhy(); break;
            case PetClick.Bubble: ToggleBubble(); break;
            default: _ask(AskKind.Plain, null, IntPtr.Zero); break;
        }
    }

    /// <summary>
    /// The typed box beside the pet. The window in front is noted before the box takes the keys,
    /// and the question is asked about it, through the same path as the ask box's Send.
    /// </summary>
    private void ToggleBubble()
    {
        if (_window is null)
            return;
        if (_bubble is { IsClosed: false })
        {
            _bubble.Close();
            return;
        }
        var target = Native.GetForegroundWindow();
        CloseCards(menu: true);
        var box = new PetAskWindow(question => _send(question, target));
        _bubble = box;
        _window.Beside(box);
        FluentApp.Show(box);
        box.Activate();
    }

    private void CloseBubble()
    {
        if (_bubble is { IsClosed: false })
            _bubble.Close();
    }

    /// <summary>The left button went down on the pet. A second press while it listens ends the talk; otherwise the tray may start one after the hold time.</summary>
    private void Pressed(int press)
    {
        if (_hold.Active)
        {
            EndHold(PetHoldEnd.SecondPress);
            // That press ended a talk; letting it go is not a click.
            _window?.LongPress();
            return;
        }
        if (BubbleOn(EnvFile.Load(_install.Paths.EnvFile)))
            _press(press);
    }

    /// <summary>Is that press still down on the pet?</summary>
    public bool StillPressed(int press) => _window is { } w && w.StillPressed(press);

    /// <summary>
    /// The hold time has passed. Starts the talk when the press is still down and the surroundings and
    /// switches allow it; a press that is long but cannot listen is not a click when it is let go.
    /// </summary>
    public PetTalkStart TalkStart(int press)
    {
        if (_window is null || !_window.StillPressed(press))
            return PetTalkStart.No;
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var bubble = BubbleOn(env);
        if (PetBubble.Blocker(Surroundings(env, DaemonState.Read(_install.Paths.StateFile)), bubble) is not null)
            return PetTalkStart.No;
        var gate = PetBubble.Gate(bubble, AppSettings.FeatureOn(env, "hold-to-talk"), Listening.Installed(_install.Paths));
        if (gate == PetTalkGate.Off)
            return PetTalkStart.No;
        _window.LongPress();
        if (gate == PetTalkGate.NotSetUp)
            return PetTalkStart.NotSetUp;
        CloseCards(menu: true);
        CloseBubble();
        _hold.Begin(DateTime.UtcNow);
        _window.SetTalking(true);
        _polls = 0;
        return PetTalkStart.Go;
    }

    /// <summary>
    /// Asked on every turn of the tray's hold loop (the one Win+Y's hold runs): the button, Esc,
    /// and about every 300 ms the surroundings and the switch. False once the talk has ended.
    /// </summary>
    public bool TalkHeld()
    {
        if (!_hold.Active)
            return false;
        PetHoldEnd? blocker = null;
        if (_polls++ % 10 == 9)
        {
            var env = EnvFile.Load(_install.Paths.EnvFile);
            blocker = PetBubble.Blocker(Surroundings(env, DaemonState.Read(_install.Paths.StateFile)), BubbleOn(env));
        }
        var more = _hold.Poll(PetWindow.ButtonDown(), (Native.GetAsyncKeyState(0x1B) & 0x8000) != 0, blocker, DateTime.UtcNow);
        if (!more)
            _window?.SetTalking(false);
        return more;
    }

    /// <summary>Cancelled when the talk ends any way that must not send what was said.</summary>
    public CancellationToken TalkDiscard => _hold.Discard;

    /// <summary>The listening is over (however it ended): the pet looks as it did.</summary>
    public void TalkEnded()
    {
        _hold.End(PetHoldEnd.Timeout);
        _window?.SetTalking(false);
    }

    private void EndHold(PetHoldEnd why)
    {
        if (_hold.End(why))
            _window?.SetTalking(false);
    }

    /// <summary>The tray is quitting: no talk may outlive it.</summary>
    public void Shutdown()
    {
        EndHold(PetHoldEnd.TrayExit);
        CloseBubble();
    }

    /// <summary>
    /// The why card: the reason is what <c>friday-ctl fix-it</c> says, read when the card opens
    /// and at no other time. Retry asks the question again in the ask box.
    /// </summary>
    private void ToggleWhy()
    {
        if (_window is null)
            return;
        if (_why is { IsClosed: false })
        {
            _why.Close();
            return;
        }
        CloseCards(menu: true);
        CloseBubble();
        var question = PetRing.Question(_state.LastGoal);
        var card = new PetWhyWindow(() => _ask(AskKind.Plain, question == "" ? null : question, IntPtr.Zero));
        card.Cleared += () =>
        {
            _fail.Dismiss();
            _window?.SetMark(false);
        };
        _why = card;
        _window.Beside(card);
        FluentApp.Show(card);
        card.Activate();
        _ = ReadWhyAsync(card);
    }

    private async Task ReadWhyAsync(PetWhyWindow card)
    {
        var run = await Ctl.RunAsync(_install, ["fix-it"], TimeSpan.FromSeconds(10));
        if (!card.IsClosed)
            card.SetReason(PetRing.WhyText(run.Ok ? run.Output : null));
    }

    /// <summary>
    /// The right-click menu: the ring with <c>pet-ring</c> on, else the two first lines. The
    /// window in front is noted before the menu takes the focus, for the ask lines.
    /// </summary>
    private void OpenMenu()
    {
        if (_window is null || _hold.Active)
            return;
        var ring = PetRing.IsOn(EnvFile.Load(_install.Paths.EnvFile), File.Exists(PetRing.FlagFile(_install.Paths)));
        // A second right click closes the open menu, as a click on the pet closes the why card.
        if (_menu is { IsClosed: false })
        {
            _menu.Close();
            return;
        }
        var target = Native.GetForegroundWindow();
        CloseCards(menu: false);
        CloseBubble();
        var menu = new PetMenuWindow(PetRing.Items(ring, _key(AskKind.Screen), _key(AskKind.Selection)), id =>
        {
            switch (id)
            {
                case PetRing.Screen: _ask(AskKind.Screen, PetRing.ScreenQuestion, target); break;
                case PetRing.Selection: _ask(AskKind.Selection, PetRing.SelectionQuestion, target); break;
                case PetRing.Hide: HideForAnHour(); break;
                case PetRing.TurnOff: TurnOff(); break;
            }
        });
        _menu = menu;
        _window.Beside(menu);
        FluentApp.Show(menu);
        menu.Activate();
    }

    /// <summary>Closes the why card, and the menu too when asked.</summary>
    private void CloseCards(bool menu)
    {
        if (_why is { IsClosed: false })
            _why.Close();
        if (menu && _menu is { IsClosed: false })
            _menu.Close();
    }

    private void HideForAnHour()
    {
        _quietUntil = DateTime.UtcNow.AddHours(1);
        Apply();
    }

    /// <summary>The same as switching it off in Settings: its flag file goes; Settings turns it back on.</summary>
    private void TurnOff()
    {
        try { File.Delete(DesktopPet.FlagFile(_install.Paths)); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        Apply();
    }

    private void Close()
    {
        if (_window is null)
            return;
        Listen(false);
        EndHold(PetHoldEnd.SwitchOff);
        CloseCards(menu: true);
        CloseBubble();
        _window.Close();
        _window = null;
    }

    /// <summary>Where it was dragged: kept whole on its screen, and remembered.</summary>
    private void Moved(double x, double y)
    {
        Reposition((x, y));
        if (_window is null)
            return;
        try
        {
            Directory.CreateDirectory(_install.Paths.ConfigDir);
            File.WriteAllText(DesktopPet.PositionFile(_install.Paths), DesktopPet.FormatPosition(_window.Left, _window.Top));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    /// <summary>Puts it at <paramref name="at"/>, else where it was left, else the bottom-right corner of the primary screen.</summary>
    private void Reposition((double X, double Y)? at = null)
    {
        if (_window is null)
            return;
        var saved = at ?? (_window.IsVisible ? (_window.Left, _window.Top) : ReadSaved());
        // Screens come in pixels, the window in device-independent units.
        var scale = System.Windows.Forms.Screen.PrimaryScreen is { } p ? p.Bounds.Width / System.Windows.SystemParameters.PrimaryScreenWidth : 1;
        PetBox Area(System.Windows.Forms.Screen s) =>
            new(s.WorkingArea.Left / scale, s.WorkingArea.Top / scale, s.WorkingArea.Width / scale, s.WorkingArea.Height / scale);
        var areas = System.Windows.Forms.Screen.AllScreens.Select(Area).ToList();
        var primary = System.Windows.Forms.Screen.PrimaryScreen is { } ps ? Area(ps) : areas[0];
        var box = DesktopPet.Place(saved, areas, primary);
        _window.Left = box.Left;
        _window.Top = box.Top;
    }

    private (double X, double Y)? ReadSaved()
    {
        try { return DesktopPet.ParsePosition(File.ReadAllText(DesktopPet.PositionFile(_install.Paths))); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
    }

    /// <summary>The lock screen and a changed set of monitors, as events (no polling), only while the pet is on screen.</summary>
    private void Listen(bool on)
    {
        if (on == _listening)
            return;
        _listening = on;
        if (on)
        {
            SystemEvents.SessionSwitch += OnSession;
            SystemEvents.DisplaySettingsChanged += OnDisplay;
        }
        else
        {
            SystemEvents.SessionSwitch -= OnSession;
            SystemEvents.DisplaySettingsChanged -= OnDisplay;
        }
    }

    private void OnSession(object? sender, SessionSwitchEventArgs e)
    {
        if (e.Reason is SessionSwitchReason.SessionLock or SessionSwitchReason.SessionUnlock or SessionSwitchReason.ConsoleDisconnect
            or SessionSwitchReason.ConsoleConnect or SessionSwitchReason.RemoteDisconnect or SessionSwitchReason.RemoteConnect)
        {
            var locked = e.Reason is SessionSwitchReason.SessionLock or SessionSwitchReason.ConsoleDisconnect or SessionSwitchReason.RemoteDisconnect;
            _ui.Post(_ => { _locked = locked; Apply(); }, null);
        }
    }

    private void OnDisplay(object? sender, EventArgs e) => _ui.Post(_ => Reposition(), null);
}

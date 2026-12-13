using FridayTray.Core;
using FridayTray.Fluent;
using Microsoft.Win32;

namespace FridayTray;

/// <summary>
/// Keeps the desktop pet (switch: desktop-pet) in step with the tray: it is
/// asked once on every tick of the tray's own 2-second status timer and when
/// an ask starts or ends, shows or hides the window by the etiquette rules,
/// picks the sprite, and remembers where it was dragged. With <c>pet-ring</c>
/// on it also holds the failure mark, opens the why card from it and offers the
/// right-click ring. It adds no timer of its own; the lock and monitor events
/// are listened to only while the pet is on screen.
/// </summary>
internal sealed class PetHost
{
    private readonly Install _install;
    private readonly Action<AskKind, string?, IntPtr> _ask;
    private readonly Func<AskKind, string?> _key;
    private readonly PetMood _mood = new();
    private readonly PetFailMark _fail = new();
    private readonly SynchronizationContext _ui;
    private PetWindow? _window;
    private PetWhyWindow? _why;
    private PetMenuWindow? _menu;
    private DaemonState _state = new("offline", "");
    private bool _asking, _failed, _locked, _listening;
    private DateTime _quietUntil = DateTime.MinValue;

    /// <param name="ask">Opens the ask box of that kind with the question filled in (when given); the window is the one it is about (zero: the one in front).</param>
    /// <param name="key">The hotkey label of an ask kind, or null.</param>
    public PetHost(Install install, Action<AskKind, string?, IntPtr> ask, Func<AskKind, string?> key)
    {
        _install = install;
        _ask = ask;
        _key = key;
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
        var screen = Native.NotificationState();
        var visible = DesktopPet.Visible(new PetSurroundings(
            DesktopPet.IsOn(env, flagExists: true),
            _state.Private || AppSettings.PrivateModeOn(env),
            File.Exists(DesktopPet.PanicFile(paths)),
            DesktopPet.FullScreen(screen),
            _locked || DesktopPet.Locked(screen),
            DateTime.UtcNow < _quietUntil));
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
            _window?.Conceal();
            return;
        }
        if (_window is null)
        {
            Listen(true);
            _window = new PetWindow(OnClick, OpenMenu, Moved);
        }
        _window.SetMark(_fail.Marked);
        if (!_window.IsVisible)
        {
            Reposition();
            FluentApp.Show(_window);
        }
        _window.SetPose(pose);
    }

    /// <summary>A click asks, as the tray icon does; while the pet holds the failure mark it opens the why card instead.</summary>
    private void OnClick()
    {
        if (_fail.Marked)
            ToggleWhy();
        else
            _ask(AskKind.Plain, null, IntPtr.Zero);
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
        if (_window is null)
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
        CloseCards(menu: true);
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

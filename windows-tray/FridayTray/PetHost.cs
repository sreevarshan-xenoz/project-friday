using FridayTray.Core;
using FridayTray.Fluent;
using Microsoft.Win32;

namespace FridayTray;

/// <summary>
/// Keeps the desktop pet (switch: desktop-pet) in step with the tray: it is
/// asked once on every tick of the tray's own 2-second status timer and when
/// an ask starts or ends, shows or hides the window by the etiquette rules,
/// picks the sprite, and remembers where it was dragged. It adds no timer of
/// its own; the lock and monitor events are listened to only while the pet is
/// on screen.
/// </summary>
internal sealed class PetHost
{
    private readonly Install _install;
    private readonly Action _ask;
    private readonly PetMood _mood = new();
    private readonly SynchronizationContext _ui;
    private PetWindow? _window;
    private DaemonState _state = new("offline", "");
    private bool _asking, _failed, _locked, _listening;
    private DateTime _quietUntil = DateTime.MinValue;

    public PetHost(Install install, Action ask)
    {
        _install = install;
        _ask = ask;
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
        if (!visible)
        {
            _window?.Conceal();
            return;
        }
        if (_window is null)
        {
            Listen(true);
            _window = new PetWindow(_ask, HideForAnHour, TurnOff, Moved);
        }
        if (!_window.IsVisible)
        {
            Reposition();
            FluentApp.Show(_window);
        }
        _window.SetPose(pose);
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

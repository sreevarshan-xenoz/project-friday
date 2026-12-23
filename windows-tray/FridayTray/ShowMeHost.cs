using FridayTray.Core;
using FridayTray.Fluent;

namespace FridayTray;

/// <summary>
/// The tray's "show me where" (switch: show-me): a question like "where's output devices?" asks the daemon
/// (<c>friday-ctl where --json</c>, which reads the control names of the window in front, refuses a private
/// window, private mode without a local model and panic, and answers with a place and a reason) and rings
/// the control it names; a point ask rings the control it picked. One ring at a time: a new one replaces
/// the last, and it goes away after six seconds (the one one-shot timer here), when private mode or panic
/// begins, when the switch is turned off, and when another program's window takes the front (all asked on
/// the tray's own status tick, <see cref="Check"/>). Esc is not one of them: the ring adds no key hook (the
/// tray's only input hook is pause-on-touch's, installed only while FRIDAY drives an app; Win+Y's press only asks whether the ask key is down, see PressArbiter). Nothing is read or drawn in private mode or after panic.
/// </summary>
internal sealed class ShowMeHost : IDisposable
{
    private readonly Install _install;
    private readonly RingLife _life = new();
    private readonly System.Windows.Forms.Timer _gone = new() { Interval = ShowMe.RingMs };
    private RingOverlayWindow? _window;

    public ShowMeHost(Install install)
    {
        _install = install;
        _gone.Tick += (_, _) => Hide();
    }

    /// <summary>The ring now on the screen, if any (the VM checks and the screenshots look at it).</summary>
    public bool Shown => _life.Shown;

    /// <summary>
    /// Asks where <paramref name="query"/> is in <paramref name="target"/> (the window in front when the question was
    /// typed) and rings it. True when this was dealt with (a ring, or the reason said through <paramref name="say"/>);
    /// false when the question should go on as an ordinary one (nothing by that name, an app with no controls to read,
    /// the switch off).
    /// </summary>
    public async Task<bool> WhereAsync(string query, IntPtr target, Action<string> say)
    {
        if (!AppSettings.FeatureOn(EnvFile.Load(_install.Paths.EnvFile), ShowMe.Feature))
            return false;
        // The ask box has just closed: the window asked about is put back in front, as a screen ask does.
        if (target != IntPtr.Zero)
        {
            Native.RestoreForeground(target);
            await FocusWait.WaitForForegroundAsync(target, Native.GetForegroundWindow);
        }
        var run = await Ctl.RunAsync(_install, ["where", "--json", "-"], TimeSpan.FromSeconds(75), input: query);
        var found = ShowMe.ParseWhere(run.Output);
        if (!found.Found)
        {
            if (ShowMe.FallsThrough(found.Reason))
                return false;
            say(found.Reason);
            return true;
        }
        // Drawn only if it still may be (private mode or panic may have begun while the daemon looked).
        Ring(found.Bounds!.Value, found.Name, found.Reason);
        return true;
    }

    /// <summary>Rings <paramref name="target"/> (physical pixels), with a label when there is a name or a reason. False when it may not be drawn or has no place on any monitor.</summary>
    public bool Ring(PhysicalRect target, string? name, string? reason)
    {
        Hide();
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var foreground = Native.GetForegroundWindow();
        if (!_life.Show(AppSettings.FeatureOn(env, ShowMe.Feature), Private(), Panicked(), foreground))
            return false;
        var window = new RingOverlayWindow(name, reason);
        var label = window.LabelSize();
        if (RingLayout.Plan(target, Native.Monitors(), label.Width, label.Height) is not { } plan)
        {
            _life.End();
            window.Close();
            return false;
        }
        window.Present(plan, pulse: true);
        _window = window;
        _gone.Start();
        return true;
    }

    /// <summary>On the tray's status tick: does anything put the ring away? (No timer of its own.)</summary>
    public void Check(DaemonState state)
    {
        if (!_life.Shown)
            return;
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var front = Native.GetForegroundWindow();
        var watch = new RingWatch(AppSettings.FeatureOn(env, ShowMe.Feature), Private(), Panicked(), (long)front, 0, Native.IsOwn(front));
        if (_life.Check(watch) is not null)
            Hide();
    }

    public void Hide()
    {
        _gone.Stop();
        _life.End();
        var window = _window;
        _window = null;
        window?.Close();
    }

    // Private mode as everywhere else in the tray reads it, failing closed (a
    // corrupt or locked state file counts as private).
    private bool Private() => PrivateMode.On(_install.Paths);

    private bool Panicked() => File.Exists(DesktopPet.PanicFile(_install.Paths));

    public void Dispose()
    {
        Hide();
        _gone.Dispose();
    }
}

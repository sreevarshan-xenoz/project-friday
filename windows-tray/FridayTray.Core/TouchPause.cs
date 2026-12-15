namespace FridayTray.Core;

/// <summary>What the person did that the hook saw. A key or button going up is not passed on: the key that sent the ask is still coming up.</summary>
public enum TouchKind { Move, Press }

/// <summary>
/// "You touch it, it pauses" (switch: <c>pause-on-touch</c>, opt-in, the same name as on Linux).
/// While FRIDAY drives an app for a task the person asked for, real mouse or keyboard input from the
/// person pauses it at once. The daemon says it is driving by keeping the <see cref="DrivingFile"/>
/// in the state folder (made at its first click, typed text or key press, gone when the task ends);
/// only while it is there, and the switch is on, does the tray ask for an input hook
/// (<see cref="WantsHook"/>), and the hook is taken away again as soon as the pause is decided or
/// the file is gone. Input FRIDAY injects itself (the hook's injected flag) is never a touch.
/// This is the rule; the hook and the notice are the tray's. Nothing here runs on a timer: it is fed
/// from the tray's status tick and from the hook's own events.
/// </summary>
public sealed class TouchPause
{
    public const string SwitchName = "pause-on-touch";
    public const string DrivingFile = "driving";

    /// <summary>Input in this long after the hook went in is ignored: the key or button that sent the ask may still be coming down.</summary>
    public const int SettleMs = 700;

    /// <summary>How far (in pixels) a real pointer must travel from where it was first seen to count: a mouse that sits still still reports tiny jitter.</summary>
    public const int MoveSlop = 12;

    /// <summary>A marker older than this is a daemon that died with it in place, not a task that is running.</summary>
    public static readonly TimeSpan MarkerMaxAge = TimeSpan.FromMinutes(15);

    public const string Notice = "You took over, so I paused. Say 'continue' and I'll look at the screen again and carry on.";

    public enum Phase { Off, Watching, Paused }

    private long _armedAt;
    private (int X, int Y)? _anchor;

    public Phase State { get; private set; } = Phase.Off;

    /// <summary>The hook should be installed: it is, exactly, while FRIDAY drives and nobody has touched yet.</summary>
    public bool WantsHook => State == Phase.Watching;

    public static string MarkerFile(Paths p) => Path.Combine(p.StateDir, DrivingFile);

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>The marker says a task is driving: it exists and is not left over from a dead daemon.</summary>
    public static bool Driving(DateTime? markerWrittenUtc, DateTime nowUtc) =>
        markerWrittenUtc is { } t && nowUtc - t < MarkerMaxAge;

    /// <summary>
    /// The status tick (and the switch): whether the switch is on and a task is driving. Starting to drive arms the
    /// watch; the end of the task, or the switch going off, disarms it, and a pause is over with the task that was paused.
    /// </summary>
    public void Update(bool switchOn, bool driving, long nowMs)
    {
        if (!switchOn || !driving)
        {
            State = Phase.Off;
            _anchor = null;
            return;
        }
        if (State != Phase.Off)
            return;
        State = Phase.Watching;
        _armedAt = nowMs;
        _anchor = null;
    }

    /// <summary>
    /// One input the hook saw. True exactly once per task: the person touched it, so pause. The hook is wanted no longer
    /// after that.
    /// </summary>
    public bool Touch(TouchKind kind, bool injected, int x, int y, long nowMs)
    {
        if (State != Phase.Watching || injected || nowMs - _armedAt < SettleMs)
            return false;
        if (kind == TouchKind.Move)
        {
            var (ax, ay) = _anchor ??= (x, y);
            var (dx, dy) = ((long)x - ax, (long)y - ay);
            if (dx * dx + dy * dy <= (long)MoveSlop * MoveSlop)
                return false;
        }
        State = Phase.Paused;
        _anchor = null;
        return true;
    }
}

namespace WindowsHost.Win32;

/// <summary>What the host read about one top-level window. No title, no text: nothing here
/// says what the window shows.</summary>
public readonly record struct WindowFacts(
    long Handle, int Pid, string? Path,
    bool Visible, bool TopLevel, bool Owned, bool Cloaked, bool Minimized,
    bool ToolWindow, bool NoActivate, bool Popup, bool Caption, bool AppWindow, bool ConsoleClass,
    int Width, int Height);

/// <summary>
/// The rule for "a new window of the program that was started" (FRIDAY Live I13), with no Windows
/// API, so <c>windows-host.Tests</c> runs it on recorded events.
/// A window counts when ALL of these hold:
///  - it is visible, top-level (its own root), un-owned, not cloaked, and of normal size
///    (at least 100 x 60 pixels);
///  - it is not a tool window (tooltips, floating palettes) and not a no-activate window, and not
///    a console window (the console host is not the program);
///  - a popup with no caption bar and no taskbar button is not counted: a splash screen looks
///    exactly like that and nothing the host reads tells the two apart, so when unsure it is not
///    seen (an app that opens only such a window stays "requested");
///  - its process's full path can be read AND equals the started program's full path. That holds for
///    the started process and for another process of the same program (a single-instance app hands
///    over to its running copy and exits). A process id is not evidence: ids are reused, and a path
///    that cannot be read (an elevated or protected process) is "not seen";
///  - it is NEW: its handle was not among the program's windows (shown or hidden) when the watch
///    began. An old window that is only raised, shown again or restored is never evidence.
/// A window of another program never counts, nor does one after the bound.
/// </summary>
public static class WindowSeen
{
    public const int MinWidth = 100;
    public const int MinHeight = 60;

    /// <summary>Whether the window is a real, normal window and not a tooltip, splash or console.</summary>
    public static bool Looks(WindowFacts f) =>
        f.Visible && f.TopLevel && !f.Owned && !f.Cloaked && !f.Minimized
        && !f.ToolWindow && !f.NoActivate && !f.ConsoleClass
        && !(f.Popup && !f.Caption && !f.AppWindow)
        && f.Width >= MinWidth && f.Height >= MinHeight;

    /// <summary>The same program: the full paths are equal, ignoring case and the kind of
    /// slash (both come from Windows as full paths already). An unknown path is never the same.</summary>
    public static bool SameProgram(string? a, string? b)
    {
        if (string.IsNullOrWhiteSpace(a) || string.IsNullOrWhiteSpace(b)) return false;
        return string.Equals(a.Trim().Replace('/', '\\'), b.Trim().Replace('/', '\\'), StringComparison.OrdinalIgnoreCase);
    }
}

/// <summary>
/// Follows one launch's window events: the baseline (the program's windows that already existed),
/// then events as they arrive, and the moment the start returned. Events that come before that are
/// kept (up to <see cref="MaxEarly"/>) and judged when it does. The first window that counts is
/// the answer. Single-threaded by use: the host feeds it from the one hook thread under its lock.
/// </summary>
public sealed class SeenTracker
{
    public const int MaxEarly = 64;
    private readonly string _path;
    private readonly HashSet<long> _baseline;
    private readonly List<WindowFacts> _early = new();
    private bool _started;

    public bool Seen { get; private set; }

    public SeenTracker(string programPath, IEnumerable<long> baseline)
    {
        _path = programPath;
        _baseline = new HashSet<long>(baseline);
    }

    /// <summary>A window of the program that existed before the start (shown or hidden).</summary>
    public void AddBaseline(long handle) => _baseline.Add(handle);

    /// <summary>The start returned. True if a window already kept counts.</summary>
    public bool Started()
    {
        _started = true;
        foreach (var f in _early)
            if (Judge(f)) return true;
        _early.Clear();
        return false;
    }

    /// <summary>One window event. True when this window is the one that counts.</summary>
    public bool Offer(WindowFacts f)
    {
        if (Seen) return false;
        if (!_started)
        {
            // Not judged yet, but a window that can never count is not kept.
            if (_early.Count < MaxEarly && !_baseline.Contains(f.Handle) && WindowSeen.Looks(f)) _early.Add(f);
            return false;
        }
        return Judge(f);
    }

    private bool Judge(WindowFacts f)
    {
        if (_baseline.Contains(f.Handle) || !WindowSeen.Looks(f)) return false;
        if (!WindowSeen.SameProgram(f.Path, _path)) return false;
        Seen = true;
        return true;
    }
}

/// <summary>Which connections the host serves on the accept loop (one at a time, in order: the
/// guarantee that desktop calls never overlap) and which it hands over. Only the window watch's
/// wait is handed over; every other verb, known or not, stays on the loop.</summary>
public static class HostRoute
{
    public const string WatchWindowIntent = "windows.watchwindow";
    /// <summary>True only for a real wait: {id} with neither <c>cancel</c> nor <c>live</c>. Those two
    /// answer at once, on the loop, and never take a slot (so four waits cannot block a cancel).</summary>
    public static bool HandsOver(string? action, System.Text.Json.JsonElement payload)
        => action == WatchWindowIntent && !Flag(payload, "cancel") && !Flag(payload, "live");

    public static bool Flag(System.Text.Json.JsonElement payload, string name)
        => payload.ValueKind == System.Text.Json.JsonValueKind.Object
            && payload.TryGetProperty(name, out var v) && v.ValueKind == System.Text.Json.JsonValueKind.True;
}

/// <summary>A small cap on the watch connections open at once: one more is refused with a plain
/// answer, so nothing a client does can use up the host's pipe instances.</summary>
public sealed class WatchSlots
{
    private readonly int _max;
    private int _open;
    public WatchSlots(int max) => _max = max;
    public bool TryEnter()
    {
        if (Interlocked.Increment(ref _open) <= _max) return true;
        Interlocked.Decrement(ref _open);
        return false;
    }
    public void Exit() => Interlocked.Decrement(ref _open);
    public int Open => Volatile.Read(ref _open);
}

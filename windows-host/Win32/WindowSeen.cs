namespace WindowsHost.Win32;

/// <summary>What the host read about one top-level window. No title, no text: nothing here
/// says what the window shows.</summary>
public readonly record struct WindowFacts(
    long Handle, int Pid, string? Path,
    bool Visible, bool TopLevel, bool Owned, bool Cloaked,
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
///  - it belongs to the process that was started, or to another process of the SAME full program
///    path (a single-instance app hands over to its running copy and exits);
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
        f.Visible && f.TopLevel && !f.Owned && !f.Cloaked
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
/// then events as they arrive, then the process id once the start returns. Events that come before
/// the id is known are kept and judged when it is. The first window that counts is the answer.
/// Single-threaded by use: the host feeds it from the one hook thread under its own lock.
/// </summary>
public sealed class SeenTracker
{
    private readonly string _path;
    private readonly HashSet<long> _baseline;
    private readonly List<WindowFacts> _early = new();
    private int? _pid;

    public bool Seen { get; private set; }

    public SeenTracker(string programPath, IEnumerable<long> baseline)
    {
        _path = programPath;
        _baseline = new HashSet<long>(baseline);
    }

    /// <summary>A window of the program that existed before the start (shown or hidden).</summary>
    public void AddBaseline(long handle) => _baseline.Add(handle);

    /// <summary>The program's process id is known (its start returned). True if a window already
    /// kept now counts.</summary>
    public bool Started(int pid)
    {
        _pid = pid;
        foreach (var f in _early)
            if (Judge(f)) return true;
        _early.Clear();
        return false;
    }

    /// <summary>One window event. True when this window is the one that counts.</summary>
    public bool Offer(WindowFacts f)
    {
        if (Seen) return false;
        if (_pid is null)
        {
            // Not judged yet, but a window that can never count is not kept.
            if (!_baseline.Contains(f.Handle) && WindowSeen.Looks(f)) _early.Add(f);
            return false;
        }
        return Judge(f);
    }

    private bool Judge(WindowFacts f)
    {
        if (_baseline.Contains(f.Handle) || !WindowSeen.Looks(f)) return false;
        if (f.Pid != _pid && !WindowSeen.SameProgram(f.Path, _path)) return false;
        Seen = true;
        return true;
    }
}

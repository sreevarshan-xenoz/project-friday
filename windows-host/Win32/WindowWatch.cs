using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Text;

namespace WindowsHost.Win32;

/// <summary>
/// The window evidence for one launch (FRIDAY Live I13). It exists only while a watch is open:
/// <see cref="Begin"/> starts a thread with a message loop, hooks window create and show events,
/// and takes the baseline (the program's windows that exist now) BEFORE the program is started;
/// <see cref="Started"/> hands over the process id; the first new window that
/// <see cref="WindowSeen"/> accepts, the bound (one timer) or <see cref="Cancel"/> ends it, and
/// ending it unhooks and stops the thread. At rest nothing is hooked, no thread and no timer exist.
/// No title is read. One watch at a time: a new one ends the older.
/// </summary>
[SupportedOSPlatform("windows")]
public sealed class WindowWatch
{
    private static readonly object Gate = new();
    private static WindowWatch? _current;

    private readonly string _id;
    private readonly SeenTracker _tracker;
    private readonly object _lock = new();
    private readonly Stopwatch _clock = Stopwatch.StartNew();
    private readonly TaskCompletionSource<bool> _done = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly ManualResetEventSlim _ready = new(false);
    private readonly string _path;
    private Thread? _thread;
    private volatile uint _threadId;
    private System.Diagnostics.Process? _process;
    private Timer? _timer;
    private bool _ended;
    private long _seenAtMs;
    // Kept alive for the hooks' lifetime.
    private Api.WinEventProc? _proc;

    private WindowWatch(string id, string path)
    {
        _id = id;
        _path = path;
        _tracker = new SeenTracker(path, Array.Empty<long>());
    }

    /// <summary>Completes when the watch ended: true if a window was seen.</summary>
    public Task<bool> Done => _done.Task;

    /// <summary>Milliseconds from the start of the watch to the window seen.</summary>
    public long SeenAtMs => Interlocked.Read(ref _seenAtMs);

    /// <summary>The latest watch if it has this id, finished or not: a window seen before its answer
    /// was asked for is still the answer (the finished watch holds only its result: no hook, no
    /// thread, no timer).</summary>
    public static WindowWatch? Find(string id)
    {
        lock (Gate) return _current is { } w && w._id == id ? w : null;
    }

    /// <summary>How many watches are open now: 1 while the watch's thread is still running (its hook
    /// is removed as that thread leaves), 0 once the hook is gone and the thread has ended. For the
    /// end-to-end test that nothing listens at rest.</summary>
    public static int Live
    {
        get
        {
            WindowWatch? w;
            lock (Gate) w = _current;
            return w?._thread is { IsAlive: true } ? 1 : 0;
        }
    }

    /// <summary>Subscribes and takes the baseline for <paramref name="programPath"/>; null when
    /// that cannot be done quickly (the start then goes ahead without a watch).</summary>
    public static WindowWatch? Begin(string id, string programPath, TimeSpan bound)
    {
        WindowWatch? old;
        var w = new WindowWatch(id, programPath);
        lock (Gate) { old = _current; _current = w; }
        if (old is not null)
        {
            old.End(false);
            // The older hook and thread are gone before this one is made (a limit, not a wait for ever).
            old._thread?.Join(TimeSpan.FromSeconds(2));
        }
        w._thread = new Thread(w.Loop) { IsBackground = true, Name = "friday-window-watch" };
        w._thread.Start();
        if (!w._ready.Wait(TimeSpan.FromSeconds(2)))
        {
            w.End(false);
            return null;
        }
        lock (w._lock)
        {
            if (w._ended) return null;
            w._timer = new Timer(_ => w.End(false), null, bound, Timeout.InfiniteTimeSpan);
        }
        return w;
    }

    /// <summary>The start returned. The process handle is kept until the watch ends, so its id cannot
    /// be reused meanwhile (the rule itself judges by path, never by id).</summary>
    public void Started(System.Diagnostics.Process? process)
    {
        lock (_lock)
        {
            if (_ended) { process?.Dispose(); return; }
            _process = process;
            if (_tracker.Started()) Finish(true);
        }
    }

    /// <summary>Ends the watch with nothing seen (a cancel, a failed start, a newer watch).</summary>
    public void Cancel() => End(false);

    private void End(bool seen)
    {
        lock (_lock) Finish(seen);
    }

    // Caller holds _lock.
    private void Finish(bool seen)
    {
        if (_ended) return;
        _ended = true;
        if (seen) Interlocked.Exchange(ref _seenAtMs, _clock.ElapsedMilliseconds);
        _timer?.Dispose();
        _timer = null;
        _process?.Dispose();
        _process = null;
        // Stops the message loop; the thread unhooks as it leaves.
        if (_threadId != 0) Api.PostThreadMessage(_threadId, Api.WM_QUIT, UIntPtr.Zero, IntPtr.Zero);
        _done.TrySetResult(seen);
    }

    private void Loop()
    {
        _threadId = Api.GetCurrentThreadId();
        // Creates this thread's message queue before anyone can post to it.
        Api.PeekMessage(out _, IntPtr.Zero, 0, 0, 0);
        _proc = OnEvent;
        var hooks = new[]
        {
            Api.SetWinEventHook(Api.EVENT_OBJECT_CREATE, Api.EVENT_OBJECT_CREATE, IntPtr.Zero, _proc, 0, 0, Api.WINEVENT_OUTOFCONTEXT | Api.WINEVENT_SKIPOWNPROCESS),
            Api.SetWinEventHook(Api.EVENT_OBJECT_SHOW, Api.EVENT_OBJECT_SHOW, IntPtr.Zero, _proc, 0, 0, Api.WINEVENT_OUTOFCONTEXT | Api.WINEVENT_SKIPOWNPROCESS),
        };
        try
        {
            if (hooks.Any(h => h == IntPtr.Zero))
            {
                // No events: no watch (Begin sees the watch end and answers null).
                End(false);
                _ready.Set();
                return;
            }
            // The baseline, after the hooks (a window made in between is in it and not new).
            var baseline = new List<long>();
            Api.EnumWindows((h, _) =>
            {
                var f = Read(h);
                if (WindowSeen.SameProgram(f.Path, _path)) baseline.Add(f.Handle);
                return true;
            }, IntPtr.Zero);
            lock (_lock)
            {
                foreach (var h in baseline) _tracker.AddBaseline(h);
            }
            _ready.Set();
            lock (_lock) { if (_ended) return; }
            while (Api.GetMessage(out var msg, IntPtr.Zero, 0, 0) > 0)
            {
                Api.TranslateMessage(ref msg);
                Api.DispatchMessage(ref msg);
            }
        }
        finally
        {
            foreach (var h in hooks)
                if (h != IntPtr.Zero) Api.UnhookWinEvent(h);
            // A loop that ended for any other reason ends the watch too.
            End(false);
            _ready.Set();
        }
    }

    private void OnEvent(IntPtr hook, uint evt, IntPtr hwnd, int idObject, int idChild, uint thread, uint time)
    {
        if (hwnd == IntPtr.Zero || idObject != Api.OBJID_WINDOW || idChild != 0) return;
        var facts = Read(hwnd);
        lock (_lock)
        {
            if (_ended) return;
            if (_tracker.Offer(facts)) Finish(true);
        }
    }

    /// <summary>What the window is, never what it shows.</summary>
    private static WindowFacts Read(IntPtr h)
    {
        Api.GetWindowThreadProcessId(h, out var pid);
        var style = unchecked((uint)Api.GetWindowLong(h, Api.GWL_STYLE));
        var ex = unchecked((uint)Api.GetWindowLong(h, Api.GWL_EXSTYLE));
        Api.GetWindowRect(h, out var r);
        // A failed cloak check counts as cloaked: when unsure, not seen.
        var cloaked = Api.DwmGetWindowAttribute(h, Api.DWMWA_CLOAKED, out var cloakedValue, sizeof(int)) != 0 || cloakedValue != 0;
        var cls = new StringBuilder(64);
        Api.GetClassName(h, cls, cls.Capacity);
        var c = cls.ToString();
        return new WindowFacts(
            h.ToInt64(), (int)pid, PathOf(pid),
            Api.IsWindowVisible(h), Api.GetAncestor(h, Api.GA_ROOT) == h, Api.GetWindow(h, Api.GW_OWNER) != IntPtr.Zero, cloaked, Api.IsIconic(h),
            (ex & Api.WS_EX_TOOLWINDOW) != 0, (ex & Api.WS_EX_NOACTIVATE) != 0, (style & Api.WS_POPUP) != 0,
            (style & Api.WS_CAPTION) == Api.WS_CAPTION, (ex & Api.WS_EX_APPWINDOW) != 0,
            c is "ConsoleWindowClass" or "PseudoConsoleWindow" or "CASCADIA_HOSTING_WINDOW_CLASS",
            r.Right - r.Left, r.Bottom - r.Top);
    }

    private static string? PathOf(uint pid)
    {
        var p = Api.OpenProcess(Api.PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if (p == IntPtr.Zero) return null;
        try
        {
            var sb = new StringBuilder(4096);
            var n = sb.Capacity;
            return Api.QueryFullProcessImageName(p, 0, sb, ref n) ? sb.ToString() : null;
        }
        finally { Api.CloseHandle(p); }
    }

    private static class Api
    {
        public const uint EVENT_OBJECT_CREATE = 0x8000;
        public const uint EVENT_OBJECT_SHOW = 0x8002;
        public const uint WINEVENT_OUTOFCONTEXT = 0;
        public const uint WINEVENT_SKIPOWNPROCESS = 2;
        public const int OBJID_WINDOW = 0;
        public const uint WM_QUIT = 0x0012;
        public const int GWL_STYLE = -16;
        public const int GWL_EXSTYLE = -20;
        public const uint WS_POPUP = 0x80000000;
        public const uint WS_CAPTION = 0x00C00000;
        public const uint WS_EX_TOOLWINDOW = 0x00000080;
        public const uint WS_EX_APPWINDOW = 0x00040000;
        public const uint WS_EX_NOACTIVATE = 0x08000000;
        public const uint GA_ROOT = 2;
        public const uint GW_OWNER = 4;
        public const int DWMWA_CLOAKED = 14;
        public const uint PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;

        public delegate void WinEventProc(IntPtr hook, uint evt, IntPtr hwnd, int idObject, int idChild, uint thread, uint time);
        public delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);

        [StructLayout(LayoutKind.Sequential)]
        public struct RECT { public int Left, Top, Right, Bottom; }

        [StructLayout(LayoutKind.Sequential)]
        public struct MSG { public IntPtr hwnd; public uint message; public UIntPtr wParam; public IntPtr lParam; public uint time; public int x, y; }

        [DllImport("user32.dll")] public static extern IntPtr SetWinEventHook(uint min, uint max, IntPtr mod, WinEventProc proc, uint pid, uint thread, uint flags);
        [DllImport("user32.dll")] public static extern bool UnhookWinEvent(IntPtr hook);
        [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc proc, IntPtr lParam);
        [DllImport("user32.dll")] public static extern int GetMessage(out MSG msg, IntPtr hwnd, uint min, uint max);
        [DllImport("user32.dll")] public static extern bool PeekMessage(out MSG msg, IntPtr hwnd, uint min, uint max, uint remove);
        [DllImport("user32.dll")] public static extern bool TranslateMessage(ref MSG msg);
        [DllImport("user32.dll")] public static extern IntPtr DispatchMessage(ref MSG msg);
        [DllImport("user32.dll")] public static extern bool PostThreadMessage(uint thread, uint msg, UIntPtr wParam, IntPtr lParam);
        [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] public static extern int GetWindowLong(IntPtr hwnd, int index);
        [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
        [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
        [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder name, int max);
        [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr hwnd, int attr, out int value, int size);
        [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
        [DllImport("kernel32.dll")] public static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
        [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern bool QueryFullProcessImageName(IntPtr p, uint flags, StringBuilder name, ref int size);
    }
}

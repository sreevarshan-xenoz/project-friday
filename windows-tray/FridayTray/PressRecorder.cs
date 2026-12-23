using System.Diagnostics;
using System.Runtime.InteropServices;
using FridayTray.Core;

namespace FridayTray;

/// <summary>
/// Record at press (switch <c>listen-at-press</c>, <see cref="PressDecision"/>, <see cref="PressArbiter"/>):
/// <c>friday-ctl listen hold --at-press</c> is started at the key press, on another thread so the press is not
/// held up by the process starting, and told in words on its input: <c>open</c> once it has started and the press
/// is still alive (only then may it open the microphone, so a press that ended while it started never does),
/// <c>hold</c> once the delay is over with the key still down, <c>end</c> when the key is up (it then closes the
/// microphone and works out what was said). A tap is ended by killing it: nothing is transcribed. A low-level
/// keyboard hook, installed only from the press until the verdict, gives the release its own time; it reads
/// only whether an event is the ask key's release and keeps nothing. The hook lives on its own small thread
/// with a message loop (blocked in GetMessage, no polling) for the length of one press, not on the tray's UI
/// thread: a UI thread that is busy for a second would otherwise deliver a real hold's key-up late, or Windows
/// would skip the hook, and the hold would be taken for a tap. One thread per press rather than one for the
/// tray's life: nothing idles between presses, and the hook is installed and removed by the thread that owns it.
/// If the hook cannot be installed there is no recording at the press at all (<see cref="TryBegin"/> says so
/// and the old order is used).
/// </summary>
internal sealed class PressRecorder : IDisposable
{
    private readonly PressArbiter _arbiter;
    private readonly uint _key;
    private readonly TaskCompletionSource<Process?> _started = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly object _lock = new();
    private readonly Native.HookProc _hookProc;
    private uint _hookThread;
    private bool _hookInstalled;
    private Process? _process;
    private bool _killed, _holdSaid, _inputClosed, _taken;

    /// <summary>Cancelled when a new press, panic, a lock or sleep ends this recording: nothing is asked.</summary>
    public CancellationTokenSource Discard { get; } = new();

    /// <summary>Called once, when the recording's input is closed (it is being worked out).</summary>
    public Action? Closed { get; set; }

    private PressRecorder(ProcessStartInfo start, PressArbiter arbiter, uint key)
    {
        _arbiter = arbiter;
        _key = key;
        _hookProc = HookProc;
        _hookInstalled = StartHookThread();
        if (_hookInstalled)
            _ = Task.Run(() => Start(start));
    }

    /// <summary>Starts the hook's thread and waits (a moment) until the hook is in or refused.</summary>
    private bool StartHookThread()
    {
        // Not disposed here: a thread that starts after the wait below gave up still sets it.
        var ready = new ManualResetEventSlim();
        var installed = false;
        var givenUp = 0;
        var thread = new Thread(() =>
        {
            var hook = Native.SetWindowsHookExW(Native.WH_KEYBOARD_LL, Marshal.GetFunctionPointerForDelegate(_hookProc), Native.GetModuleHandleW(null), 0);
            installed = hook != IntPtr.Zero;
            // The thread has a message queue before anyone can post to it.
            Native.PeekMessage(out _, IntPtr.Zero, 0, 0, 0);
            if (installed)
                Interlocked.Exchange(ref _hookThread, Native.GetCurrentThreadId());
            ready.Set();
            if (!installed)
                return;
            // Too late: this press already went the old order, so the hook goes at once.
            if (Interlocked.Exchange(ref givenUp, 1) != 0)
            {
                Native.UnhookWindowsHookEx(hook);
                return;
            }
            // Blocked here, with no polling, until the press is over (WM_QUIT): the hook's callbacks run in this call.
            while (Native.GetMessage(out _, IntPtr.Zero, 0, 0) > 0) { }
            Native.UnhookWindowsHookEx(hook);
        })
        { IsBackground = true, Name = "friday-press-hook" };
        thread.Start();
        if (!ready.Wait(TimeSpan.FromSeconds(2)) && Interlocked.Exchange(ref givenUp, 1) == 0)
            return false;
        return installed;
    }

    /// <summary>The recorder for a press, or null when the keyboard hook could not be installed (the old order is used then).</summary>
    public static PressRecorder? TryBegin(ProcessStartInfo start, uint pressMs, uint key, Func<bool> held)
    {
        var arbiter = new PressArbiter(new PressDecision(pressMs, Listening.HoldDelay), held, NowMs, Native.InputDesktopIsUsers);
        var recorder = new PressRecorder(start, arbiter, key);
        if (recorder._hookInstalled)
            return recorder;
        recorder.Dispose();
        return null;
    }

    public Task<PressOutcome> DecideAsync(uint pressMs) => DecideThenUnhookAsync(pressMs);

    private async Task<PressOutcome> DecideThenUnhookAsync(uint pressMs)
    {
        try { return await _arbiter.DecideAsync(pressMs, Listening.HoldDelay, TimeSpan.FromMilliseconds(100)); }
        finally { RemoveHook(); }
    }

    /// <summary>The listener, once it has started (null when it could not). Taking it hands it over: the caller disposes it.</summary>
    public Task<Process?> ProcessAsync()
    {
        lock (_lock)
            _taken = true;
        return _started.Task;
    }

    private static uint NowMs() => unchecked((uint)Environment.TickCount);

    private void Start(ProcessStartInfo start)
    {
        // Already ended before it was started: it is never started.
        lock (_lock)
        {
            if (_killed)
            {
                _started.TrySetResult(null);
                return;
            }
        }
        Process? p = null;
        try
        {
            p = Process.Start(start);
            // Ends with the tray if the tray dies, like the daemon and the host.
            if (p is not null)
                Supervised.KillWithTray(p);
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException) { }
        lock (_lock)
        {
            _process = p;
            if (p is not null)
            {
                // A release or a new press may have come while the process was starting: it never hears "open".
                if (_killed)
                    Terminate(p, false);
                else
                {
                    Say(p, "open");
                    if (_holdSaid)
                        Say(p, "hold");
                    if (_inputClosed)
                    {
                        Say(p, "end");
                        try { p.StandardInput.Close(); } catch (Exception e) when (e is IOException or InvalidOperationException) { }
                    }
                }
            }
        }
        bool killed;
        lock (_lock)
            killed = _killed;
        _started.TrySetResult(killed ? null : p);
    }

    private IntPtr HookProc(int code, IntPtr wParam, IntPtr lParam)
    {
        if (code >= 0 && (int)wParam is Native.WM_KEYUP or Native.WM_SYSKEYUP)
        {
            var s = Marshal.PtrToStructure<Native.KBDLLHOOKSTRUCT>(lParam);
            if (s.VkCode == _key)
                _arbiter.KeyUp(s.Time);
        }
        return Native.CallNextHookEx(IntPtr.Zero, code, wParam, lParam);
    }

    /// <summary>Ends the hook's thread; it removes the hook itself (the thread that owns a hook removes it).</summary>
    private void RemoveHook()
    {
        var thread = Interlocked.Exchange(ref _hookThread, 0);
        if (thread != 0)
            Native.PostThreadMessage(thread, Native.WM_QUIT, UIntPtr.Zero, IntPtr.Zero);
    }

    /// <summary>The key is still down after the delay: tells the listener (a hold).</summary>
    public void SayHold()
    {
        lock (_lock)
        {
            if (_holdSaid || _killed)
                return;
            _holdSaid = true;
            if (_process is { } p)
                Say(p, "hold");
        }
    }

    /// <summary>The key is up: the listener is told to end (it closes the microphone, then works out what was said) and its input is closed.</summary>
    public void InputClosed()
    {
        lock (_lock)
        {
            if (_inputClosed)
                return;
            _inputClosed = true;
            if (_process is { } p && !_killed)
            {
                Say(p, "end");
                try { p.StandardInput.Close(); } catch (Exception e) when (e is IOException or InvalidOperationException) { }
            }
        }
        Closed?.Invoke();
    }

    /// <summary>A tap, a new press, panic, a lock or sleep: the listener ends now, with nothing transcribed. Nothing once its input is closed.</summary>
    public void Kill()
    {
        lock (_lock)
        {
            if (_killed || _inputClosed)
                return;
            _killed = true;
            if (_process is { } p)
                Terminate(p, _holdSaid);
        }
        RemoveHook();
    }

    /// <summary>Ends a recording that is still open (not one being worked out) and tells whoever is deciding.</summary>
    public void Cancel()
    {
        _arbiter.Interrupt();
        Kill();
        try { Discard.Cancel(); } catch (ObjectDisposedException) { }
    }

    private static void Say(Process p, string word)
    {
        try
        {
            p.StandardInput.WriteLine(word);
            p.StandardInput.Flush();
        }
        catch (Exception e) when (e is IOException or InvalidOperationException) { }
    }

    /// <summary>Ends the process; after a hold the whole tree (it may be running the recognizer) and its temporary recording go too.</summary>
    private void Terminate(Process p, bool afterHold)
    {
        int id = 0;
        try
        {
            id = p.Id;
            if (!p.HasExited)
                p.Kill(entireProcessTree: afterHold);
        }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
        if (afterHold && id != 0)
            _ = Task.Run(() => RemoveRecordings(id));
        // A process nobody took (a tap) is finished with here.
        if (!_taken)
        {
            try { p.Dispose(); } catch (InvalidOperationException) { }
        }
    }

    /// <summary>After a tree kill: waits (bounded, off the calling thread) until the process is really gone, then deletes the recordings it may have left.</summary>
    private static void RemoveRecordings(int id)
    {
        // Its own handle: the caller's is disposed meanwhile.
        try
        {
            using var gone = Process.GetProcessById(id);
            gone.WaitForExit(3000);
        }
        catch (ArgumentException) { } // already gone
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { Thread.Sleep(500); }
        foreach (var name in new[] { $"friday-listen-{id}.wav", $"friday-hear-{id}.wav" })
        {
            for (var tries = 0; tries < 5; tries++)
            {
                try { File.Delete(Path.Combine(Path.GetTempPath(), name)); break; }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Thread.Sleep(200); }
            }
        }
    }

    public void Dispose()
    {
        RemoveHook();
        Discard.Dispose();
    }
}

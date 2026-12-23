using System.Diagnostics;
using System.Runtime.InteropServices;
using FridayTray.Core;

namespace FridayTray;

/// <summary>
/// Record at press (switch <c>listen-at-press</c>, <see cref="PressDecision"/>): <c>friday-ctl listen hold --at-press</c>
/// is started at the key press, on another thread so the press is not held up by the process starting. It
/// listens from then on and keeps everything in memory. It is told "hold" on its input once the delay is over
/// with the key still down, and the input is closed when the key is let go (it then writes what was said).
/// A tap is ended by killing it: nothing is transcribed or written. A low-level keyboard hook, installed
/// only from the press until the verdict, gives the release its own time (the event's, not when this program
/// got to it); it reads only whether an event is the ask key's release, and keeps nothing.
/// </summary>
internal sealed class PressRecorder
{
    private readonly PressDecision _decision;
    private readonly uint _key;
    private readonly TaskCompletionSource<Process?> _started = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly TaskCompletionSource<uint> _released = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly object _lock = new();
    private readonly Native.HookProc _hookProc;
    private IntPtr _hook;
    private Process? _process;
    private bool _killed, _holdSaid, _inputClosed;

    /// <summary>Cancelled when a new press, or panic, ends this recording: nothing is asked.</summary>
    public CancellationTokenSource Discard { get; } = new();

    public PressRecorder(ProcessStartInfo start, PressDecision decision, uint key)
    {
        _decision = decision;
        _key = key;
        _hookProc = HookProc;
        _hook = Native.SetWindowsHookExW(Native.WH_KEYBOARD_LL, Marshal.GetFunctionPointerForDelegate(_hookProc), Native.GetModuleHandleW(null), 0);
        _ = Task.Run(() => Start(start));
    }

    /// <summary>The listener, once it has started (null when it could not).</summary>
    public Task<Process?> ProcessAsync() => _started.Task;

    private void Start(ProcessStartInfo start)
    {
        Process? p = null;
        try { p = Process.Start(start); }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException) { }
        lock (_lock)
        {
            _process = p;
            if (p is not null)
            {
                // A release or a new press may have come while the process was starting.
                if (_killed)
                    Terminate(p);
                else if (_holdSaid)
                    WriteHold(p);
                if (_inputClosed && !_killed)
                    CloseInput(p);
            }
        }
        _started.TrySetResult(p);
    }

    private IntPtr HookProc(int code, IntPtr wParam, IntPtr lParam)
    {
        if (code >= 0 && (int)wParam is Native.WM_KEYUP or Native.WM_SYSKEYUP)
        {
            var s = Marshal.PtrToStructure<Native.KBDLLHOOKSTRUCT>(lParam);
            if (s.VkCode == _key)
                _released.TrySetResult(s.Time);
        }
        return Native.CallNextHookEx(IntPtr.Zero, code, wParam, lParam);
    }

    private void RemoveHook()
    {
        if (_hook != IntPtr.Zero)
            Native.UnhookWindowsHookEx(_hook);
        _hook = IntPtr.Zero;
    }

    private static uint NowMs() => unchecked((uint)Environment.TickCount);

    /// <summary>
    /// Waits for the verdict: the release's own time if the key goes up before the delay is over (a tap),
    /// otherwise the timer's claim of hold. <paramref name="held"/> is the key's state now.
    /// </summary>
    public async Task<PressVerdict> DecideAsync(Func<bool> held, uint pressMs, TimeSpan delay)
    {
        try
        {
            // Up before the hook was in place: its time is unknown, the clock now is the best there is.
            if (!held())
                _released.TrySetResult(NowMs());
            var gone = unchecked(NowMs() - pressMs);
            var left = gone > int.MaxValue ? delay : delay - TimeSpan.FromMilliseconds(gone);
            var first = await Task.WhenAny(_released.Task, Task.Delay(left < TimeSpan.Zero ? TimeSpan.Zero : left));
            if (first == _released.Task)
                return _decision.Release(await _released.Task);
            // The delay is over. A key that is already up has released: its event is on its way (bounded wait).
            if (!held())
            {
                var late = await Task.WhenAny(_released.Task, Task.Delay(100));
                return _decision.Release(late == _released.Task ? await _released.Task : NowMs());
            }
            return _decision.ClaimHold();
        }
        finally
        {
            RemoveHook();
        }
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
                WriteHold(p);
        }
    }

    /// <summary>The listening is over (the key is up): its input is closed, and it writes what was said.</summary>
    public void InputClosed()
    {
        lock (_lock)
        {
            _inputClosed = true;
            if (_process is { } p && !_killed)
                CloseInput(p);
        }
    }

    /// <summary>A tap, a new press or panic: the listener ends now, with nothing transcribed. Nothing after the input is closed.</summary>
    public void Kill()
    {
        lock (_lock)
        {
            if (_killed || _inputClosed)
                return;
            _killed = true;
            if (_process is { } p)
                Terminate(p);
        }
        RemoveHook();
    }

    /// <summary>A later press or panic ends a recording that is still open (not one that is being worked out).</summary>
    public void Cancel()
    {
        Kill();
        Discard.Cancel();
    }

    private static void WriteHold(Process p)
    {
        try
        {
            p.StandardInput.WriteLine("hold");
            p.StandardInput.Flush();
        }
        catch (Exception e) when (e is IOException or InvalidOperationException) { }
    }

    private static void CloseInput(Process p)
    {
        try { p.StandardInput.Close(); } catch (Exception e) when (e is IOException or InvalidOperationException) { }
    }

    private static void Terminate(Process p)
    {
        try { if (!p.HasExited) p.Kill(); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
    }
}

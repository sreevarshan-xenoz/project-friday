using System.Diagnostics;
using FridayTray.Core;

namespace FridayTray;

/// <summary>
/// Record at press (switch <c>listen-at-press</c>, <see cref="PressDecision"/>, <see cref="PressArbiter"/>):
/// <c>friday-ctl listen hold --at-press</c> is started at the key press, on another thread so the press is not
/// held up by the process starting, and told in words on its input: <c>open</c> once it has started and the press
/// is still alive (only then may it open the microphone, so a press that ended while it started never does),
/// <c>hold</c> once the delay is over with the key down, <c>end</c> when the key is up (it then closes the
/// microphone and works out what was said). A tap is ended by killing it: nothing is transcribed. What the press
/// was is decided by a small thread of its own that asks Windows whether the ask key, and only that key, is down
/// every 10 ms from the press until the delay is over, then ends (a bounded poll: no keyboard hook is installed
/// and no key code is read). It does not depend on the tray's UI thread, so a busy UI cannot turn a hold into a
/// tap. A hold is lost, and becomes a tap, only if that thread got no turn from before the delay until after the
/// key was let go.
/// </summary>
internal sealed class PressRecorder : IDisposable
{
    private readonly PressArbiter _arbiter;
    private readonly TaskCompletionSource<PressOutcome> _outcome = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly TaskCompletionSource<Process?> _started = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly object _lock = new();
    private Process? _process;
    private bool _killed, _holdSaid, _inputClosed, _taken;

    /// <summary>Cancelled when a new press, panic, a lock or sleep ends this recording: nothing is asked.</summary>
    public CancellationTokenSource Discard { get; } = new();

    /// <summary>Called once, when the recording's input is closed (it is being worked out).</summary>
    public Action? Closed { get; set; }

    /// <summary>Starts the listener and the watch of the ask key; <paramref name="held"/> says whether that key is down.</summary>
    public PressRecorder(ProcessStartInfo start, uint pressMs, Func<bool> held)
    {
        _arbiter = new PressArbiter(pressMs, Listening.HoldDelay, held, NowMs, Native.InputDesktopIsUsers);
        new Thread(() => _outcome.TrySetResult(_arbiter.Watch())) { IsBackground = true, Name = "friday-press-watch" }.Start();
        _ = Task.Run(() => Start(start));
    }

    /// <summary>What the press was (<see cref="PressOutcome"/>).</summary>
    public Task<PressOutcome> DecideAsync() => _outcome.Task;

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
    internal static void RemoveRecordings(int id)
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
        _arbiter.Interrupt();
        Discard.Dispose();
    }
}

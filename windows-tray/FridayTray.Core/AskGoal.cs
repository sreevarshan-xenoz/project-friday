using System.Text.RegularExpressions;

namespace FridayTray.Core;

/// <summary>
/// The daemon's goal behind one ask the tray started (TD-20). The tray learns the goal's request id from
/// the reply <c>friday-ctl goal</c> prints when the daemon admits it, and when a newer question replaces
/// the ask it cancels that goal by that id (<c>friday-ctl cancel --id</c>), and only that one: an ask
/// whose id was never seen (a goal started by friday-ctl, the phone or the daemon's own standing task,
/// or one friday-ctl was stopped before it printed) is never cancelled, and never by its words or as
/// "whatever runs now". Nothing here waits: the cancel is handed off and the new ask goes on at once.
/// </summary>
public sealed partial class AskGoal : IDisposable
{
    /// <summary>
    /// The longest a replaced ask keeps its friday-ctl alive to read its goal's id. The tray's own bound:
    /// friday-ctl waits about 10 s for the daemon's reply, but its start, its stdin and its connection come
    /// before that, so it can take longer.
    /// </summary>
    public static readonly TimeSpan AdmissionWait = TimeSpan.FromSeconds(10);

    private enum Reply { NotStarted, Reading, Over }

    private readonly object _lock = new();
    private readonly Action<string>? _cancelGoal;
    private readonly TimeSpan _wait;
    private readonly CancellationTokenSource _kill = new();
    private Reply _reply = Reply.NotStarted;
    private string? _id;
    private bool _replaced, _cancelSent, _ended, _disposed;

    /// <param name="cancelGoal">Hands a request id to whatever cancels it; it must return at once (the tray runs it in the background).</param>
    /// <param name="admissionWait">How long a replaced ask waits for its id (for tests; the default is <see cref="AdmissionWait"/>).</param>
    public AskGoal(Action<string>? cancelGoal = null, TimeSpan? admissionWait = null)
    {
        _cancelGoal = cancelGoal;
        _wait = admissionWait ?? AdmissionWait;
    }

    /// <summary>The request id the daemon gave the ask, once friday-ctl has printed it.</summary>
    public string? Id { get { lock (_lock) return _id; } }

    /// <summary>
    /// When the friday-ctl waiting for this ask may be stopped. A replaced ask whose id is not known yet
    /// keeps it alive for a moment (never longer than <see cref="AdmissionWait"/>), so the id can still be
    /// read and the goal cancelled; the card, the voice and the pet are the newer ask's from the start.
    /// </summary>
    public CancellationToken Kill => _kill.Token;

    /// <summary>
    /// One line of friday-ctl's output. Only the reply it prints first, the pretty-printed object the
    /// daemon answered with, is read (its top-level <c>request_id</c>); the answer's own words after it
    /// are never taken for an id. Never throws.
    /// </summary>
    public void SawLine(string line)
    {
        string? cancel = null;
        var killNow = false;
        lock (_lock)
        {
            if (_reply == Reply.Over || _disposed)
                return;
            var text = line.TrimEnd();
            if (_reply == Reply.NotStarted)
            {
                if (text.Length == 0)
                    return;
                // Anything but the opening brace first: not the reply, so there is no id to be had.
                _reply = text == "{" ? Reply.Reading : Reply.Over;
            }
            else if (text.StartsWith('}'))
                _reply = Reply.Over;
            else if (IdLine().Match(text) is { Success: true } m)
            {
                _id = m.Groups[1].Value;
                _reply = Reply.Over;
            }
            if (_reply != Reply.Over || !_replaced)
                return;
            cancel = CancelIfDue();
            killNow = true;
        }
        Finish(cancel, killNow);
    }

    /// <summary>
    /// A newer question replaced this ask. Its goal is cancelled by its id if the id is known, as soon as
    /// it is known if the reply is still on its way, and never if the ask is already over.
    /// </summary>
    public void Replaced()
    {
        string? cancel = null;
        var killNow = false;
        var wait = false;
        lock (_lock)
        {
            if (_replaced || _ended || _disposed)
                return;
            _replaced = true;
            if (_reply == Reply.Over)
            {
                cancel = CancelIfDue();
                killNow = true;
            }
            else
                wait = true;
        }
        if (wait)
            StopAfter(_wait);
        Finish(cancel, killNow);
    }

    /// <summary>The tray is stopping the ask for good (it is exiting): friday-ctl stops, no goal is named.</summary>
    public void Stopped()
    {
        lock (_lock)
        {
            if (_ended || _disposed)
                return;
            _ended = true;
        }
        Finish(null, true);
    }

    /// <summary>friday-ctl ended by itself (answered, failed, timed out): the goal is over or not ours to cancel.</summary>
    public void Ended()
    {
        lock (_lock)
            _ended = true;
    }

    public void Dispose()
    {
        lock (_lock)
        {
            if (_disposed)
                return;
            _disposed = true;
            _ended = true;
        }
        _kill.Dispose();
    }

    /// <summary>The id to cancel, once, if this ask has one and is replaced. Call under the lock.</summary>
    private string? CancelIfDue()
    {
        if (_id is null || _cancelSent || _ended)
            return null;
        _cancelSent = true;
        return _id;
    }

    private void Finish(string? cancel, bool killNow)
    {
        if (cancel is not null)
        {
            try { _cancelGoal?.Invoke(cancel); }
            catch (Exception) { /* a refused or failed cancel never holds up the new ask */ }
        }
        if (killNow)
            StopAfter(TimeSpan.Zero);
    }

    private void StopAfter(TimeSpan delay)
    {
        try
        {
            if (delay <= TimeSpan.Zero)
                _kill.Cancel();
            else
                _kill.CancelAfter(delay);
        }
        catch (ObjectDisposedException) { }
    }

    [GeneratedRegex("^  \"request_id\": \"(goal-[0-9A-Za-z-]+)\",?$")]
    private static partial Regex IdLine();
}

using FridayTray.Core;
using Xunit;

// TD-20: a replaced ask's daemon goal is cancelled by its request id, and only that one.
public class AskGoalTests
{
    private const string Old = "goal-0123456789abcdef0123456789abcdef";
    private const string Other = "goal-fedcba9876543210fedcba9876543210";

    // What friday-ctl prints first when the daemon takes an ask (the reply, pretty-printed).
    private static readonly string[] Admission =
    [
        "{",
        "  \"accepted\": true,",
        "  \"admission\": \"running\",",
        "  \"generation\": 1,",
        "  \"request_id\": \"" + Old + "\"",
        "}",
    ];

    private static void Feed(AskGoal goal, params string[] lines)
    {
        foreach (var line in lines)
            goal.SawLine(line);
    }

    private static (AskRun Run, List<string> Cancelled) Run()
    {
        var cancelled = new List<string>();
        return (new AskRun(cancelled.Add), cancelled);
    }

    [Fact]
    public void The_id_is_read_from_the_reply_friday_ctl_prints_first()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        Feed(a.Goal, Admission);
        Assert.Equal(Old, a.Goal.Id);
        Assert.Empty(cancelled);
    }

    [Fact]
    public void A_queued_reply_with_a_position_still_gives_the_id()
    {
        var (run, _) = Run();
        using var a = run.Begin();
        Feed(a.Goal, "{", "  \"accepted\": true,", "  \"admission\": \"queued\",", "  \"position\": 1,",
            "  \"request_id\": \"" + Old + "\"", "}");
        Assert.Equal(Old, a.Goal.Id);
    }

    [Fact]
    public void A_replaced_ask_whose_id_is_known_cancels_that_goal_once_and_friday_ctl_stops()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        Feed(a.Goal, Admission);
        using var b = run.Begin();
        Assert.Equal([Old], cancelled);
        Assert.True(a.Goal.Kill.IsCancellationRequested);
        Assert.True(a.IsCancelled);
        // Nothing of the old one touches the new: no id, nothing cancelled, friday-ctl of the new one runs on.
        Assert.Null(b.Goal.Id);
        Assert.False(b.Goal.Kill.IsCancellationRequested);
        // Replaced again, and a late line of the old one: still only one cancel.
        Feed(a.Goal, Admission);
        using var c = run.Begin();
        Assert.Equal([Old], cancelled);
    }

    [Fact]
    public void Replaced_before_the_id_is_known_waits_for_it_then_cancels_that_goal()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        using var b = run.Begin();
        // Nothing is cancelled by guessing, and friday-ctl is kept alive to print the id.
        Assert.Empty(cancelled);
        Assert.False(a.Goal.Kill.IsCancellationRequested);
        Assert.True(a.IsCancelled);
        Feed(a.Goal, Admission);
        Assert.Equal([Old], cancelled);
        Assert.True(a.Goal.Kill.IsCancellationRequested);
    }

    [Fact]
    public async Task Replaced_before_the_id_and_it_never_comes_friday_ctl_is_stopped_after_the_bound_and_nothing_is_cancelled()
    {
        var cancelled = new List<string>();
        using var goal = new AskGoal(cancelled.Add, TimeSpan.FromMilliseconds(100));
        var stopped = new TaskCompletionSource();
        goal.Kill.Register(() => stopped.TrySetResult());
        var clock = System.Diagnostics.Stopwatch.StartNew();
        goal.Replaced();
        Assert.False(stopped.Task.IsCompleted);
        Assert.Same(stopped.Task, await Task.WhenAny(stopped.Task, Task.Delay(3000)));
        // After the bound, not at once and not much later.
        Assert.InRange(clock.ElapsedMilliseconds, 80, 1500);
        Assert.Empty(cancelled);
        Assert.True(AskGoal.AdmissionWait <= TimeSpan.FromSeconds(10));
    }

    [Fact]
    public void A_reply_without_an_id_is_never_guessed_at()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        // The daemon was busy: no request id.
        Feed(a.Goal, "{", "  \"admission\": \"busy\",", "  \"error\": \"busy: try again\"", "}");
        Assert.Null(a.Goal.Id);
        using var b = run.Begin();
        Assert.Empty(cancelled);
        Assert.True(a.Goal.Kill.IsCancellationRequested);
    }

    [Fact]
    public void An_id_in_the_answer_is_not_the_goals_id()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        Feed(a.Goal, Admission[..^1].Where(l => !l.Contains("request_id")).Append("}").ToArray());
        Assert.Null(a.Goal.Id);
        // The answer's own text, later, with a line shaped like the reply's.
        Feed(a.Goal, "Here is JSON:", "  \"request_id\": \"" + Other + "\"");
        using var b = run.Begin();
        Assert.Null(a.Goal.Id);
        Assert.Empty(cancelled);
    }

    [Fact]
    public void Output_that_does_not_start_with_the_reply_gives_no_id()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        Feed(a.Goal, "warning: something", "{", "  \"request_id\": \"" + Other + "\"", "}");
        Assert.Null(a.Goal.Id);
        using var b = run.Begin();
        Assert.Empty(cancelled);
    }

    [Fact]
    public void A_nested_request_id_is_not_taken()
    {
        var (run, _) = Run();
        using var a = run.Begin();
        Feed(a.Goal, "{", "  \"details\": {", "    \"request_id\": \"" + Other + "\"", "  },", "  \"request_id\": \"" + Old + "\"", "}");
        Assert.Equal(Old, a.Goal.Id);
    }

    [Fact]
    public void An_ask_that_already_finished_is_not_cancelled_when_a_new_one_comes()
    {
        var (run, cancelled) = Run();
        var a = run.Begin();
        Feed(a.Goal, Admission);
        // friday-ctl ended by itself (the goal is over); the ask is still the current one when the next begins.
        a.Goal.Ended();
        Assert.True(a.IsCurrent);
        using var b = run.Begin();
        Assert.Empty(cancelled);
        a.Dispose();
    }

    [Fact]
    public void Goals_from_elsewhere_are_never_cancelled_and_never_by_a_bare_cancel()
    {
        // The only ids the tray cancels are those friday-ctl printed for its own asks. Other goals show up
        // in other places (state.json's current and queue, another reply); none of that is taken for an id.
        var cancelled = new List<string>();
        var run = new AskRun(cancelled.Add);
        using var a = run.Begin();
        Feed(a.Goal, Admission);
        Feed(a.Goal, "  \"request_id\": \"" + Other + "\"", "{ \"current\": { \"id\": \"" + Other + "\" } }");
        // The next ask was turned away (busy) and gave no id; then a third replaces it.
        using var b = run.Begin();
        Feed(b.Goal, "{", "  \"admission\": \"busy\",", "  \"error\": \"busy\"", "}");
        using var c = run.Begin();
        using var d = run.Begin();
        // Only the first ask's own id, once; nothing empty, nothing else.
        Assert.Equal([Old], cancelled);
        Assert.All(cancelled, id => Assert.StartsWith("goal-", id));
    }

    [Fact]
    public void A_cancel_that_fails_does_not_touch_the_new_ask()
    {
        // The tray's hook hands the cancel to a background task and returns at once, so a refused cancel or a
        // daemon that is down never holds Begin; a hook that throws anyway changes nothing either.
        var run = new AskRun(_ => throw new InvalidOperationException("daemon down"));
        using var c = run.Begin();
        Feed(c.Goal, Admission);
        using var d = run.Begin();
        Assert.True(d.IsCurrent);
        Assert.False(d.IsCancelled);
        Assert.True(c.IsCancelled);
        Assert.True(c.Goal.Kill.IsCancellationRequested);
    }

    [Fact]
    public void Stopping_the_current_ask_stops_friday_ctl_and_names_no_goal()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        Feed(a.Goal, Admission);
        Assert.True(run.CancelCurrent());
        Assert.Empty(cancelled);
        Assert.True(a.Goal.Kill.IsCancellationRequested);
    }

    [Fact]
    public void A_replaced_ask_is_cancelled_the_moment_it_is_replaced_before_friday_ctl_is_stopped()
    {
        // The card and the voice follow ask.Cancel (the tray registers on it), which fires at the replacement
        // while the old friday-ctl may live on, waiting for the goal's id.
        var (run, cancelled) = Run();
        using var a = run.Begin();
        var fired = false;
        var kill = a.Goal.Kill;
        var killedAtThatMoment = true;
        using var registration = a.Cancel.Register(() =>
        {
            fired = true;
            killedAtThatMoment = kill.IsCancellationRequested;
        });
        using var b = run.Begin();
        Assert.True(fired);
        Assert.False(killedAtThatMoment);
        Assert.False(kill.IsCancellationRequested);
        Assert.Empty(cancelled);
    }

    [Fact]
    public void At_exit_every_replaced_ask_still_waiting_stops_and_no_cancel_starts_after()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        using var b = run.Begin();
        using var c = run.Begin();
        Assert.False(a.Goal.Kill.IsCancellationRequested);
        Assert.False(b.Goal.Kill.IsCancellationRequested);
        run.StopAll();
        Assert.True(a.Goal.Kill.IsCancellationRequested);
        Assert.True(b.Goal.Kill.IsCancellationRequested);
        Assert.True(c.Goal.Kill.IsCancellationRequested);
        // Their replies arrive late: nothing is cancelled now.
        Feed(a.Goal, Admission);
        Feed(b.Goal, "{", "  \"request_id\": \"" + Other + "\"", "}");
        Assert.Empty(cancelled);
    }

    [Fact]
    public void At_panic_replaced_asks_stop_and_the_current_one_is_left()
    {
        var (run, cancelled) = Run();
        using var a = run.Begin();
        using var b = run.Begin();
        run.StopReplaced();
        Assert.True(a.Goal.Kill.IsCancellationRequested);
        Assert.False(b.Goal.Kill.IsCancellationRequested);
        Feed(a.Goal, Admission);
        Assert.Empty(cancelled);
    }

    [Fact]
    public void An_ended_replaced_ask_is_forgotten_and_a_stop_all_after_it_is_harmless()
    {
        var (run, cancelled) = Run();
        var a = run.Begin();
        using var b = run.Begin();
        a.Dispose();
        run.StopAll();
        Assert.Empty(cancelled);
        Assert.True(b.Goal.Kill.IsCancellationRequested);
    }

    [Fact]
    public void Lines_after_the_reply_or_without_a_cancel_hook_never_throw()
    {
        using var goal = new AskGoal();
        Feed(goal, Admission);
        goal.SawLine("more");
        goal.Replaced();
        goal.Replaced();
        goal.Stopped();
        goal.Ended();
        Assert.Equal(Old, goal.Id);
    }
}

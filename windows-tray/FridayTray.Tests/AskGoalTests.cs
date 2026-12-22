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
    public async Task Replaced_before_the_id_and_it_never_comes_friday_ctl_is_stopped_after_a_bound_and_nothing_is_cancelled()
    {
        var cancelled = new List<string>();
        using var goal = new AskGoal(cancelled.Add, TimeSpan.FromMilliseconds(50));
        goal.Replaced();
        var kill = goal.Kill;
        Assert.False(kill.IsCancellationRequested);
        await Task.Delay(1000);
        Assert.True(kill.IsCancellationRequested);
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
        a.Goal.Ended();
        a.Dispose();
        using var b = run.Begin();
        Assert.Empty(cancelled);
    }

    [Fact]
    public void A_goal_the_tray_did_not_start_is_never_cancelled()
    {
        // The tray names only an id it read from its own friday-ctl: with none read, a new ask cancels nothing,
        // however many goals run in the daemon (friday-ctl, the phone, a standing task).
        var (run, cancelled) = Run();
        using var a = run.Begin();
        using var b = run.Begin();
        using var c = run.Begin();
        Assert.Empty(cancelled);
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

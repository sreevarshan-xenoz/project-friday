using FridayTray.Core;
using Xunit;

public class AskRunTests
{
    [Fact]
    public void A_new_model_ask_cancels_the_one_before_at_once_and_becomes_current()
    {
        var run = new AskRun();
        using var a = run.Begin();
        using var b = run.Begin();
        Assert.True(a.IsCancelled);
        Assert.False(b.IsCancelled);
        Assert.True(b.IsCurrent);
        Assert.False(a.IsCurrent);
        Assert.True(run.Running);
    }

    [Fact]
    public void A_ending_while_B_is_current_leaves_B_alone()
    {
        var run = new AskRun();
        var a = run.Begin();
        using var b = run.Begin();
        a.Dispose();
        Assert.True(run.Running);
        Assert.True(b.IsCurrent);
        Assert.False(b.IsCancelled);
        a.Dispose(); // twice is fine
        Assert.True(b.IsCurrent);
    }

    [Fact]
    public void A_throwing_frees_only_its_own_slot_and_leaves_no_disposed_source_behind()
    {
        var run = new AskRun();
        try
        {
            using var a = run.Begin();
            throw new InvalidOperationException("the call broke");
        }
        catch (InvalidOperationException) { }
        Assert.False(run.Running);
        // The next ask and a stop control work: nothing disposed is left to cancel.
        using var b = run.Begin();
        Assert.True(run.CancelCurrent());
        Assert.True(b.IsCancelled);
    }

    [Fact]
    public void C_starting_while_B_is_still_collecting_cancels_B_and_nobody_is_dropped()
    {
        var run = new AskRun();
        using var a = run.Begin();
        using var b = run.Begin();
        using var c = run.Begin();
        Assert.True(a.IsCancelled);
        Assert.True(b.IsCancelled);
        Assert.False(c.IsCancelled);
        Assert.True(c.IsCurrent);
        // B finishing late does not end C.
        b.Dispose();
        Assert.True(run.Running);
        Assert.True(c.IsCurrent);
    }

    [Fact]
    public void Stop_and_cancel_hit_only_the_current_ask()
    {
        var run = new AskRun();
        Assert.False(run.CancelCurrent());
        using var a = run.Begin();
        using var b = run.Begin();
        var stopped = run.CancelCurrent();
        Assert.True(stopped);
        Assert.True(b.IsCancelled);
        // A had been replaced already; a later ask is not touched by the earlier stop.
        using var c = run.Begin();
        Assert.False(c.IsCancelled);
    }

    [Theory]
    [InlineData(AskStep.BoxOpened)]
    [InlineData(AskStep.BoxCancelled)]
    [InlineData(AskStep.LocalAnswered)]
    [InlineData(AskStep.HotkeyPressed)]
    [InlineData(AskStep.PetPressed)]
    [InlineData(AskStep.WakeHeard)]
    public void Win_Y_the_pet_the_wake_word_the_box_Esc_and_a_local_answer_do_not_cancel_a_running_ask(AskStep step)
    {
        var run = new AskRun();
        using var running = run.Begin();
        run.OnStep(step);
        Assert.False(running.IsCancelled);
        Assert.True(running.IsCurrent);
    }

    [Fact]
    public void Only_a_model_ask_really_sent_replaces_a_running_one()
    {
        Assert.True(InflightPolicy.CancelRunning(true, AskStep.ModelAsk));
        Assert.False(InflightPolicy.CancelRunning(false, AskStep.ModelAsk));
    }

    [Fact]
    public void One_ask_box_at_a_time_and_a_running_ask_does_not_close_it()
    {
        var run = new AskRun();
        using var first = run.TryEnterStage();
        Assert.NotNull(first);
        Assert.Null(run.TryEnterStage());
        using var ask = run.Begin();
        Assert.True(run.StageOpen);
        first!.Dispose();
        Assert.False(run.StageOpen);
        Assert.True(run.Busy);
        using var second = run.TryEnterStage();
        Assert.NotNull(second);
    }
}

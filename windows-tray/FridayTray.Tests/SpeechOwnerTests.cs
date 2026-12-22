using FridayTray.Core;
using Xunit;

/// <summary>A replaced or closed ask must not touch the newer one's voice, and the person's own stop ends everything.</summary>
public class SpeechOwnerTests
{
    [Fact]
    public void An_ask_replaced_by_another_that_speaks_cannot_stop_the_new_voice()
    {
        var speech = new SpeechOwner();
        var a = new object();
        var b = new object();
        speech.Start(a);
        speech.Start(b);                     // B replaced A and speaks now
        Assert.False(speech.Stop(a));        // A ending or being cancelled: a no-op
        Assert.Same(b, speech.Current);
        Assert.True(speech.Stop(b));
        Assert.Null(speech.Current);
    }

    [Fact]
    public void Closing_a_local_answer_card_while_another_ask_speaks_leaves_the_voice_alone()
    {
        var speech = new SpeechOwner();
        var localCard = new object();        // a local answer: it never spoke
        var b = new object();
        speech.Start(b);
        Assert.False(speech.Stop(localCard));
        Assert.Same(b, speech.Current);
    }

    [Fact]
    public void Closing_the_card_that_is_speaking_stops_it_once()
    {
        var speech = new SpeechOwner();
        var a = new object();
        speech.Start(a);
        Assert.True(speech.Stop(a));
        Assert.False(speech.Stop(a));
    }

    [Fact]
    public void An_explicit_stop_ends_everyones_speech()
    {
        var speech = new SpeechOwner();
        var a = new object();
        speech.Start(a);
        speech.StopAll();                    // the person's Stop, panic, or the talk key
        Assert.Null(speech.Current);
        Assert.False(speech.Stop(a));
    }

    [Fact]
    public void Nobody_speaking_means_every_stop_is_a_no_op()
    {
        var speech = new SpeechOwner();
        Assert.False(speech.Stop(new object()));
    }
}

public class CtlInputTests
{
    [Fact]
    public async Task A_cancel_before_the_write_sends_nothing()
    {
        using var stream = new MemoryStream();
        using var cts = new CancellationTokenSource();
        cts.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => CtlInput.WriteAsync(stream, "what time is it", cts.Token));
        Assert.Equal(0, stream.Length);
    }

    [Fact]
    public async Task Without_a_cancel_the_question_is_written_as_utf8_without_a_bom()
    {
        var stream = new MemoryStream();
        await CtlInput.WriteAsync(stream, "café", CancellationToken.None);
        Assert.Equal(System.Text.Encoding.UTF8.GetBytes("café"), stream.ToArray());
    }
}

public class StandingTasksWaitTests
{
    [Fact]
    public void The_wait_for_a_busy_ask_is_capped_at_ten_minutes()
    {
        Assert.Equal(TimeSpan.FromMinutes(10), StandingTasks.MaxWait);
    }

    [Fact]
    public void Goals_put_back_are_taken_again_at_the_next_sweep()
    {
        var dir = Path.Combine(Path.GetTempPath(), "friday-due-" + Guid.NewGuid().ToString("N"));
        var due = Path.Combine(dir, "due.jsonl");
        try
        {
            StandingTasks.Requeue(due, ["check the build", "summarise mail"]);
            Assert.Equal(["check the build", "summarise mail"], StandingTasks.TakeDue(due));
            Assert.Empty(StandingTasks.TakeDue(due));
        }
        finally
        {
            if (Directory.Exists(dir))
                Directory.Delete(dir, true);
        }
    }
}

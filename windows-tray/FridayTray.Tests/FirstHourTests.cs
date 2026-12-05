using FridayTray.Core;
using Xunit;

public class FirstHourTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "friday-firsthour-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        if (Directory.Exists(_root))
            Directory.Delete(_root, recursive: true);
    }

    [Fact]
    public void Three_rows_with_the_starter_questions()
    {
        var rows = FirstHour.Rows(true, false, []);
        Assert.Equal(StarterChips.Defaults, rows.Select(r => r.Question));
        Assert.All(rows, r => Assert.False(r.Done));
    }

    [Fact]
    public void A_row_is_ticked_when_its_question_is_in_the_history()
    {
        var rows = FirstHour.Rows(true, false, ["something else", " explain this "]);
        Assert.Equal([false, false, true], rows.Select(r => r.Done));
    }

    [Fact]
    public void No_rows_when_off_or_skipped()
    {
        Assert.Empty(FirstHour.Rows(false, false, []));
        Assert.Empty(FirstHour.Rows(true, true, []));
    }

    [Fact]
    public void Skip_is_kept_next_to_the_welcome_marker()
    {
        var paths = new Paths(Path.Combine(_root, "local"), Path.Combine(_root, "roaming"));
        Assert.False(FirstHour.Skipped(paths));
        FirstHour.Skip(paths);
        Assert.True(FirstHour.Skipped(paths));
        Assert.Equal(Path.GetDirectoryName(paths.HistoryFile), paths.StateDir);
    }
}

using FridayTray.Core;
using Xunit;

public class WelcomeTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "friday-welcome-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        if (Directory.Exists(_root))
            Directory.Delete(_root, recursive: true);
    }

    [Fact]
    public void The_welcome_is_pending_until_it_has_been_shown()
    {
        var paths = new Paths(Path.Combine(_root, "local"), Path.Combine(_root, "roaming"));
        Assert.True(Welcome.Pending(paths));
        Welcome.MarkShown(paths);
        Assert.False(Welcome.Pending(paths));
    }
}

public class WelcomeStartupTests
{
    [Theory]
    [InlineData(true, true, true, Welcome.Notice.KeyTaken, true)]    // Win+Alt+Y taken, fell back: welcome still opens
    [InlineData(true, true, false, Welcome.Notice.KeyTaken, false)]
    [InlineData(false, false, true, Welcome.Notice.NoHotkeys, true)]
    [InlineData(false, true, true, Welcome.Notice.None, true)]
    [InlineData(false, true, false, Welcome.Notice.Running, false)]
    public void A_taken_key_is_said_but_never_hides_the_welcome(bool taken, bool registered, bool pending, Welcome.Notice notice, bool welcome)
    {
        Assert.Equal((notice, welcome), Welcome.AtStart(taken, registered, pending));
    }
}

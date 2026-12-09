using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class EarnedClassesTests
{
    [Fact]
    public void Lists_known_classes_once_and_ignores_comments_and_hard_stops()
    {
        var conf = "# note\nwindows 1800000000\nsudo 1\ndelete 2\nsound-display\nwindows 3 # again\n";
        var rows = EarnedClasses.Parse(conf);
        Assert.Equal(new[] { "windows", "sound-display" }, rows.Select(r => r.Class));
        Assert.Equal("move and focus windows", rows[0].Label);
    }

    [Fact]
    public void Nothing_earned_when_the_file_is_missing()
    {
        var dir = Path.Combine(Path.GetTempPath(), "friday-earned-" + Guid.NewGuid().ToString("N"));
        var paths = Paths.FromEnvironment(dir, dir, name => name == Paths.ConfigDirVar ? dir : null);
        Assert.Empty(EarnedClasses.Load(paths));
    }
}

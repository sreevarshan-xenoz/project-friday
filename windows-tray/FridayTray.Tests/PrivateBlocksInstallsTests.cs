using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PrivateBlocksInstallsTests
{
    [Fact]
    public void The_switch_is_listed_and_named_as_the_daemon_reads_it()
    {
        Assert.Contains(AppSettings.Features, f => f.Name == AppSettings.PrivateBlocksInstalls);
        Assert.Equal("private-blocks-installs", AppSettings.PrivateBlocksInstalls);
    }
}

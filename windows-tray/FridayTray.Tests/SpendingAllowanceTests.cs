using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class SpendingAllowanceTests
{
    [Fact]
    public void The_allowance_is_listed_and_its_flag_sits_in_the_config_folder()
    {
        Assert.Contains(AppSettings.Features, f => f.Name == AppSettings.SpendingAllowance);
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "spending-allowance"), AppSettings.SpendingAllowanceFlag(paths));
    }
}

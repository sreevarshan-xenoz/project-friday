using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class AgentFirewallStrictTests
{
    [Fact]
    public void The_strict_firewall_is_listed_and_its_flag_sits_in_the_config_folder()
    {
        Assert.Contains(AppSettings.Features, f => f.Name == AppSettings.AgentFirewallStrict);
        Assert.Contains(AppSettings.Features, f => f.Name == "agent-firewall");
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "agent-firewall-strict"), AppSettings.AgentFirewallStrictFlag(paths));
    }
}

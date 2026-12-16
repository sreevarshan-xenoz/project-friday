using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class AgentControlTests
{
    private static AgentRun Run(string id, string request, string status = "waiting_for_you") =>
        new(id, Agent: "agy", Request: request, Status: status, Pending: new AgentPending("rm x", "deletes"));

    [Fact]
    public void The_switch_is_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("agent-control", AgentControl.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == AgentControl.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(AgentControl.IsOn(none, flagExists: false));
        Assert.True(AgentControl.IsOn(none, flagExists: true));
        // The off list wins over the flag file.
        Assert.False(AgentControl.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "agent-control" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "agent-control"), AgentControl.FlagFile(paths));
    }

    [Fact]
    public void A_flag_file_with_the_name_in_the_features_off_file_is_off_like_the_daemon_reads_it()
    {
        var none = new Dictionary<string, string>();
        Assert.True(AgentControl.IsOn(none, flagExists: true, featuresOffFile: "pet-gaze\r\nother\r\n"));
        Assert.False(AgentControl.IsOn(none, flagExists: true, featuresOffFile: "pet-gaze\r\nagent-control\r\n"));
        Assert.False(AgentControl.IsOn(none, flagExists: true, featuresOffFile: "agent-control"));
        Assert.False(AgentControl.IsOn(none, flagExists: false, featuresOffFile: ""));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "features-off"), AgentControl.FeaturesOffFile(paths));
    }

    [Fact]
    public void Without_agent_control_a_step_in_your_own_session_shows_no_prompt_or_badge()
    {
        var own = Run("r1", AgentControl.OwnSessionRequest);
        var mine = Run("r2", "fix the tests");
        var runs = new List<AgentRun> { own, mine };
        // FRIDAY's own runs (friday agents run) keep their prompt; only the own-session one goes.
        Assert.Equal(new[] { "r2" }, AgentControl.ForDisplay(runs, controlOn: false).Select(r => r.Id));
        Assert.Equal(new[] { "r1", "r2" }, AgentControl.ForDisplay(runs, controlOn: true).Select(r => r.Id));
    }

    [Fact]
    public void The_own_session_text_is_the_one_the_daemon_records()
    {
        var daemon = File.ReadAllText(FindFromRepo("services/mobile/src/agent_hooks.rs"));
        Assert.Contains($"request: \"{AgentControl.OwnSessionRequest}\".into()", daemon);
    }

    private static string FindFromRepo(string relative)
    {
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        while (dir is not null && !File.Exists(Path.Combine(dir.FullName, relative)))
            dir = dir.Parent;
        return dir is null ? throw new FileNotFoundException(relative) : Path.Combine(dir.FullName, relative);
    }
}

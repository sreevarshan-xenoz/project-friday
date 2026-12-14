using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetAgentsTests
{
    private static AgentRun Run(string id, string agent, string status, long started = 100, long? ended = null) =>
        new(id, agent, "C:\\work", Status: status, Started: started, Ended: ended,
            Pending: status == "waiting_for_you" ? new AgentPending("npm install x", "firewall held it") : null);

    [Fact]
    public void The_switch_is_the_Linux_one_listed_and_on_unless_it_is_in_the_off_list()
    {
        Assert.Equal("pet-agents", PetAgents.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetAgents.SwitchName);
        Assert.True(PetAgents.IsOn(new Dictionary<string, string>()));
        Assert.False(PetAgents.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-agents" }));
        Assert.True(PetAgents.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-speech" }));
    }

    [Fact]
    public void No_runs_and_finished_runs_show_no_badge()
    {
        Assert.Equal(PetAgentKind.None, PetAgents.Badge([]).Kind);
        var done = PetAgents.Badge([Run("r1", "claude", "done"), Run("r2", "opencode", "failed")]);
        Assert.Equal(PetAgentKind.None, done.Kind);
        Assert.Equal("", PetAgents.Face(done));
        // A queued follow-up has not started: it is not running.
        Assert.Equal(PetAgentKind.None, PetAgents.Badge([Run("r1", "claude", "queued")]).Kind);
    }

    [Fact]
    public void One_running_agent_has_a_quiet_badge_with_no_number()
    {
        var b = PetAgents.Badge([Run("r1", "claude", "running")]);
        Assert.Equal((PetAgentKind.Running, 1, "1 coding agent is running"), (b.Kind, b.Count, b.Name));
        Assert.Equal("", PetAgents.Face(b));
    }

    [Fact]
    public void Several_running_agents_are_counted()
    {
        var b = PetAgents.Badge([Run("r1", "claude", "running"), Run("r2", "opencode", "running"), Run("r3", "agy", "running"), Run("r4", "agy", "done")]);
        Assert.Equal((PetAgentKind.Running, 3, "3 coding agents are running"), (b.Kind, b.Count, b.Name));
        Assert.Equal("3", PetAgents.Face(b));
    }

    [Fact]
    public void One_that_needs_you_shows_a_bang_and_its_name_in_Linuxs_words()
    {
        var b = PetAgents.Badge([Run("r1", "claude", "waiting_for_you")]);
        Assert.Equal((PetAgentKind.Waiting, 1, "claude is waiting for you"), (b.Kind, b.Count, b.Name));
        Assert.Equal("!", PetAgents.Face(b));
    }

    [Fact]
    public void Several_that_need_you_are_counted_and_win_over_one_that_runs()
    {
        var b = PetAgents.Badge([Run("r1", "claude", "waiting_for_you"), Run("r2", "opencode", "waiting_for_you"), Run("r3", "agy", "running")]);
        Assert.Equal((PetAgentKind.Waiting, 2, "2 coding agents are waiting for you"), (b.Kind, b.Count, b.Name));
        Assert.Equal("2", PetAgents.Face(b));
        // Never wider than one digit.
        Assert.Equal("9", PetAgents.Face(new PetAgentBadge(PetAgentKind.Waiting, 14, "")));
    }

    [Fact]
    public void A_run_with_a_bad_id_is_not_counted()
    {
        Assert.Equal(PetAgentKind.None, PetAgents.Badge([Run("bad id", "claude", "waiting_for_you")]).Kind);
    }

    [Fact]
    public void A_name_is_one_short_clean_line()
    {
        Assert.Equal("An agent", PetAgents.Clean(null));
        Assert.Equal("An agent", PetAgents.Clean("  \n\t "));
        Assert.Equal("claude code", PetAgents.Clean("claude\n  code\u0007"));
        var cut = PetAgents.Clean(new string('x', 60));
        Assert.Equal(PetAgents.NameChars, cut.Length);
        Assert.Equal("claude is waiting for you", PetAgents.WaitingLine("claude"));
        Assert.Equal("opencode is done", PetAgents.EndedLine("opencode", failed: false));
        Assert.Equal("opencode stopped", PetAgents.EndedLine("opencode", failed: true));
    }

    [Fact]
    public void The_badge_is_not_drawn_with_the_switch_off_or_in_the_private_pose()
    {
        Assert.True(PetAgents.Shown(switchOn: true, privatePose: false));
        Assert.False(PetAgents.Shown(switchOn: false, privatePose: false));
        Assert.False(PetAgents.Shown(switchOn: true, privatePose: true));
    }

    [Fact]
    public void The_first_look_says_nothing_about_runs_that_had_ended_but_a_waiting_agent_is_said()
    {
        var watch = new PetAgentWatch();
        var first = watch.Update([Run("r1", "claude", "done", ended: 50), Run("r2", "opencode", "failed", ended: 60)]);
        Assert.Null(first.Line);
        var waiting = new PetAgentWatch().Update([Run("r1", "claude", "waiting_for_you")]);
        Assert.Equal("claude is waiting for you", waiting.Line);
        Assert.Equal(PetAgentKind.Waiting, waiting.Badge.Kind);
    }

    [Fact]
    public void A_waiting_agent_is_said_once_and_again_when_another_one_waits()
    {
        var watch = new PetAgentWatch();
        Assert.Equal("claude is waiting for you", watch.Update([Run("r1", "claude", "waiting_for_you")]).Line);
        Assert.Null(watch.Update([Run("r1", "claude", "waiting_for_you")]).Line);
        Assert.Equal("opencode is waiting for you", watch.Update([Run("r2", "opencode", "waiting_for_you", started: 200), Run("r1", "claude", "waiting_for_you", started: 100)]).Line);
        // After it answered and a new wait starts, it is said again.
        Assert.Null(watch.Update([Run("r2", "opencode", "running", started: 200)]).Line);
        Assert.Equal("opencode is waiting for you", watch.Update([Run("r2", "opencode", "waiting_for_you", started: 200)]).Line);
    }

    [Fact]
    public void A_run_that_ends_is_said_once_done_or_stopped()
    {
        var watch = new PetAgentWatch();
        Assert.Null(watch.Update([Run("r1", "opencode", "running")]).Line);
        var done = watch.Update([Run("r1", "opencode", "done", ended: 300)]);
        Assert.Equal("opencode is done", done.Line);
        Assert.Equal(PetAgentKind.None, done.Badge.Kind);
        Assert.Null(watch.Update([Run("r1", "opencode", "done", ended: 300)]).Line);
        Assert.Null(watch.Update([Run("r2", "claude", "running", started: 400)]).Line);
        Assert.Equal("claude stopped", watch.Update([Run("r2", "claude", "failed", started: 400, ended: 500)]).Line);
    }

    [Fact]
    public void A_run_seen_only_finished_and_one_that_waited_then_ended_are_told_apart()
    {
        var watch = new PetAgentWatch();
        // A run that appears already finished was never seen going: not news.
        Assert.Null(watch.Update([]).Line);
        Assert.Null(watch.Update([Run("r1", "claude", "done", ended: 10)]).Line);
        // One seen waiting that then ends is news.
        Assert.Equal("agy is waiting for you", watch.Update([Run("r2", "agy", "waiting_for_you", started: 20)]).Line);
        Assert.Equal("agy is done", watch.Update([Run("r2", "agy", "done", started: 20, ended: 30)]).Line);
    }

    [Fact]
    public void Several_ending_at_once_say_the_newest_and_a_reset_starts_over()
    {
        var watch = new PetAgentWatch();
        watch.Update([Run("r1", "claude", "running"), Run("r2", "agy", "running")]);
        Assert.Equal("agy is done", watch.Update([Run("r1", "claude", "done", ended: 100), Run("r2", "agy", "done", ended: 200)]).Line);
        watch.Reset();
        // After a reset the next look is a first look again.
        Assert.Null(watch.Update([Run("r3", "opencode", "done", ended: 300)]).Line);
    }
}

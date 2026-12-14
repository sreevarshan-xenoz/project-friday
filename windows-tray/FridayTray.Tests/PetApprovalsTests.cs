using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetApprovalsTests : IDisposable
{
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);
    private static readonly DateTime T0 = new(2026, 12, 14, 12, 0, 0, DateTimeKind.Utc);
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "friday-pet-approvals-" + Guid.NewGuid());

    public PetApprovalsTests() => Directory.CreateDirectory(_dir);

    public void Dispose() => Directory.Delete(_dir, recursive: true);

    private static AgentRun Run(string id, string step, long started = 100, string status = "waiting_for_you", string why = "firewall held it") =>
        new(id, "claude", "C:\\work", Status: status, Started: started, Pending: new AgentPending(step, why));

    [Fact]
    public void The_switch_is_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("pet-approvals", PetApprovals.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetApprovals.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(PetApprovals.IsOn(none, flagExists: false));
        Assert.True(PetApprovals.IsOn(none, flagExists: true));
        // The off list wins over the flag file.
        Assert.False(PetApprovals.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-approvals" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "pet-approvals"), PetApprovals.FlagFile(paths));
    }

    [Fact]
    public void Nothing_waiting_holds_nothing_and_one_or_many_queue_longest_waiting_first()
    {
        Assert.Empty(PetApprovals.Waiting([]));
        Assert.Empty(PetApprovals.Waiting([Run("r1", "npm install x", status: "running")]));
        var one = PetApprovals.Waiting([Run("r1", "npm install x")]);
        Assert.Single(one);
        Assert.Equal(("r1", "claude", "C:\\work", "npm install x", "firewall held it"), (one[0].RunId, one[0].Agent, one[0].Folder, one[0].Step, one[0].Why));
        var many = PetApprovals.Waiting([Run("r3", "c", started: 300), Run("r1", "a", started: 100), Run("r2", "b", started: 200)]);
        Assert.Equal(["r1", "r2", "r3"], many.Select(a => a.RunId));
    }

    [Fact]
    public void A_question_for_you_a_bad_id_or_an_empty_step_is_not_an_approval()
    {
        var question = Run("r1", "Which branch?", why: "has a question for you");
        Assert.True(question.IsQuestion);
        Assert.Empty(PetApprovals.Waiting([question, Run("bad id", "rm x"), Run("r2", "   ")]));
    }

    [Fact]
    public void Private_mode_panic_a_hidden_pet_and_the_switch_stop_it_holding()
    {
        Assert.True(PetApprovals.Holds(true, Clear, 1));
        Assert.False(PetApprovals.Holds(true, Clear, 0));
        Assert.False(PetApprovals.Holds(false, Clear, 1));
        Assert.False(PetApprovals.Holds(true, Clear with { Private = true }, 1));
        Assert.False(PetApprovals.Holds(true, Clear with { Panicked = true }, 1));
        Assert.False(PetApprovals.Holds(true, Clear with { FullScreen = true }, 1));
        Assert.False(PetApprovals.Holds(true, Clear with { Locked = true }, 1));
        Assert.False(PetApprovals.Holds(true, Clear with { Quiet = true }, 1));
        Assert.False(PetApprovals.Holds(true, Clear with { SwitchOn = false }, 1));
        // The private pose (pet-etiquette) keeps the pet on screen but never holds a question in it.
        Assert.False(PetApprovals.Holds(true, Clear with { Private = true }, 1));
    }

    [Fact]
    public void Yes_needs_the_card_open_armed_the_same_question_and_the_button_still_down()
    {
        Assert.True(PetApprovals.MayApprove(true, true, true, true, true));
        Assert.False(PetApprovals.MayApprove(false, true, true, true, true));
        Assert.False(PetApprovals.MayApprove(true, false, true, true, true));
        Assert.False(PetApprovals.MayApprove(true, true, false, true, true));
        Assert.False(PetApprovals.MayApprove(true, true, true, false, true));
        Assert.False(PetApprovals.MayApprove(true, true, true, true, false));
    }

    [Fact]
    public void The_hold_is_Shells_one_second_and_the_card_is_greyed_for_600_ms_first()
    {
        Assert.Equal(TimeSpan.FromMilliseconds(600), PetApprovals.ArmAfter);
        Assert.Equal(TimeSpan.FromMilliseconds(1000), PetApprovals.HoldFor);
    }

    [Theory]
    [InlineData("npm install left-pad", "Install or sudo")]
    [InlineData("winget install Git.Git", "Install or sudo")]
    [InlineData("sudo reboot", "Install or sudo")]
    [InlineData("C:\\Windows\\System32\\runas.exe /user:x cmd", "Install or sudo")]
    [InlineData("rm -rf build", "Delete or overwrite")]
    [InlineData("Remove-Item C:\\x -Recurse", "Delete or overwrite")]
    [InlineData("git reset --hard HEAD~1", "Delete or overwrite")]
    [InlineData("git push origin main", "Send as you")]
    [InlineData("curl -X POST https://example.com", "Send as you")]
    [InlineData("npm run build", "Asks first")]
    [InlineData("git status", "Asks first")]
    [InlineData("", "Asks first")]
    public void The_card_says_what_kind_of_step_it_is(string step, string kind) => Assert.Equal(kind, PetApprovals.Kind(step));

    [Fact]
    public void The_pet_shows_the_longest_waiting_one_and_counts_the_rest()
    {
        var held = new PetHeld();
        Assert.Null(held.Current);
        Assert.Equal(0, held.Behind);
        held.Update([Run("r2", "b", 200)], T0);
        Assert.Equal("r2", held.Current!.RunId);
        Assert.Equal(0, held.Behind);
        held.Update([Run("r2", "b", 200), Run("r1", "a", 100), Run("r3", "c", 300)], T0);
        Assert.Equal("r1", held.Current!.RunId);
        Assert.Equal(2, held.Behind);
        held.Update([Run("r2", "b", 200, status: "running")], T0);
        Assert.Null(held.Current);
    }

    [Fact]
    public void An_answer_is_claimed_once_and_the_next_in_line_comes_up()
    {
        var held = new PetHeld();
        held.Update([Run("r1", "a", 100), Run("r2", "b", 200)], T0);
        var first = held.Current!;
        Assert.True(held.Claim(first, T0));
        // A second press, a second card or a second tick cannot answer the same question again.
        Assert.False(held.Claim(first, T0));
        Assert.Equal("r2", held.Current!.RunId);
        Assert.Equal(0, held.Behind);
        // The file still says waiting a moment later: still hidden, still not claimable.
        held.Update([Run("r1", "a", 100), Run("r2", "b", 200)], T0.AddSeconds(2));
        Assert.Equal("r2", held.Current!.RunId);
        Assert.False(held.Claim(first, T0.AddSeconds(2)));
    }

    [Fact]
    public void A_claim_ends_when_the_run_moves_on_or_after_ten_seconds()
    {
        var held = new PetHeld();
        held.Update([Run("r1", "a")], T0);
        Assert.True(held.Claim(held.Current!, T0));
        // The daemon took the answer: the run is no longer waiting, and a later identical step is a new question.
        held.Update([Run("r1", "a", status: "running")], T0.AddSeconds(2));
        held.Update([Run("r1", "a")], T0.AddSeconds(3));
        Assert.Equal("r1", held.Current!.RunId);
        // Still waiting ten seconds after the answer (it was not taken): it shows again.
        Assert.True(held.Claim(held.Current!, T0.AddSeconds(3)));
        held.Update([Run("r1", "a")], T0.AddSeconds(14));
        Assert.Equal("r1", held.Current!.RunId);
    }

    [Fact]
    public void A_refused_answer_lets_the_question_show_again()
    {
        var held = new PetHeld();
        held.Update([Run("r1", "a")], T0);
        var q = held.Current!;
        Assert.True(held.Claim(q, T0));
        held.Release(q);
        held.Update([Run("r1", "a")], T0.AddSeconds(1));
        Assert.Equal("r1", held.Current!.RunId);
    }

    private void Write(string id, string step, string status = "waiting_for_you", string why = "firewall held it") =>
        File.WriteAllText(Path.Combine(_dir, id + ".json"),
            $$$"""{"id":"{{{id}}}","agent":"claude","folder":"C:\\work","status":"{{{status}}}","started":1,"pending":{"step":"{{{step}}}","why":"{{{why}}}"}}""");

    [Fact]
    public void Answering_checks_the_step_that_was_shown_and_writes_the_answer_the_prompt_window_writes()
    {
        Write("r1", "npm install a");
        var shown = PetApprovals.Waiting(AgentRuns.Load(_dir))[0];
        // The run moved on to another step while the card was open: nothing is written.
        Write("r1", "rm -rf b");
        Assert.False(AgentRuns.Answer(_dir, "r1", "allow", shown.Pending));
        Assert.False(File.Exists(Path.Combine(_dir, "r1.answer")));
        // Same step: the answer file is exactly what the prompt window's Allow writes.
        Write("r1", "npm install a");
        Assert.True(AgentRuns.Answer(_dir, "r1", "allow", shown.Pending));
        Assert.Equal("allow", File.ReadAllText(Path.Combine(_dir, "r1.answer")));
        // The plain call (the prompt window's) is unchanged.
        Assert.True(AgentRuns.Answer(_dir, "r1", "deny"));
        Assert.Equal("deny", File.ReadAllText(Path.Combine(_dir, "r1.answer")));
    }

    [Fact]
    public void An_answer_for_a_run_that_stopped_waiting_is_refused()
    {
        Write("r1", "npm install a", status: "running");
        Assert.False(AgentRuns.Answer(_dir, "r1", "allow", new AgentPending("npm install a", "firewall held it")));
        Assert.False(File.Exists(Path.Combine(_dir, "r1.answer")));
    }

    [Fact]
    public void Two_waiting_runs_are_answered_one_after_the_other_each_once()
    {
        Write("r1", "npm install a");
        Write("r2", "git push");
        var held = new PetHeld();
        held.Update(AgentRuns.Load(_dir), T0);
        var calls = 0;
        bool Press(PetApproval a, bool allow)
        {
            if (!held.Claim(a, T0))
                return false;
            calls++;
            return AgentRuns.Answer(_dir, a.RunId, allow ? "allow" : "deny", a.Pending);
        }
        var first = held.Current!;
        Assert.Equal(1, held.Behind);
        Assert.True(Press(first, allow: true));
        Assert.False(Press(first, allow: true));
        Assert.False(Press(first, allow: false));
        Assert.Equal(1, calls);
        Assert.Equal("allow", File.ReadAllText(Path.Combine(_dir, first.RunId + ".answer")));
        // The queue moved up: the second is shown and has no answer yet.
        var second = held.Current!;
        Assert.NotEqual(first.RunId, second.RunId);
        Assert.False(File.Exists(Path.Combine(_dir, second.RunId + ".answer")));
        Assert.True(Press(second, allow: false));
        Assert.Equal(2, calls);
        Assert.Equal("deny", File.ReadAllText(Path.Combine(_dir, second.RunId + ".answer")));
        Assert.Null(held.Current);
    }
}

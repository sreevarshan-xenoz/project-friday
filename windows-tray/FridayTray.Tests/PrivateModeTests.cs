using FridayTray.Core;
using Xunit;

public class PrivateModeTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "friday-private-" + Guid.NewGuid().ToString("N"));
    private string Env => Path.Combine(_dir, "friday.env");
    private string State => Path.Combine(_dir, "state.json");

    public PrivateModeTests() => Directory.CreateDirectory(_dir);

    public void Dispose()
    {
        try { Directory.Delete(_dir, true); } catch (IOException) { }
    }

    [Theory]
    [InlineData("1", true)]
    [InlineData("true", true)]
    [InlineData("TRUE", true)]
    [InlineData("True", true)]
    [InlineData("tRuE", true)]
    [InlineData("0", false)]
    [InlineData("yes", false)]
    [InlineData("", false)]
    [InlineData(null, false)]
    public void The_variable_is_one_or_true_in_any_case(string? value, bool expected)
    {
        Assert.Equal(expected, PrivateMode.On(value, Env, State));
    }

    [Theory]
    [InlineData("FRIDAY_PRIVATE=1", true)]
    [InlineData("FRIDAY_PRIVATE=true", true)]
    [InlineData("export FRIDAY_PRIVATE=true", true)]
    [InlineData("FRIDAY_PRIVATE=\"1\"", true)]
    [InlineData("FRIDAY_PRIVATE='true'", true)]
    [InlineData("FRIDAY_PRIVATE=TRUE # on", true)]
    [InlineData("  FRIDAY_PRIVATE = 1", true)]
    [InlineData("FRIDAY_PRIVATE=tRuE", true)]
    [InlineData("export  FRIDAY_PRIVATE=1", true)]
    [InlineData("FRIDAY_PRIVATE=\"1", true)]
    [InlineData("FRIDAY_PRIVATE=\"true\" # c", true)]
    [InlineData("FRIDAY_PRIVATE=\"1  ", true)]
    [InlineData("F R I D A Y_PRIVATE=1", false)]
    [InlineData("export\tFRIDAY_PRIVATE=1", false)]
    [InlineData("FRIDAY_PRIVATE=0", false)]
    [InlineData("# FRIDAY_PRIVATE=1", false)]
    [InlineData("FRIDAY_PRIVATE=1x", false)]
    [InlineData("OTHER_PRIVATE=1", false)]
    [InlineData("FRIDAY_PRIVATE=", false)]
    public void The_env_file_is_read_in_every_form_the_daemon_reads(string line, bool expected)
    {
        File.WriteAllText(Env, "OTHER=1\r\n" + line + "\r\n");
        Assert.Equal(expected, PrivateMode.On(null, Env, State));
    }

    [Theory]
    [InlineData("{\"private\": true}", true)]
    [InlineData("{\"private\": \"true\"}", true)]
    [InlineData("{\"private\": \"false\"}", true)]
    [InlineData("{\"private\": 1}", true)]
    [InlineData("{\"private\": false}", false)]
    [InlineData("{\"private\": null}", false)]
    [InlineData("{\"status\": \"running\"}", false)]
    [InlineData("{not json", true)]
    [InlineData("", true)]
    [InlineData("[1]", false)]
    public void The_state_file_fails_closed_when_it_cannot_be_understood(string json, bool expected)
    {
        File.WriteAllText(State, json);
        Assert.Equal(expected, PrivateMode.On(null, Env, State));
    }

    [Fact]
    public void Missing_files_mean_not_private()
    {
        Assert.False(PrivateMode.On(null, Env, State));
    }

    [Fact]
    public void A_file_that_exists_but_cannot_be_read_is_private()
    {
        File.WriteAllText(Env, "OTHER=1\n");
        File.WriteAllText(State, "{\"private\": false}");
        // Held open for exclusive use: the read fails (as for a locked or mid-write file).
        using (new FileStream(State, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            Assert.True(PrivateMode.On(null, Env, State));
        using (new FileStream(Env, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            Assert.True(PrivateMode.On(null, Env, State));
        Assert.False(PrivateMode.On(null, Env, State));
    }

    [Fact]
    public void An_install_reads_private_mode_from_its_own_files_and_a_corrupt_one_is_private()
    {
        // What the ring and the pet ask (through PrivateMode.On(Paths)).
        var paths = new Paths(Path.Combine(_dir, "local"), Path.Combine(_dir, "roaming"));
        Directory.CreateDirectory(Path.GetDirectoryName(paths.StateFile)!);
        Directory.CreateDirectory(Path.GetDirectoryName(paths.EnvFile)!);
        // The process's own FRIDAY_PRIVATE would decide it: not for this test.
        var before = Environment.GetEnvironmentVariable("FRIDAY_PRIVATE");
        Environment.SetEnvironmentVariable("FRIDAY_PRIVATE", null);
        try
        {
            Assert.False(PrivateMode.On(paths));
            File.WriteAllText(paths.StateFile, "{\"private\": false}");
            Assert.False(PrivateMode.On(paths));
            File.WriteAllText(paths.StateFile, "{not json");
            Assert.True(PrivateMode.On(paths));
            File.WriteAllText(paths.StateFile, "{\"private\": false}");
            File.WriteAllText(paths.EnvFile, "export FRIDAY_PRIVATE=true # on\n");
            Assert.True(PrivateMode.On(paths));
        }
        finally
        {
            Environment.SetEnvironmentVariable("FRIDAY_PRIVATE", before);
        }
    }

    private bool MarkerThere() => File.ReadAllText(Env).Contains("FRIDAY_PRIVATE=1");

    [Fact]
    public async Task Turning_it_on_writes_the_marker_first_then_cancels_then_restarts()
    {
        File.WriteAllText(Env, "KEEP=1\n");
        var steps = new List<string>();
        var turn = await PrivateMode.TurnAsync(Env, true,
            () =>
            {
                steps.Add("cancel:" + (MarkerThere() ? "marker-there" : "marker-missing"));
                return Task.CompletedTask;
            },
            () => steps.Add("restart:" + (MarkerThere() ? "marker-there" : "marker-missing")));
        Assert.Equal(PrivateTurnState.Done, turn.State);
        Assert.Equal(["cancel:marker-there", "restart:marker-there"], steps);
        Assert.Contains("KEEP=1", File.ReadAllText(Env));
        Assert.False(File.Exists(Env + ".tmp"), "the write was one rename");
        Assert.Equal(["cancel"], PrivateMode.CancelInFlightArgs(true)!);
    }

    [Fact]
    public async Task Turning_it_off_takes_the_marker_out_and_cancels_nothing()
    {
        File.WriteAllText(Env, "FRIDAY_PRIVATE=1\nKEEP=1\n");
        var steps = new List<string>();
        var turn = await PrivateMode.TurnAsync(Env, false, () => { steps.Add("cancel"); return Task.CompletedTask; }, () => steps.Add("restart"));
        Assert.Equal(PrivateTurnState.Done, turn.State);
        Assert.Equal(["restart"], steps);
        Assert.DoesNotContain("FRIDAY_PRIVATE", File.ReadAllText(Env));
        Assert.Contains("KEEP=1", File.ReadAllText(Env));
        Assert.Null(PrivateMode.CancelInFlightArgs(false));
    }

    [Fact]
    public async Task A_cancel_that_throws_does_not_stop_the_restart_and_the_marker_stays()
    {
        File.WriteAllText(Env, "KEEP=1\n");
        var restarted = false;
        var turn = await PrivateMode.TurnAsync(Env, true,
            () => throw new InvalidOperationException("friday-ctl is missing"),
            () => restarted = true);
        Assert.Equal(PrivateTurnState.Done, turn.State);
        Assert.True(restarted, "the restart ends what was running anyway");
        Assert.True(MarkerThere());
    }

    [Fact]
    public async Task A_failed_restart_when_turning_it_on_keeps_the_marker_and_says_cloud_asks_stay_blocked()
    {
        File.WriteAllText(Env, "KEEP=1\n");
        var turn = await PrivateMode.TurnAsync(Env, true, () => Task.CompletedTask,
            () => throw new IOException("the daemon would not start"));
        Assert.Equal(PrivateTurnState.SetupFailed, turn.State);
        Assert.True(MarkerThere(), "never quietly back to the cloud");
        var said = turn.Message(true);
        Assert.Contains("Private mode setup failed: the daemon would not start", said);
        Assert.Contains("Cloud asks stay blocked until you turn Private mode off", said);
        Assert.DoesNotContain("is off", said);
        Assert.DoesNotContain("recall", said, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public async Task A_failed_restart_when_turning_it_off_says_so()
    {
        File.WriteAllText(Env, "FRIDAY_PRIVATE=1\n");
        var turn = await PrivateMode.TurnAsync(Env, false, () => Task.CompletedTask, () => throw new IOException("busy"));
        Assert.Equal(PrivateTurnState.RestartFailed, turn.State);
        Assert.DoesNotContain("FRIDAY_PRIVATE", File.ReadAllText(Env));
        Assert.Contains("did not restart (busy)", turn.Message(false));
    }

    [Fact]
    public async Task A_marker_that_cannot_be_written_changes_nothing_and_does_not_restart()
    {
        // A folder where the file should be: the write cannot happen.
        Directory.CreateDirectory(Env);
        var restarted = false;
        var turn = await PrivateMode.TurnAsync(Env, true, () => Task.CompletedTask, () => restarted = true);
        Assert.Equal(PrivateTurnState.NotWritten, turn.State);
        Assert.False(restarted);
        Assert.Contains("was not changed", turn.Message(true));
    }

    [Fact]
    public async Task A_second_toggle_while_one_runs_is_ignored()
    {
        File.WriteAllText(Env, "KEEP=1\n");
        var inCancel = new TaskCompletionSource();
        var release = new TaskCompletionSource();
        var restarts = 0;
        var first = PrivateMode.TurnAsync(Env, true,
            async () =>
            {
                inCancel.SetResult();
                await release.Task;
            },
            () => restarts++);
        await inCancel.Task;
        // The first is waiting in its cancel; a second toggle (off) must change nothing.
        var second = await PrivateMode.TurnAsync(Env, false, () => Task.CompletedTask, () => restarts++);
        Assert.Equal(PrivateTurnState.Ignored, second.State);
        Assert.True(MarkerThere(), "the ignored toggle did not take the marker out");
        release.SetResult();
        Assert.Equal(PrivateTurnState.Done, (await first).State);
        Assert.Equal(1, restarts);
        // And it is free again afterwards.
        Assert.Equal(PrivateTurnState.Done, (await PrivateMode.TurnAsync(Env, false, () => Task.CompletedTask, () => { })).State);
    }

    [Fact]
    public void Turning_private_mode_on_also_asks_friday_ctl_to_keep_riff_local()
    {
        Assert.Equal(["riff", "keep-local"], PrivateMode.KeepRiffLocalArgs(true)!);
        Assert.Null(PrivateMode.KeepRiffLocalArgs(false));
    }
}

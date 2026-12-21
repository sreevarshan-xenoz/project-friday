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

    [Fact]
    public async Task Turning_it_on_writes_the_marker_first_then_cancels_then_restarts()
    {
        File.WriteAllText(Env, "KEEP=1\n");
        var steps = new List<string>();
        await PrivateMode.TurnAsync(Env, true,
            () =>
            {
                steps.Add("cancel:" + (File.ReadAllText(Env).Contains("FRIDAY_PRIVATE=1") ? "marker-there" : "marker-missing"));
                return Task.CompletedTask;
            },
            () => steps.Add("restart:" + (File.ReadAllText(Env).Contains("FRIDAY_PRIVATE=1") ? "marker-there" : "marker-missing")));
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
        await PrivateMode.TurnAsync(Env, false, () => { steps.Add("cancel"); return Task.CompletedTask; }, () => steps.Add("restart"));
        Assert.Equal(["restart"], steps);
        Assert.DoesNotContain("FRIDAY_PRIVATE", File.ReadAllText(Env));
        Assert.Contains("KEEP=1", File.ReadAllText(Env));
        Assert.Null(PrivateMode.CancelInFlightArgs(false));
    }

    [Fact]
    public void Turning_private_mode_on_also_asks_friday_ctl_to_keep_riff_local()
    {
        Assert.Equal(["riff", "keep-local"], PrivateMode.KeepRiffLocalArgs(true)!);
        Assert.Null(PrivateMode.KeepRiffLocalArgs(false));
    }
}

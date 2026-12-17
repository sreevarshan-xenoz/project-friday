using FridayTray.Core;
using Xunit;

public class PanicSwitchTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "friday-panic-" + Guid.NewGuid().ToString("N"));

    public PanicSwitchTests() => Directory.CreateDirectory(_dir);

    public void Dispose()
    {
        try { Directory.Delete(_dir, true); } catch (IOException) { }
    }

    private Paths P => Paths.FromEnvironment(_dir, _dir, _ => null);

    [Fact]
    public void Panic_is_the_marker_file_friday_ctl_writes_in_the_state_folder()
    {
        Assert.False(PanicSwitch.On(P));
        Directory.CreateDirectory(P.StateDir);
        File.WriteAllText(Path.Combine(P.StateDir, "panic"), "");
        Assert.True(PanicSwitch.On(P));
    }

    [Theory]
    [InlineData(true, true, false, PanicSwitch.Step.StopDaemon)]
    [InlineData(true, false, true, PanicSwitch.Step.None)]
    [InlineData(true, false, false, PanicSwitch.Step.None)]
    [InlineData(false, false, true, PanicSwitch.Step.StartDaemon)]
    [InlineData(false, false, false, PanicSwitch.Step.None)]
    [InlineData(false, true, false, PanicSwitch.Step.None)]
    public void The_tray_stops_the_daemon_while_panic_is_on_and_starts_it_only_if_panic_stopped_it(
        bool panic, bool running, bool stoppedByPanic, PanicSwitch.Step expected)
    {
        Assert.Equal(expected, PanicSwitch.Decide(panic, running, stoppedByPanic));
    }

    [Fact]
    public void Private_mode_written_for_the_tray_is_read_back_by_the_tray_and_friday_ctl_alike()
    {
        var path = P.EnvFile;
        Directory.CreateDirectory(P.ConfigDir);
        File.WriteAllText(path, "OPENAI_API_KEY=abc\nexport FRIDAY_PRIVATE=true\n");
        File.WriteAllText(path, AppSettings.WithPrivate(File.ReadAllText(path), true));
        Assert.Equal("OPENAI_API_KEY=abc\nFRIDAY_PRIVATE=1\n", File.ReadAllText(path));
        Assert.True(PrivateMode.On(null, path, P.StateFile));
        Assert.True(AppSettings.PrivateModeOn(EnvFile.Load(path)));

        File.WriteAllText(path, AppSettings.WithPrivate(File.ReadAllText(path), false));
        Assert.Equal("OPENAI_API_KEY=abc\n", File.ReadAllText(path));
        Assert.False(PrivateMode.On(null, path, P.StateFile));
    }

    [Fact]
    public void Turning_private_mode_off_removes_a_hand_written_export_line_too()
    {
        var off = AppSettings.WithPrivate("export FRIDAY_PRIVATE=true\nA=1\n", false);
        Assert.Equal("A=1\n", off);
    }
}

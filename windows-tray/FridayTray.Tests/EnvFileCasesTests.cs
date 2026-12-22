using System.Text;
using System.Text.Json.Nodes;
using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

/// <summary>
/// The friday.env reading cases the daemon's reader runs too (tests/fixtures/friday-env-cases.json,
/// services/intelligence/src/live_env.rs): the tray, which writes the file and shows the switches, and the
/// daemon, which obeys them, must read every case the same way, byte order mark included.
/// </summary>
public class EnvFileCasesTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "friday-envcases-" + Guid.NewGuid().ToString("N"));

    public EnvFileCasesTests() => Directory.CreateDirectory(_dir);

    public void Dispose()
    {
        try { Directory.Delete(_dir, true); } catch (IOException) { }
    }

    public static IEnumerable<object[]> Cases() =>
        JsonNode.Parse(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "friday-env-cases.json")))!.AsArray()
            .Select(c => new object[] { c!["name"]!.GetValue<string>() });

    private static JsonNode Case(string name) =>
        JsonNode.Parse(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "friday-env-cases.json")))!.AsArray()
            .First(c => c!["name"]!.GetValue<string>() == name)!;

    [Theory]
    [MemberData(nameof(Cases))]
    public void The_tray_reads_each_case_as_the_daemon_does(string name)
    {
        var c = Case(name);
        var paths = Paths.FromEnvironment(_dir, _dir, _ => null);
        Directory.CreateDirectory(Path.GetDirectoryName(paths.EnvFile)!);
        var bytes = (c["bom"]?.GetValue<bool>() == true ? new byte[] { 0xEF, 0xBB, 0xBF } : [])
            .Concat(new UTF8Encoding(false).GetBytes(c["text"]!.GetValue<string>())).ToArray();
        File.WriteAllBytes(paths.EnvFile, bytes);

        // The switch list: how the tray reads the file (File.ReadAllText drops a byte order mark).
        var env = EnvFile.Load(paths.EnvFile);
        var expected = c["features_off"]?.GetValue<string>();
        Assert.Equal(expected, env.TryGetValue(AppSettings.FeaturesOff, out var v) ? v : null);

        // Private mode: the tray's own reading of the same file (with FRIDAY_PRIVATE unset in the process).
        Assert.False(PrivateMode.IsOn(Environment.GetEnvironmentVariable("FRIDAY_PRIVATE")), "the test needs FRIDAY_PRIVATE unset");
        Assert.Equal(c["private"]!.GetValue<bool>(), PrivateMode.On(paths));
    }

    [Fact]
    public void A_file_with_nothing_left_is_never_written_empty()
    {
        // The last switch turned back on in an otherwise empty file: the daemon treats zero bytes as a cut-off
        // write, so the tray writes a comment line, which is a valid file with every switch on.
        var left = AppSettings.WithFeature(AppSettings.WithFeature("", "trace", false), "trace", true);
        Assert.Equal("", left);
        var written = EnvFile.ForWrite(left);
        Assert.NotEqual("", written);
        Assert.True(AppSettings.FeatureOn(EnvFile.Parse(written), "trace"));
        Assert.Equal("FRIDAY_NOTE=x\n", EnvFile.ForWrite("FRIDAY_NOTE=x\n"));
    }
}

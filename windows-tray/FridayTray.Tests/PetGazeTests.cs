using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetGazeTests
{
    private const double W = DesktopPet.Size;

    [Fact]
    public void The_switch_is_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("pet-gaze", PetGaze.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetGaze.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(PetGaze.IsOn(none, flagExists: false));
        Assert.True(PetGaze.IsOn(none, flagExists: true));
        // The off list wins over the flag file.
        Assert.False(PetGaze.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-gaze" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "pet-gaze"), PetGaze.FlagFile(paths));
    }

    [Fact]
    public void A_pointer_in_the_middle_is_straight_ahead()
    {
        Assert.Equal(0, PetGaze.Lean(W / 2, W));
        // A tenth of the half width either side is still straight ahead; just outside it is the first degree.
        Assert.Equal(0, PetGaze.Lean(W / 2 + 0.09 * W / 2, W));
        Assert.Equal(0, PetGaze.Lean(W / 2 - 0.09 * W / 2, W));
        Assert.Equal(1, PetGaze.Lean(W / 2 + 0.11 * W / 2, W));
        Assert.Equal(-1, PetGaze.Lean(W / 2 - 0.11 * W / 2, W));
    }

    [Fact]
    public void It_leans_toward_the_side_the_pointer_is_on_and_no_further_than_seven_degrees()
    {
        Assert.True(PetGaze.Lean(W * 0.8, W) > 0);
        Assert.True(PetGaze.Lean(W * 0.2, W) < 0);
        // The full lean from 60% of the half width outward, and the edges of the square and beyond never exceed it.
        Assert.Equal(PetGaze.MaxDegrees, PetGaze.Lean(W / 2 + 0.61 * W / 2, W));
        Assert.Equal(PetGaze.MaxDegrees, PetGaze.Lean(W, W));
        Assert.Equal(-PetGaze.MaxDegrees, PetGaze.Lean(0, W));
        Assert.Equal(PetGaze.MaxDegrees, PetGaze.Lean(W * 5, W));
        Assert.Equal(-PetGaze.MaxDegrees, PetGaze.Lean(-W * 5, W));
        Assert.Equal(7, PetGaze.MaxDegrees);
    }

    [Fact]
    public void The_lean_grows_with_the_distance_and_is_the_same_either_side()
    {
        var last = 0;
        for (double x = W / 2; x <= W; x += 1)
        {
            var d = PetGaze.Lean(x, W);
            Assert.True(d >= last, $"x={x}");
            last = d;
            Assert.Equal(-d, PetGaze.Lean(W - x, W));
        }
        // At most fifteen distinct whole-degree values: the picture is redrawn at most that many ways.
        var seen = new HashSet<int>();
        for (double x = -20; x <= W + 20; x += 0.25)
            seen.Add(PetGaze.Lean(x, W));
        Assert.Equal(15, seen.Count);
    }

    [Fact]
    public void Nothing_that_is_not_a_number_leans()
    {
        Assert.Equal(0, PetGaze.Lean(double.NaN, W));
        Assert.Equal(0, PetGaze.Lean(10, 0));
        Assert.Equal(0, PetGaze.Lean(10, double.NaN));
        Assert.Equal(0, PetGaze.Lean(10, -5));
    }

    [Fact]
    public void Only_a_pet_sitting_awake_leans()
    {
        var cell = PetLiving.Std;
        PetLook Look(string sheet, bool baby = false, int frame = 0) => new(sheet, cell, false, false, frame, false, baby, false, 1, 100, null);
        Assert.True(PetGaze.Sits(Look("idle")));
        Assert.True(PetGaze.Sits(Look("think")));
        Assert.True(PetGaze.Sits(Look("happy")));
        Assert.True(PetGaze.Sits(Look("baby/idle", baby: true)));
        foreach (var moving in new[] { "walk", "dance", "stretch", "play", "sleep" })
            Assert.False(PetGaze.Sits(Look(moving)), moving);
        // A baby asleep (its eyes-closed frame) does not.
        Assert.False(PetGaze.Sits(Look("baby/idle", baby: true, frame: PetLiving.BabyClosed)));
    }

    [Fact]
    public void It_may_lean_only_with_the_switch_and_animations_on_and_nothing_in_the_way()
    {
        bool May(bool on = true, bool motion = true, bool priv = false, bool egg = false, bool holding = false, bool listening = false, bool pressed = false, bool sits = true) =>
            PetGaze.May(on, motion, priv, egg, holding, listening, pressed, sits);
        Assert.True(May());
        Assert.False(May(on: false));
        Assert.False(May(motion: false));
        Assert.False(May(priv: true));
        Assert.False(May(egg: true));
        Assert.False(May(holding: true));
        Assert.False(May(listening: true));
        Assert.False(May(pressed: true));
        Assert.False(May(sits: false));
    }

    private static string RepoFile(params string[] parts)
    {
        for (var dir = new DirectoryInfo(AppContext.BaseDirectory); dir is not null; dir = dir.Parent)
        {
            if (File.Exists(Path.Combine(dir.FullName, "AGENTS.md")) && Directory.Exists(Path.Combine(dir.FullName, "packaging", "linux", "shell")))
                return Path.Combine([dir.FullName, .. parts]);
        }
        throw new InvalidOperationException("the repository root was not found above " + AppContext.BaseDirectory);
    }

    [Fact]
    public void The_numbers_are_FRIDAY_Shells()
    {
        var qml = File.ReadAllText(RepoFile("packaging", "linux", "friday-link", "PetGaze.qml"));
        Assert.Contains("if (!(Math.abs(d) >= " + PetGaze.DeadZone.ToString(System.Globalization.CultureInfo.InvariantCulture) + ")) return 0;", qml);
        Assert.Contains("Math.round(Math.min(1, Math.abs(d) / " + PetGaze.FullAt.ToString(System.Globalization.CultureInfo.InvariantCulture) + ") * " + PetGaze.MaxDegrees + ")", qml);
        Assert.Contains("return d < 0 ? -deg : deg;", qml);
        // The ease is Shell's Theme.fast.
        Assert.Contains("readonly property int fast: motion ? " + PetGaze.EaseMs + " : 0", File.ReadAllText(RepoFile("packaging", "linux", "shell", "common", "Theme.qml")));
    }
}

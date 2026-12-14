using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetChoiceTests
{
    private static Dictionary<string, string> Env(string? pet) =>
        pet is null ? new() : new() { [PetChoice.EnvKey] = pet };

    [Fact]
    public void Cookie_is_the_pet_until_another_is_picked()
    {
        Assert.Equal("cookie", PetChoice.Pick(Env(null)));
        Assert.Equal("cookie", PetChoice.Pick(Env("cookie")));
        Assert.Equal("cookie", PetChoice.Pick(Env("")));
    }

    [Theory]
    [InlineData("ferro")]
    [InlineData("iris")]
    [InlineData("bolt")]
    [InlineData("kiri")]
    [InlineData("nox")]
    public void Each_of_the_other_five_can_be_picked(string name)
    {
        Assert.Equal(name, PetChoice.Pick(Env(name)));
        // Case and stray spaces do not matter.
        Assert.Equal(name, PetChoice.Pick(Env("  " + name.ToUpperInvariant() + " ")));
    }

    [Theory]
    [InlineData("mote")]
    [InlineData("rex")]
    [InlineData("../iris")]
    [InlineData("iris,nox")]
    [InlineData("cookie/baby")]
    public void A_name_nobody_knows_is_Cookie(string name)
    {
        // Shell's added pets (pet-packs) are not on Windows; the old name Mote is Cookie, as `friday shell pet mote` makes it.
        Assert.Equal("cookie", PetChoice.Pick(Env(name)));
    }

    [Fact]
    public void Off_is_a_pick_too_and_hides_the_pet()
    {
        Assert.Equal("off", PetChoice.Pick(Env("off")));
        Assert.Equal("off", PetChoice.Pick(Env(" Off ")));
    }

    [Fact]
    public void The_pets_and_what_Settings_offers_are_Shells_in_Shells_order()
    {
        // packaging/linux/shell/common/Config.qml: builtInPets, and the Control drawer's model: ["off"].concat(Config.pets).
        Assert.Equal(["cookie", "ferro", "iris", "bolt", "kiri", "nox"], PetChoice.Pets);
        Assert.Equal(["off", "cookie", "ferro", "iris", "bolt", "kiri", "nox"], PetChoice.Choices);
        Assert.Equal("Cookie", PetChoice.Label("cookie"));
        Assert.Equal("Off", PetChoice.Label("off"));
    }

    [Fact]
    public void Picking_writes_one_line_and_keeps_the_others()
    {
        var env = "FRIDAY_PALETTE=ember\nFRIDAY_FEATURES_OFF=pet-speech\n";
        var iris = PetChoice.WithPick(env, "iris");
        Assert.Equal("iris", PetChoice.Pick(EnvFile.Parse(iris)));
        Assert.Equal("ember", EnvFile.Parse(iris)["FRIDAY_PALETTE"]);
        Assert.Equal("pet-speech", EnvFile.Parse(iris)["FRIDAY_FEATURES_OFF"]);
        Assert.Equal(1, iris.Split('\n').Count(l => l.StartsWith("FRIDAY_PET=")));
        // Another pick replaces it; Cookie, the default, removes the line.
        var nox = PetChoice.WithPick(iris, "nox");
        Assert.Equal("nox", PetChoice.Pick(EnvFile.Parse(nox)));
        Assert.Equal(1, nox.Split('\n').Count(l => l.StartsWith("FRIDAY_PET=")));
        var cookie = PetChoice.WithPick(nox, "cookie");
        Assert.DoesNotContain("FRIDAY_PET", cookie);
        Assert.Equal("ember", EnvFile.Parse(cookie)["FRIDAY_PALETTE"]);
        Assert.Equal("off", PetChoice.Pick(EnvFile.Parse(PetChoice.WithPick(cookie, "off"))));
        // A name that is not a choice writes nothing.
        Assert.DoesNotContain("FRIDAY_PET", PetChoice.WithPick(env, "rex"));
    }

    [Fact]
    public void Only_Cookie_lives()
    {
        Assert.True(PetChoice.CanLive("cookie"));
        foreach (var p in PetChoice.Pets.Where(p => p != "cookie"))
            Assert.False(PetChoice.CanLive(p));
        Assert.False(PetChoice.CanLive("off"));
    }

    [Fact]
    public void The_private_pose_shuts_the_eyes_on_each_pets_own_frame()
    {
        // FRIDAY Shell's closedFrame: { cookie: 20, ferro: 13, bolt: 8 }; the pets without one show the first frame.
        Assert.Equal(20, PetChoice.ClosedFrame("cookie"));
        Assert.Equal(13, PetChoice.ClosedFrame("ferro"));
        Assert.Equal(8, PetChoice.ClosedFrame("bolt"));
        Assert.Equal(0, PetChoice.ClosedFrame("iris"));
        Assert.Equal(0, PetChoice.ClosedFrame("kiri"));
        Assert.Equal(0, PetChoice.ClosedFrame("nox"));
        Assert.Equal(13, PetEtiquette.Look(baby: false, flip: false, "ferro").Frame);
        Assert.Equal(PetEtiquette.ClosedFrame, PetEtiquette.Look(baby: false, flip: false).Frame);
        // The sheet and the plain 160 px cell are the same for every pet.
        var look = PetEtiquette.Look(baby: false, flip: false, "bolt");
        Assert.Equal("idle", look.Sheet);
        Assert.Equal(PetLiving.Std, look.Cell);
        Assert.False(look.Playing);
    }

    [Fact]
    public void Sheets_are_read_from_the_pets_own_folder_inside_the_exe()
    {
        Assert.EndsWith("/Fluent/Pets/iris/think.png", PetChoice.Resource("iris", "think"));
        Assert.Equal("think", DesktopPet.Sheet(PetPose.Think));
    }

    private static string RepoRoot()
    {
        for (var dir = new DirectoryInfo(AppContext.BaseDirectory); dir is not null; dir = dir.Parent)
        {
            if (File.Exists(Path.Combine(dir.FullName, "AGENTS.md")) && Directory.Exists(Path.Combine(dir.FullName, "packaging", "linux", "shell", "pets")))
                return dir.FullName;
        }
        throw new InvalidOperationException("the repository root was not found above " + AppContext.BaseDirectory);
    }

    private static (int Width, int Height) PngSize(string file)
    {
        var head = File.ReadAllBytes(file).AsSpan(0, 24).ToArray();
        Assert.Equal(new byte[] { 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A }, head[..8]);
        int Be(int at) => (head[at] << 24) | (head[at + 1] << 16) | (head[at + 2] << 8) | head[at + 3];
        return (Be(16), Be(20));
    }

    [Theory]
    [InlineData("ferro")]
    [InlineData("iris")]
    [InlineData("bolt")]
    [InlineData("kiri")]
    [InlineData("nox")]
    public void The_five_pets_sheets_are_Shells_files_and_are_8_by_6_frames_of_160_px(string pet)
    {
        var root = RepoRoot();
        foreach (var sheet in new[] { "idle", "think", "happy" })
        {
            var mine = Path.Combine(root, "windows-tray", "FridayTray", "Fluent", "Pets", pet, sheet + ".png");
            var shells = Path.Combine(root, "packaging", "linux", "shell", "pets", pet, sheet + ".png");
            Assert.True(File.Exists(mine), mine);
            Assert.Equal(File.ReadAllBytes(shells), File.ReadAllBytes(mine));
            // The same grid as Cookie's first three: 8 columns, 6 rows, 160 px a frame (Shell's std cell for every pet but a living Cookie).
            Assert.Equal((DesktopPet.Columns * PetLiving.Std.W, DesktopPet.Rows * PetLiving.Std.H), PngSize(mine));
        }
        // And nothing else is in the folder: no art of its own.
        Assert.Equal(new[] { "happy.png", "idle.png", "think.png" },
            Directory.GetFiles(Path.Combine(root, "windows-tray", "FridayTray", "Fluent", "Pets", pet)).Select(f => Path.GetFileName(f)).Order().ToArray());
    }
}

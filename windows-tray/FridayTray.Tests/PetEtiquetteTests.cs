using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetEtiquetteTests
{
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);
    private static readonly PetSurroundings Priv = Clear with { Private = true };

    [Fact]
    public void The_switch_is_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("pet-etiquette", PetEtiquette.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetEtiquette.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(PetEtiquette.IsOn(none, flagExists: false));
        Assert.True(PetEtiquette.IsOn(none, flagExists: true));
        Assert.False(PetEtiquette.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-etiquette" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "pet-etiquette"), PetEtiquette.FlagFile(paths));
    }

    [Fact]
    public void Without_the_switch_the_pet_still_steps_aside_in_private_mode()
    {
        Assert.False(PetEtiquette.PrivatePose(Priv, switchOn: false));
        Assert.False(DesktopPet.Visible(Priv));
        Assert.False(DesktopPet.Visible(Priv, privatePose: PetEtiquette.PrivatePose(Priv, false)));
    }

    [Fact]
    public void With_the_switch_private_mode_shows_the_pose_and_the_pet_stays()
    {
        Assert.True(PetEtiquette.PrivatePose(Priv, switchOn: true));
        Assert.True(DesktopPet.Visible(Priv, privatePose: true));
        // Not private: no pose, an ordinary pet.
        Assert.False(PetEtiquette.PrivatePose(Clear, switchOn: true));
        Assert.True(DesktopPet.Visible(Clear, privatePose: false));
    }

    [Fact]
    public void Panic_a_full_screen_app_the_lock_screen_being_sent_away_and_the_pet_switch_still_hide_it()
    {
        Assert.False(PetEtiquette.PrivatePose(Priv with { Panicked = true }, true));
        Assert.False(PetEtiquette.PrivatePose(Priv with { FullScreen = true }, true));
        Assert.False(PetEtiquette.PrivatePose(Priv with { Locked = true }, true));
        Assert.False(PetEtiquette.PrivatePose(Priv with { Quiet = true }, true));
        Assert.False(PetEtiquette.PrivatePose(Priv with { SwitchOn = false }, true));
        Assert.False(DesktopPet.Visible(Priv with { Panicked = true }, privatePose: true));
    }

    [Fact]
    public void The_pose_is_inert_whatever_the_other_switches_say()
    {
        // Calm (the life rules) is false in private mode with or without the pose: nothing starts.
        Assert.False(PetLiving.Calm(Priv, cardOpen: false, listening: false, dragging: false));
        // A talk is refused in private mode (the pose does not change that), and nothing is held.
        Assert.Equal(PetHoldEnd.Private, PetBubble.Blocker(Priv, bubbleOn: true));
        Assert.False(PetApprovals.Holds(true, Priv, 3));
    }

    [Fact]
    public void The_pose_is_Cookies_shut_eyed_frame_faint_and_a_baby_has_its_own()
    {
        var teen = PetEtiquette.Look(baby: false, flip: false);
        Assert.Equal(("idle", 20, 0.55, false, false), (teen.Sheet, teen.Frame, teen.Opacity, teen.Playing, teen.Scarf));
        Assert.Equal(PetLiving.Std, teen.Cell);
        var baby = PetEtiquette.Look(baby: true, flip: true);
        Assert.Equal(("baby/idle", 44, true, true, false), (baby.Sheet, baby.Frame, baby.Baby, baby.Flip, baby.Playing));
        Assert.Equal(PetLiving.Cell("baby/idle"), baby.Cell);
        Assert.Null(baby.WalkTo);
        Assert.Equal("Private mode is on", PetEtiquette.LockName);
    }
}

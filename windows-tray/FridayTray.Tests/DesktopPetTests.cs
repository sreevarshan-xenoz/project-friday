using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class DesktopPetTests
{
    private static readonly PetBox Screen = new(0, 0, 1920, 1040);
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);

    [Fact]
    public void The_switch_is_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Contains(AppSettings.Features, f => f.Name == DesktopPet.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(DesktopPet.IsOn(none, flagExists: false));
        Assert.True(DesktopPet.IsOn(none, flagExists: true));
        // The off list wins over the flag file, as on Linux.
        Assert.False(DesktopPet.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "desktop-pet" }, flagExists: true));
    }

    [Fact]
    public void Its_files_sit_in_the_config_and_state_folders()
    {
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "desktop-pet"), DesktopPet.FlagFile(paths));
        Assert.Equal(Path.Combine(paths.ConfigDir, "desktop-pet-position"), DesktopPet.PositionFile(paths));
        Assert.Equal(Path.Combine(paths.StateDir, "panic"), DesktopPet.PanicFile(paths));
    }

    [Fact]
    public void Idle_until_FRIDAY_works_then_thinks()
    {
        var mood = new PetMood();
        var t = new DateTime(2026, 12, 13, 9, 0, 0, DateTimeKind.Utc);
        Assert.Equal(PetPose.Idle, mood.Update(busy: false, t));
        Assert.Equal(PetPose.Think, mood.Update(busy: true, t));
        Assert.Equal(PetPose.Think, mood.Update(busy: true, t.AddMinutes(5)));
    }

    [Fact]
    public void A_finished_answer_cheers_for_one_play_of_the_sheet_then_idles()
    {
        var mood = new PetMood();
        var t = new DateTime(2026, 12, 13, 9, 0, 0, DateTimeKind.Utc);
        mood.Update(busy: true, t);
        Assert.Equal(PetPose.Happy, mood.Update(busy: false, t.AddSeconds(2)));
        Assert.Equal(PetPose.Happy, mood.Update(busy: false, t.AddSeconds(2) + PetMood.Cheer - TimeSpan.FromMilliseconds(1)));
        Assert.Equal(PetPose.Idle, mood.Update(busy: false, t.AddSeconds(2) + PetMood.Cheer));
        Assert.Equal(TimeSpan.FromSeconds(6), PetMood.Cheer);
    }

    [Fact]
    public void A_failed_ask_does_not_cheer_and_a_new_one_cuts_the_cheer_short()
    {
        var mood = new PetMood();
        var t = new DateTime(2026, 12, 13, 9, 0, 0, DateTimeKind.Utc);
        mood.Update(busy: true, t);
        Assert.Equal(PetPose.Idle, mood.Update(busy: false, t.AddSeconds(1), failed: true));
        mood.Update(busy: true, t.AddSeconds(2));
        Assert.Equal(PetPose.Happy, mood.Update(busy: false, t.AddSeconds(3)));
        Assert.Equal(PetPose.Think, mood.Update(busy: true, t.AddSeconds(4)));
        Assert.Equal(PetPose.Idle, mood.Update(busy: false, t.AddSeconds(5), failed: true));
    }

    [Fact]
    public void Each_pose_has_its_sheet_and_frames_walk_the_eight_by_six_grid()
    {
        Assert.Equal("idle", DesktopPet.Sheet(PetPose.Idle));
        Assert.Equal("think", DesktopPet.Sheet(PetPose.Think));
        Assert.Equal("happy", DesktopPet.Sheet(PetPose.Happy));
        Assert.Equal((0.0, 0.0, 0.125, 1.0 / 6), DesktopPet.Frame(0));
        Assert.Equal((7.0 / 8, 0.0, 0.125, 1.0 / 6), DesktopPet.Frame(7));
        Assert.Equal((0.0, 1.0 / 6, 0.125, 1.0 / 6), DesktopPet.Frame(8));
        Assert.Equal((7.0 / 8, 5.0 / 6, 0.125, 1.0 / 6), DesktopPet.Frame(47));
        Assert.Equal(DesktopPet.Frame(47), DesktopPet.Frame(900));
        Assert.Equal(DesktopPet.Frame(0), DesktopPet.Frame(-3));
    }

    [Fact]
    public void It_shows_only_when_the_switch_is_on_and_nothing_asks_it_to_step_aside()
    {
        Assert.True(DesktopPet.Visible(Clear));
        Assert.False(DesktopPet.Visible(Clear with { SwitchOn = false }));
        Assert.False(DesktopPet.Visible(Clear with { Private = true }));
        Assert.False(DesktopPet.Visible(Clear with { Panicked = true }));
        Assert.False(DesktopPet.Visible(Clear with { FullScreen = true }));
        Assert.False(DesktopPet.Visible(Clear with { Locked = true }));
        Assert.False(DesktopPet.Visible(Clear with { Quiet = true }));
    }

    [Theory]
    [InlineData(1, false, true)]
    [InlineData(2, true, false)]
    [InlineData(3, true, false)]
    [InlineData(4, true, false)]
    [InlineData(5, false, false)]
    [InlineData(6, false, false)]
    [InlineData(7, true, false)]
    public void Windows_notification_states_say_full_screen_or_locked(int state, bool fullScreen, bool locked)
    {
        Assert.Equal(fullScreen, DesktopPet.FullScreen(state));
        Assert.Equal(locked, DesktopPet.Locked(state));
    }

    [Fact]
    public void Unplaced_it_sits_in_the_bottom_right_corner_of_the_work_area()
    {
        var box = DesktopPet.Place(null, [Screen], Screen);
        Assert.Equal(1920 - DesktopPet.Size - DesktopPet.Margin, box.Left);
        Assert.Equal(1040 - DesktopPet.Size - DesktopPet.Margin, box.Top);
        Assert.Equal(DesktopPet.Size, box.Width);
    }

    [Fact]
    public void A_saved_spot_on_a_screen_is_kept()
    {
        var box = DesktopPet.Place((300, 200), [Screen], Screen);
        Assert.Equal((300.0, 200.0), (box.Left, box.Top));
    }

    [Fact]
    public void A_spot_half_off_the_edge_is_pulled_back_whole()
    {
        var box = DesktopPet.Place((1900, 1030), [Screen], Screen);
        Assert.Equal(1920 - DesktopPet.Size, box.Left);
        Assert.Equal(1040 - DesktopPet.Size, box.Top);
        var top = DesktopPet.Place((-40, -40 + 20), [Screen], Screen);
        Assert.Equal((0.0, 0.0), (top.Left, top.Top));
    }

    [Fact]
    public void A_spot_on_a_second_screen_stays_there_and_a_vanished_screen_sends_it_home()
    {
        var second = new PetBox(1920, 0, 1280, 1024);
        var both = new[] { Screen, second };
        var kept = DesktopPet.Place((2500, 400), both, Screen);
        Assert.Equal((2500.0, 400.0), (kept.Left, kept.Top));
        // The second monitor was unplugged.
        var home = DesktopPet.Place((2500, 400), [Screen], Screen);
        Assert.Equal(1920 - DesktopPet.Size - DesktopPet.Margin, home.Left);
        Assert.Equal(1040 - DesktopPet.Size - DesktopPet.Margin, home.Top);
    }

    [Fact]
    public void A_screen_smaller_than_the_pet_does_not_throw()
    {
        var tiny = new PetBox(0, 0, 50, 50);
        var box = DesktopPet.Place((10, 10), [tiny], tiny);
        Assert.Equal((0.0, 0.0), (box.Left, box.Top));
    }

    [Fact]
    public void The_position_round_trips_and_bad_text_is_nothing()
    {
        Assert.Equal("1700,900", DesktopPet.FormatPosition(1700.4, 899.6));
        Assert.Equal((1700.0, 900.0), DesktopPet.ParsePosition("1700,900"));
        Assert.Equal((-20.0, 5.0), DesktopPet.ParsePosition(" -20 , 5\n"));
        Assert.Null(DesktopPet.ParsePosition(null));
        Assert.Null(DesktopPet.ParsePosition(""));
        Assert.Null(DesktopPet.ParsePosition("12"));
        Assert.Null(DesktopPet.ParsePosition("a,b"));
        Assert.Null(DesktopPet.ParsePosition("1,2,3"));
        Assert.Null(DesktopPet.ParsePosition("NaN,1"));
    }
}

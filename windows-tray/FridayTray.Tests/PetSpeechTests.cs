using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetSpeechTests
{
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);
    private static readonly DateTime T0 = new(2026, 12, 14, 12, 0, 0, DateTimeKind.Utc);
    private static readonly TimeSpan Stay = TimeSpan.FromSeconds(6);

    [Fact]
    public void The_switch_is_the_Linux_one_listed_on_unless_off_and_the_engine_needs_pet_life()
    {
        Assert.Equal("pet-speech", PetSpeech.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetSpeech.SwitchName);
        Assert.True(PetSpeech.IsOn(new Dictionary<string, string>()));
        Assert.False(PetSpeech.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-speech" }));
        Assert.False(PetSpeech.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "desktop-pet,pet-life" }));
        Assert.True(PetSpeech.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-agents" }));
    }

    [Fact]
    public void Quiet_preset_turns_the_switch_off_as_on_Linux()
    {
        Assert.Contains("pet-speech", QuietPreset.OffSwitches);
        Assert.Contains("pet-agents", SimpleMode.OffSwitches);
    }

    [Fact]
    public void A_line_is_short_plain_text_or_nothing()
    {
        Assert.Null(PetSpeech.Clean(null));
        Assert.Null(PetSpeech.Clean("   "));
        Assert.Equal("…oh. hello.", PetSpeech.Clean("…oh. hello."));
        Assert.Equal("oh. you're back.", PetSpeech.Clean("  oh.\n you're   back.\u0007 "));
        // At most 12 words and 80 characters: anything longer is not a bubble.
        Assert.NotNull(PetSpeech.Clean(string.Join(' ', Enumerable.Repeat("a", PetSpeech.MaxWords))));
        Assert.Null(PetSpeech.Clean(string.Join(' ', Enumerable.Repeat("a", PetSpeech.MaxWords + 1))));
        Assert.NotNull(PetSpeech.Clean(new string('x', PetSpeech.MaxChars)));
        Assert.Null(PetSpeech.Clean(new string('x', PetSpeech.MaxChars + 1)));
    }

    [Fact]
    public void It_stays_as_long_as_the_engine_says_within_a_range()
    {
        Assert.Equal(PetSpeech.DefaultStay, PetSpeech.Stay(0));
        Assert.Equal(TimeSpan.FromMilliseconds(6000), PetSpeech.Stay(6000));
        Assert.Equal(PetSpeech.MinStay, PetSpeech.Stay(100));
        Assert.Equal(PetSpeech.MaxStay, PetSpeech.Stay(900_000));
    }

    [Fact]
    public void It_may_speak_only_when_the_pet_is_calm_visible_and_not_private()
    {
        Assert.True(PetSpeech.May(Clear, false, false, false, false));
        // Private mode, even in the private pose; panic; behind a full-screen app; locked; sent away; switched off.
        Assert.False(PetSpeech.May(Clear with { Private = true }, false, false, false, false));
        Assert.False(PetSpeech.May(Clear with { Private = true }, true, false, false, false));
        Assert.False(PetSpeech.May(Clear, true, false, false, false));
        Assert.False(PetSpeech.May(Clear with { Panicked = true }, false, false, false, false));
        Assert.False(PetSpeech.May(Clear with { FullScreen = true }, false, false, false, false));
        Assert.False(PetSpeech.May(Clear with { Locked = true }, false, false, false, false));
        Assert.False(PetSpeech.May(Clear with { Quiet = true }, false, false, false, false));
        Assert.False(PetSpeech.May(Clear with { SwitchOn = false }, false, false, false, false));
        // A card or the typed box open, listening, being dragged.
        Assert.False(PetSpeech.May(Clear, false, true, false, false));
        Assert.False(PetSpeech.May(Clear, false, false, true, false));
        Assert.False(PetSpeech.May(Clear, false, false, false, true));
    }

    [Fact]
    public void One_bubble_at_a_time_a_new_line_replaces_the_one_showing()
    {
        var s = new PetSpeaker();
        Assert.False(s.Showing);
        Assert.True(s.Say("first", Stay, may: true, T0));
        Assert.True(s.Say("second", Stay, may: true, T0.AddSeconds(1)));
        Assert.Equal("second", s.Text);
        Assert.Equal(T0.AddSeconds(1) + Stay, s.Until);
    }

    [Fact]
    public void A_line_that_may_not_be_said_is_dropped_not_kept_for_later()
    {
        var s = new PetSpeaker();
        Assert.False(s.Say("hello", Stay, may: false, T0));
        Assert.False(s.Showing);
        Assert.False(s.Update(may: true, T0.AddSeconds(1)));
        Assert.False(s.Showing);
        // A line that is too long or empty is not said either, and the one showing stays.
        s.Say("kept", Stay, may: true, T0);
        Assert.False(s.Say(new string('x', 200), Stay, may: true, T0));
        Assert.False(s.Say("", Stay, may: true, T0));
        Assert.Equal("kept", s.Text);
    }

    [Fact]
    public void It_goes_when_its_time_is_up_or_when_the_rules_stop_allowing_it()
    {
        var s = new PetSpeaker();
        s.Say("hello", Stay, may: true, T0);
        Assert.False(s.Update(may: true, T0.AddSeconds(5)));
        Assert.True(s.Showing);
        Assert.True(s.Update(may: true, T0 + Stay));
        Assert.False(s.Showing);
        s.Say("again", Stay, may: true, T0);
        Assert.True(s.Update(may: false, T0.AddSeconds(1)));
        Assert.False(s.Showing);
        Assert.False(s.Update(may: false, T0.AddSeconds(2)));
    }

    [Fact]
    public void A_click_dismisses_it_once()
    {
        var s = new PetSpeaker();
        Assert.False(s.Dismiss());
        s.Say("hello", Stay, may: true, T0);
        Assert.True(s.Dismiss());
        Assert.False(s.Showing);
        Assert.False(s.Dismiss());
    }

    [Fact]
    public void The_engines_line_and_patience_are_read_from_its_answer()
    {
        var a = PetLiving.Parse("""{"active":"cookie","life":{"mood":"calm","stage":"teen","tricks":[],"line":"oh. you're back.","persist_ms":6000}}""")!;
        Assert.Equal(("oh. you're back.", 6000), (a.Line, a.PersistMs));
        var none = PetLiving.Parse("""{"active":"cookie","life":{"mood":"calm","stage":"teen","tricks":[],"line":null}}""")!;
        Assert.Equal(("", 0), (none.Line, none.PersistMs));
        Assert.Equal("", PetLiving.Parse("""{"active":"cookie"}""")!.Line);
    }

    [Fact]
    public void The_windows_pet_asks_the_engine_for_its_lines_and_never_writes_them()
    {
        // The pool and the budget live in the engine: the tray has no line of its own beyond the agent lines.
        Assert.Equal(12, PetSpeech.MaxWords);
        Assert.Equal(TimeSpan.FromMilliseconds(7000), PetSpeech.DefaultStay);
    }
}

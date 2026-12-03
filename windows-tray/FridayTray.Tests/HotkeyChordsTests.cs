using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class HotkeyChordsTests
{
    private static readonly Dictionary<string, string> NoEnv = new();

    [Theory]
    [InlineData("Win+Y", HotkeyChords.Win, 'Y')]
    [InlineData("ctrl+alt+k", HotkeyChords.Ctrl | HotkeyChords.Alt, 'K')]
    [InlineData("Shift + Alt + 7", HotkeyChords.Shift | HotkeyChords.Alt, '7')]
    public void Parses_chords_in_any_case_and_order(string text, uint mods, char key)
    {
        Assert.True(HotkeyChords.TryParse(text, out var c));
        Assert.Equal(new Chord(mods, key), c);
    }

    [Theory]
    [InlineData("")]
    [InlineData("Y")]
    [InlineData("Shift+Y")]
    [InlineData("Ctrl")]
    [InlineData("Ctrl+Y+K")]
    [InlineData("Ctrl+F5")]
    [InlineData("Ctrl+;")]
    public void Refuses_chords_without_a_real_modifier_or_a_single_key(string text) =>
        Assert.False(HotkeyChords.TryParse(text, out _));

    [Fact]
    public void Formats_in_a_fixed_order_and_round_trips()
    {
        var c = new Chord(HotkeyChords.Shift | HotkeyChords.Alt | HotkeyChords.Win, 'Y');
        Assert.Equal("Win+Alt+Shift+Y", c.Label);
        Assert.True(HotkeyChords.TryParse(c.Label, out var back));
        Assert.Equal(c, back);
    }

    [Fact]
    public void Defaults_are_the_three_windows_key_chords()
    {
        Assert.Equal("Win+Y", HotkeyChords.Default(AskKind.Plain).Label);
        Assert.Equal("Win+Alt+Y", HotkeyChords.Default(AskKind.Selection).Label);
        Assert.Equal("Win+Ctrl+Y", HotkeyChords.Default(AskKind.Screen).Label);
    }

    [Fact]
    public void Choices_without_a_pick_are_the_default_then_the_fallback()
    {
        var l = HotkeyChords.Choices(NoEnv, AskKind.Plain);
        Assert.Equal(new[] { "Win+Y", "Ctrl+Alt+Y" }, l.Select(c => c.Label));
    }

    [Fact]
    public void Choices_try_the_pick_first_and_keep_the_fallbacks()
    {
        var env = new Dictionary<string, string> { ["FRIDAY_HOTKEY_ASK"] = "Ctrl+Alt+K" };
        var l = HotkeyChords.Choices(env, AskKind.Plain);
        Assert.Equal(new[] { "Ctrl+Alt+K", "Win+Y", "Ctrl+Alt+Y" }, l.Select(c => c.Label));
    }

    [Fact]
    public void A_pick_equal_to_the_default_is_not_tried_twice()
    {
        var env = new Dictionary<string, string> { ["FRIDAY_HOTKEY_ASK"] = "Win+Y" };
        Assert.Equal(2, HotkeyChords.Choices(env, AskKind.Plain).Count);
    }

    [Fact]
    public void A_saved_chord_that_is_not_valid_is_ignored()
    {
        var env = new Dictionary<string, string> { ["FRIDAY_HOTKEY_ASK"] = "Y" };
        Assert.Null(HotkeyChords.Chosen(env, AskKind.Plain));
        Assert.Equal("Win+Y", HotkeyChords.Wanted(env, AskKind.Plain).Label);
    }

    [Fact]
    public void The_switch_turns_picks_off()
    {
        var env = new Dictionary<string, string>
        {
            ["FRIDAY_HOTKEY_ASK"] = "Ctrl+Alt+K",
            [AppSettings.FeaturesOff] = "hotkey-recovery",
        };
        Assert.Null(HotkeyChords.Chosen(env, AskKind.Plain));
    }

    [Fact]
    public void Saving_and_loading_a_pick_round_trips_through_the_env_file()
    {
        var text = HotkeyChords.WithChord("FRIDAY_PALETTE=ember\n", AskKind.Screen, new Chord(HotkeyChords.Ctrl | HotkeyChords.Alt, 'M'));
        Assert.Contains("FRIDAY_PALETTE=ember", text);
        Assert.Contains("FRIDAY_HOTKEY_SCREEN=Ctrl+Alt+M", text);
        var env = EnvFile.Parse(text);
        Assert.Equal("Ctrl+Alt+M", HotkeyChords.Chosen(env, AskKind.Screen)!.Value.Label);
        Assert.Null(HotkeyChords.Chosen(env, AskKind.Plain));
    }

    [Fact]
    public void Saving_replaces_an_earlier_pick_and_refuses_an_invalid_chord()
    {
        var once = HotkeyChords.WithChord("", AskKind.Plain, new Chord(HotkeyChords.Ctrl | HotkeyChords.Alt, 'K'));
        var twice = HotkeyChords.WithChord(once, AskKind.Plain, new Chord(HotkeyChords.Ctrl | HotkeyChords.Alt, 'J'));
        Assert.Equal("FRIDAY_HOTKEY_ASK=Ctrl+Alt+J\n", twice);
        Assert.Equal(twice, HotkeyChords.WithChord(twice, AskKind.Plain, new Chord(0, 'Y')));
    }

    [Fact]
    public void Taken_lists_the_kinds_that_did_not_get_their_wanted_chord()
    {
        var got = new Dictionary<AskKind, string>
        {
            [AskKind.Plain] = "Ctrl+Alt+Y",
            [AskKind.Selection] = "Win+Alt+Y",
        };
        var taken = HotkeyChords.Taken(NoEnv, got);
        Assert.Equal(new[] { (AskKind.Plain, "Win+Y"), (AskKind.Screen, "Win+Ctrl+Y") }, taken);
        Assert.Equal("Win+Y is used by another program. Pick another key", HotkeyChords.TakenMessage(taken[0].Wanted));
    }

    [Fact]
    public void Nothing_is_taken_when_every_wanted_chord_registered()
    {
        var got = new Dictionary<AskKind, string>
        {
            [AskKind.Plain] = "Win+Y", [AskKind.Selection] = "Win+Alt+Y", [AskKind.Screen] = "Win+Ctrl+Y",
        };
        Assert.Empty(HotkeyChords.Taken(NoEnv, got));
    }

    [Fact]
    public void Falls_back_when_the_pick_and_the_default_are_taken()
    {
        var tried = new List<string>();
        var (ok, chosen) = HotkeyRegistration.RegisterWithRetry(
            HotkeyChords.Choices(new Dictionary<string, string> { ["FRIDAY_HOTKEY_ASK"] = "Ctrl+Alt+K" }, AskKind.Plain),
            c => { tried.Add(c.Label); return c.Label == "Ctrl+Alt+Y"; },
            delay: _ => { });
        Assert.True(ok);
        Assert.Equal("Ctrl+Alt+Y", chosen.Label);
        Assert.Equal("Ctrl+Alt+K", tried[0]);
    }
}

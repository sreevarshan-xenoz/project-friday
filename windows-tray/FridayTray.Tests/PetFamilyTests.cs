using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetFamilyTests
{
    // The shapes friday-ctl prints (services/mobile/src/bin/friday-ctl.rs, `pet`): an egg has no life and no gift; a hatching names
    // "hatched"; a plain wake has "hatched": null.
    private const string Egg = """{"active":"kiri","hatched":null,"family":[{"species":"kiri","egg":true,"hatch_at":1767225600}]}""";
    private const string Hatching = """{"active":"kiri","hatched":"kiri","life":{"mood":"calm","stones":0,"finished":0,"returned":false,"trace":"","line":null,"react":"","from_stones":0,"from_finished":0,"tempo":120,"persist_ms":18000,"stage":"baby","tricks":[],"scarf":false,"cheer":""},"gift":null,"visit":null,"family":[{"species":"kiri","egg":false,"hatch_at":1767225600}]}""";
    private const string Hatched = """{"active":"kiri","hatched":null,"life":{"mood":"calm","stones":1,"finished":0,"returned":false,"trace":"","line":null,"react":"","from_stones":0,"from_finished":0,"tempo":120,"persist_ms":18000,"stage":"baby","tricks":[],"scarf":false,"cheer":""},"gift":null,"visit":null,"family":[{"species":"kiri","egg":false,"hatch_at":1767225600}]}""";

    private static PetLifeAnswer Answer(string json) => PetLiving.Parse(json)!;

    [Fact]
    public void The_switches_are_the_Linux_ones_on_unless_switched_off_and_the_engine_needs_pet_life()
    {
        Assert.Equal("pet-eggs", PetFamily.EggsSwitch);
        Assert.Equal("pet-life", PetLiving.LifeSwitch);
        Assert.Contains(AppSettings.Features, f => f.Name == "pet-eggs");
        Assert.Contains(AppSettings.Features, f => f.Name == "pet-life");
        Assert.True(PetFamily.EggsOn(new Dictionary<string, string>()));
        Assert.False(PetFamily.EggsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-eggs" }));
        Assert.False(PetFamily.EggsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "desktop-pet,pet-life" }));
        // Quiet preset turns both off, as Linux's quiet list does.
        Assert.Contains("pet-eggs", QuietPreset.OffSwitches);
        Assert.Contains("pet-life", QuietPreset.OffSwitches);
    }

    [Fact]
    public void An_egg_answer_is_read_with_its_hatch_time()
    {
        var a = Answer(Egg);
        Assert.Equal("kiri", a.Active);
        Assert.True(a.Egg);
        Assert.False(a.HasLife);
        Assert.Equal(1767225600, a.HatchAt);
        Assert.Equal("", a.Hatched);
    }

    [Fact]
    public void A_hatching_answer_names_the_hatched_pet_and_is_no_longer_an_egg()
    {
        var a = Answer(Hatching);
        Assert.Equal("kiri", a.Hatched);
        Assert.False(a.Egg);
        Assert.True(a.HasLife);
        Assert.Equal("", Answer(Hatched).Hatched);
    }

    [Fact]
    public void Mote_is_Cookie_in_every_field()
    {
        var a = Answer("""{"active":"mote","hatched":"mote","family":[{"species":"mote","egg":true,"hatch_at":9}]}""");
        Assert.Equal("cookie", a.Active);
        Assert.Equal("cookie", a.Hatched);
        Assert.True(a.Egg);
        Assert.Equal("cookie", PetFamily.ParseDen("""[{"species":"mote","egg":false,"active":true}]""")[0].Species);
    }

    [Fact]
    public void The_engines_active_pet_wins_when_it_is_on_and_the_pick_otherwise()
    {
        var iris = Answer("""{"active":"iris","family":[{"species":"iris","egg":false,"hatch_at":0}]}""");
        Assert.Equal("iris", PetFamily.Species("cookie", iris, engineOn: true));
        // pet-life or pet-living off, or no answer yet: Settings' pick (slice 8).
        Assert.Equal("cookie", PetFamily.Species("cookie", iris, engineOn: false));
        Assert.Equal("ferro", PetFamily.Species("ferro", null, engineOn: true));
        // The engine answering {"off":true} (pet-life off there) leaves the pick.
        Assert.Equal("bolt", PetFamily.Species("bolt", Answer("""{"off":true}"""), engineOn: true));
        // "off" in Settings hides the pet whatever the family says.
        Assert.Equal("off", PetFamily.Species("off", iris, engineOn: true));
        // A pet nobody here can draw is never shown.
        Assert.Equal("cookie", PetFamily.Species("cookie", Answer("""{"active":"zzz"}"""), engineOn: true));
    }

    [Fact]
    public void An_egg_is_the_active_species_and_warms_over_three_days()
    {
        Assert.Equal("kiri", PetFamily.Species("cookie", Answer(Egg), engineOn: true));
        const double hatch = 1_000_000;
        Assert.Equal(0, PetFamily.Warmth(hatch, hatch - 3 * 86400 - 1));
        Assert.Equal(0.5, PetFamily.Warmth(hatch, hatch - 86400 * 1.5), 6);
        Assert.Equal(0.7, PetFamily.Warmth(hatch, hatch + 5));
        // A pet that was never an egg here has hatch_at 0: the longest-ago time is the warmest.
        Assert.Equal(0.7, PetFamily.Warmth(0, 1_000_000));
    }

    [Fact]
    public void A_hatching_is_noticed_once_when_the_answer_says_so()
    {
        var h = new PetHatching();
        Assert.Null(h.Observe(Answer(Egg)));
        Assert.Equal("kiri", h.Observe(Answer(Hatching)));
        // The next refresh says nothing again.
        Assert.Null(h.Observe(Answer(Hatched)));
        Assert.Null(h.Observe(Answer(Hatched)));
    }

    [Fact]
    public void A_pet_that_was_already_hatched_when_the_tray_started_is_no_hatching()
    {
        var h = new PetHatching();
        Assert.Null(h.Observe(Answer(Hatched)));
        Assert.Null(h.Observe(Answer(Hatched)));
    }

    [Fact]
    public void An_egg_that_hatched_while_the_tray_was_away_still_plays_when_the_answer_says_so()
    {
        // Started with the egg already hatching in the very first answer: it hatched while you were there.
        Assert.Equal("kiri", new PetHatching().Observe(Answer(Hatching)));
    }

    [Fact]
    public void An_egg_seen_then_the_same_pet_hatched_is_a_hatching_even_without_the_hatched_field_and_only_once()
    {
        var h = new PetHatching();
        Assert.Null(h.Observe(Answer(Egg)));
        Assert.Equal("kiri", h.Observe(Answer(Hatched)));
        Assert.Null(h.Observe(Answer(Hatched)));
    }

    [Fact]
    public void Another_pet_brought_out_is_not_a_hatching_and_forgetting_starts_afresh()
    {
        var h = new PetHatching();
        h.Observe(Answer(Egg));
        // Another pet became the active one while the egg waited: not the egg's hatching.
        Assert.Null(h.Observe(Answer("""{"active":"iris","hatched":null,"family":[{"species":"iris","egg":false,"hatch_at":0},{"species":"kiri","egg":true,"hatch_at":9}]}""")));
        h.Observe(Answer(Egg));
        h.Forget();
        Assert.Null(h.Observe(Answer(Hatched)));
        // The engine going off is nothing either.
        Assert.Null(h.Observe(Answer("""{"off":true}""")));
    }

    [Fact]
    public void The_first_word_is_Shells_table_and_a_stranger_says_hello()
    {
        Assert.Equal("…oh. hello.", PetFamily.Debut("cookie"));
        Assert.Equal("online.", PetFamily.Debut("ferro"));
        Assert.Equal("so bright!", PetFamily.Debut("iris"));
        Assert.Equal("ready!", PetFamily.Debut("bolt"));
        Assert.Equal("mm. hi.", PetFamily.Debut("kiri"));
        Assert.Equal("…too bright.", PetFamily.Debut("nox"));
        Assert.Equal("hello.", PetFamily.Debut("zzz"));
        // Every line is one the speech bubble shows (12 words, 80 characters).
        foreach (var pet in PetChoice.Pets)
            Assert.NotNull(PetSpeech.Clean(PetFamily.Debut(pet)));
    }

    [Fact]
    public void The_first_word_is_a_bubble_only_when_pet_speech_is_on_and_the_quiet_rules_allow_it()
    {
        var clear = new PetSurroundings(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);
        Assert.Equal("so bright!", PetFamily.DebutLine("iris", speechOn: true, PetSpeech.May(clear, privatePose: false, cardOpen: false, listening: false, dragging: false)));
        Assert.Null(PetFamily.DebutLine("iris", speechOn: false, may: true));
        // Private mode (not even its pose), panic, full screen, locked, sent away, a card, listening, a drag: dropped, never kept.
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear with { Private = true }, false, false, false, false)));
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear, privatePose: true, false, false, false)));
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear with { Panicked = true }, false, false, false, false)));
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear with { FullScreen = true }, false, false, false, false)));
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear with { Locked = true }, false, false, false, false)));
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear with { Quiet = true }, false, false, false, false)));
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear, false, cardOpen: true, false, false)));
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear, false, false, listening: true, false)));
        Assert.Null(PetFamily.DebutLine("iris", true, PetSpeech.May(clear, false, false, false, dragging: true)));
    }

    [Fact]
    public void The_hatching_is_shells_ceremony()
    {
        Assert.Equal(90, PetFamily.RockStepMs);
        Assert.Equal(2500, PetFamily.HoldMs);
        Assert.Equal(5, PetFamily.RockDegrees);
        Assert.Equal(259200, PetFamily.HatchSeconds);
    }

    private const string Den = """[{"species":"cookie","egg":false,"active":true,"hatch_at":0,"dormant":false,"can_turn":false,"stones":7,"finished":1,"mood":"calm"},{"species":"iris","egg":false,"active":false,"hatch_at":5,"dormant":false,"can_turn":false,"stones":2,"finished":0,"mood":"happy"},{"species":"kiri","egg":true,"active":false,"hatch_at":99,"dormant":false,"can_turn":true,"stones":0,"finished":0,"mood":"calm"},{"species":"nox","egg":true,"active":false,"hatch_at":99,"dormant":true,"can_turn":false,"stones":0,"finished":0,"mood":"calm"}]""";

    [Fact]
    public void The_den_lists_the_family_in_the_engines_order_with_the_active_one_marked()
    {
        var den = PetFamily.ParseDen(Den);
        Assert.Equal(["cookie", "iris", "kiri", "nox"], den.Select(e => e.Species));
        Assert.Equal([true, false, false, false], den.Select(e => e.Active));
        Assert.Equal([false, false, true, true], den.Select(e => e.Egg));
        Assert.Equal("cookie •", PetFamily.Caption(den[0]));
        Assert.Equal("iris", PetFamily.Caption(den[1]));
        Assert.Equal("egg", PetFamily.Caption(den[2]));
        Assert.Equal("7 stones", PetFamily.Stones(den[0]));
        Assert.Equal(7, den[0].Stones);
    }

    [Fact]
    public void Only_a_hatched_pet_that_is_not_out_can_be_brought_out()
    {
        var den = PetFamily.ParseDen(Den);
        Assert.Equal([false, true, false, false], den.Select(PetFamily.CanSwitch));
    }

    [Fact]
    public void An_eggs_buttons_are_later_or_take_out_and_turn_once()
    {
        var den = PetFamily.ParseDen(Den);
        Assert.Equal("later", PetFamily.LaterLabel(den[2]));
        Assert.Equal(PetEggAct.Later, PetFamily.Act(den[2]));
        Assert.True(den[2].CanTurn);
        Assert.Equal("take out", PetFamily.LaterLabel(den[3]));
        Assert.Equal(PetEggAct.Out, PetFamily.Act(den[3]));
        Assert.False(den[3].CanTurn);
    }

    [Fact]
    public void An_empty_or_unreadable_den_is_an_empty_list()
    {
        Assert.Empty(PetFamily.ParseDen("[]"));
        Assert.Empty(PetFamily.ParseDen(""));
        Assert.Empty(PetFamily.ParseDen(null));
        Assert.Empty(PetFamily.ParseDen("""{"off":true}"""));
        Assert.Empty(PetFamily.ParseDen("cannot reach daemon"));
        Assert.Empty(PetFamily.ParseDen("[{"));
    }

    [Fact]
    public void A_warning_line_before_the_den_is_ignored()
    {
        Assert.Single(PetFamily.ParseDen("warning: something\n[{\"species\":\"bolt\",\"egg\":false,\"active\":true,\"stones\":3}]\n"));
    }

    [Fact]
    public void The_den_has_six_pets_at_most_and_leaves_out_ones_it_cannot_draw_and_repeats()
    {
        var rows = string.Join(",", PetChoice.Pets.Concat(["cookie", "ferro", "nox"]).Select(p => $"{{\"species\":\"{p}\",\"egg\":false}}"));
        var den = PetFamily.ParseDen("[" + rows + "]");
        Assert.Equal(PetChoice.Pets, den.Select(e => e.Species));
        Assert.Equal(PetFamily.Max, den.Count);
        // A species nobody ships (a name from the future, or junk) is left out, and a row that is not an object is skipped.
        var odd = PetFamily.ParseDen("""[{"species":"dragon","egg":false},3,{"species":"iris","egg":false,"stones":-4},{"egg":true}]""");
        Assert.Equal(["iris"], odd.Select(e => e.Species));
        Assert.Equal(0, odd[0].Stones);
    }

    [Fact]
    public void The_commands_are_the_engines_own()
    {
        Assert.Equal(["pet", "switch", "iris"], PetFamily.SwitchArgs("iris"));
        Assert.Equal(["pet", "egg", "later", "kiri"], PetFamily.EggArgs(PetEggAct.Later, "kiri"));
        Assert.Equal(["pet", "egg", "out", "nox"], PetFamily.EggArgs(PetEggAct.Out, "nox"));
        Assert.Equal(["pet", "egg", "turn", "kiri"], PetFamily.EggArgs(PetEggAct.Turn, "kiri"));
    }

    [Fact]
    public void An_egg_is_plain_and_silent_for_the_living_pet()
    {
        // The living rules already treat an egg as plain (no stage, no tricks, no reactions); the family adds the picture.
        var life = new LivingPet();
        life.Read(Answer(Egg));
        Assert.True(life.Egg);
        Assert.True(life.Plain);
        Assert.False(PetReactions.May(new PetSurroundings(true, false, false, false, false, false), false, false, false, false, false, false, egg: true, motion: true));
    }
}

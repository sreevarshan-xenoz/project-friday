using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetLivingTests
{
    private static readonly DateTime Noon = new(2026, 12, 14, 12, 0, 0);
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);

    private static PetLifeAnswer Answer(string stage = "teen", string[]? tricks = null, bool scarf = false, string mood = "calm", int tempo = 80,
        string active = "cookie", bool egg = false, bool off = false, string cheer = "", string react = "") =>
        new(off, active, egg, true, stage, tricks ?? [], scarf, mood, tempo, cheer, react);

    private static LivingPet Teen(params string[] tricks)
    {
        var p = new LivingPet();
        p.Read(Answer(tricks: tricks));
        return p;
    }

    private static LivingPet Baby()
    {
        var p = new LivingPet();
        p.Read(Answer("baby"));
        return p;
    }

    // ---- the switch

    [Fact]
    public void The_switch_is_the_Linux_one_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("pet-living", PetLiving.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetLiving.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(PetLiving.IsOn(none, flagExists: false));
        Assert.True(PetLiving.IsOn(none, flagExists: true));
    }

    [Fact]
    public void The_off_list_wins_and_so_does_pet_life_which_the_engine_needs()
    {
        Assert.False(PetLiving.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-living" }, flagExists: true));
        Assert.False(PetLiving.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "desktop-pet,pet-life" }, flagExists: true));
        Assert.True(PetLiving.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-ring" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "pet-living"), PetLiving.FlagFile(paths));
    }

    // ---- the geometry table (FRIDAY Shell's, a static check keeps them equal)

    [Theory]
    [InlineData("walk", 157, 151, 24, -1)]
    [InlineData("dance", 175, 151, -6, -4)]
    [InlineData("stretch", 261, 205, -31, -38)]
    [InlineData("play", 228, 172, -40, 7)]
    [InlineData("sleep", 168, 158, 19, 6)]
    [InlineData("baby/idle", 201, 156, 6, 3)]
    public void Each_life_sheet_has_the_cell_Linux_cuts_it_with(string sheet, int w, int h, int ox, int oy) =>
        Assert.Equal(new PetCell(w, h, ox, oy), PetLiving.Cell(sheet));

    [Theory]
    [InlineData("idle")]
    [InlineData("think")]
    [InlineData("happy")]
    [InlineData("nothing")]
    public void The_first_three_sheets_are_the_160_px_square(string sheet) => Assert.Equal(new PetCell(160, 160, 0, 0), PetLiving.Cell(sheet));

    [Fact]
    public void The_window_has_room_for_every_cell_and_the_walk()
    {
        var k = DesktopPet.Size / 160.0;
        foreach (var sheet in new[] { "walk", "dance", "stretch", "play", "sleep", "baby/idle" })
        {
            var c = PetLiving.Cell(sheet);
            foreach (var ox in new[] { c.Ox, (int)PetLiving.Mirror - c.Ox - c.W })
            {
                // Left and right edge of the cell against the pet's square, and the walk's room is on the left.
                Assert.True(ox * k >= -PetLiving.PadLeft, $"{sheet} reaches left past the window");
                Assert.True((ox + c.W) * k <= DesktopPet.Size + PetLiving.PadRight, $"{sheet} reaches right past the window");
            }
            Assert.True(c.Oy * k >= -PetLiving.PadTop, $"{sheet} reaches above the window");
            Assert.True((c.Oy + c.H) * k <= DesktopPet.Size + PetLiving.PadBottom, $"{sheet} reaches below the window");
        }
        Assert.Equal(PetLiving.PadLeft + 130 + 112 + PetLiving.PadRight, PetLiving.WindowWidth);
        Assert.Equal(PetLiving.PadLeft + 130, PetLiving.OffsetX);
        // The pet sits 16 px above the work area's bottom, as before, and the window ends there.
        Assert.Equal(DesktopPet.Margin, PetLiving.PadBottom);
    }

    [Fact]
    public void The_frame_time_follows_the_pets_own_tempo()
    {
        Assert.Equal(156, PetLiving.FrameMs(80));
        Assert.Equal(125, PetLiving.FrameMs(100));
        Assert.Equal(PetLiving.FrameMs(20), PetLiving.FrameMs(0));
    }

    // ---- what the engine says

    [Fact]
    public void A_life_answer_gives_the_stage_tricks_scarf_mood_and_tempo()
    {
        var a = PetLiving.Parse("""{"active":"cookie","hatched":null,"life":{"mood":"sleepy","stage":"teen","tricks":["play","stretch"],"scarf":true,"tempo":80,"cheer":"dance","react":"purr"},"family":[{"species":"cookie","egg":false,"hatch_at":0}]}""");
        Assert.NotNull(a);
        Assert.True(a!.HasLife);
        Assert.False(a.Egg);
        Assert.Equal("teen", a.Stage);
        Assert.Equal(["play", "stretch"], a.Tricks);
        Assert.True(a.Scarf);
        Assert.Equal("sleepy", a.Mood);
        Assert.Equal(80, a.Tempo);
        Assert.Equal("dance", a.Cheer);
        Assert.Equal("purr", a.React);
        Assert.Equal("baby", PetLiving.Parse("""{"active":"cookie","life":{"stage":"baby","tricks":[]}}""")!.Stage);
    }

    [Fact]
    public void An_off_answer_an_egg_and_an_unreadable_one_are_told_apart()
    {
        Assert.True(PetLiving.Parse("""{"off":true}""")!.Off);
        var egg = PetLiving.Parse("""{"active":"cookie","family":[{"species":"cookie","egg":true,"hatch_at":5}]}""")!;
        Assert.True(egg.Egg);
        Assert.False(egg.HasLife);
        Assert.Null(PetLiving.Parse("cannot reach daemon"));
        Assert.Null(PetLiving.Parse(""));
        Assert.Null(PetLiving.Parse(null));
        Assert.Null(PetLiving.Parse("[1]"));
        // A warning line before the answer does not spoil it.
        Assert.Equal("baby", PetLiving.Parse("warning: something\n{\"active\":\"cookie\",\"life\":{\"stage\":\"baby\"}}\n")!.Stage);
    }

    [Theory]
    [InlineData("""{"move":"walk"}""", "walk")]
    [InlineData("""{"move":"play"}""", "play")]
    [InlineData("""{"move":"dance"}""", "dance")]
    [InlineData("""{"move":"idle"}""", "idle")]
    [InlineData("""{"move":"fly"}""", "idle")]
    [InlineData("nonsense", "idle")]
    [InlineData("", "idle")]
    public void What_it_does_next_is_one_of_the_engines_four_words(string text, string move) => Assert.Equal(move, PetLiving.ParseMove(text));

    // ---- stage

    [Fact]
    public void Before_the_engine_answers_it_is_the_teen_it_was_and_a_baby_below_the_teen_mark()
    {
        var p = new LivingPet();
        Assert.False(p.Baby);
        Assert.Equal("idle", p.Look().Sheet);
        p.Read(Answer("baby"));
        Assert.True(p.Baby);
        var look = p.Look();
        Assert.Equal("baby/idle", look.Sheet);
        Assert.Equal(PetLiving.Cell("baby/idle"), look.Cell);
        p.Read(Answer("teen"));
        Assert.False(p.Baby);
        Assert.Equal("idle", p.Look().Sheet);
    }

    [Fact]
    public void A_baby_has_its_idle_sheet_for_every_state_and_a_teen_has_one_sheet_each()
    {
        var baby = Baby();
        baby.Pose(PetPose.Idle, PetPose.Think, motion: true, Noon);
        Assert.Equal("baby/idle", baby.Look().Sheet);
        var teen = Teen("play", "stretch", "dance");
        foreach (var (move, sheet) in new (PetMove, string)[] { (PetMove.Think, "think"), (PetMove.Happy, "happy"), (PetMove.Walk, "walk"), (PetMove.Dance, "dance"), (PetMove.Stretch, "stretch"), (PetMove.Play, "play"), (PetMove.Idle, "idle"), (PetMove.None, "idle") })
        {
            var t = Teen();
            switch (move)
            {
                case PetMove.Think: t.Pose(PetPose.Idle, PetPose.Think, true, Noon); break;
                case PetMove.Happy: t.Pose(PetPose.Think, PetPose.Happy, true, Noon); break;
                case PetMove.Walk: t.Act("walk", true, true, false, true, 0, 130); break;
                case PetMove.Dance: t.Act("dance", true, true, false, false, 0, 0); break;
                case PetMove.Play: t.Act("play", true, true, false, false, 0, 0); break;
                case PetMove.Stretch: t.Nap(true, false); t.Rouse(false, true, true, Noon); break;
            }
            // (the stretch needs the trick)
            if (move == PetMove.Stretch)
                continue;
            Assert.Equal(sheet, t.Look().Sheet);
        }
        Assert.Equal("idle", teen.Look().Sheet);
    }

    [Fact]
    public void A_baby_asleep_shows_the_closed_eyes_frame_and_is_fainter()
    {
        var baby = Baby();
        baby.Nap(calm: true, working: false);
        var look = baby.Look();
        Assert.Equal(PetLiving.BabyClosed, look.Frame);
        Assert.Equal(0.6, look.Opacity);
        Assert.Equal("baby/idle", look.Sheet);
        Assert.False(look.Playing);
        Assert.True(look.Baby);
    }

    [Fact]
    public void A_tired_pet_is_a_little_fainter_and_a_sleeping_teen_shows_the_sleep_sheet()
    {
        var p = new LivingPet();
        p.Read(Answer(mood: "sleepy"));
        Assert.Equal(0.8, p.Look().Opacity);
        p.Nap(true, false);
        Assert.Equal("sleep", p.Look().Sheet);
        Assert.Equal(0, p.Look().Frame);
    }

    [Fact]
    public void The_scarf_is_for_a_teen_the_engine_says_wears_it_and_only_over_the_sitting_poses()
    {
        var p = new LivingPet();
        p.Read(Answer(scarf: true));
        Assert.True(p.WearsScarf);
        Assert.True(p.Look().Scarf);
        p.Pose(PetPose.Idle, PetPose.Think, true, Noon);
        Assert.True(p.Look().Scarf);
        p.End();
        p.Act("dance", true, true, false, false, 0, 0);
        Assert.False(p.Look().Scarf);
        p.End();
        p.Nap(true, false);
        Assert.False(p.Look().Scarf);
        var none = Teen();
        Assert.False(none.Look().Scarf);
        // A baby never wears it, whatever is said.
        var baby = new LivingPet();
        baby.Read(Answer("baby", scarf: true));
        Assert.False(baby.WearsScarf);
        Assert.False(baby.Look().Scarf);
    }

    [Theory]
    [InlineData("ferro", false, false)]
    [InlineData("cookie", true, false)]
    [InlineData("cookie", false, true)]
    public void Another_pet_an_egg_or_pet_life_off_leaves_the_plain_pet_of_the_first_slice(string active, bool egg, bool off)
    {
        var p = new LivingPet();
        p.Read(Answer("baby", ["play"], scarf: true, mood: "sleepy", active: active, egg: egg, off: off));
        Assert.True(p.Plain);
        Assert.False(p.Baby);
        Assert.False(p.WearsScarf);
        Assert.Equal("idle", p.Look().Sheet);
        Assert.Equal(1, p.Look().Opacity);
        p.Nap(true, false);
        Assert.False(p.Asleep);
        Assert.Equal(PetTick.Done, p.Tick(Noon, true, false));
        p.Act("dance", true, true, false, false, 0, 0);
        Assert.Equal(PetMove.None, p.Move);
    }

    [Fact]
    public void An_answer_with_no_life_leaves_it_as_it_was_and_a_reset_makes_it_plain_and_awake()
    {
        var p = Baby();
        p.Read(PetLiving.Parse("""{"active":"cookie"}""")!);
        Assert.True(p.Baby);
        p.Nap(true, false);
        p.Reset();
        Assert.False(p.Baby);
        Assert.False(p.Asleep);
        Assert.Equal(PetMove.None, p.Move);
    }

    // ---- tricks (the engine gates them by bond: play 55, stretch 65, dance 75; the pet plays what it is told)

    [Fact]
    public void A_pet_stretches_on_waking_only_if_it_has_learned_to_and_a_baby_never_does()
    {
        var learned = Teen("play", "stretch");
        learned.Nap(true, false);
        learned.Rouse(quiet: false, calm: true, motion: true, Noon);
        Assert.Equal(PetMove.Stretch, learned.Move);
        Assert.Equal("stretch", learned.Look().Sheet);

        var unlearned = Teen("play");
        unlearned.Nap(true, false);
        unlearned.Rouse(false, true, true, Noon);
        Assert.Equal(PetMove.Idle, unlearned.Move);

        var baby = new LivingPet();
        baby.Read(Answer("baby", ["stretch"]));
        baby.Nap(true, false);
        baby.Rouse(false, true, true, Noon);
        Assert.Equal(PetMove.Idle, baby.Move);
    }

    [Theory]
    [InlineData("play", PetMove.Play, "play")]
    [InlineData("dance", PetMove.Dance, "dance")]
    [InlineData("idle", PetMove.Idle, "idle")]
    [InlineData("unknown", PetMove.Idle, "idle")]
    public void What_the_engine_picks_is_the_sheet_that_plays(string move, PetMove expected, string sheet)
    {
        var p = Teen("play", "stretch", "dance");
        p.Act(move, calm: true, motion: true, working: false, walkable: false, walkX: 0, room: 0);
        Assert.Equal(expected, p.Move);
        Assert.Equal(sheet, p.Look().Sheet);
        Assert.True(p.Look().Playing);
        Assert.False(p.Look().Loop);
    }

    [Fact]
    public void A_good_answer_is_a_dance_for_a_teen_the_engine_says_so_for_and_never_for_a_baby()
    {
        var teen = Teen("play", "stretch", "dance");
        teen.Pose(PetPose.Think, PetPose.Happy, true, Noon);
        teen.Cheer("dance", true, Noon.AddMilliseconds(300));
        Assert.Equal(PetMove.Dance, teen.Move);

        var late = Teen("dance");
        late.Pose(PetPose.Think, PetPose.Happy, true, Noon);
        late.Cheer("dance", true, Noon.AddSeconds(2));
        Assert.Equal(PetMove.Happy, late.Move);

        var baby = Baby();
        baby.Pose(PetPose.Think, PetPose.Happy, true, Noon);
        baby.Cheer("dance", true, Noon);
        Assert.Equal(PetMove.Happy, baby.Move);

        var plain = Teen();
        plain.Pose(PetPose.Think, PetPose.Happy, true, Noon);
        plain.Cheer("happy", true, Noon);
        Assert.Equal(PetMove.Happy, plain.Move);
    }

    [Fact]
    public void A_stroke_makes_it_purr_only_when_nothing_else_plays()
    {
        var p = Teen();
        p.Purr("purr", true, Noon);
        Assert.Equal(PetMove.Happy, p.Move);
        var busy = Teen("dance");
        busy.Act("dance", true, true, false, false, 0, 0);
        busy.Purr("purr", true, Noon);
        Assert.Equal(PetMove.Dance, busy.Move);
        var relaxed = Teen();
        relaxed.Purr("relax", true, Noon);
        Assert.Equal(PetMove.None, relaxed.Move);
        var still = Teen();
        still.Purr("purr", false, Noon);
        Assert.Equal(PetMove.None, still.Move);
    }

    // ---- sleep and waking

    [Theory]
    [InlineData(22, 59, false)]
    [InlineData(23, 0, true)]
    [InlineData(0, 30, true)]
    [InlineData(6, 59, true)]
    [InlineData(7, 0, false)]
    [InlineData(12, 0, false)]
    public void It_sleeps_from_23_to_07(int hour, int minute, bool asleep)
    {
        var p = Teen();
        p.NapIfDrowsy(new DateTime(2026, 12, 14, hour, minute, 0), calm: true, working: false);
        Assert.Equal(asleep, p.Asleep);
    }

    [Fact]
    public void A_tired_pet_sleeps_by_day_and_a_woken_one_stays_awake_half_an_hour()
    {
        var p = new LivingPet();
        p.Read(Answer(mood: "sleepy"));
        p.NapIfDrowsy(Noon, true, false);
        Assert.True(p.Asleep);
        p.Rouse(quiet: true, calm: true, motion: true, Noon);
        Assert.False(p.Asleep);
        Assert.Equal(Noon + PetLiving.StayAwake, p.AwakeUntil);
        p.NapIfDrowsy(Noon.AddMinutes(29), true, false);
        Assert.False(p.Asleep);
        p.NapIfDrowsy(Noon.AddMinutes(31), true, false);
        Assert.True(p.Asleep);
        Assert.Equal(TimeSpan.FromMinutes(30), PetLiving.StayAwake);
    }

    [Fact]
    public void Being_away_is_ten_minutes_and_the_engine_is_asked_every_half_hour()
    {
        Assert.Equal(TimeSpan.FromMinutes(10), PetLiving.AwayAfter);
        Assert.Equal(TimeSpan.FromMinutes(30), PetLiving.WakeEvery);
        Assert.Equal(TimeSpan.FromSeconds(45), PetLiving.TickEvery);
    }

    [Fact]
    public void A_pet_that_is_held_still_or_working_does_not_fall_asleep()
    {
        var p = Teen();
        p.Nap(calm: false, working: false);
        Assert.False(p.Asleep);
        p.Nap(calm: true, working: true);
        Assert.False(p.Asleep);
        p.Nap(calm: true, working: false);
        Assert.True(p.Asleep);
    }

    [Fact]
    public void Waking_quietly_or_without_motion_or_when_held_still_does_not_stretch()
    {
        foreach (var (quiet, calm, motion) in new[] { (true, true, true), (false, false, true), (false, true, false) })
        {
            var p = Teen("stretch");
            p.Nap(true, false);
            p.Rouse(quiet, calm, motion, Noon);
            Assert.False(p.Asleep);
            Assert.Equal(PetMove.None, p.Move);
        }
        var awake = Teen("stretch");
        awake.Rouse(false, true, true, Noon);
        Assert.Equal(PetMove.None, awake.Move);
        Assert.Equal(DateTime.MinValue, awake.AwakeUntil);
    }

    // ---- the idle tick

    [Fact]
    public void The_tick_breathes_for_a_sleeper_and_a_baby_and_asks_the_engine_for_a_teen()
    {
        var sleeper = Teen();
        sleeper.Nap(true, false);
        Assert.Equal(PetTick.Done, sleeper.Tick(Noon, true, false));
        Assert.Equal(PetMove.Sleep, sleeper.Move);
        Assert.Equal("sleep", sleeper.Look().Sheet);

        var babyAsleep = Baby();
        babyAsleep.Nap(true, false);
        Assert.Equal(PetTick.Done, babyAsleep.Tick(Noon, true, false));
        Assert.Equal(PetMove.Idle, babyAsleep.Move);
        Assert.Equal("baby/idle", babyAsleep.Look().Sheet);

        var baby = Baby();
        Assert.Equal(PetTick.Done, baby.Tick(Noon, true, false));
        Assert.Equal(PetMove.Idle, baby.Move);

        var teen = Teen("play");
        Assert.Equal(PetTick.Ask, teen.Tick(Noon, true, false));
        Assert.Equal(PetMove.None, teen.Move);
    }

    [Fact]
    public void The_tick_puts_a_pet_to_bed_at_night()
    {
        var p = Teen();
        Assert.Equal(PetTick.Done, p.Tick(new DateTime(2026, 12, 14, 23, 30, 0), true, false));
        Assert.True(p.Asleep);
    }

    // ---- walking

    [Fact]
    public void It_walks_left_from_home_and_home_from_where_it_stands()
    {
        var p = Teen("play");
        p.Act("walk", calm: true, motion: true, working: false, walkable: true, walkX: 0, room: 130);
        Assert.Equal(PetMove.Walk, p.Move);
        Assert.True(p.FacingLeft);
        Assert.Equal(130, p.WalkTo);
        var look = p.Look();
        Assert.Equal("walk", look.Sheet);
        Assert.True(look.Flip);
        Assert.Equal(130, look.WalkTo);

        p.End();
        p.Act("walk", true, true, false, true, walkX: 130, room: 130);
        Assert.False(p.FacingLeft);
        Assert.Equal(0, p.WalkTo);
        // Stopped part way and walked again: home, not further.
        p.End();
        p.Act("walk", true, true, false, true, walkX: 61, room: 130);
        Assert.Equal(0, p.WalkTo);
        Assert.False(p.FacingLeft);
        Assert.Equal(130, LivingPet.WalkTarget(0.4, 130));
        Assert.Equal(0, LivingPet.WalkTarget(1, 130));
    }

    [Fact]
    public void A_walk_that_is_not_possible_any_more_is_a_breath_instead()
    {
        var p = Teen();
        p.Act("walk", true, true, false, walkable: false, 0, 130);
        Assert.Equal(PetMove.Idle, p.Move);
    }

    [Theory]
    [InlineData(true, true, false, false, false, 0.0, 130.0, true)]
    [InlineData(false, true, false, false, false, 0.0, 130.0, false)]   // held still
    [InlineData(true, false, false, false, false, 0.0, 130.0, false)]   // reduced motion
    [InlineData(true, true, true, false, false, 0.0, 130.0, false)]     // FRIDAY is working
    [InlineData(true, true, false, true, false, 0.0, 130.0, false)]     // the pointer is on it
    [InlineData(true, true, false, false, true, 0.0, 130.0, false)]     // asleep
    [InlineData(true, true, false, false, false, 0.0, 39.0, false)]     // at the screen's edge
    [InlineData(true, true, false, false, false, 0.0, 40.0, true)]
    [InlineData(true, true, false, false, false, 100.0, 0.0, true)]     // coming home needs no room
    public void It_sets_off_on_a_walk_only_when_nothing_is_in_the_way(bool calm, bool motion, bool working, bool pointer, bool asleep, double walkX, double room, bool can)
    {
        var p = Teen();
        if (asleep)
            p.Nap(true, false);
        Assert.Equal(can, p.CanWalk(calm, motion, working, pointer, walkX, room));
    }

    [Fact]
    public void It_cannot_walk_while_a_move_plays_or_when_it_is_plain()
    {
        var p = Teen();
        p.Act("dance", true, true, false, false, 0, 0);
        Assert.False(p.CanWalk(true, true, false, false, 0, 130));
        var plain = new LivingPet();
        plain.Read(Answer(egg: true));
        Assert.False(plain.CanWalk(true, true, false, false, 0, 130));
    }

    [Fact]
    public void The_walk_stays_inside_the_screen_it_is_on()
    {
        var left = new PetBox(0, 0, 1920, 1040);
        var right = new PetBox(1920, 0, 1920, 1040);
        PetBox At(double x) => new(x, 900, 112, 112);
        Assert.Equal(130, PetLiving.WalkRoom(At(1700), [left, right]));
        Assert.Equal(80, PetLiving.WalkRoom(At(80), [left, right]));
        Assert.Equal(0, PetLiving.WalkRoom(At(0), [left, right]));
        // On the second screen the room is up to that screen's own left edge, not the first screen's.
        Assert.Equal(130, PetLiving.WalkRoom(At(2300), [left, right]));
        Assert.Equal(30, PetLiving.WalkRoom(At(1950), [left, right]));
        Assert.Equal(0, PetLiving.WalkRoom(At(1920 - 56 - 112 / 2.0 + 0), [new PetBox(5000, 0, 100, 100)]));
        Assert.Equal(0, PetLiving.WalkRoom(At(1700), []));
    }

    [Fact]
    public void A_pet_that_lives_sits_further_from_the_right_edge_and_the_same_height()
    {
        var screen = new PetBox(0, 0, 1920, 1040);
        var plain = DesktopPet.Place(null, [screen], screen);
        var lives = DesktopPet.Place(null, [screen], screen, PetLiving.Margin);
        Assert.Equal(1920 - 112 - 16, plain.Left);
        Assert.Equal(1920 - 112 - 48, lives.Left);
        Assert.Equal(plain.Top, lives.Top);
        // A saved spot is where it was left, whatever the margin.
        Assert.Equal(300, DesktopPet.Place((300, 200), [screen], screen, PetLiving.Margin).Left);
    }

    // ---- etiquette: what makes it inert

    [Fact]
    public void It_is_calm_when_nothing_is_in_the_way()
    {
        Assert.True(PetLiving.Calm(Clear, cardOpen: false, listening: false, dragging: false));
    }

    [Theory]
    [InlineData("switch")]
    [InlineData("private")]
    [InlineData("panic")]
    [InlineData("fullscreen")]
    [InlineData("locked")]
    [InlineData("quiet")]
    [InlineData("card")]
    [InlineData("listening")]
    [InlineData("dragging")]
    public void Each_of_these_makes_it_inert(string why)
    {
        var s = why switch
        {
            "switch" => Clear with { SwitchOn = false },
            "private" => Clear with { Private = true },
            "panic" => Clear with { Panicked = true },
            "fullscreen" => Clear with { FullScreen = true },
            "locked" => Clear with { Locked = true },
            "quiet" => Clear with { Quiet = true },
            _ => Clear,
        };
        Assert.False(PetLiving.Calm(s, why == "card", why == "listening", why == "dragging"));
    }

    [Fact]
    public void A_pet_that_is_not_calm_does_not_start_anything()
    {
        var p = Teen("play");
        p.Act("dance", calm: false, motion: true, working: false, walkable: true, 0, 130);
        Assert.Equal(PetMove.None, p.Move);
        p.Act("dance", true, motion: false, false, false, 0, 0);
        Assert.Equal(PetMove.None, p.Move);
        p.Act("dance", true, true, working: true, false, 0, 0);
        Assert.Equal(PetMove.None, p.Move);
        p.Nap(true, false);
        p.Act("dance", true, true, false, false, 0, 0);
        Assert.Equal(PetMove.None, p.Move);
        // One that is already playing is not interrupted by a second answer.
        var q = Teen();
        q.Act("play", true, true, false, false, 0, 0);
        q.Act("dance", true, true, false, false, 0, 0);
        Assert.Equal(PetMove.Play, q.Move);
    }

    // ---- FRIDAY's poses

    [Fact]
    public void Work_wakes_it_without_a_stretch_and_it_thinks_as_long_as_work_lasts()
    {
        var p = Teen("stretch");
        p.Nap(true, false);
        p.Pose(PetPose.Idle, PetPose.Think, motion: true, Noon);
        Assert.False(p.Asleep);
        Assert.Equal(PetMove.Think, p.Move);
        Assert.True(p.Look().Loop);
        // Stopped by a drag or a card, it thinks again on the next look while work goes on.
        p.End();
        p.Pose(PetPose.Think, PetPose.Think, true, Noon);
        Assert.Equal(PetMove.Think, p.Move);
        // A failed or cancelled ask ends it.
        p.Pose(PetPose.Think, PetPose.Idle, true, Noon);
        Assert.Equal(PetMove.None, p.Move);
    }

    [Fact]
    public void A_cheer_plays_once_and_not_at_all_without_motion()
    {
        var p = Teen();
        p.Pose(PetPose.Think, PetPose.Happy, true, Noon);
        Assert.Equal(PetMove.Happy, p.Move);
        Assert.True(p.Look().Playing);
        Assert.False(p.Look().Loop);
        // The pose going back to idle while it plays does not cut it short; the sheet ending does.
        p.Pose(PetPose.Happy, PetPose.Idle, true, Noon.AddSeconds(6));
        Assert.Equal(PetMove.Happy, p.Move);
        p.End();
        Assert.Equal(PetMove.None, p.Move);

        var still = Teen();
        still.Pose(PetPose.Think, PetPose.Happy, motion: false, Noon);
        Assert.Equal(PetMove.None, still.Move);
    }

    [Fact]
    public void The_same_look_twice_is_equal_so_the_window_skips_it()
    {
        var p = Teen("play");
        Assert.Equal(p.Look(), p.Look());
        p.Act("play", true, true, false, false, 0, 0);
        Assert.NotEqual(Teen("play").Look(), p.Look());
    }

    // ---- stroking

    [Fact]
    public void Stroking_is_a_long_pass_over_the_pet_at_most_every_twenty_seconds()
    {
        var s = new PetStroke();
        var t = Noon;
        var stroked = false;
        for (var i = 0; i < 12; i++)
            stroked |= s.Move(i % 2 == 0 ? 10 : 100, t.AddMilliseconds(i * 100));
        Assert.True(stroked);
        // Straight away again: too soon.
        var again = false;
        for (var i = 0; i < 12; i++)
            again |= s.Move(i % 2 == 0 ? 10 : 100, t.AddSeconds(5).AddMilliseconds(i * 100));
        Assert.False(again);
        var later = false;
        for (var i = 0; i < 12; i++)
            later |= s.Move(i % 2 == 0 ? 10 : 100, t.AddSeconds(30).AddMilliseconds(i * 100));
        Assert.True(later);
    }

    [Fact]
    public void A_slow_wander_over_the_pet_is_not_a_stroke_and_leaving_forgets_the_pointer()
    {
        var s = new PetStroke();
        var any = false;
        for (var i = 0; i < 30; i++)
            any |= s.Move(10 + i * 4, Noon.AddSeconds(i * 2));
        Assert.False(any);
        s.Leave();
        Assert.False(s.Move(500, Noon.AddSeconds(100)));
    }
}

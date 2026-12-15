using System.Text.Json;

namespace FridayTray.Core;

/// <summary>What the living pet is playing. None is one still frame; Idle is one breath.</summary>
public enum PetMove { None, Idle, Think, Happy, Walk, Dance, Stretch, Play, Sleep }

/// <summary>A sheet's cell in sheet pixels, and where its top left lies in the idle cell's pixels (the stretch reaches well outside the 160 px square).</summary>
public readonly record struct PetCell(int W, int H, int Ox, int Oy);

/// <summary>
/// Everything the window needs to draw the living pet: the sheet and its cell, whether it plays
/// (and loops) or shows one still frame, the way it faces, the scarf, how faint it is, and where
/// a walk ends (null: no walk). Two equal looks draw the same, so the window skips the second.
/// </summary>
public readonly record struct PetLook(string Sheet, PetCell Cell, bool Playing, bool Loop, int Frame, bool Flip, bool Baby, bool Scarf, double Opacity, int FrameMs, double? WalkTo);

/// <summary>
/// What <c>friday-ctl pet</c> says (its stage, tricks, scarf, mood, and a bubble line with how long it stays, which the engine only gives within its budget) and what <c>friday-ctl pet act</c> says (its move).
/// <paramref name="Active"/> is the family's active pet and <paramref name="Egg"/> says it is still an egg (<paramref name="HatchAt"/>: when, in Unix seconds);
/// <paramref name="Hatched"/> names the egg that hatched in this very answer (the engine says it once), else "".
/// </summary>
public sealed record PetLifeAnswer(bool Off, string Active, bool Egg, bool HasLife, string Stage, IReadOnlyList<string> Tricks, bool Scarf, string Mood, int Tempo, string Cheer, string React, string Line = "", int PersistMs = 0, string Hatched = "", double HatchAt = 0);

/// <summary>The next step of the idle tick: nothing to ask (a breath, or it sleeps), or ask the engine what to do.</summary>
public enum PetTick { Done, Ask }

/// <summary>
/// The living Cookie (switch <c>pet-living</c>, opt-in, the same name and meaning as on Linux; only
/// Cookie has the sheets). With it on the pet is a baby or a teen, sleeps, wakes with a stretch, plays,
/// dances, walks a little way along its own window's bottom, and wears a scarf at a high bond: the
/// engine (<c>friday-ctl pet</c>) decides the stage and the tricks, the rules here and FRIDAY Shell's
/// are the same. This file holds the parts that are not UI. It has no timer: the tray's own
/// two-second status check drives it.
/// </summary>
public static class PetLiving
{
    public const string SwitchName = "pet-living";

    /// <summary>`friday-ctl pet` answers {"off":true} without this one (FRIDAY Shell: Config.featureOn("pet-life")).</summary>
    public const string LifeSwitch = "pet-life";

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, off whenever the switch (or pet-life, which the engine needs) is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName) && AppSettings.FeatureOn(env, LifeSwitch);

    // Cookie's life sheets are 8x6 of 48 frames like the first three, but each has the cell its clip
    // needs: w and h in sheet pixels, ox and oy where the cell's top left lies in the idle cell's
    // pixels. The same table as FRIDAY Shell's desktop/Pet.qml (a static check keeps them equal).
    public static readonly PetCell Std = new(160, 160, 0, 0);

    private static readonly Dictionary<string, PetCell> Cells = new()
    {
        ["walk"] = new(157, 151, 24, -1),
        ["dance"] = new(175, 151, -6, -4),
        ["stretch"] = new(261, 205, -31, -38),
        ["play"] = new(228, 172, -40, 7),
        ["sleep"] = new(168, 158, 19, 6),
        ["baby/idle"] = new(201, 156, 6, 3),
    };

    public static PetCell Cell(string sheet) => Cells.TryGetValue(sheet, out var c) ? c : Std;

    /// <summary>A baby's frame with the eyes closed (asleep).</summary>
    public const int BabyClosed = 44;

    /// <summary>How big the baby is drawn against the teen, about its feet (the idle baseline, row 142), and the x (of the baby's frame, and the teen's 86.8) its middle stands at.</summary>
    public const double BabyK = 0.72, BabyBaseline = 142, BabyMiddle = 95.7, BabyShift = 8.9;

    /// <summary>The sheet is mirrored about the cat's own centre (x 93 of the idle cell) when it faces left.</summary>
    public const double Mirror = 186;

    /// <summary>The scarf's cell, in idle-cell pixels, and where it sits (x when facing right and left, y).</summary>
    public const double ScarfW = 56, ScarfH = 34, ScarfXRight = 54, ScarfXLeft = 186 - 110, ScarfY = 88;

    /// <summary>A walk takes the pet up to this far (device-independent pixels) to the left, as on Linux.</summary>
    public const double WalkMax = 130;

    /// <summary>Less room than this to the left and it does not set off (the pet is at the screen's edge).</summary>
    public const double WalkMin = 40;

    /// <summary>
    /// The window's room around the pet's square: the stretch and the sleeper reach past it (left 31, right
    /// 49, above 27, below 5 px at this size); the walk's room is on the left. A pet that lives sits
    /// <see cref="Margin"/> from the corner so the stretch is not cut off (Linux: about 30 px further).
    /// </summary>
    public const double PadLeft = 32, PadRight = 50, PadTop = 28, PadBottom = 16, Margin = 48;

    /// <summary>The pet's square within the window.</summary>
    public const double OffsetX = PadLeft + WalkMax, OffsetY = PadTop;

    public const double WindowWidth = PadLeft + WalkMax + DesktopPet.Size + PadRight, WindowHeight = PadTop + DesktopPet.Size + PadBottom;

    /// <summary>Time constants: the idle tick, how often the engine is asked how it is (it plays missing time forward), how long a woken pet stays awake, and when you are away.</summary>
    public static readonly TimeSpan TickEvery = TimeSpan.FromSeconds(45), WakeEvery = TimeSpan.FromMinutes(30),
        StayAwake = TimeSpan.FromMinutes(30), AwayAfter = TimeSpan.FromMinutes(10);

    /// <summary>The frame time at the pet's own tempo (percent of normal: Cookie is 80).</summary>
    public static int FrameMs(int tempo) => (int)Math.Round(12500.0 / Math.Clamp(tempo, 20, 200));

    /// <summary>
    /// How far it may walk left from <paramref name="rest"/>: up to <see cref="WalkMax"/>, never past the
    /// left edge of the work area it is on (the one under the middle of the pet; none, no walk).
    /// </summary>
    public static double WalkRoom(PetBox rest, IReadOnlyList<PetBox> workAreas)
    {
        var mx = rest.Left + rest.Width / 2;
        var my = rest.Top + rest.Height / 2;
        foreach (var a in workAreas)
        {
            if (mx >= a.Left && mx < a.Right && my >= a.Top && my < a.Bottom)
                return Math.Clamp(rest.Left - a.Left, 0, WalkMax);
        }
        return 0;
    }

    /// <summary>
    /// Still and inert: it does not walk, sleep, play or wake itself while it is hidden (private mode,
    /// panic, a full-screen app, locked, sent away), while any card or the typed box is open, while it
    /// listens, and while it is being dragged. Reduced motion is separate (sleep and growth still show).
    /// </summary>
    public static bool Calm(PetSurroundings s, bool cardOpen, bool listening, bool dragging) =>
        DesktopPet.Visible(s) && !cardOpen && !listening && !dragging;

    /// <summary>friday-ctl's output may carry a warning line: the answer is the last line that is a JSON object.</summary>
    private static string JsonLine(string? text) =>
        (text ?? "").Split('\n').Select(l => l.Trim()).LastOrDefault(l => l.StartsWith('{')) ?? "";

    /// <summary>The life answer: null when it is not JSON (the engine is not there yet), and then the pet stays as it was.</summary>
    public static PetLifeAnswer? Parse(string? text)
    {
        try
        {
            using var doc = JsonDocument.Parse(JsonLine(text));
            var j = doc.RootElement;
            if (j.ValueKind != JsonValueKind.Object)
                return null;
            string Str(JsonElement e, string name) => e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
            var active = PetFamily.Canon(Str(j, "active"));
            var hatched = PetFamily.Canon(Str(j, "hatched"));
            var egg = false;
            double hatchAt = 0;
            if (j.TryGetProperty("family", out var fam) && fam.ValueKind == JsonValueKind.Array)
            {
                foreach (var m in fam.EnumerateArray())
                {
                    if (PetFamily.Canon(Str(m, "species")) != active)
                        continue;
                    if (m.TryGetProperty("egg", out var e) && e.ValueKind == JsonValueKind.True)
                        egg = true;
                    if (m.TryGetProperty("hatch_at", out var h) && h.ValueKind == JsonValueKind.Number && h.TryGetDouble(out var at))
                        hatchAt = at;
                }
            }
            var off = j.TryGetProperty("off", out var o) && o.ValueKind == JsonValueKind.True;
            if (!j.TryGetProperty("life", out var life) || life.ValueKind != JsonValueKind.Object)
                return new PetLifeAnswer(off, active, egg, false, "teen", [], false, "calm", 100, "", "", Hatched: hatched, HatchAt: hatchAt);
            var tricks = life.TryGetProperty("tricks", out var t) && t.ValueKind == JsonValueKind.Array
                ? t.EnumerateArray().Where(x => x.ValueKind == JsonValueKind.String).Select(x => x.GetString() ?? "").ToList()
                : [];
            var stage = Str(life, "stage");
            return new PetLifeAnswer(off, active, egg, true, stage == "baby" ? "baby" : "teen", tricks,
                life.TryGetProperty("scarf", out var s) && s.ValueKind == JsonValueKind.True, Str(life, "mood") is { Length: > 0 } mood ? mood : "calm",
                life.TryGetProperty("tempo", out var tp) && tp.ValueKind == JsonValueKind.Number && tp.TryGetInt32(out var n) && n > 0 ? n : 100,
                Str(life, "cheer"), Str(life, "react"), Str(life, "line"),
                life.TryGetProperty("persist_ms", out var pm) && pm.ValueKind == JsonValueKind.Number && pm.TryGetInt32(out var ms) ? ms : 0,
                hatched, hatchAt);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>What <c>friday-ctl pet act</c> says it does next: "idle", "play", "dance" or "walk" (anything else, or nothing, is idle).</summary>
    public static string ParseMove(string? text)
    {
        try
        {
            using var doc = JsonDocument.Parse(JsonLine(text));
            if (doc.RootElement.ValueKind == JsonValueKind.Object && doc.RootElement.TryGetProperty("move", out var m) && m.GetString() is "play" or "dance" or "walk")
                return m.GetString()!;
        }
        catch (JsonException) { }
        return "idle";
    }
}

/// <summary>
/// One living pet's state and its rules: asleep or awake, the stage and tricks the engine reported, the
/// move it is playing, and the way it faces. Every method takes what the surroundings say (calm, motion,
/// working) and the time, so the rules are exact in a test. The window only draws the <see cref="Look"/>.
/// </summary>
public sealed class LivingPet
{
    public string Stage { get; private set; } = "teen";
    public IReadOnlyList<string> Tricks { get; private set; } = [];
    public bool Scarf { get; private set; }
    public string Mood { get; private set; } = "calm";
    public int Tempo { get; private set; } = 100;

    /// <summary>The engine says there is no life to show: pet-life off, an egg, or another pet. The pet is then the plain Cookie of the first slice.</summary>
    public bool Plain { get; private set; }

    /// <summary>The engine says the active pet is still an egg (it has no life yet, and does not react).</summary>
    public bool Egg { get; private set; }

    public bool Asleep { get; private set; }
    public bool FacingLeft { get; private set; }
    public PetMove Move { get; private set; }
    public DateTime AwakeUntil { get; private set; } = DateTime.MinValue;
    public DateTime HappyAt { get; private set; } = DateTime.MinValue;

    /// <summary>Where the walk that is playing ends: how far left of home (0: home).</summary>
    public double WalkTo { get; private set; }

    public bool Baby => !Plain && Stage == "baby";
    public bool WearsScarf => !Plain && Stage != "baby" && Scarf;

    /// <summary>Takes the engine's answer: the stage, tricks, scarf, mood and tempo (an off or egg answer, or another pet, makes it plain).</summary>
    public void Read(PetLifeAnswer a)
    {
        Plain = a.Off || a.Egg || (a.Active != "" && a.Active != "cookie");
        Egg = a.Egg;
        if (Plain)
        {
            Asleep = false;
            Stage = "teen";
            Tricks = [];
            Scarf = false;
            Mood = "calm";
            return;
        }
        if (!a.HasLife)
            return;
        Stage = a.Stage;
        Tricks = a.Tricks;
        Scarf = a.Scarf;
        Mood = a.Mood;
        Tempo = a.Tempo;
    }

    /// <summary>The switch went off, or the pet is gone: back to a plain awake pet that is not moving.</summary>
    public void Reset()
    {
        Plain = false;
        Egg = false;
        Stage = "teen";
        Tricks = [];
        Scarf = false;
        Mood = "calm";
        Tempo = 100;
        Asleep = false;
        FacingLeft = false;
        Move = PetMove.None;
        AwakeUntil = DateTime.MinValue;
    }

    /// <summary>A move ended (its sheet played out) or was stopped: back to one still frame.</summary>
    public void End() => Move = PetMove.None;

    /// <summary>
    /// FRIDAY's pose (the first slice's: thinking while it works, one cheer when an answer comes) arriving
    /// at <paramref name="pose"/> from <paramref name="before"/>. Work wakes it quietly and thinks; the
    /// cheer plays once when motion is allowed; thinking ends when work does (a cheer ends by itself).
    /// </summary>
    public void Pose(PetPose before, PetPose pose, bool motion, DateTime now)
    {
        // Thinking is as long as work is, so a drag or a card that stopped it does not lose it.
        if (pose == PetPose.Think)
        {
            if (before != PetPose.Think)
                Rouse(quiet: true, calm: true, motion: motion, now);
            Move = PetMove.Think;
            return;
        }
        if (pose == before)
            return;
        if (pose == PetPose.Happy)
        {
            if (motion)
            {
                Move = PetMove.Happy;
                HappyAt = now;
            }
        }
        else if (Move == PetMove.Think)
        {
            Move = PetMove.None;
        }
    }

    /// <summary>The cheer of a good answer becomes a dance for a teen with a high bond (the engine answers a moment later).</summary>
    public void Cheer(string cheer, bool motion, DateTime now)
    {
        if (cheer == "dance" && !Plain && !Baby && motion && Move == PetMove.Happy && now - HappyAt < TimeSpan.FromSeconds(1))
            Move = PetMove.Dance;
    }

    /// <summary>
    /// The pet noticed the machine (<see cref="PetReactions"/>): its happy sheet or its idle sheet, once, when nothing else is
    /// playing and animations are on. True when it plays. A sleeping pet does not wake for it, as on Linux.
    /// </summary>
    public bool React(PetReaction reaction, bool motion)
    {
        if (reaction == PetReaction.None || !motion || Move != PetMove.None)
            return false;
        Move = PetReactions.Move(reaction);
        return true;
    }

    /// <summary>A stroke's purr: a little cheer when nothing else is playing.</summary>
    public void Purr(string react, bool motion, DateTime now)
    {
        if (react == "purr" && motion && Move == PetMove.None)
        {
            Move = PetMove.Happy;
            HappyAt = now;
        }
    }

    /// <summary>Sleep: night (23:00 to 07:00), a tired pet, unless it was woken in the last half hour.</summary>
    public void NapIfDrowsy(DateTime now, bool calm, bool working)
    {
        var h = now.Hour;
        if ((h >= 23 || h < 7 || Mood == "sleepy") && now > AwakeUntil)
            Nap(calm, working);
    }

    /// <summary>Falls asleep (you are away, night, tired): a still curled frame. Never while hidden, held still or working.</summary>
    public void Nap(bool calm, bool working)
    {
        if (Plain || Asleep || !calm || working)
            return;
        Asleep = true;
        Move = PetMove.None;
    }

    /// <summary>
    /// Wakes (you are back, a click, a stroke, FRIDAY starts to work) and stays awake half an hour. With
    /// <paramref name="quiet"/>, or when it must not move, there is no stretch; otherwise a pet that has
    /// learned it stretches, and any other breathes once.
    /// </summary>
    public void Rouse(bool quiet, bool calm, bool motion, DateTime now)
    {
        if (!Asleep)
            return;
        Asleep = false;
        AwakeUntil = now + PetLiving.StayAwake;
        Move = quiet || !motion || !calm ? PetMove.None : !Baby && Tricks.Contains("stretch") ? PetMove.Stretch : PetMove.Idle;
    }

    /// <summary>
    /// The idle tick (every 45 s while nothing is playing, motion is allowed and it is calm): a sleeper
    /// breathes in its sleep sheet, a baby only breathes, and a teen asks the engine what it does next.
    /// </summary>
    public PetTick Tick(DateTime now, bool calm, bool working)
    {
        if (Plain)
            return PetTick.Done;
        if (!Asleep)
            NapIfDrowsy(now, calm, working);
        if (Asleep)
        {
            Move = Baby ? PetMove.Idle : PetMove.Sleep;
            return PetTick.Done;
        }
        if (Baby)
        {
            Move = PetMove.Idle;
            return PetTick.Done;
        }
        return PetTick.Ask;
    }

    /// <summary>May it set off on a walk now: calm, awake, not working, the pointer not on it, with room to go (coming home needs none).</summary>
    public bool CanWalk(bool calm, bool motion, bool working, bool pointerOn, double walkX, double room) =>
        !Plain && calm && motion && !working && !pointerOn && !Asleep && Move == PetMove.None && (walkX >= 1 || room >= PetLiving.WalkMin);

    /// <summary>The engine's answer to "what next": something else may have started while it answered, and then it is ignored.</summary>
    public void Act(string move, bool calm, bool motion, bool working, bool walkable, double walkX, double room)
    {
        if (Plain || Move != PetMove.None || Asleep || !calm || working || !motion)
            return;
        if (move == "walk" && walkable)
        {
            // Left from home, home from where it stands (the pet faces the way it goes and sits facing that way).
            FacingLeft = walkX < 1;
            WalkTo = WalkTarget(walkX, room);
            Move = PetMove.Walk;
        }
        else
        {
            Move = move == "play" ? PetMove.Play : move == "dance" ? PetMove.Dance : PetMove.Idle;
        }
    }

    /// <summary>Where a walk from <paramref name="walkX"/> ends: its room to the left from home, home from anywhere else.</summary>
    public static double WalkTarget(double walkX, double room) => walkX < 1 ? room : 0;

    /// <summary>The sheet drawn: a baby has its idle sheet for every state; a sleeping pet shows the sleep sheet (still, or a breath).</summary>
    public string Sheet => Baby ? "baby/idle"
        : Asleep && (Move == PetMove.None || Move == PetMove.Sleep) ? "sleep"
        : Move switch
        {
            PetMove.Think => "think",
            PetMove.Happy => "happy",
            PetMove.Walk => "walk",
            PetMove.Dance => "dance",
            PetMove.Stretch => "stretch",
            PetMove.Play => "play",
            PetMove.Sleep => "sleep",
            _ => "idle",
        };

    /// <summary>What the window draws now.</summary>
    public PetLook Look()
    {
        var sheet = Sheet;
        var scarf = WearsScarf && !Asleep && sheet is "idle" or "think" or "happy";
        return new PetLook(sheet, PetLiving.Cell(sheet), Move != PetMove.None, Move == PetMove.Think,
            Baby && Move == PetMove.None && Asleep ? PetLiving.BabyClosed : 0, FacingLeft, Baby, scarf,
            Baby && Asleep ? 0.6 : Mood == "sleepy" ? 0.8 : 1, PetLiving.FrameMs(Tempo),
            Move == PetMove.Walk ? WalkTo : null);
    }
}

/// <summary>
/// Stroking: the pointer travelling more than 260 px within 1.5 s over the pet pets it, at most once every
/// 20 s (FRIDAY Shell's rule). It owns no timer: every pointer move asks.
/// </summary>
public sealed class PetStroke
{
    private double _path, _lastX = -1;
    private DateTime _since = DateTime.MinValue, _last = DateTime.MinValue;

    /// <summary>The pointer is at <paramref name="x"/> now; true when that is a stroke.</summary>
    public bool Move(double x, DateTime now)
    {
        if ((now - _since).TotalMilliseconds > 1500)
        {
            _path = 0;
            _since = now;
        }
        if (_lastX >= 0)
            _path += Math.Abs(x - _lastX);
        _lastX = x;
        if (_path > 260 && (now - _last).TotalMilliseconds > 20000)
        {
            _path = 0;
            _last = now;
            return true;
        }
        return false;
    }

    public void Leave() => _lastX = -1;
}

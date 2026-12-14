using System.Globalization;

namespace FridayTray.Core;

/// <summary>What the pet is drawing: Cookie's sprite sheets, one per pose.</summary>
public enum PetPose { Idle, Think, Happy }

/// <summary>A rectangle in screen units (the tray works in device-independent ones).</summary>
public readonly record struct PetBox(double Left, double Top, double Width, double Height)
{
    public double Right => Left + Width;
    public double Bottom => Top + Height;
}

/// <summary>Everything that decides whether the pet may be on screen right now.</summary>
public readonly record struct PetSurroundings(bool SwitchOn, bool Private, bool Panicked, bool FullScreen, bool Locked, bool Quiet);

/// <summary>
/// The desktop pet (switch: <c>desktop-pet</c>, opt-in: its flag file in the
/// config folder, like Linux's pet, which this first slice mirrors): Cookie
/// in the bottom-right corner, thinking while FRIDAY works and cheering once
/// when an answer comes. The rules here are the parts that are not UI: which
/// sprite, when it hides, where it sits, and the file that remembers it.
/// </summary>
public static class DesktopPet
{
    public const string SwitchName = "desktop-pet";

    /// <summary>The pet's square, in device-independent pixels (Linux draws it 112 px too).</summary>
    public const double Size = 112;

    /// <summary>How far the pet sits from the edges of the work area until it is dragged.</summary>
    public const double Margin = 16;

    // A sheet is 8 columns by 6 rows of square frames (48), played at 8 a second.
    public const int Columns = 8, Rows = 6, Frames = Columns * Rows, FramesPerSecond = 8;

    /// <summary>The sheet's file, under Fluent/Pets/cookie.</summary>
    public static string Sheet(PetPose pose) => pose switch
    {
        PetPose.Think => "think",
        PetPose.Happy => "happy",
        _ => "idle",
    };

    /// <summary>Frame <paramref name="index"/> of a sheet as fractions of it (x, y, width, height).</summary>
    public static (double X, double Y, double W, double H) Frame(int index)
    {
        var i = Math.Clamp(index, 0, Frames - 1);
        return ((double)(i % Columns) / Columns, (double)(i / Columns) / Rows, 1.0 / Columns, 1.0 / Rows);
    }

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    public static string PositionFile(Paths p) => Path.Combine(p.ConfigDir, "desktop-pet-position");

    /// <summary>`panic` in the state folder: the kill switch's mark, the one the daemon reads.</summary>
    public static string PanicFile(Paths p) => Path.Combine(p.StateDir, "panic");

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>The pet steps aside in private mode, after panic, behind a full-screen app, video or game, while the screen is locked, and for the hour it was sent away.</summary>
    public static bool Visible(PetSurroundings s) => Visible(s, privatePose: false);

    /// <summary>The same, except that with <paramref name="privatePose"/> (switch pet-etiquette) the pet stays, still, in private mode.</summary>
    public static bool Visible(PetSurroundings s, bool privatePose) =>
        s.SwitchOn && (privatePose || !s.Private) && !s.Panicked && !s.FullScreen && !s.Locked && !s.Quiet;

    // SHQueryUserNotificationState: 1 not present (locked, screen saver), 2 busy
    // (a full-screen app), 3 a full-screen Direct3D app, 4 presentation mode,
    // 5 can notify, 6 quiet time, 7 a full-screen app from the Store.
    public static bool FullScreen(int notificationState) => notificationState is 2 or 3 or 4 or 7;

    public static bool Locked(int notificationState) => notificationState == 1;

    /// <summary>
    /// Where the pet goes: the saved spot when it is still on a screen (kept
    /// whole inside that screen's work area), else the bottom-right corner of
    /// the primary one (<paramref name="margin"/> from its right edge: the living pet's is wider). A monitor that went away takes the saved spot with it.
    /// </summary>
    public static PetBox Place((double X, double Y)? saved, IReadOnlyList<PetBox> workAreas, PetBox primary, double margin = Margin)
    {
        PetBox Fit(PetBox area, double x, double y) => new(
            Math.Clamp(x, area.Left, Math.Max(area.Left, area.Right - Size)),
            Math.Clamp(y, area.Top, Math.Max(area.Top, area.Bottom - Size)), Size, Size);

        if (saved is { } s)
        {
            // Any part of it on a screen keeps it there (a moved taskbar or a
            // smaller resolution only pulls it back in); none and it goes home.
            foreach (var area in workAreas)
            {
                if (s.X < area.Right && s.X + Size > area.Left && s.Y < area.Bottom && s.Y + Size > area.Top)
                    return Fit(area, s.X, s.Y);
            }
        }
        return Fit(primary, primary.Right - Size - margin, primary.Bottom - Size - Margin);
    }

    public static string FormatPosition(double x, double y) =>
        string.Create(CultureInfo.InvariantCulture, $"{Math.Round(x)},{Math.Round(y)}");

    public static (double X, double Y)? ParsePosition(string? text)
    {
        var parts = (text ?? "").Trim().Split(',');
        if (parts.Length == 2
            && double.TryParse(parts[0], NumberStyles.Float, CultureInfo.InvariantCulture, out var x)
            && double.TryParse(parts[1], NumberStyles.Float, CultureInfo.InvariantCulture, out var y)
            && double.IsFinite(x) && double.IsFinite(y))
            return (x, y);
        return null;
    }
}

/// <summary>
/// Which sprite, from what FRIDAY is doing: thinking while it works, a cheer
/// for <see cref="Cheer"/> once it finishes without failing, idle otherwise.
/// It only remembers the last busy state, so asking it again is free.
/// </summary>
public sealed class PetMood
{
    /// <summary>One play of the happy sheet: 48 frames at 8 a second.</summary>
    public static readonly TimeSpan Cheer = TimeSpan.FromSeconds(DesktopPet.Frames / (double)DesktopPet.FramesPerSecond);

    private bool _busy;
    private DateTime _cheerUntil = DateTime.MinValue;

    public PetPose Update(bool busy, DateTime now, bool failed = false)
    {
        if (_busy && !busy && !failed)
            _cheerUntil = now + Cheer;
        else if (busy || failed)
            _cheerUntil = DateTime.MinValue;
        _busy = busy;
        return busy ? PetPose.Think : now < _cheerUntil ? PetPose.Happy : PetPose.Idle;
    }
}

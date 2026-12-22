using System.Globalization;
using System.Text.RegularExpressions;

namespace FridayTray.Core;

public enum LocalKind { Battery, Timer, Settings, Brief, Clock, Calc }

/// <summary>A request this PC answers by itself.</summary>
public sealed record LocalCommand(LocalKind Kind, int Seconds = 0, string Label = "", string Uri = "", string Expr = "");

/// <summary>What the tray does with a <see cref="LocalCommand"/> before it runs it.</summary>
public enum LocalGate { Run, Stopped, Model }

/// <summary>
/// Requests the tray handles with no AI and nothing sent anywhere, like
/// `friday_local_command` in packaging/linux/friday: the battery, a timer, and
/// the Wi-Fi, Bluetooth and sound settings, "what's the brief", and under the
/// <c>instant-answers</c> switch the time, the date, arithmetic and percentages.
/// The phrases are the Linux ones: tests/fixtures/instant-answers.json holds the
/// golden cases both sides are tested against (what the tray leaves to the daemon,
/// as volume, media, brightness and unit conversions, is declared there).
/// Anything else goes to the model.
/// </summary>
public static partial class LocalCommands
{
    public const int MaxTimerSeconds = 24 * 3600;

    [GeneratedRegex(@"^(battery|battery (level|status)|how much battery( is left| do i have)?)$")]
    private static partial Regex BatteryRx();

    [GeneratedRegex(@"^(set )?(a )?timer (for )?(\d+) ?(s|sec|secs|seconds?|m|min|mins|minutes?|h|hr|hours?)$")]
    private static partial Regex TimerRx();

    [GeneratedRegex(@"^(open )?(the )?(wi-?fi|network|bluetooth|sound) (settings|controls)$")]
    private static partial Regex SettingsRx();

    /// <summary>"What did I miss?": answered by friday-ctl brief from FRIDAY's own records.</summary>
    [GeneratedRegex(@"^((so )?what did i miss|catch me up|brief me|(my |the )?morning brief|good morning,?( friday)?)$")]
    private static partial Regex BriefRx();

    // "what time is it" / "what's the date" (curly apostrophes count as straight ones).
    [GeneratedRegex(@"^(what('s| is)? (the )?time( is it)?|(tell me )?the (current )?time)( (right )?now)?$")]
    private static partial Regex TimeRx();

    [GeneratedRegex(@"^(what('s| is)? (the )?(date|day)( is it)?|what('s| is) today'?s date)( today)?$")]
    private static partial Regex DateRx();

    [GeneratedRegex(@"^(what is|what's|calculate|calc|compute|convert|how much is) ")]
    private static partial Regex MathLeadRx();

    [GeneratedRegex(@"\.?[0-9][0-9.,]*")]
    private static partial Regex NumberRunRx();

    [GeneratedRegex(@"^[1-9][0-9]{0,2}(,[0-9]{3})+(\.[0-9]+)?$")]
    private static partial Regex WesternGroupsRx();

    [GeneratedRegex(@"^[1-9][0-9]?(,[0-9]{2})*,[0-9]{3}(\.[0-9]+)?$")]
    private static partial Regex IndianGroupsRx();

    [GeneratedRegex(@"^([0-9]+(\.[0-9]+)?|\.[0-9]+)$")]
    private static partial Regex PlainDecimalRx();

    [GeneratedRegex(@"^([0-9.]+) ?% of ([0-9.]+)$")]
    private static partial Regex PercentRx();

    [GeneratedRegex(@"^[-0-9. ()+*/^x×÷]+$")]
    private static partial Regex ArithRx();

    // An operator that cannot be a date, version, phone number or "24/7": + * x × ÷ ^ anywhere,
    // - and / only with spaces around them.
    [GeneratedRegex(@"[0-9)] *[+*^x×÷] *[0-9(.]|[0-9)] [-/] [0-9(.]")]
    private static partial Regex OperatorRx();

    [GeneratedRegex(@"[0-9]*\.[0-9]*\.")]
    private static partial Regex DotsRx();

    // "2026 - 11 - 22": a date, not a subtraction.
    [GeneratedRegex(@"^[0-9]{4} +[-/] +[0-9]{1,2} +[-/] +[0-9]{1,2}$")]
    private static partial Regex DateLikeRx();

    /// <summary>The switch a command needs on (null: none), as on Linux: the brief has its own, the rest of the instant answers share one.</summary>
    public static string? Switch(LocalCommand cmd) => cmd.Kind switch
    {
        LocalKind.Brief => "brief",
        LocalKind.Clock or LocalKind.Calc => "instant-answers",
        _ => null,
    };

    /// <summary>
    /// Whether to run a command, say the tray is stopped, or leave it to the model: the panic switch
    /// stops every ask (Linux refuses before it looks at the words); a switch that is off sends the
    /// question on; private mode changes nothing here, as no local answer sends anything anywhere.
    /// </summary>
    public static LocalGate Gate(LocalCommand cmd, bool panicOn, Func<string, bool> featureOn) =>
        panicOn ? LocalGate.Stopped
        : Switch(cmd) is { } name && !featureOn(name) ? LocalGate.Model
        : LocalGate.Run;

    /// <param name="decimalMark">The computer's decimal mark ("." or ","); null: this PC's own.</param>
    public static LocalCommand? Parse(string? question, string? decimalMark = null)
    {
        var q = (question ?? "").Trim().ToLowerInvariant().TrimEnd(' ', '\t', '?', '.', '!');
        if (q.Length == 0 || q.Length > 80)
            return null;
        if (BatteryRx().IsMatch(q))
            return new LocalCommand(LocalKind.Battery);
        if (BriefRx().IsMatch(q))
            return new LocalCommand(LocalKind.Brief);
        var straight = q.Replace('\u2019', '\'');
        if (TimeRx().IsMatch(straight))
            return new LocalCommand(LocalKind.Clock, Label: "time");
        if (DateRx().IsMatch(straight))
            return new LocalCommand(LocalKind.Clock, Label: "date");
        if (MathExpression(straight, decimalMark ?? CultureInfo.CurrentCulture.NumberFormat.NumberDecimalSeparator) is { } expr
            && Evaluate(expr) is { } value && Format(value) is not null)
            return new LocalCommand(LocalKind.Calc, Expr: expr);
        if (TimerRx().Match(q) is { Success: true } t)
        {
            if (!int.TryParse(t.Groups[4].Value, out var n) || n <= 0)
                return null;
            var unit = t.Groups[5].Value[0];
            var (secs, word) = unit switch
            {
                's' => (n, "second"),
                'm' => (n * 60, "minute"),
                _ => (n * 3600, "hour"),
            };
            if (secs > MaxTimerSeconds || n > 100_000)
                return null;
            return new LocalCommand(LocalKind.Timer, secs, n == 1 ? $"{n} {word}" : $"{n} {word}s");
        }
        if (SettingsRx().Match(q) is { Success: true } s)
        {
            var which = s.Groups[3].Value;
            return which switch
            {
                "bluetooth" => new LocalCommand(LocalKind.Settings, Label: "Bluetooth", Uri: "ms-settings:bluetooth"),
                "sound" => new LocalCommand(LocalKind.Settings, Label: "sound", Uri: "ms-settings:sound"),
                _ => new LocalCommand(LocalKind.Settings, Label: "Wi-Fi", Uri: "ms-settings:network-wifi"),
            };
        }
        return null;
    }

    /// <summary>
    /// The arithmetic or percentage in a question, as the Linux CLI reads it ("15% of 80" is
    /// 15/100*80); null for anything else, unit conversions included (they need a units library).
    /// </summary>
    public static string? MathExpression(string q, string decimalMark)
    {
        q = MathLeadRx().Replace(q, "");
        // One rule, from the computer's own decimal mark, never a guess from the shape of the number.
        // A dot is the mark: a dot is a decimal point (0.125, 1.000, .5) and a comma is accepted only in
        // valid groups (1,500 or 1,00,000); anything else ("1,5") goes to the model. Not a dot: any
        // number with a dot or a comma goes to the model.
        foreach (Match run in NumberRunRx().Matches(q))
        {
            var r = run.Value;
            if (r.IndexOfAny(['.', ',']) < 0)
                continue;
            if (decimalMark != "." || !(WesternGroupsRx().IsMatch(r) || IndianGroupsRx().IsMatch(r) || PlainDecimalRx().IsMatch(r)))
                return null;
        }
        q = q.Replace(",", "");
        if (DateLikeRx().IsMatch(q))
            return null;
        if (PercentRx().Match(q) is { Success: true } p)
            return $"{p.Groups[1].Value}/100*{p.Groups[2].Value}";
        if (ArithRx().IsMatch(q) && OperatorRx().IsMatch(q) && !DotsRx().IsMatch(q))
            return q.Replace('x', '*').Replace('×', '*').Replace('÷', '/');
        return null;
    }

    /// <summary>The value of an arithmetic expression (+ - * / ^, brackets, a leading minus), or null when it is not one or has no value (a division by zero).</summary>
    public static double? Evaluate(string expr)
    {
        var s = expr.Replace(" ", "");
        var i = 0;
        var depth = 0;
        const int MaxDepth = 64;
        double? Sum()
        {
            var v = Term();
            while (v is not null && i < s.Length && s[i] is '+' or '-')
            {
                var op = s[i++];
                var r = Term();
                v = r is null ? null : op == '+' ? v + r : v - r;
            }
            return v;
        }
        double? Term()
        {
            var v = Unary();
            while (v is not null && i < s.Length && s[i] is '*' or '/')
            {
                var op = s[i++];
                var r = Unary();
                v = r is null || (op == '/' && r == 0) ? null : op == '*' ? v * r : v / r;
            }
            return v;
        }
        double? Power()
        {
            var b = Primary();
            if (b is null || i >= s.Length || s[i] != '^')
                return b;
            i++;
            var e = Unary();
            return e is null ? null : Math.Pow(b.Value, e.Value);
        }
        // A sign binds looser than a power: -2 ^ 2 is -(2 ^ 2), as qalc reads it.
        double? Unary()
        {
            if (i < s.Length && s[i] is '-' or '+')
            {
                var minus = s[i++] == '-';
                if (++depth > MaxDepth)
                    return null;
                var v = Unary();
                depth--;
                return minus ? -v : v;
            }
            return Power();
        }
        double? Primary()
        {
            if (i < s.Length && s[i] == '(')
            {
                i++;
                if (++depth > MaxDepth)
                    return null;
                var v = Sum();
                depth--;
                if (i >= s.Length || s[i] != ')')
                    return null;
                i++;
                return v;
            }
            var start = i;
            while (i < s.Length && (char.IsAsciiDigit(s[i]) || s[i] == '.'))
                i++;
            return double.TryParse(s.AsSpan(start, i - start), NumberStyles.Float, CultureInfo.InvariantCulture, out var n) ? n : null;
        }
        var result = Sum();
        return result is { } d && i == s.Length && double.IsFinite(d) ? d : null;
    }

    /// <summary>A result as digits, ten significant at most; null when it would not read honestly (too big, too small, an exponent).</summary>
    public static string? Format(double d, CultureInfo? culture = null)
    {
        if (d == 0)
            return "0";
        var a = Math.Abs(d);
        if (a >= 1e15 || a < 1e-4)
            return null;
        if (d == Math.Floor(d))
            return d.ToString("F0", CultureInfo.InvariantCulture);
        var text = d.ToString("G10", CultureInfo.InvariantCulture);
        if (text.Contains('E'))
            return null;
        // The computer's own decimal mark, and no grouping.
        return text.Replace(".", (culture ?? CultureInfo.CurrentCulture).NumberFormat.NumberDecimalSeparator);
    }

    /// <summary>"2+2 = 4": the expression as asked and its value.</summary>
    public static string CalcAnswer(LocalCommand c, CultureInfo? culture = null) =>
        $"{c.Expr} = {(Evaluate(c.Expr) is { } v ? Format(v, culture) : null) ?? "?"}";

    /// <summary>"It's 14:05." or "It's 2:05 PM." in the PC's own time and date formats, "Today is ...".</summary>
    public static string ClockAnswer(LocalCommand c, DateTime now, CultureInfo culture) =>
        c.Label == "date"
            ? $"Today is {now.ToString("D", culture)}."
            : $"It's {now.ToString("t", culture)}.";

    /// <summary>
    /// Whether a local answer may be given for this ask at all: a plain typed or spoken question with nothing
    /// attached. A selection, the screen or window context, a dropped text or file, or a file in the ask
    /// box all mean the person asked about that, so the question goes on to the model.
    /// </summary>
    public static bool NothingAttached(bool plainAsk, bool hasContext, bool hasAttachedFile, bool hasDroppedText, bool hasDroppedFile) =>
        plainAsk && !hasContext && !hasAttachedFile && !hasDroppedText && !hasDroppedFile;

    /// <summary>
    /// `friday-tray --local "<words>"` for tests: what the tray's own local path says to these words, with
    /// no window. Exit 0 and the answer; 1 not a local question (it would go to the model); 4 stopped by
    /// panic; 3 a local command with an effect or a reading of this PC (a timer, a settings page, the
    /// battery, the brief), which this mode never runs.
    /// </summary>
    public static (int Exit, string Text) Try(string? question, bool panicOn, Func<string, bool> featureOn, DateTime now, CultureInfo culture)
    {
        if (Parse(question, culture.NumberFormat.NumberDecimalSeparator) is not { } cmd)
            return (1, "not a local question");
        switch (Gate(cmd, panicOn, featureOn))
        {
            case LocalGate.Model: return (1, "not local: its switch is off");
            case LocalGate.Stopped: return (4, "FRIDAY is stopped by the panic switch");
        }
        return cmd.Kind switch
        {
            LocalKind.Clock => (0, ClockAnswer(cmd, now, culture)),
            LocalKind.Calc => (0, CalcAnswer(cmd, culture)),
            _ => (3, "a local command this mode does not run"),
        };
    }

    /// <summary>friday.env; when it cannot be read, a set with instant answers off (fail closed).</summary>
    public static IReadOnlyDictionary<string, string> SafeEnv(Paths paths)
    {
        try { return EnvFile.Load(paths.EnvFile); }
        // The switches cannot be read: instant answers are OFF (fail closed), the question goes to the model.
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return EnvFile.Parse(AppSettings.WithFeature("", "instant-answers", false));
        }
    }

    /// <summary><see cref="Try"/> with the panic marker and the switches read from this user's FRIDAY folders (the ones the tray reads).</summary>
    public static (int Exit, string Text) TryFor(Paths paths, string? question, DateTime now, CultureInfo culture)
    {
        var env = SafeEnv(paths);
        return Try(question, PanicSwitch.On(paths), name => AppSettings.FeatureOn(env, name), now, culture);
    }

    /// <summary>The answer to a battery question. <paramref name="percent"/> is null with no battery.</summary>
    public static string BatteryAnswer(int? percent, bool pluggedIn, bool charging)
    {
        if (percent is not { } p || p is < 0 or > 100)
            return "This computer has no battery.";
        var state = charging ? "charging" : pluggedIn ? "plugged in" : "discharging";
        return $"Battery: {p}% ({state}).";
    }

    public static string TimerAnswer(LocalCommand c) => $"Timer set for {c.Label}.";

    public static string SettingsAnswer(LocalCommand c) => $"Opened {c.Label} settings.";
}

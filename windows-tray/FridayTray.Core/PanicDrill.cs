using System.Text;
using System.Text.Json;

namespace FridayTray.Core;

public sealed record PanicTarget(string Kind, string Summary, bool Ok, string Why = "");

public sealed record PanicDrillReport(
    bool Ok,
    bool TurnedOff,
    string Verdict,
    IReadOnlyList<PanicTarget> Targets);

/// <summary>
/// Parses and formats <c>friday-ctl panic drill --json</c> output for Settings.
/// </summary>
public static class PanicDrill
{
    public const string Feature = "panic-drill";

    public static readonly string[] CtlArgs = ["panic", "drill", "--json"];

    public const string DisabledMessage =
        "The panic drill is turned off (Settings -> General -> Features -> panic-drill).";

    public static bool Enabled(IReadOnlyDictionary<string, string> env) =>
        AppSettings.FeatureOn(env, Feature);

    public static PanicDrillReport? Parse(string? json)
    {
        if (string.IsNullOrWhiteSpace(json))
            return null;
        try
        {
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
                return null;
            if (!root.TryGetProperty("ok", out var okEl)
                || okEl.ValueKind is not (JsonValueKind.True or JsonValueKind.False))
                return null;

            var ok = okEl.ValueKind == JsonValueKind.True;
            var turnedOff = root.TryGetProperty("turned_off", out var offEl)
                && offEl.ValueKind == JsonValueKind.True;
            var verdict = root.TryGetProperty("verdict", out var vEl) && vEl.ValueKind == JsonValueKind.String
                ? vEl.GetString() ?? ""
                : "";

            var targets = new List<PanicTarget>();
            if (root.TryGetProperty("targets", out var tEl) && tEl.ValueKind == JsonValueKind.Array)
            {
                foreach (var item in tEl.EnumerateArray())
                {
                    if (item.ValueKind != JsonValueKind.Object)
                        continue;
                    var kind = item.TryGetProperty("kind", out var kEl) && kEl.ValueKind == JsonValueKind.String
                        ? kEl.GetString() ?? ""
                        : "";
                    var summary = item.TryGetProperty("summary", out var sEl) && sEl.ValueKind == JsonValueKind.String
                        ? sEl.GetString() ?? ""
                        : "";
                    if (string.IsNullOrWhiteSpace(kind) && string.IsNullOrWhiteSpace(summary))
                        continue;
                    var itemOk = item.TryGetProperty("ok", out var itemOkEl)
                        && itemOkEl.ValueKind == JsonValueKind.True;
                    var why = item.TryGetProperty("why", out var wEl) && wEl.ValueKind == JsonValueKind.String
                        ? wEl.GetString() ?? ""
                        : "";
                    targets.Add(new PanicTarget(kind, summary, itemOk, why));
                }
            }

            return new PanicDrillReport(ok, turnedOff, verdict, targets);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    public static string Format(string? json)
    {
        var report = Parse(json);
        if (report is null)
            return "Could not read panic drill output.";
        if (report.TurnedOff)
            return string.IsNullOrWhiteSpace(report.Verdict) ? DisabledMessage : report.Verdict;

        var sb = new StringBuilder();
        foreach (var target in report.Targets)
        {
            if (string.IsNullOrWhiteSpace(target.Summary))
                continue;
            if (sb.Length > 0)
                sb.AppendLine();
            sb.Append(target.Summary);
        }
        if (!string.IsNullOrWhiteSpace(report.Verdict))
        {
            if (sb.Length > 0)
                sb.AppendLine();
            sb.Append(report.Verdict);
        }
        return sb.Length > 0 ? sb.ToString() : "Could not read panic drill output.";
    }

    public static (bool Success, string Text) FormatOutcome(bool ctlOk, string? output, int exitCode)
    {
        var report = Parse(output);
        if (report is null)
        {
            var fallback = string.IsNullOrWhiteSpace(output)
                ? "Could not run the kill switch test."
                : output.Trim();
            return (false, fallback);
        }
        if (report.TurnedOff)
            return (false, Format(output));
        return (ctlOk && exitCode == 0 && report.Ok, Format(output));
    }
}

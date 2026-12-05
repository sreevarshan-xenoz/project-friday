using System.Text;
using System.Text.Json;

namespace FridayTray.Core;

public sealed record SetupCheckItem(string Name, string Status, bool Ok, string Hint);

/// <summary>
/// Parses and formats <c>friday-ctl check --json</c> output for Settings.
/// </summary>
public static class SetupCheck
{
    public static IReadOnlyList<SetupCheckItem> Parse(string? json)
    {
        if (string.IsNullOrWhiteSpace(json))
            return [];
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Array)
                return [];
            var items = new List<SetupCheckItem>();
            foreach (var el in doc.RootElement.EnumerateArray())
            {
                if (el.ValueKind != JsonValueKind.Object)
                    continue;
                var name = el.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String
                    ? n.GetString() ?? ""
                    : "";
                if (string.IsNullOrWhiteSpace(name))
                    continue;
                var ok = el.TryGetProperty("ok", out var o) && o.ValueKind == JsonValueKind.True;
                var status = el.TryGetProperty("status", out var s) && s.ValueKind == JsonValueKind.String
                    ? s.GetString() ?? (ok ? "ok" : "needs attention")
                    : (ok ? "ok" : "needs attention");
                var hint = el.TryGetProperty("hint", out var h) && h.ValueKind == JsonValueKind.String
                    ? h.GetString() ?? ""
                    : "";
                items.Add(new SetupCheckItem(name, status, ok, hint));
            }
            return items;
        }
        catch (JsonException)
        {
            return [];
        }
    }

    public static string Format(string? json)
    {
        var items = Parse(json);
        if (items.Count == 0)
            return "Could not read setup check output.";
        var sb = new StringBuilder();
        foreach (var item in items)
        {
            if (sb.Length > 0)
                sb.AppendLine();
            sb.Append(item.Name).Append(": ").Append(item.Status);
            if (!string.IsNullOrWhiteSpace(item.Hint))
                sb.Append(" - ").Append(item.Hint);
        }
        return sb.ToString();
    }
}

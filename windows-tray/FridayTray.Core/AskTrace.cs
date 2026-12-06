namespace FridayTray.Core;

public sealed record TraceResult(bool CanCopy, string TraceText, string Message);

/// <summary>
/// Interprets <c>friday-ctl trace</c> output for Settings ("Copy last ask trace").
/// </summary>
public static class AskTrace
{
    public const string SwitchName = "trace";
    public static readonly string[] CtlArgs = ["trace"];

    public static TraceResult Interpret(bool ok, string? output)
    {
        var trimmed = (output ?? "").Trim();
        if (!ok)
        {
            var err = trimmed.Length > 0 ? trimmed : "Could not read the last ask trace.";
            return new TraceResult(false, "", err);
        }
        if (trimmed.Length == 0)
            return new TraceResult(false, "", "No ask trace available.");
        if (trimmed.StartsWith("Ask:", StringComparison.Ordinal))
            return new TraceResult(true, trimmed.ReplaceLineEndings(), "Copied last ask trace to clipboard.");
        return new TraceResult(false, "", trimmed);
    }
}

namespace FridayTray.Core;

/// <summary>
/// Three starter chips offered in an empty generic ask box when no app-specific
/// suggestion applies (switch: starter-chips). Plain fixed strings; nothing is
/// read or sent until the person clicks one.
/// </summary>
public static class StarterChips
{
    public static readonly IReadOnlyList<string> Defaults =
    [
        "What's on my screen?",
        "Summarize what I selected",
        "Explain this",
    ];

    public static IReadOnlyList<string> For(IReadOnlyCollection<string>? appSuggestions, bool inputIsEmpty, bool enabled = true) =>
        enabled && inputIsEmpty && (appSuggestions is null || appSuggestions.Count == 0)
            ? Defaults
            : [];
}

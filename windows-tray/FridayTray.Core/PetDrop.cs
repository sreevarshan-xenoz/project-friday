using System.Text;
using System.Text.RegularExpressions;

namespace FridayTray.Core;

/// <summary>What was dropped on the pet.</summary>
public enum PetDropKind { Files, Text, Url }

/// <summary>What a card button asks to do with it.</summary>
public enum PetDropVerb { Summarise, Explain, What, Ask }

/// <summary>What the pet caught and is showing; nothing of it has been read.</summary>
public sealed record PetDropItem(PetDropKind Kind, IReadOnlyList<string> Files, string Text, string Url);

/// <summary>The ask that a confirmed drop becomes: the question as typed through the ordinary path, and for text the text as its context.</summary>
public sealed record PetDropAsk(string Question, string? Text, bool IsFile);

/// <summary>What <see cref="PetDrop.Build"/> made: the ask, or why there is none.</summary>
public sealed record PetDropBuilt(PetDropAsk? Ask, string? Refusal);

/// <summary>
/// Files, text and links dropped on the desktop pet (switch: <c>pet-drop</c>, opt-in, the same name,
/// default, words and limits as on Linux). A drop only stages: the pet shows a small card beside it
/// with exactly what it caught (file names, the first 80 characters of a text, a link's host and
/// path) and waits. Nothing is read or sent until a button on the card is pressed, and then it goes
/// through the ordinary typed-ask path. Private mode, panic, a full-screen app and a talk in progress
/// refuse a drop. The rules here are the parts that are not UI.
/// </summary>
public static partial class PetDrop
{
    public const string SwitchName = "pet-drop";

    /// <summary>FRIDAY Shell's limits: twenty files, 4000 characters of text, five names and eighty characters shown.</summary>
    public const int MaxFiles = 20, MaxText = 4000, ShownFiles = 5, ShownChars = 80;

    /// <summary>The card opens at least this far (device-independent pixels) from where the pointer was on the pet.</summary>
    public const double MinGap = 200;

    public const string Unread = "Nothing has been read or sent yet.";
    public const string OneAtATime = "FRIDAY reads one file at a time: the one marked >. Click a name to change it.";
    public const string NoSecretText = "That text looks like a password or token, so I won't send it.";
    public const string NoQuoteName = "I can't take a file with a quote or a line break in its name.";
    public const string NoMentions = "File mentions are turned off in Settings, so I can't read that file.";

    /// <summary>The data formats a drop is taken from.</summary>
    public static readonly string[] Formats = ["FileDrop", "UnicodeText", "Text", "UniformResourceLocatorW", "UniformResourceLocator"];

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>
    /// Does the pet take a drop now? Only with the switch on and the pet on screen and not private (the
    /// private pose refuses too), and not while a talk is held.
    /// </summary>
    public static bool Accepts(bool switchOn, PetSurroundings s, bool listening) =>
        switchOn && DesktopPet.Visible(s) && !listening;

    /// <summary>
    /// What the pet caught from a drop's files, text and links, or null (it refuses): files first (twenty at
    /// most, folders left out), then a web link, then text (4000 characters at most). A link must be
    /// http or https and carry no login.
    /// </summary>
    public static PetDropItem? Caught(IEnumerable<string>? files, string? text, IEnumerable<string>? urls, Func<string, bool> isFolder)
    {
        var list = (files ?? []).Where(f => !string.IsNullOrWhiteSpace(f)).ToList();
        if (list.Count > 0)
        {
            var taken = list.Where(f => !isFolder(f)).Take(MaxFiles).ToList();
            return taken.Count == 0 ? null : new PetDropItem(PetDropKind.Files, taken, "", "");
        }
        var plain = (text ?? "").Trim();
        var link = (urls ?? []).Select(u => u.Trim()).FirstOrDefault(u => SchemeStart().IsMatch(u)) ?? (HttpOnly().IsMatch(plain) ? plain : "");
        if (link != "")
            return LinkOk(link) ? new PetDropItem(PetDropKind.Url, [], "", link) : null;
        if (plain != "")
            return new PetDropItem(PetDropKind.Text, [], plain.Length > MaxText ? plain[..MaxText] : plain, "");
        return null;
    }

    /// <summary>A web address with no spaces or quotes, and never one with a login in it.</summary>
    public static bool LinkOk(string url)
    {
        if (!HttpOnlyNoQuote().IsMatch(url))
            return false;
        var host = SchemeStart().Replace(url, "").Split('/', '?', '#')[0];
        return !host.Contains('@');
    }

    /// <summary>What the card's heading says it caught.</summary>
    public static string Head(PetDropItem item) => item.Kind switch
    {
        PetDropKind.Files => item.Files.Count == 1 ? "1 file" : item.Files.Count + " files",
        PetDropKind.Text => "Text, " + item.Text.Length + " characters",
        _ => "A web link",
    };

    /// <summary>The text under the heading: a text's first 80 characters, a link's host and path (no query), nothing for files.</summary>
    public static string Shown(PetDropItem item)
    {
        if (item.Kind == PetDropKind.Text)
        {
            var one = Whitespace().Replace(item.Text, " ").Trim();
            return (one.Length > ShownChars ? one[..ShownChars] : one) + (one.Length > ShownChars ? "..." : "");
        }
        if (item.Kind == PetDropKind.Url)
        {
            var bare = SchemeStart().Replace(item.Url, "");
            var cut = bare.IndexOfAny(['?', '#']);
            return cut >= 0 ? bare[..cut] : bare;
        }
        return "";
    }

    /// <summary>The names the card lists (the first five), and how many more there are.</summary>
    public static IReadOnlyList<string> Names(PetDropItem item) =>
        item.Files.Take(ShownFiles).Select(f => f.TrimEnd('\\', '/')[(f.TrimEnd('\\', '/').LastIndexOfAny(['\\', '/']) + 1)..] is { Length: > 0 } n ? n : f).ToList();

    public static int More(PetDropItem item) => Math.Max(0, item.Files.Count - ShownFiles);

    /// <summary>The buttons the card offers (Cancel is always there): Summarise; Explain, not for a link; What is this?, only for a file; Ask...</summary>
    public static IReadOnlyList<PetDropVerb> Verbs(PetDropKind kind) =>
    [
        PetDropVerb.Summarise,
        .. kind == PetDropKind.Url ? [] : new[] { PetDropVerb.Explain },
        .. kind == PetDropKind.Files ? new[] { PetDropVerb.What } : [],
        PetDropVerb.Ask,
    ];

    public static string Label(PetDropVerb verb) => verb switch
    {
        PetDropVerb.Summarise => "Summarise",
        PetDropVerb.Explain => "Explain",
        PetDropVerb.What => "What is this?",
        _ => "Ask...",
    };

    /// <summary>The question each button asks (Ask... takes the person's own).</summary>
    public static string? Question(PetDropVerb verb) => verb switch
    {
        PetDropVerb.Summarise => "Summarize this",
        PetDropVerb.Explain => "Explain this simply",
        PetDropVerb.What => "What is this, in short?",
        _ => null,
    };

    /// <summary>The card's room for the pointer: how far past the pet's left edge it opens, given where the pointer was on the pet.</summary>
    public static double Extra(double pointerFromLeft) => Math.Max(8, MinGap - 4 - pointerFromLeft);

    /// <summary>The box's hint for Ask...: what it is about.</summary>
    public static string AskHint(PetDropItem item, int pick) => "Ask about " + (item.Kind switch
    {
        PetDropKind.Files => Names(item).ElementAtOrDefault(Math.Clamp(pick, 0, Math.Max(0, Names(item).Count - 1))) ?? "the file",
        PetDropKind.Url => "this link",
        _ => "this text",
    }) + "…";

    /// <summary>
    /// The ask a confirmed drop becomes. A file goes in as the question's own <c>@file "path"</c> (the way
    /// FRIDAY Shell does it, so the ordinary file rules apply: text, PDF and documents only, never a key
    /// file or a picture) and a link as the address in the question (FRIDAY's page reader fetches it, with
    /// its usual consent). Text is the ask's context, never a file read (an @file inside it is only content)
    /// and never a password- or token-shaped one.
    /// </summary>
    public static PetDropBuilt Build(PetDropItem item, int pick, string? question)
    {
        var q = (question ?? "").Trim();
        if (q.Length == 0)
            return new(null, null);
        switch (item.Kind)
        {
            case PetDropKind.Files:
                var path = item.Files.Count == 0 ? "" : item.Files[Math.Clamp(pick, 0, item.Files.Count - 1)];
                if (path == "" || path.Contains('"') || path.Contains('\n') || path.Contains('\r'))
                    return new(null, NoQuoteName);
                return new(new PetDropAsk(q + " @file \"" + path + "\"", null, true), null);
            case PetDropKind.Url:
                return LinkOk(item.Url) ? new(new PetDropAsk(q + " " + item.Url, null, false), null) : new(null, null);
            default:
                if (string.IsNullOrWhiteSpace(item.Text))
                    return new(null, null);
                return Asking.LooksLikeSecret(item.Text) ? new(null, NoSecretText) : new(new PetDropAsk(q, item.Text, false), null);
        }
    }

    /// <summary>A link from a browser's drag: the clipboard format holds the address, wide (UTF-16) or ANSI, ended by a zero.</summary>
    public static string? DecodeLink(byte[]? bytes, bool wide)
    {
        if (bytes is null || bytes.Length == 0)
            return null;
        var text = (wide ? Encoding.Unicode : Encoding.Latin1).GetString(bytes);
        var end = text.IndexOf('\0');
        var link = (end >= 0 ? text[..end] : text).Trim();
        return link.Length == 0 ? null : link;
    }

    [GeneratedRegex(@"^https?://", RegexOptions.IgnoreCase)]
    private static partial Regex SchemeStart();

    [GeneratedRegex(@"^https?://\S+$", RegexOptions.IgnoreCase)]
    private static partial Regex HttpOnly();

    [GeneratedRegex("^https?://[^\\s\"]+$", RegexOptions.IgnoreCase)]
    private static partial Regex HttpOnlyNoQuote();

    [GeneratedRegex(@"\s+")]
    private static partial Regex Whitespace();
}

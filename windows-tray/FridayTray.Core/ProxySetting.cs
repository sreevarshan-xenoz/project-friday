namespace FridayTray.Core;

/// <summary>
/// The proxy FRIDAY's own requests use: HTTPS_PROXY in friday.env. Same rules
/// as `friday proxy` on Linux (services/mobile/src/proxy.rs). Credentials are
/// never shown.
/// </summary>
public static class ProxySetting
{
    public const string Name = "HTTPS_PROXY";

    /// <summary>http://, https:// or socks5:// with a host, no spaces, none of the quote, backslash, $ or backtick characters.</summary>
    public static bool Valid(string? s)
    {
        s = s?.Trim() ?? "";
        if (s.Length == 0 || s.Any(c => char.IsWhiteSpace(c) || char.IsControl(c) || c is '"' or '\'' or '\\' or '$' or '`'))
            return false;
        var sep = s.IndexOf("://", StringComparison.Ordinal);
        if (sep < 0 || !s[..sep].ToLowerInvariant().Equals("http") && !s[..sep].ToLowerInvariant().Equals("https") && !s[..sep].ToLowerInvariant().Equals("socks5"))
            return false;
        var rest = s[(sep + 3)..];
        var end = rest.IndexOfAny(['/', '?', '#']);
        var authority = end < 0 ? rest : rest[..end];
        var host = authority[(authority.LastIndexOf('@') + 1)..];
        if (host.StartsWith('['))
            return host.Contains(']') && !host.StartsWith("[]");
        return host.Length > 0 && !host.StartsWith(':');
    }

    /// <summary>The URL with any user:secret@ shown as ***@; text that is not a URL is never echoed.</summary>
    public static string Mask(string? s)
    {
        s = s?.Trim() ?? "";
        var sep = s.IndexOf("://", StringComparison.Ordinal);
        if (sep < 0)
            return "***";
        var rest = s[(sep + 3)..];
        var end = rest.IndexOfAny(['/', '?', '#']);
        var authority = end < 0 ? rest : rest[..end];
        var tail = end < 0 ? "" : rest[end..];
        var at = authority.LastIndexOf('@');
        return at >= 0 ? $"{s[..sep]}://***@{authority[(at + 1)..]}{tail}" : $"{s[..sep]}://{authority}{tail}";
    }

    /// <summary>The proxy in the environment, or null when none is set.</summary>
    public static string? Current(IReadOnlyDictionary<string, string> env) =>
        env.TryGetValue(Name, out var v) && Valid(v) ? v.Trim() : null;

    /// <summary>
    /// The file with the proxy set (and NO_PROXY for local calls when it has
    /// none), or removed when <paramref name="url"/> is empty. Call
    /// <see cref="Valid"/> first: an invalid value is left out.
    /// </summary>
    public static string With(string existing, string? url)
    {
        if (string.IsNullOrWhiteSpace(url) || !Valid(url))
            return EnvFile.WithSetting(existing, Name, null);
        var set = EnvFile.WithSetting(existing, Name, url.Trim());
        return EnvFile.Parse(set).ContainsKey("NO_PROXY")
            ? set
            : EnvFile.WithSetting(set, "NO_PROXY", "localhost,127.0.0.1,::1");
    }
}

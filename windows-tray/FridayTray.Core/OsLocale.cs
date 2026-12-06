using System.Globalization;

namespace FridayTray.Core;

/// <summary>
/// Maps Windows' display culture (<see cref="CultureInfo.CurrentUICulture"/>)
/// to a POSIX <c>LANG</c> value (e.g. <c>de_DE.UTF-8</c>) so the daemon's
/// <c>os_language_from_env</c> detects it when <c>LANG</c> and <c>LC_ALL</c>
/// are unset.
/// </summary>
public static class OsLocale
{
    /// <summary>
    /// Formats <paramref name="culture"/> as a UTF-8 POSIX locale string
    /// (e.g. <c>de-DE</c> -> <c>de_DE.UTF-8</c>), or null when invariant or empty.
    /// </summary>
    public static string? PosixLocale(CultureInfo? culture = null)
    {
        var name = (culture ?? CultureInfo.CurrentUICulture).Name.Trim();
        if (name.Length == 0)
            return null;
        var clean = name.Split('.', '@')[0].Replace('-', '_');
        return clean.Length == 0 ? null : $"{clean}.UTF-8";
    }

    /// <summary>
    /// Sets <c>LANG</c> in <paramref name="env"/> from <paramref name="culture"/>
    /// (defaulting to <see cref="CultureInfo.CurrentUICulture"/>) when neither
    /// <c>LANG</c> nor <c>LC_ALL</c> is already set in <paramref name="env"/> or
    /// the current process environment.
    /// </summary>
    public static void Apply(
        IDictionary<string, string> env,
        CultureInfo? culture = null,
        Func<string, string?>? getProcessEnv = null)
    {
        getProcessEnv ??= Environment.GetEnvironmentVariable;
        if (IsSet(env, "LANG", getProcessEnv) || IsSet(env, "LC_ALL", getProcessEnv))
            return;
        if (PosixLocale(culture) is { } lang)
            env["LANG"] = lang;
    }

    private static bool IsSet(
        IDictionary<string, string> env,
        string key,
        Func<string, string?> getProcessEnv)
    {
        if (env.TryGetValue(key, out var val))
            return !string.IsNullOrWhiteSpace(val);
        return !string.IsNullOrWhiteSpace(getProcessEnv(key));
    }
}

using System.Globalization;
using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class OsLocaleTests
{
    [Theory]
    [InlineData("de-DE", "de_DE.UTF-8")]
    [InlineData("en-US", "en_US.UTF-8")]
    [InlineData("pt-BR", "pt_BR.UTF-8")]
    [InlineData("de", "de.UTF-8")]
    [InlineData("zh-Hans-CN", "zh_Hans_CN.UTF-8")]
    public void PosixLocale_formats_culture_names_for_daemon(string cultureName, string expected) =>
        Assert.Equal(expected, OsLocale.PosixLocale(CultureInfo.GetCultureInfo(cultureName)));

    [Fact]
    public void PosixLocale_returns_null_for_invariant_culture() =>
        Assert.Null(OsLocale.PosixLocale(CultureInfo.InvariantCulture));

    [Fact]
    public void Apply_sets_LANG_when_LANG_and_LC_ALL_are_unset()
    {
        var env = new Dictionary<string, string>();
        OsLocale.Apply(env, CultureInfo.GetCultureInfo("de-DE"), _ => null);
        Assert.Equal("de_DE.UTF-8", env["LANG"]);
    }

    [Fact]
    public void Apply_does_not_override_existing_LANG_or_LC_ALL_in_env_or_process()
    {
        var withLang = new Dictionary<string, string> { ["LANG"] = "fr_FR.UTF-8" };
        OsLocale.Apply(withLang, CultureInfo.GetCultureInfo("de-DE"), _ => null);
        Assert.Equal("fr_FR.UTF-8", withLang["LANG"]);

        var withLcAll = new Dictionary<string, string> { ["LC_ALL"] = "es_ES.UTF-8" };
        OsLocale.Apply(withLcAll, CultureInfo.GetCultureInfo("de-DE"), _ => null);
        Assert.False(withLcAll.ContainsKey("LANG"));

        var fromProcessLang = new Dictionary<string, string>();
        OsLocale.Apply(fromProcessLang, CultureInfo.GetCultureInfo("de-DE"), k => k == "LANG" ? "ja_JP.UTF-8" : null);
        Assert.False(fromProcessLang.ContainsKey("LANG"));

        var fromProcessLcAll = new Dictionary<string, string>();
        OsLocale.Apply(fromProcessLcAll, CultureInfo.GetCultureInfo("de-DE"), k => k == "LC_ALL" ? "C" : null);
        Assert.False(fromProcessLcAll.ContainsKey("LANG"));
    }

    [Fact]
    public void Apply_treats_blank_LANG_and_LC_ALL_as_unset_and_skips_invariant()
    {
        var blank = new Dictionary<string, string> { ["LANG"] = "  ", ["LC_ALL"] = "" };
        OsLocale.Apply(blank, CultureInfo.GetCultureInfo("de-DE"), _ => " ");
        Assert.Equal("de_DE.UTF-8", blank["LANG"]);

        var invariant = new Dictionary<string, string>();
        OsLocale.Apply(invariant, CultureInfo.InvariantCulture, _ => null);
        Assert.False(invariant.ContainsKey("LANG"));
    }
}

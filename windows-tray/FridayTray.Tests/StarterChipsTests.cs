using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class StarterChipsTests
{
    [Fact]
    public void Empty_box_with_no_app_suggestions_shows_three_starter_chips()
    {
        Assert.Equal(
            ["What's on my screen?", "Summarize what I selected", "Explain this"],
            StarterChips.For([], inputIsEmpty: true));
        Assert.Equal(StarterChips.Defaults, StarterChips.For(null, inputIsEmpty: true));
    }

    [Fact]
    public void Typing_or_app_suggestions_or_disabled_switch_hides_them()
    {
        Assert.Empty(StarterChips.For([], inputIsEmpty: false));
        Assert.Empty(StarterChips.For(["Summarize this page"], inputIsEmpty: true));
        Assert.Empty(StarterChips.For([], inputIsEmpty: true, enabled: false));
    }

    [Fact]
    public void Follows_app_suggestions_for_known_and_unknown_apps()
    {
        var browser = AppSuggestions.For("firefox").Select(s => s.Label).ToList();
        var editor = AppSuggestions.For("notepad").Select(s => s.Label).ToList();

        Assert.Empty(StarterChips.For(browser, inputIsEmpty: true));
        Assert.Equal(StarterChips.Defaults, StarterChips.For(editor, inputIsEmpty: true));
    }
}

using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetDropTests
{
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);
    private static bool NoFolder(string _) => false;

    [Fact]
    public void The_switch_is_the_Linux_one_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("pet-drop", PetDrop.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetDrop.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(PetDrop.IsOn(none, flagExists: false));
        Assert.True(PetDrop.IsOn(none, flagExists: true));
        Assert.False(PetDrop.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-drop" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "pet-drop"), PetDrop.FlagFile(paths));
    }

    [Fact]
    public void One_file_is_caught_by_its_name_and_nothing_is_read()
    {
        var read = new List<string>();
        var item = PetDrop.Caught([@"C:\work\notes.txt"], null, null, p => { read.Add(p); return false; })!;
        Assert.Equal(PetDropKind.Files, item.Kind);
        Assert.Equal("1 file", PetDrop.Head(item));
        Assert.Equal(["notes.txt"], PetDrop.Names(item));
        Assert.Equal("", PetDrop.Shown(item));
        // The only thing looked at is whether it is a folder; no file is opened.
        Assert.Equal([@"C:\work\notes.txt"], read);
    }

    [Fact]
    public void Several_files_are_listed_five_at_a_time_and_capped_at_twenty()
    {
        var many = Enumerable.Range(1, 30).Select(i => $@"C:\work\f{i}.txt").ToList();
        var item = PetDrop.Caught(many, null, null, NoFolder)!;
        Assert.Equal(20, item.Files.Count);
        Assert.Equal("20 files", PetDrop.Head(item));
        Assert.Equal(5, PetDrop.Names(item).Count);
        Assert.Equal(15, PetDrop.More(item));
        Assert.Equal("3 files", PetDrop.Head(PetDrop.Caught(many.Take(3), null, null, NoFolder)!));
    }

    [Fact]
    public void A_folder_is_left_out_and_a_drop_of_only_folders_is_refused()
    {
        var item = PetDrop.Caught([@"C:\work", @"C:\work\a.txt"], null, null, p => p == @"C:\work")!;
        Assert.Equal([@"C:\work\a.txt"], item.Files);
        Assert.Null(PetDrop.Caught([@"C:\work"], "words", null, _ => true));
    }

    [Fact]
    public void Files_win_over_a_link_and_a_link_over_text()
    {
        Assert.Equal(PetDropKind.Files, PetDrop.Caught([@"C:\a.txt"], "https://example.com/x", ["https://example.com/x"], NoFolder)!.Kind);
        Assert.Equal(PetDropKind.Url, PetDrop.Caught(null, "some words", ["https://example.com/x"], NoFolder)!.Kind);
        Assert.Equal(PetDropKind.Url, PetDrop.Caught(null, "  https://example.com/x  ", null, NoFolder)!.Kind);
        Assert.Equal(PetDropKind.Text, PetDrop.Caught(null, "see https://example.com/x for more", null, NoFolder)!.Kind);
        Assert.Null(PetDrop.Caught(null, "   ", null, NoFolder));
        Assert.Null(PetDrop.Caught([], null, [], NoFolder));
    }

    [Fact]
    public void Text_shows_its_first_eighty_characters_and_its_length_and_is_capped_at_4000()
    {
        var long80 = new string('a', 100);
        var item = PetDrop.Caught(null, long80 + "\n\nmore", null, NoFolder)!;
        Assert.Equal("Text, " + (long80 + "\n\nmore").Length + " characters", PetDrop.Head(item));
        Assert.Equal(new string('a', 80) + "...", PetDrop.Shown(item));
        var small = PetDrop.Caught(null, "two  words\nhere", null, NoFolder)!;
        Assert.Equal("two words here", PetDrop.Shown(small));
        var huge = PetDrop.Caught(null, new string('x', 9000), null, NoFolder)!;
        Assert.Equal(4000, huge.Text.Length);
        Assert.Equal("Text, 4000 characters", PetDrop.Head(huge));
    }

    [Fact]
    public void A_link_shows_its_host_and_path_only_and_one_with_a_login_is_refused()
    {
        var item = PetDrop.Caught(null, null, ["https://example.com/page/one?token=abc#top"], NoFolder)!;
        Assert.Equal("A web link", PetDrop.Head(item));
        Assert.Equal("example.com/page/one", PetDrop.Shown(item));
        Assert.Null(PetDrop.Caught(null, null, ["https://user:pw@example.com/page"], NoFolder));
        Assert.Null(PetDrop.Caught(null, "https://user@example.com/", null, NoFolder));
        Assert.False(PetDrop.LinkOk("ftp://example.com/x"));
        Assert.False(PetDrop.LinkOk("https://example.com/a b"));
        Assert.False(PetDrop.LinkOk("https://example.com/a\"b"));
        Assert.True(PetDrop.LinkOk("http://example.com"));
    }

    [Fact]
    public void A_link_from_a_browser_is_decoded_from_either_clipboard_format()
    {
        var wide = System.Text.Encoding.Unicode.GetBytes("https://example.com/a\0junk");
        Assert.Equal("https://example.com/a", PetDrop.DecodeLink(wide, wide: true));
        var ansi = System.Text.Encoding.Latin1.GetBytes("https://example.com/b\0");
        Assert.Equal("https://example.com/b", PetDrop.DecodeLink(ansi, wide: false));
        Assert.Null(PetDrop.DecodeLink([], true));
        Assert.Null(PetDrop.DecodeLink(null, true));
        Assert.Null(PetDrop.DecodeLink([0, 0], true));
    }

    [Fact]
    public void The_card_offers_the_verbs_Linux_does()
    {
        Assert.Equal([PetDropVerb.Summarise, PetDropVerb.Explain, PetDropVerb.What, PetDropVerb.Ask], PetDrop.Verbs(PetDropKind.Files));
        Assert.Equal([PetDropVerb.Summarise, PetDropVerb.Explain, PetDropVerb.Ask], PetDrop.Verbs(PetDropKind.Text));
        Assert.Equal([PetDropVerb.Summarise, PetDropVerb.Ask], PetDrop.Verbs(PetDropKind.Url));
        Assert.Equal("Summarize this", PetDrop.Question(PetDropVerb.Summarise));
        Assert.Equal("Explain this simply", PetDrop.Question(PetDropVerb.Explain));
        Assert.Equal("What is this, in short?", PetDrop.Question(PetDropVerb.What));
        Assert.Null(PetDrop.Question(PetDropVerb.Ask));
        Assert.Equal("Nothing has been read or sent yet.", PetDrop.Unread);
        Assert.Equal("Ask...", PetDrop.Label(PetDropVerb.Ask));
    }

    [Fact]
    public void The_card_opens_at_least_200_px_from_the_pointer()
    {
        // The card's left edge sits 4 px + Extra left of the pet; the pointer is Px right of the pet's left edge.
        foreach (var px in new[] { 0.0, 30, 56, 112 })
            Assert.True(4 + PetDrop.Extra(px) + px >= PetDrop.MinGap);
        Assert.Equal(84, PetDrop.Extra(112));
        Assert.Equal(8, PetDrop.Extra(500));
    }

    [Fact]
    public void A_file_becomes_the_questions_own_at_file_so_the_ordinary_file_rules_apply()
    {
        var item = PetDrop.Caught([@"C:\a.txt", @"C:\b.txt"], null, null, NoFolder)!;
        var built = PetDrop.Build(item, 1, "Summarize this");
        Assert.Null(built.Refusal);
        Assert.Equal("Summarize this @file \"C:\\b.txt\"", built.Ask!.Question);
        Assert.True(built.Ask.IsFile);
        Assert.Null(built.Ask.Text);
        // The picked name is clamped, never out of range.
        Assert.Contains("a.txt", PetDrop.Build(item, -4, "x").Ask!.Question);
        Assert.Contains("b.txt", PetDrop.Build(item, 99, "x").Ask!.Question);
        // The same one-file rule the ordinary @file has: it can be parsed back out.
        var (q, path, error) = FileMention.Parse(built.Ask.Question);
        Assert.Null(error);
        Assert.Equal("Summarize this", q);
        Assert.Equal(@"C:\b.txt", path);
    }

    [Fact]
    public void A_file_with_a_quote_or_a_line_break_in_its_name_is_refused()
    {
        var quote = new PetDropItem(PetDropKind.Files, ["C:\\a\"b.txt"], "", "");
        Assert.Null(PetDrop.Build(quote, 0, "What is this").Ask);
        Assert.Equal(PetDrop.NoQuoteName, PetDrop.Build(quote, 0, "What is this").Refusal);
        Assert.Null(PetDrop.Build(new PetDropItem(PetDropKind.Files, ["C:\\a\nb.txt"], "", ""), 0, "x").Ask);
    }

    [Fact]
    public void A_link_goes_in_the_question_for_the_page_reader()
    {
        var item = PetDrop.Caught(null, null, ["https://example.com/page"], NoFolder)!;
        var built = PetDrop.Build(item, 0, "Summarize this");
        Assert.Equal("Summarize this https://example.com/page", built.Ask!.Question);
        Assert.False(built.Ask.IsFile);
        Assert.Null(built.Ask.Text);
    }

    [Fact]
    public void Text_is_the_context_and_an_at_file_inside_it_is_only_content()
    {
        var item = PetDrop.Caught(null, "@file C:\\secret.txt please read", null, NoFolder)!;
        var built = PetDrop.Build(item, 0, "Summarize this");
        Assert.Equal("Summarize this", built.Ask!.Question);
        Assert.Equal("@file C:\\secret.txt please read", built.Ask.Text);
        Assert.False(built.Ask.IsFile);
    }

    [Fact]
    public void A_password_or_token_shaped_text_is_refused()
    {
        var item = new PetDropItem(PetDropKind.Text, [], "hunter2SecretToken99", "");
        var built = PetDrop.Build(item, 0, "What is this");
        Assert.Null(built.Ask);
        Assert.Equal(PetDrop.NoSecretText, built.Refusal);
    }

    [Fact]
    public void An_empty_question_asks_nothing_and_says_nothing()
    {
        var item = PetDrop.Caught(null, "some words", null, NoFolder)!;
        foreach (var q in new string?[] { null, "", "   " })
        {
            var built = PetDrop.Build(item, 0, q);
            Assert.Null(built.Ask);
            Assert.Null(built.Refusal);
        }
    }

    [Fact]
    public void Ask_dots_names_what_it_is_about()
    {
        var files = PetDrop.Caught([@"C:\a.txt", @"C:\b.txt"], null, null, NoFolder)!;
        Assert.Equal("Ask about b.txt…", PetDrop.AskHint(files, 1));
        Assert.Equal("Ask about this text…", PetDrop.AskHint(PetDrop.Caught(null, "w", null, NoFolder)!, 0));
        Assert.Equal("Ask about this link…", PetDrop.AskHint(PetDrop.Caught(null, null, ["https://example.com"], NoFolder)!, 0));
    }

    [Fact]
    public void A_drop_is_taken_only_with_the_switch_on_and_the_pet_on_screen_and_not_private_and_not_listening()
    {
        Assert.True(PetDrop.Accepts(true, Clear, listening: false));
        Assert.False(PetDrop.Accepts(false, Clear, listening: false));
        Assert.False(PetDrop.Accepts(true, Clear, listening: true));
        // Private mode refuses it, with or without the private pose.
        Assert.False(PetDrop.Accepts(true, Clear with { Private = true }, false));
        Assert.False(PetDrop.Accepts(true, Clear with { Panicked = true }, false));
        Assert.False(PetDrop.Accepts(true, Clear with { FullScreen = true }, false));
        Assert.False(PetDrop.Accepts(true, Clear with { Locked = true }, false));
        Assert.False(PetDrop.Accepts(true, Clear with { Quiet = true }, false));
        Assert.False(PetDrop.Accepts(true, Clear with { SwitchOn = false }, false));
    }
}

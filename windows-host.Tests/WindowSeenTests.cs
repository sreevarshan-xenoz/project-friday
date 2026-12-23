using WindowsHost.Win32;
using Xunit;

namespace WindowsHost.Tests;

/// <summary>Which window events count as "a new window of the program that was started"
/// (docs/roadmap/friday-live.md, I13), on recorded events: no Windows call.</summary>
public class WindowSeenTests
{
    private const string App = @"C:\Program Files\App\app.exe";

    private static WindowFacts W(long h = 10, int pid = 100, string? path = App, bool visible = true, bool top = true, bool owned = false,
        bool cloaked = false, bool minimized = false, bool tool = false, bool noActivate = false, bool popup = false, bool caption = true, bool appWindow = false,
        bool console = false, int w = 800, int ht = 600) =>
        new(h, pid, path, visible, top, owned, cloaked, minimized, tool, noActivate, popup, caption, appWindow, console, w, ht);

    private static SeenTracker Started(int pid = 100, params long[] baseline)
    {
        var t = new SeenTracker(App, baseline);
        Assert.False(t.Started());
        return t;
    }

    [Fact] public void A_new_normal_window_of_the_started_process_counts() => Assert.True(Started().Offer(W()));

    [Fact] public void A_window_that_was_there_before_the_start_does_not_count_even_when_it_is_raised_again() =>
        Assert.False(Started(100, 10).Offer(W(h: 10)));

    [Fact] public void A_new_window_of_another_process_of_the_same_program_counts() =>
        Assert.True(Started(100, 10).Offer(W(h: 11, pid: 200)));

    [Fact] public void The_same_program_is_compared_by_full_path_ignoring_case_and_separators() =>
        Assert.True(Started().Offer(W(pid: 200, path: @"c:/program files/app/APP.EXE")));

    [Theory]
    [InlineData(@"C:\Program Files\Other\app.exe")]
    [InlineData(@"C:\Program Files\App\other.exe")]
    [InlineData(null)]
    [InlineData("")]
    public void A_window_of_another_program_or_an_unknown_one_does_not_count(string? path) =>
        Assert.False(Started().Offer(W(pid: 200, path: path)));

    [Fact] public void A_window_whose_process_path_cannot_be_read_does_not_count_even_for_the_started_process_id() =>
        Assert.False(Started().Offer(W(path: null)));

    [Fact] public void A_reused_process_id_with_another_program_path_does_not_count() =>
        Assert.False(Started(100).Offer(W(pid: 100, path: @"C:\Other\x.exe")));

    [Fact] public void A_minimized_window_does_not_count() => Assert.False(Started().Offer(W(minimized: true)));

    [Fact] public void A_hidden_window_does_not_count_until_it_is_shown() => Assert.False(Started().Offer(W(visible: false)));
    [Fact] public void An_owned_window_does_not_count() => Assert.False(Started().Offer(W(owned: true)));
    [Fact] public void A_child_window_does_not_count() => Assert.False(Started().Offer(W(top: false)));
    [Fact] public void A_cloaked_window_does_not_count() => Assert.False(Started().Offer(W(cloaked: true)));
    [Fact] public void A_tool_window_such_as_a_tooltip_does_not_count() => Assert.False(Started().Offer(W(tool: true)));
    [Fact] public void A_window_that_never_takes_focus_does_not_count() => Assert.False(Started().Offer(W(noActivate: true)));
    [Fact] public void A_console_window_does_not_count() => Assert.False(Started().Offer(W(console: true)));

    [Theory]
    [InlineData(99, 600)]
    [InlineData(800, 59)]
    [InlineData(0, 0)]
    [InlineData(1, 1)]
    public void A_window_that_is_not_of_normal_size_does_not_count(int w, int h) => Assert.False(Started().Offer(W(w: w, ht: h)));

    [Fact] public void A_window_of_exactly_the_smallest_size_counts() =>
        Assert.True(Started().Offer(W(w: WindowSeen.MinWidth, ht: WindowSeen.MinHeight)));

    [Fact] public void A_captionless_popup_with_no_taskbar_button_is_taken_for_a_splash_and_does_not_count() =>
        Assert.False(Started().Offer(W(popup: true, caption: false)));

    [Fact] public void A_captionless_popup_with_a_taskbar_button_is_a_window() =>
        Assert.True(Started().Offer(W(popup: true, caption: false, appWindow: true)));

    [Fact] public void A_popup_with_a_caption_is_a_window() => Assert.True(Started().Offer(W(popup: true, caption: true)));

    [Fact]
    public void A_splash_then_the_real_window_says_seen_at_the_real_window()
    {
        var t = Started();
        Assert.False(t.Offer(W(h: 1, popup: true, caption: false)));
        Assert.False(t.Seen);
        Assert.True(t.Offer(W(h: 2)));
        Assert.True(t.Seen);
    }

    [Fact]
    public void Only_the_first_window_is_the_answer()
    {
        var t = Started();
        Assert.True(t.Offer(W(h: 1)));
        Assert.False(t.Offer(W(h: 2)));
    }

    [Fact]
    public void A_window_shown_before_the_process_id_is_known_is_judged_when_it_is()
    {
        var t = new SeenTracker(App, Array.Empty<long>());
        Assert.False(t.Offer(W(h: 5, pid: 300)));
        Assert.True(t.Started());
        Assert.True(t.Seen);
    }

    [Fact]
    public void A_window_before_the_process_id_that_turns_out_to_be_another_program_does_not_count()
    {
        var t = new SeenTracker(App, Array.Empty<long>());
        Assert.False(t.Offer(W(h: 5, pid: 300, path: @"C:\Other\x.exe")));
        Assert.False(t.Started());
        Assert.False(t.Seen);
    }

    [Fact]
    public void A_baseline_window_before_the_process_id_is_never_kept()
    {
        var t = new SeenTracker(App, [5L]);
        Assert.False(t.Offer(W(h: 5)));
        Assert.False(t.Started());
    }

    [Fact]
    public void No_event_at_all_is_not_seen()
    {
        var t = Started();
        Assert.False(t.Seen);
    }

    [Fact]
    public void Events_before_the_start_returned_are_kept_only_up_to_a_cap()
    {
        var t = new SeenTracker(App, Array.Empty<long>());
        for (var i = 0; i < SeenTracker.MaxEarly + 10; i++) Assert.False(t.Offer(W(h: 1000 + i, path: @"C:\Other\x.exe")));
        // Only the first MaxEarly were kept: a late-listed good one past the cap is not judged.
        Assert.False(t.Offer(W(h: 9999)));
        Assert.False(t.Started());
    }

    [Fact]
    public void Only_the_watch_wait_leaves_the_accept_loop_so_every_other_verb_stays_one_at_a_time()
    {
        Assert.True(HostRoute.HandsOver("windows.watchwindow", P("{\"id\":\"a\"}")));
        foreach (var verb in new[] { "windows.open", "windows.close", "windows.focus", "windows.move", "windows.resize", "windows.capture",
            "windows.list", "windows.foreground", "windows.click", "windows.type", "windows.scroll", "windows.clipboard.read",
            "windows.clipboard.write", "windows.media", "windows.nowplaying", "windows.volume", "windows.brightness", "windows.desktops",
            "windows.findapp", "windows.health", "windows.ui_controls", "windows.ui_locate", "windows.ui_at_point", "windows.startapps",
            "windows.openstart", "windows.manifest", "windows.unknown", "", null })
            Assert.False(HostRoute.HandsOver(verb, P("{\"id\":\"a\"}")), verb);
    }

    private static System.Text.Json.JsonElement P(string json) => System.Text.Json.JsonDocument.Parse(json).RootElement.Clone();

    [Fact]
    public void A_cancel_or_a_live_count_never_waits_so_it_is_served_on_the_loop_and_takes_no_slot()
    {
        const string v = "windows.watchwindow";
        Assert.False(HostRoute.HandsOver(v, P("{\"id\":\"a\",\"cancel\":true}")));
        Assert.False(HostRoute.HandsOver(v, P("{\"live\":true}")));
        Assert.False(HostRoute.HandsOver(v, P("{\"id\":\"\",\"live\":true}")));
        // a false flag, or a flag of another type, is still a wait
        Assert.True(HostRoute.HandsOver(v, P("{\"id\":\"a\",\"cancel\":false}")));
        Assert.True(HostRoute.HandsOver(v, P("{\"id\":\"a\",\"live\":\"true\"}")));
        // with every slot taken, the cancel is still not a thing that asks for one
        var slots = new WatchSlots(4);
        for (var i = 0; i < 4; i++) Assert.True(slots.TryEnter());
        var needsSlot = HostRoute.HandsOver(v, P("{\"id\":\"a\",\"cancel\":true}"));
        Assert.False(needsSlot);
        Assert.Equal(4, slots.Open);
    }

    [Fact]
    public void At_most_the_cap_of_watch_connections_are_open_and_one_more_is_refused_until_one_leaves()
    {
        var slots = new WatchSlots(4);
        for (var i = 0; i < 4; i++) Assert.True(slots.TryEnter());
        Assert.False(slots.TryEnter());
        Assert.Equal(4, slots.Open);
        slots.Exit();
        Assert.True(slots.TryEnter());
        Assert.False(slots.TryEnter());
        Assert.Equal(4, slots.Open);
    }
}

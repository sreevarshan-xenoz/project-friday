using FridayTray.Core;
using Xunit;

public class DataFoldersTests : IDisposable
{
    readonly string _root = Path.Combine(Path.GetTempPath(), "friday-data-" + Guid.NewGuid().ToString("N"));
    readonly string _state, _config, _other;

    public DataFoldersTests()
    {
        _state = Path.Combine(_root, "local", "friday");
        _config = Path.Combine(_root, "roaming", "friday");
        _other = Path.Combine(_root, "local", "other");
        Directory.CreateDirectory(_state);
        Directory.CreateDirectory(_config);
        Directory.CreateDirectory(_other);
    }

    public void Dispose() => Directory.Delete(_root, recursive: true);

    [Fact]
    public void Listing_counts_files_and_sizes()
    {
        Directory.CreateDirectory(Path.Combine(_state, "sub"));
        File.WriteAllBytes(Path.Combine(_state, "a"), new byte[2048]);
        File.WriteAllBytes(Path.Combine(_state, "sub", "b"), new byte[1]);
        File.WriteAllBytes(Path.Combine(_config, "c"), new byte[10]);
        var lines = DataFolders.List(_state, _config);
        Assert.Contains("2 files, 3 KB", lines[0]);
        Assert.Contains("1 files, 1 KB", lines[1]);
    }

    [Fact]
    public void Empty_or_missing_folders_list_cleanly()
    {
        var lines = DataFolders.List(_state, Path.Combine(_root, "gone"));
        Assert.Contains("0 files, 0 KB", lines[0]);
        Assert.Contains("nothing there", lines[1]);
    }

    [Fact]
    public void Listing_never_shows_file_contents()
    {
        File.WriteAllText(Path.Combine(_config, "friday.env"), "API_KEY=fake-secret-not-real-123");
        var text = string.Join("\n", DataFolders.List(_state, _config));
        Assert.DoesNotContain("fake-secret", text);
        Assert.DoesNotContain("API_KEY", text);
        Assert.DoesNotContain("friday.env", text);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("Yes")]
    [InlineData("yes ")]
    [InlineData("y")]
    [InlineData("no")]
    public void Wrong_word_removes_nothing(string? typed)
    {
        File.WriteAllText(Path.Combine(_state, "a"), "x");
        Assert.Null(DataFolders.Remove(_state, _config, typed));
        Assert.True(File.Exists(Path.Combine(_state, "a")));
        Assert.True(Directory.Exists(_config));
    }

    [Fact]
    public void Exact_word_removes_only_the_two_folders()
    {
        File.WriteAllText(Path.Combine(_state, "a"), "x");
        File.WriteAllText(Path.Combine(_other, "keep"), "x");
        var failed = DataFolders.Remove(_state, _config, "yes");
        Assert.Empty(failed!);
        Assert.False(Directory.Exists(_state));
        Assert.False(Directory.Exists(_config));
        Assert.True(File.Exists(Path.Combine(_other, "keep")));
        Assert.True(Directory.Exists(Path.Combine(_root, "local")));
    }

    [Fact]
    public void A_root_or_the_users_own_top_folder_is_never_deleted()
    {
        var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var failed = DataFolders.Remove(home, Path.GetPathRoot(home) ?? "/", DataFolders.Word);
        Assert.NotNull(failed);
        Assert.Equal(2, failed!.Count);
        Assert.True(Directory.Exists(home));
    }
}

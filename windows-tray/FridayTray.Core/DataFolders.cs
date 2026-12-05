namespace FridayTray.Core;

/// <summary>
/// What FRIDAY keeps in its two per-user folders, listed (names, counts, sizes;
/// never contents) and removed only on the typed word. Uninstalling the MSI
/// keeps these folders on purpose.
/// </summary>
public static class DataFolders
{
    public const string Word = "yes";

    /// <summary>One plain line per folder: name, files, size in KB.</summary>
    public static IReadOnlyList<string> List(string stateDir, string configDir) =>
        [Line(stateDir), Line(configDir)];

    private static string Line(string dir)
    {
        var name = Path.GetFileName(dir.TrimEnd('/', '\\'));
        if (!Directory.Exists(dir))
            return $"{dir}: nothing there";
        long files = 0, bytes = 0;
        foreach (var f in new DirectoryInfo(dir).EnumerateFiles("*", SearchOption.AllDirectories))
        {
            files++;
            bytes += f.Length;
        }
        return $"{dir} ({name}): {files} files, {(bytes + 1023) / 1024} KB";
    }

    /// <summary>
    /// Delete the two folders, only when the typed word is exactly "yes".
    /// Returns the folders that could not be deleted; null when the word was wrong.
    /// </summary>
    public static IReadOnlyList<string>? Remove(string stateDir, string configDir, string? typed)
    {
        if (typed != Word)
            return null;
        var failed = new List<string>();
        foreach (var dir in new[] { stateDir, configDir })
        {
            try
            {
                if (Directory.Exists(dir))
                    Directory.Delete(dir, recursive: true);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                failed.Add(dir);
            }
        }
        return failed;
    }
}

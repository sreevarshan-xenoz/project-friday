namespace FridayTray.Core;

public abstract record DropCheckResult
{
    private DropCheckResult() { }

    public sealed record Accept : DropCheckResult;
    public sealed record Refuse(string Reason) : DropCheckResult;

    public bool Accepted => this is Accept;
}

/// <summary>
/// Checks one file dropped onto the Windows ask box: only text-like files up
/// to 256 KB are accepted, while folders, missing files, images, archives,
/// binaries (including NUL bytes) and secret-looking paths are refused.
/// </summary>
public static class DroppedFile
{
    public const long MaxBytes = 256 * 1024;
    private const int SniffBytes = 8192;

    private static readonly string[] SecretDirs =
    [
        "/.ssh/",
        "/.gnupg/",
        "/.aws/",
        "/.config/gcloud/",
        "/.password-store/",
        "/.local/share/gopass/",
        "/.config/keepassxc/",
        "/.config/bitwarden/",
        "/.config/1password/",
        "/.mozilla/",
        "/.zen/",
        "/.config/google-chrome/",
        "/.config/chromium/",
        "/.config/bravesoftware/",
        "/.config/microsoft-edge/",
        "/appdata/local/google/chrome/user data/",
        "/appdata/local/microsoft/edge/user data/",
        "/appdata/local/bravesoftware/",
        "/appdata/roaming/mozilla/",
        "/appdata/roaming/gnupg/",
        "/appdata/roaming/bitwarden/",
        "/appdata/roaming/microsoft/credentials/",
        "/appdata/local/microsoft/credentials/",
    ];

    private static readonly HashSet<string> SecretNames = new(StringComparer.OrdinalIgnoreCase)
    {
        ".netrc",
        "_netrc",
        ".git-credentials",
        ".env",
        ".pgpass",
        "key4.db",
        "login data",
        "cookies",
        "cookies.sqlite",
        "logins.json",
        ".bash_history",
        ".zsh_history",
        ".python_history",
        "fish_history",
        ".psql_history",
        ".mysql_history",
        ".node_repl_history",
        "consolehost_history.txt",
    };

    private static readonly HashSet<string> SecretExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".pem", ".key", ".p12", ".pfx", ".kdbx",
    };

    private static readonly HashSet<string> ImageExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".ico", ".tif", ".tiff", ".heic", ".avif",
    };

    private static readonly HashSet<string> ArchiveExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".zip", ".tar", ".gz", ".tgz", ".bz2", ".xz", ".7z", ".rar", ".zst", ".cab", ".iso", ".dmg",
    };

    private static readonly HashSet<string> BinaryExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".exe", ".dll", ".so", ".dylib", ".bin", ".obj", ".o", ".a", ".lib", ".pdb",
        ".class", ".jar", ".war", ".pyc", ".pyo", ".wasm", ".msi", ".msix", ".appx",
        ".deb", ".rpm", ".apk", ".ipa", ".sqlite", ".db", ".dat", ".cur", ".lnk",
        ".sys", ".drv", ".com", ".img", ".vhd", ".vhdx", ".vmdk",
        ".ttf", ".otf", ".woff", ".woff2",
        ".mp3", ".mp4", ".wav", ".flac", ".ogg", ".avi", ".mkv", ".mov", ".webm",
        ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx",
        ".odt", ".ods", ".odp", ".rtf", ".epub",
    };

    /// <summary>Input box prefix added when a dropped file is attached.</summary>
    public static string InputPrefix(string fileName) => $"About {fileName}: ";

    /// <summary>One plain sentence shown in the ask box when a drop is refused.</summary>
    public static string FormatRefusal(string reason) => $"FRIDAY didn't take that file: {reason}";

    /// <summary>
    /// Whether <paramref name="path"/> points to a key, token, credential,
    /// browser secret or shell history file (mirrors `is_secret_path` in the
    /// daemon plus Windows Credentials and `FileMention.IsKeyOrPasswordFile`).
    /// </summary>
    public static bool IsSecretPath(string? path)
    {
        if (string.IsNullOrWhiteSpace(path))
            return false;

        var norm = path.Replace('\\', '/').ToLowerInvariant();
        var parts = new List<string>();
        foreach (var segment in norm.Split('/'))
        {
            switch (segment)
            {
                case "" or "." or "~":
                    break;
                case "..":
                    if (parts.Count > 0)
                        parts.RemoveAt(parts.Count - 1);
                    break;
                default:
                    parts.Add(segment);
                    break;
            }
        }
        if (parts.Count == 0)
            return false;

        var joined = "/" + string.Join("/", parts);
        var name = parts[^1];

        if (SecretDirs.Any(d => joined.Contains(d, StringComparison.Ordinal))
            || joined.EndsWith("/.kube/config", StringComparison.Ordinal))
            return true;

        if (SecretNames.Contains(name) || name.StartsWith(".env.", StringComparison.Ordinal))
            return true;

        if (name.StartsWith("id_rsa", StringComparison.Ordinal)
            || name.StartsWith("id_ed25519", StringComparison.Ordinal)
            || name.StartsWith("id_ecdsa", StringComparison.Ordinal)
            || name.Contains("credentials", StringComparison.Ordinal))
            return true;

        var ext = Path.GetExtension(name);
        if (SecretExtensions.Contains(ext))
            return true;

        var own = joined.Contains("/.config/friday/", StringComparison.Ordinal)
            || joined.Contains("/appdata/local/friday/", StringComparison.Ordinal)
            || joined.Contains("/appdata/roaming/friday/", StringComparison.Ordinal);
        if (own && (name.Contains("key", StringComparison.Ordinal)
            || name.Contains("token", StringComparison.Ordinal)
            || name.Contains("secret", StringComparison.Ordinal)
            || name.Contains("credential", StringComparison.Ordinal)))
            return true;

        return false;
    }

    /// <summary>
    /// Pure validation of a dropped file from its path, byte size and initial
    /// bytes (no disk I/O).
    /// </summary>
    public static DropCheckResult Check(string? path, long size, byte[]? firstBytes)
    {
        if (string.IsNullOrWhiteSpace(path))
            return new DropCheckResult.Refuse("it isn't there");

        if (IsSecretPath(path))
            return new DropCheckResult.Refuse("it looks like a key file");

        if (size < 0 || firstBytes is null)
            return new DropCheckResult.Refuse("it isn't there or can't be read");

        if (size > MaxBytes)
            return new DropCheckResult.Refuse("it's larger than 256 KB");

        var ext = Path.GetExtension(path);
        if (ImageExtensions.Contains(ext))
            return new DropCheckResult.Refuse("it's an image, not a text file");

        if (ArchiveExtensions.Contains(ext))
            return new DropCheckResult.Refuse("it's an archive, not a text file");

        if (BinaryExtensions.Contains(ext))
            return new DropCheckResult.Refuse("it looks like a binary file, not text");

        if (Array.IndexOf(firstBytes, (byte)0) >= 0)
            return new DropCheckResult.Refuse("it looks like a binary file, not text");

        return new DropCheckResult.Accept();
    }

    /// <summary>
    /// Inspects <paramref name="path"/> on disk (without reading the whole
    /// file) and checks whether it may be attached to the ask box.
    /// </summary>
    public static DropCheckResult CheckFile(string? path)
    {
        if (string.IsNullOrWhiteSpace(path))
            return new DropCheckResult.Refuse("it isn't there");

        if (Directory.Exists(path))
            return new DropCheckResult.Refuse("it's a folder, not a file");

        if (!File.Exists(path))
            return new DropCheckResult.Refuse("it isn't there");

        if (IsSecretPath(path))
            return new DropCheckResult.Refuse("it looks like a key file");

        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            var size = fs.Length;
            if (size > MaxBytes)
                return Check(path, size, []);

            var toRead = (int)Math.Min(size, SniffBytes);
            var buf = new byte[toRead];
            var read = 0;
            while (read < toRead)
            {
                var n = fs.Read(buf, read, toRead - read);
                if (n == 0)
                    break;
                read += n;
            }
            if (read < buf.Length)
                buf = buf[..read];
            return Check(path, size, buf);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return new DropCheckResult.Refuse("it can't be read");
        }
    }

    /// <summary>
    /// Reads an attached file when the person presses Send, re-checking its
    /// path, size, NUL bytes, empty content and secret-shaped tokens.
    /// </summary>
    public static (string? Text, string? Error) ReadForAsk(string? path)
    {
        switch (CheckFile(path))
        {
            case DropCheckResult.Refuse(var reason):
                return (null, FormatRefusal(reason));
            case DropCheckResult.Accept:
                break;
        }

        var (text, err) = FileMention.ReadTextFile(path!, FileMention.MaxContextChars);
        if (err is null)
            return (text, null);

        if (err.StartsWith("@file ", StringComparison.Ordinal))
            return (null, FormatRefusal("it isn't a readable text file"));

        return (null, err);
    }
}

namespace FridayTray.Tests;

using System.Text;
using FridayTray.Core;
using Xunit;

public class DroppedFileTests
{
    [Theory]
    [InlineData(@"C:\Users\sam\notes.txt")]
    [InlineData(@"C:\Users\sam\README.md")]
    [InlineData(@"C:\Users\sam\app.log")]
    [InlineData(@"C:\Users\sam\config.json")]
    [InlineData(@"C:\Users\sam\report.csv")]
    [InlineData(@"C:\Users\sam\Program.cs")]
    [InlineData(@"C:\Users\sam\main.rs")]
    [InlineData(@"C:\Users\sam\Makefile")]
    public void Accepts_text_like_files_within_limit(string path)
    {
        var bytes = Encoding.UTF8.GetBytes("hello world\nline two\n");
        var result = DroppedFile.Check(path, bytes.Length, bytes);
        Assert.IsType<DropCheckResult.Accept>(result);
        Assert.True(result.Accepted);
    }

    [Fact]
    public void Refuses_binary_with_nul_bytes()
    {
        var bytes = new byte[] { 0x48, 0x65, 0x6C, 0x6C, 0x6F, 0x00, 0x57, 0x6F };
        var result = DroppedFile.Check(@"C:\Users\sam\notes.txt", bytes.Length, bytes);
        var refused = Assert.IsType<DropCheckResult.Refuse>(result);
        Assert.Contains("binary", refused.Reason, StringComparison.OrdinalIgnoreCase);
    }

    [Theory]
    [InlineData(@"C:\Users\sam\app.exe")]
    [InlineData(@"C:\Users\sam\lib.dll")]
    [InlineData(@"C:\Users\sam\data.bin")]
    [InlineData(@"C:\Users\sam\paper.pdf")]
    public void Refuses_known_binary_extensions(string path)
    {
        var bytes = Encoding.UTF8.GetBytes("header bytes");
        var result = DroppedFile.Check(path, bytes.Length, bytes);
        var refused = Assert.IsType<DropCheckResult.Refuse>(result);
        Assert.Contains("binary", refused.Reason, StringComparison.OrdinalIgnoreCase);
    }

    [Theory]
    [InlineData(@"C:\Users\sam\photo.png")]
    [InlineData(@"C:\Users\sam\photo.jpg")]
    [InlineData(@"C:\Users\sam\pic.webp")]
    [InlineData(@"C:\Users\sam\anim.gif")]
    public void Refuses_images(string path)
    {
        var result = DroppedFile.Check(path, 128, "not checked"u8.ToArray());
        var refused = Assert.IsType<DropCheckResult.Refuse>(result);
        Assert.Contains("image", refused.Reason, StringComparison.OrdinalIgnoreCase);
    }

    [Theory]
    [InlineData(@"C:\Users\sam\bundle.zip")]
    [InlineData(@"C:\Users\sam\archive.tar.gz")]
    [InlineData(@"C:\Users\sam\pack.7z")]
    [InlineData(@"C:\Users\sam\backup.rar")]
    public void Refuses_archives(string path)
    {
        var result = DroppedFile.Check(path, 128, "not checked"u8.ToArray());
        var refused = Assert.IsType<DropCheckResult.Refuse>(result);
        Assert.Contains("archive", refused.Reason, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Refuses_files_over_256_kb_limit()
    {
        var bytes = Encoding.UTF8.GetBytes("plain text");
        Assert.True(DroppedFile.Check(@"C:\Users\sam\ok.txt", DroppedFile.MaxBytes, bytes).Accepted);

        var result = DroppedFile.Check(@"C:\Users\sam\big.log", DroppedFile.MaxBytes + 1, bytes);
        var refused = Assert.IsType<DropCheckResult.Refuse>(result);
        Assert.Contains("256 KB", refused.Reason, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(@"C:\project\.env")]
    [InlineData(@"C:\project\.env.production")]
    [InlineData(@"C:\Users\sam\id_rsa")]
    [InlineData(@"C:\Users\sam\id_ed25519")]
    [InlineData(@"C:\Users\sam\server.pem")]
    [InlineData(@"C:\Users\sam\private.key")]
    [InlineData(@"C:\Users\sam\aws_credentials.json")]
    [InlineData(@"C:\Users\sam\.ssh\config")]
    [InlineData(@"C:\Users\sam\.gnupg\trustdb.gpg")]
    [InlineData(@"C:\Users\sam\AppData\Roaming\Microsoft\Credentials\cred.txt")]
    [InlineData(@"C:\Users\sam\.aws\config")]
    [InlineData(@"C:\Users\sam\AppData\Roaming\friday\tokens.json")]
    [InlineData(@"C:\Users\sam\sub\..\.ssh\known_hosts")]
    public void Refuses_secret_names_and_paths(string path)
    {
        var bytes = Encoding.UTF8.GetBytes("harmless looking text");
        var result = DroppedFile.Check(path, bytes.Length, bytes);
        var refused = Assert.IsType<DropCheckResult.Refuse>(result);
        Assert.Equal("it looks like a key file", refused.Reason);
        Assert.Equal("FRIDAY didn't take that file: it looks like a key file", DroppedFile.FormatRefusal(refused.Reason));
    }

    [Fact]
    public void Refuses_null_size_negative_or_missing_bytes()
    {
        var missingPath = Assert.IsType<DropCheckResult.Refuse>(DroppedFile.Check("", 10, "hi"u8.ToArray()));
        Assert.Contains("isn't there", missingPath.Reason, StringComparison.OrdinalIgnoreCase);

        var missingFile = Assert.IsType<DropCheckResult.Refuse>(DroppedFile.Check(@"C:\Users\sam\missing.txt", -1, null));
        Assert.Contains("isn't there", missingFile.Reason, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void CheckFile_refuses_folder_and_missing_path_and_accepts_real_text_file()
    {
        var dir = Path.Combine(Path.GetTempPath(), "friday-drop-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var folderResult = DroppedFile.CheckFile(dir);
            var folderRefused = Assert.IsType<DropCheckResult.Refuse>(folderResult);
            Assert.Contains("folder", folderRefused.Reason, StringComparison.OrdinalIgnoreCase);

            var missingResult = DroppedFile.CheckFile(Path.Combine(dir, "does-not-exist.txt"));
            var missingRefused = Assert.IsType<DropCheckResult.Refuse>(missingResult);
            Assert.Contains("isn't there", missingRefused.Reason, StringComparison.OrdinalIgnoreCase);

            var txtPath = Path.Combine(dir, "notes.txt");
            File.WriteAllText(txtPath, "hello from dropped file");
            Assert.True(DroppedFile.CheckFile(txtPath).Accepted);

            var (text, err) = DroppedFile.ReadForAsk(txtPath);
            Assert.Null(err);
            Assert.Equal("hello from dropped file", text);
        }
        finally
        {
            Directory.Delete(dir, recursive: true);
        }
    }

    [Fact]
    public void ReadForAsk_refuses_secret_shaped_content_inside_text_file()
    {
        var dir = Path.Combine(Path.GetTempPath(), "friday-drop-secret-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var txtPath = Path.Combine(dir, "token.txt");
            File.WriteAllText(txtPath, "ghp_1234567890abcdefghijklmnopqrstuvwxyzABCD");
            Assert.True(DroppedFile.CheckFile(txtPath).Accepted);

            var (text, err) = DroppedFile.ReadForAsk(txtPath);
            Assert.Null(text);
            Assert.Equal("That file looks like a password or token, so I won't send it.", err);
        }
        finally
        {
            Directory.Delete(dir, recursive: true);
        }
    }

    [Fact]
    public void InputPrefix_matches_expected_prompt_line()
    {
        Assert.Equal("About notes.txt: ", DroppedFile.InputPrefix("notes.txt"));
    }
}

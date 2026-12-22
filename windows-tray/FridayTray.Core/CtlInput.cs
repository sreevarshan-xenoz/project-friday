using System.Text;

namespace FridayTray.Core;

/// <summary>Writing the question to friday-ctl's stdin: nothing is written once the ask has been cancelled.</summary>
public static class CtlInput
{
    /// <summary>Writes <paramref name="text"/> as UTF-8 (no BOM) and closes the stream; throws OperationCanceledException, writing nothing, when already cancelled.</summary>
    public static async Task WriteAsync(Stream stdin, string text, CancellationToken cancel)
    {
        cancel.ThrowIfCancellationRequested();
        await using var writer = new StreamWriter(stdin, new UTF8Encoding(false));
        await writer.WriteAsync(text.AsMemory(), cancel);
    }
}

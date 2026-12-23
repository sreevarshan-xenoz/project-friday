using System.IO.Pipes;
using System.Runtime.Versioning;
using System.Text.Json;
using WindowsHost.IPC;
using WindowsHost.Win32;

namespace WindowsHost.Start;

/// <summary>
/// The host verb <c>watchwindow</c> {id} (FRIDAY Live I13): waits for the window watch an
/// <c>openstart</c> opened under that id and answers {seen, ms}. It waits (so it cannot be served
/// by the loop that serves one request at a time): the host's accept loop hands the connection
/// over to <see cref="Serve"/> and goes on listening. Nothing here polls: it waits on the watch's
/// completion and on its own pipe being closed. The client closing its end (a cancel, the daemon
/// gone) ends the watch at once; {id, cancel: true} ends it without waiting.
/// </summary>
[SupportedOSPlatform("windows")]
public static class WatchWindow
{
    public const string Intent = "windows.watchwindow";

    public static async Task Serve(NamedPipeServerStream pipe, BridgeFrame frame)
    {
        try
        {
            var p = frame.Message.Payload;
            var id = p.ValueKind == JsonValueKind.Object && p.TryGetProperty("id", out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
            var cancel = p.ValueKind == JsonValueKind.Object && p.TryGetProperty("cancel", out var c) && c.ValueKind == JsonValueKind.True;
            // {live: true}: how many watches are open now, for the end-to-end rest check.
            var live = p.ValueKind == JsonValueKind.Object && p.TryGetProperty("live", out var l) && l.ValueKind == JsonValueKind.True;
            var watch = WindowWatch.Find(id);
            BridgeResponse response;
            if (live)
            {
                response = new BridgeResponse { Ok = true, Output = Serde.ToElement(new { live = WindowWatch.Live }) };
            }
            else if (watch is null || cancel)
            {
                if (cancel) watch?.Cancel();
                response = new BridgeResponse { Ok = true, Output = Serde.ToElement(new { seen = false, watching = false }) };
            }
            else
            {
                // The client sends nothing more: a read that returns is its end of the pipe closing.
                var gone = pipe.ReadAsync(new byte[1]).AsTask();
                var first = await Task.WhenAny(watch.Done, gone);
                if (first == gone)
                {
                    watch.Cancel();
                    return;
                }
                var seen = await watch.Done;
                response = new BridgeResponse { Ok = true, Output = Serde.ToElement(new { seen, ms = seen ? watch.SeenAtMs : 0, watching = true }) };
            }
            var bytes = FrameCodec.Encode(FrameCodec.Respond(frame, response));
            await pipe.WriteAsync(BitConverter.GetBytes(bytes.Length));
            await pipe.WriteAsync(bytes);
            await pipe.FlushAsync();
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[windows-host] watchwindow: {ex.GetType().Name}");
        }
        finally
        {
            try { if (pipe.IsConnected) pipe.Disconnect(); } catch { }
            pipe.Dispose();
        }
    }
}

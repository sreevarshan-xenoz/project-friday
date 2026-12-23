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
    public const string Intent = HostRoute.WatchWindowIntent;

    /// <summary>At most this many watch connections are open at once; one more is refused.</summary>
    public const int MaxOpen = 4;
    public static readonly WatchSlots Slots = new(MaxOpen);

    /// <summary>Every write has this long to finish (a client that does not read cannot hold a task).</summary>
    private static readonly TimeSpan WriteLimit = TimeSpan.FromSeconds(5);

    public static async Task Serve(NamedPipeServerStream pipe, BridgeFrame frame)
    {
        try
        {
            var p = frame.Message.Payload;
            var id = IdOf(p);
            var watch = WindowWatch.Find(id);
            BridgeResponse response;
            if (watch is null)
            {
                response = new BridgeResponse { Ok = true, Output = Serde.ToElement(new { seen = false, watching = false }) };
            }
            else
            {
                // The client sends nothing more: a read that returns 0 is its end of the pipe closing
                // (a stray byte is ignored). The read is cancelled once the watch is done.
                using var stop = new CancellationTokenSource();
                var gone = Gone(pipe, stop.Token);
                var first = await Task.WhenAny(watch.Done, gone);
                if (first == gone)
                {
                    watch.Cancel();
                    return;
                }
                stop.Cancel();
                await gone; // the read ends before the pipe is disposed below
                var seen = await watch.Done;
                response = new BridgeResponse { Ok = true, Output = Serde.ToElement(new { seen, ms = seen ? watch.SeenAtMs : 0, watching = true }) };
            }
            var bytes = FrameCodec.Encode(FrameCodec.Respond(frame, response));
            // No flush: it would wait for the client to read, with no limit.
            using var limit = new CancellationTokenSource(WriteLimit);
            await pipe.WriteAsync(BitConverter.GetBytes(bytes.Length), limit.Token);
            await pipe.WriteAsync(bytes, limit.Token);
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[windows-host] watchwindow: {ex.GetType().Name}");
        }
        finally
        {
            try { if (pipe.IsConnected) pipe.Disconnect(); } catch { }
            pipe.Dispose();
            Slots.Exit();
        }
    }

    /// <summary>The two requests that never wait, answered at once on the accept loop with no slot:
    /// {id, cancel: true} ends that watch; {live: true} says how many watches are open (the rest check).</summary>
    public static BridgeResponse Quick(JsonElement p)
    {
        if (HostRoute.Flag(p, "live"))
            return new BridgeResponse { Ok = true, Output = Serde.ToElement(new { live = WindowWatch.Live }) };
        if (HostRoute.Flag(p, "cancel")) WindowWatch.Find(IdOf(p))?.Cancel();
        return new BridgeResponse { Ok = true, Output = Serde.ToElement(new { seen = false, watching = false }) };
    }

    private static string IdOf(JsonElement p)
        => p.ValueKind == JsonValueKind.Object && p.TryGetProperty("id", out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";

    private static async Task<bool> Gone(NamedPipeServerStream pipe, CancellationToken token)
    {
        var one = new byte[1];
        try
        {
            while (await pipe.ReadAsync(one, token) > 0) { }
            return true;
        }
        catch (OperationCanceledException) { return false; }
        catch (IOException) { return true; }
        catch (ObjectDisposedException) { return true; }
    }
}

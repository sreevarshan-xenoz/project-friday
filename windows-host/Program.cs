using System;
using System.Buffers;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using WindowsHost;
using WindowsHost.Actions;
using WindowsHost.IPC;
using WindowsHost.Security;
using WindowsHost.Start;
using WindowsHost.Win32;

/// <summary>
/// FRIDAY Windows Host Service.
///
/// A standalone microservice. It listens on a named pipe, decodes versioned
/// BridgeFrames, validates them, dispatches each intent to a handler that calls
/// Win32 / UI Automation / COM / PowerShell, and returns a normalized
/// BridgeResponse. It contains no planner, memory, AI, or permission logic.
/// </summary>
public static class Program
{
    public static int Main(string[] args)
    {
        // One-shot screen capture for the daemon's context collector (the
        // Windows counterpart of `grim -`); not the pipe service.
        if (args.Length > 0 && args[0] == "--screenshot")
            return OperatingSystem.IsWindows() ? Screenshot.Run(args[1..]) : 2;
        // Words read off a PNG on stdin (Windows OCR), for a window whose
        // app gives no text; the counterpart of `tesseract stdin stdout`.
        if (args.Length > 0 && args[0] == "--ocr")
            return OperatingSystem.IsWindowsVersionAtLeast(10, 0, 19041) ? Ocr.Run() : 2;
        // The focused window's bounds, so a screen ask can capture just it.
        if (args.Length > 0 && args[0] == "--active-window")
            return OperatingSystem.IsWindows() ? ActiveWindow.Run() : 2;

        // What "open <name>" would start, without starting it (used by CI and
        // for "why can't FRIDAY open X").
        if (args.Length > 1 && args[0] == "--resolve")
        {
            var found = OperatingSystem.IsWindows() ? AppResolver.Resolve(args[1]) : null;
            Console.WriteLine(found is null ? "not found" : $"{found.Via}: {found.FileName}");
            return found is null ? 1 : 0;
        }

        // The exact open's two reads, without the pipe (CI drives them with FRIDAY_TEST_APP_DIRS):
        // the programs the menu lists, and whether a listed one would still start (nothing starts).
        if (args.Length > 0 && args[0] == "--start-apps" && OperatingSystem.IsWindows())
        {
            Console.WriteLine(System.Text.Json.JsonSerializer.Serialize(
                StartMenu.Apps().Select(a => new { name = a.Name, key = a.Key, target = a.Target })));
            return 0;
        }
        if (args.Length > 3 && args[0] == "--start-check" && OperatingSystem.IsWindows())
        {
            var (refusal, app) = StartMenu.Check(args[1], args[2], args[3]);
            Console.WriteLine(refusal ?? $"would start: {app!.Target}");
            return refusal is null ? 0 : 1;
        }

        // Places the host reads (UI Automation's rectangles, window bounds) are
        // physical pixels on every monitor, whatever each one's scaling.
        Native.SetProcessDpiAwarenessContext(Native.DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        var session = Environment.GetEnvironmentVariable("FRIDAY_SESSION") ?? "default";
        var pipeName = $"friday-windows-{session}";
        var dispatcher = new Dispatcher();
        var manifest = Manifest.Load();
        // One registry for the host's lifetime: stable window ids (returned to
        // Rust) must resolve across every pipe connection, not per-request.
        var registry = new WindowRegistry();

        Console.WriteLine($"[windows-host] listening on \\\\.\\pipe\\{pipeName}");
        while (true)
        {
            // CurrentUserOnly: only this person's processes can connect (the
            // pipe's ACL), and a pipe of that name another user made is refused.
            // More than one instance: `watchwindow` waits on its own connection (handed over below)
            // while this loop goes on serving every other request one at a time.
            NamedPipeServerStream pipe;
            try
            {
                pipe = new NamedPipeServerStream(
                    pipeName, PipeDirection.InOut, MaxInstances, PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
            }
            catch (Exception ex)
            {
                // Making the next instance can fail (no free instance, a pipe of that name another user
                // made): that never ends the host. It tries again shortly (an error path, not a poll).
                Console.Error.WriteLine($"[windows-host] pipe error: {ex.GetType().Name}");
                Thread.Sleep(250);
                continue;
            }
            var handedOver = false;
            try
            {
                pipe.WaitForConnection();
                handedOver = HandleClient(pipe, dispatcher, manifest, registry);
            }
            catch (Exception ex)
            {
                // A bad client must never take down the host.
                Console.Error.WriteLine($"[windows-host] client error: {ex}");
            }
            finally
            {
                if (!handedOver)
                {
                    if (pipe.IsConnected)
                        pipe.Disconnect();
                    pipe.Dispose();
                }
            }
        }
    }

    /// <summary>Serves one request; true when the connection was handed to a task that owns it now.</summary>
    private static bool HandleClient(NamedPipeServerStream pipe, Dispatcher dispatcher, JsonElement manifest, WindowRegistry registry)
    {
        // 4-byte little-endian length prefix + UTF-8 JSON (matches Rust wire format).
        var lenBytes = ArrayPool<byte>.Shared.Rent(4);
        try
        {
            ReadExact(pipe, lenBytes, 4);
            var len = BitConverter.ToInt32(lenBytes, 0);
            if (len <= 0 || len > MaxFrame)
                throw new InvalidDataException($"frame length {len} out of range");
            var json = ArrayPool<byte>.Shared.Rent(len);
            try
            {
                ReadExact(pipe, json, len);
                var frame = FrameCodec.Decode(json.AsSpan(0, len).ToArray());

                var validation = Validator.Validate(frame);
                // The ONLY connection that leaves this loop (every other verb is served below, on this
                // thread, one at a time: that is what keeps desktop calls from overlapping): the window
                // watch's wait, up to WatchWindow.MaxOpen at once; one more is refused with a plain answer.
                // A cancel or a live count never waits, so it is served below at once and takes no slot.
                if (validation == null && HostRoute.HandsOver(frame.Message.Action, frame.Message.Payload) && OperatingSystem.IsWindows())
                {
                    if (WatchWindow.Slots.TryEnter())
                    {
                        _ = Task.Run(() => WatchWindow.Serve(pipe, frame));
                        return true;
                    }
                    validation = "Busy";
                }
                BridgeResponse response = validation != null
                    ? new BridgeResponse { Ok = false, Error = validation }
                    : frame.Message.Action == "windows.manifest"
                        ? new BridgeResponse { Ok = true, Output = manifest }
                        : frame.Message.Action == HostRoute.WatchWindowIntent && OperatingSystem.IsWindows()
                            ? WatchWindow.Quick(frame.Message.Payload)
                        : dispatcher.Dispatch(frame.Message.Action, frame.Message.Payload, registry);

                var respFrame = FrameCodec.Respond(frame, response);
                var outBytes = FrameCodec.Encode(respFrame);
                pipe.Write(BitConverter.GetBytes(outBytes.Length), 0, 4);
                pipe.Write(outBytes, 0, outBytes.Length);
                pipe.Flush();
                return false;
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(json);
            }
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(lenBytes);
        }
    }

    /// <summary>The loop's own instance, up to WatchWindow.MaxOpen handed over, and some room.</summary>
    private const int MaxInstances = WatchWindow.MaxOpen + 4;

    /// <summary>The largest request frame (a manifest or a screenshot answer is far smaller).</summary>
    private const int MaxFrame = 16 * 1024 * 1024;

    /// <summary>
    /// Reads exactly <paramref name="count"/> bytes, giving up after 5 s: a
    /// client that connects and sends nothing must not hold the host (it
    /// serves one client at a time).
    /// </summary>
    private static void ReadExact(Stream stream, byte[] buffer, int count)
    {
        var read = 0;
        using var timeout = new System.Threading.CancellationTokenSource(TimeSpan.FromSeconds(5));
        while (read < count)
        {
            var n = stream.ReadAsync(buffer.AsMemory(read, count - read), timeout.Token).AsTask().GetAwaiter().GetResult();
            if (n == 0)
                throw new EndOfStreamException("pipe closed mid-frame");
            read += n;
        }
    }
}

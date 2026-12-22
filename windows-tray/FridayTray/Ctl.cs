using System.Diagnostics;
using System.Text;
using FridayTray.Core;

namespace FridayTray;

internal readonly record struct CtlResult(bool Ok, string Output, int ExitCode)
{
    public void Deconstruct(out bool ok, out string output)
    {
        ok = Ok;
        output = Output;
    }

    public void Deconstruct(out bool ok, out string output, out int exitCode)
    {
        ok = Ok;
        output = Output;
        exitCode = ExitCode;
    }
}

/// <summary>Runs friday-ctl and collects everything it prints.</summary>
internal static class Ctl
{
    /// <summary>
    /// Private mode was just turned on by a toggle that writes <c>friday.env</c> itself: riff's stream
    /// from the network stops too. Fire and forget with a short timeout; it never holds up the toggle.
    /// </summary>
    public static void KeepRiffLocal(Install install, bool turningOn)
    {
        if (PrivateMode.KeepRiffLocalArgs(turningOn) is not { } args)
            return;
        _ = Task.Run(async () =>
        {
            try
            {
                await RunAsync(install, args, TimeSpan.FromSeconds(8));
            }
            catch
            {
                // Best effort.
            }
        });
    }


    /// <param name="onLine">Called with each line friday-ctl prints, as it prints it.</param>
    /// <param name="cancel">Stops friday-ctl (a newer question replaced this one); before it has the question, nothing is sent.</param>
    /// <param name="input">Written to friday-ctl's stdin (the question for `goal ... -`).</param>
    /// <param name="stop">Stops a friday-ctl that has the question and is waiting; defaults to <paramref name="cancel"/>.
    /// A replaced ask passes a later one, so friday-ctl can still print the goal's id to be cancelled by.</param>
    /// <param name="extraEnv">More environment for friday-ctl (the timing stamps, numbers only).</param>
    public static async Task<CtlResult> RunAsync(Install install, IEnumerable<string> args, TimeSpan timeout,
        Action<string>? onLine = null, CancellationToken cancel = default, string? input = null, CancellationToken? stop = null,
        IEnumerable<KeyValuePair<string, string>>? extraEnv = null)
    {
        var waitCancel = stop ?? cancel;
        var psi = new ProcessStartInfo(install.Ctl)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            RedirectStandardInput = input is not null,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
        };
        foreach (var a in args)
            psi.ArgumentList.Add(a);
        foreach (var (k, v) in install.ChildEnvironment())
            psi.Environment[k] = v;
        // Only this ask's own stamps: none inherited from the tray's own environment.
        psi.Environment.Remove(PressStamp.PressEnv);
        psi.Environment.Remove(PressStamp.ShownEnv);
        if (extraEnv is not null)
            foreach (var (k, v) in extraEnv)
                psi.Environment[k] = v;

        // Cancelled before it starts (a newer question already replaced this one): nothing is sent.
        if (cancel.IsCancellationRequested)
            return new CtlResult(false, "cancelled: a newer question replaced this one", -2);
        using var p = new Process { StartInfo = psi };
        try
        {
            p.Start();
        }
        catch (Exception e)
        {
            return new CtlResult(false, $"cannot reach daemon: could not start friday-ctl ({e.Message})", -1);
        }
        if (input is not null)
        {
            try
            {
                await CtlInput.WriteAsync(p.StandardInput.BaseStream, input, cancel);
            }
            catch (OperationCanceledException)
            {
                try { p.Kill(entireProcessTree: true); } catch (InvalidOperationException) { }
                return new CtlResult(false, "cancelled: a newer question replaced this one", -2);
            }
        }
        var stdout = ReadLinesAsync(p.StandardOutput, onLine);
        var stderr = p.StandardError.ReadToEndAsync();
        using var cts = CancellationTokenSource.CreateLinkedTokenSource(waitCancel);
        cts.CancelAfter(timeout);
        try
        {
            await p.WaitForExitAsync(cts.Token);
        }
        catch (OperationCanceledException)
        {
            try { p.Kill(entireProcessTree: true); } catch (InvalidOperationException) { }
            if (waitCancel.IsCancellationRequested)
                return new CtlResult(false, "cancelled: a newer question replaced this one", -2);
            return new CtlResult(false, (await stdout) + (await stderr) + $"\ntimed out after {(int)timeout.TotalSeconds}s waiting for friday-ctl", -1);
        }
        return new CtlResult(p.ExitCode == 0, (await stdout) + (await stderr), p.ExitCode);
    }

    /// <summary>Reads <paramref name="text"/> aloud (a new one replaces the one being read). Doesn't wait.</summary>
    /// <summary>
    /// <paramref name="text"/> with keys and passwords masked by friday-ctl
    /// (the daemon's own rule), or null when that can't run in 3 s: then
    /// nothing is kept, rather than keeping it unmasked.
    /// </summary>
    public static string? Mask(Install install, string text)
    {
        try
        {
            var psi = new ProcessStartInfo(install.Ctl)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                StandardOutputEncoding = Encoding.UTF8,
            };
            psi.ArgumentList.Add("mask");
            psi.ArgumentList.Add("-");
            using var p = Process.Start(psi);
            if (p is null)
                return null;
            using (var input = new StreamWriter(p.StandardInput.BaseStream, new UTF8Encoding(false)))
                input.Write(text);
            var read = p.StandardOutput.ReadToEndAsync();
            if (!p.WaitForExit(3000) || p.ExitCode != 0 || !read.Wait(500))
                return null;
            return string.IsNullOrEmpty(read.Result) ? null : read.Result;
        }
        catch (Exception)
        {
            return null;
        }
    }

    public static void Say(Install install, string text)
    {
        var psi = new ProcessStartInfo(install.Ctl)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            StandardInputEncoding = new UTF8Encoding(false),
        };
        psi.ArgumentList.Add("say");
        psi.ArgumentList.Add("-");
        foreach (var (k, v) in install.ChildEnvironment())
            psi.Environment[k] = v;
        try
        {
            var p = Process.Start(psi);
            p?.StandardInput.Write(text);
            p?.StandardInput.Close();
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or IOException)
        {
            // No voice is not worth interrupting an answer for.
        }
    }

    /// <summary>
    /// Reads <paramref name="text"/> aloud and waits: 0 when it was said to
    /// the end, other when it was stopped or couldn't be said.
    /// </summary>
    public static async Task<int> SayAsync(Install install, string text)
    {
        var psi = new ProcessStartInfo(install.Ctl)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            StandardInputEncoding = new UTF8Encoding(false),
        };
        psi.ArgumentList.Add("say");
        psi.ArgumentList.Add("-");
        foreach (var (k, v) in install.ChildEnvironment())
            psi.Environment[k] = v;
        try
        {
            using var p = Process.Start(psi);
            if (p is null)
                return -1;
            await p.StandardInput.WriteAsync(text);
            p.StandardInput.Close();
            await p.WaitForExitAsync();
            return p.ExitCode;
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or IOException)
        {
            return -1;
        }
    }

    /// <summary>
    /// Starts reading aloud an answer that is still arriving: <see cref="SayStream.Feed"/>
    /// it the answer so far, then <see cref="SayStream.EndAsync"/>. Null when the
    /// voice can't be started.
    /// </summary>
    public static SayStream? StartSaying(Install install)
    {
        var psi = new ProcessStartInfo(install.Ctl)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            StandardInputEncoding = new UTF8Encoding(false),
        };
        psi.ArgumentList.Add("say");
        psi.ArgumentList.Add("-");
        foreach (var (k, v) in install.ChildEnvironment())
            psi.Environment[k] = v;
        try
        {
            return Process.Start(psi) is { } p ? new SayStream(install, p) : null;
        }
        catch (System.ComponentModel.Win32Exception)
        {
            return null;
        }
    }

    /// <summary>Stops whatever FRIDAY is reading aloud.</summary>
    public static void StopSaying(Install install)
    {
        var psi = new ProcessStartInfo(install.Ctl, "say --stop") { UseShellExecute = false, CreateNoWindow = true };
        foreach (var (k, v) in install.ChildEnvironment())
            psi.Environment[k] = v;
        try { Process.Start(psi); }
        catch (System.ComponentModel.Win32Exception) { }
    }

    private static async Task<string> ReadLinesAsync(StreamReader reader, Action<string>? onLine)
    {
        var all = new StringBuilder();
        while (await reader.ReadLineAsync() is { } line)
        {
            all.Append(line).Append('\n');
            onLine?.Invoke(line);
        }
        return all.ToString();
    }
}

/// <summary>A `friday-ctl say -` being fed an answer as it streams.</summary>
internal sealed class SayStream
{
    private readonly Install _install;
    private readonly Process _process;
    private readonly FridayTray.Core.StreamedSpeech _speech = new();

    internal SayStream(Install install, Process process) => (_install, _process) = (install, process);

    /// <summary>Sends what is new in the answer so far.</summary>
    public void Feed(string soFar)
    {
        if (_speech.Next(soFar) is not { Length: > 0 } add)
            return;
        try
        {
            _process.StandardInput.Write(add);
            _process.StandardInput.Flush();
        }
        catch (Exception e) when (e is IOException or InvalidOperationException or ObjectDisposedException)
        {
            // The voice stopped (a newer answer, Stop): nothing more to send.
        }
    }

    /// <summary>The rest of the answer, then waits until it has been read; the say's exit code (5: stopped).</summary>
    public async Task<int> EndAsync(string answer)
    {
        Feed(answer);
        try
        {
            _process.StandardInput.Close();
            await _process.WaitForExitAsync();
            return _process.ExitCode;
        }
        catch (Exception e) when (e is IOException or InvalidOperationException or ObjectDisposedException)
        {
            return -1;
        }
    }

    /// <summary>Stops reading (the answer failed, or a newer question replaced it).</summary>
    public void Stop()
    {
        Release();
        Ctl.StopSaying(_install);
    }

    /// <summary>Ends only this stream's own reading (it is not the one being read aloud now): the global stop is not sent.</summary>
    public void Release()
    {
        try { _process.StandardInput.Close(); }
        catch (Exception e) when (e is IOException or InvalidOperationException or ObjectDisposedException) { }
        try { if (!_process.HasExited) _process.Kill(entireProcessTree: true); }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
    }
}

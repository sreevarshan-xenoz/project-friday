using System.Drawing.Imaging;
using FridayTray.Core;
using FridayTray.Fluent;

namespace FridayTray;

/// <summary>
/// `friday-tray.exe --screenshots &lt;folder&gt;`: opens each window with sample
/// content, saves a picture of it, closes it, and exits. For looking at the
/// Windows side without clicking through it (CI runs it on a real desktop).
/// Nothing is asked, sent or changed: every button does nothing here.
/// </summary>
internal static class Screenshots
{
    public static int Run(Install install, string folder)
    {
        Directory.CreateDirectory(folder);
        Console.WriteLine("[screenshots] starting");
        ApplicationConfiguration.Initialize();
        FluentApp.Init();
        Console.WriteLine("[screenshots] WPF ready");
        var keys = new Dictionary<AskKind, string>
        {
            [AskKind.Plain] = "Win+Y", [AskKind.Selection] = "Win+Alt+Y", [AskKind.Screen] = "Win+Ctrl+Y",
        };
        var nothing = new SettingsActions(() => { }, () => { }, () => { }, () => { }, () => { }, () => { }, () => { }, () => { },
            () => { }, () => { }, _ => { }, () => { }, () => { }, () => { }, () => { }, () => TimeSpan.Zero, keys, (_, _) => true);

        foreach (var section in new[] { "Home", "General", "Privacy", "AI", "Voice", "Desktop control", "Tasks", "Shortcuts", "Health & updates", "About" })
            SaveWpf(new SettingsWindow(install, nothing, section), folder, "settings-" + section.Replace(" & ", "-").Replace(' ', '-').ToLowerInvariant());
        SaveWpf(new WelcomeWindow(keys, () => { }, () => { }, () => { }, showFreeTrainingPrompt: true), folder, "welcome");
        SaveWpf(new AskWindow(AskKind.Plain, null, null, ["what's using my disk?"]), folder, "ask");
        SaveWpf(new AskWindow(AskKind.Selection, "error[E0308]: mismatched types", null, QuickActions.All(install.Paths.PromptsFile)), folder, "ask-selection");
        SaveWpf(new AskWindow(AskKind.Screen, null, null, []), folder, "ask-screen");
        var disk = "What is using my disk?";
        SaveWpf(new AnswerWindow(disk, new AskOutcome(true,
            "Your disk is mostly **photos** (41 GB) and the package cache (12 GB).\n\n- Pictures: 41 GB\n- Downloads: 12 GB\n\nEmpty the Downloads folder with `cleanmgr` to free the most space.",
            null, false, ServedBy: new ServedByInfo("kilo", "free", 3600))), folder, "answer");
        SaveWpf(new AnswerWindow(disk, new AskOutcome(false,
            "That didn't finish: every AI provider refused (rate limit).", null, false)), folder, "answer-failed");
        SaveWpf(new AnswerWindow(disk), folder, "answer-waiting");
        var streaming = new AnswerWindow(disk);
        streaming.ShowPartial("Your disk is mostly photos (41 GB) and the package");
        SaveWpf(streaming, folder, "answer-streaming");
        SaveWpf(new AnswerWindow("Close the Downloads window", new AskOutcome(true,
            "close_window: File Explorer · Downloads", null, false, Confirmation: new NeedsConfirmation("desktop", "close_window"))), folder, "answer-confirm");
        SaveMenu(folder, "tray-menu");
        SaveWpf(new EgressWindow(install.Paths), folder, "what-left-this-pc");
        SaveWpf(new ProviderWindow(install.Paths.EnvFile), folder, "ai-provider");
        SaveWpf(new AccountsWindow(install.Paths.EnvFile), folder, "accounts");
        foreach (var pose in new[] { PetPose.Idle, PetPose.Think, PetPose.Happy })
            SaveWpf(SamplePet(pose), folder, "pet-" + DesktopPet.Sheet(pose));
        // The other five pets (Settings, Appearance), each in its own sheets, and a reaction (switch: pet-reactions): mid-hop, a still frame of the happy sheet.
        foreach (var other in PetChoice.Pets.Where(p => p != PetChoice.Cookie))
            SaveWpf(SamplePet(PetPose.Idle, species: other), folder, "pet-" + other);
        var hop = SamplePet(PetPose.Idle, species: "iris");
        hop.SetLook(new PetLook("happy", PetLiving.Std, Playing: false, Loop: false, Frame: 14, Flip: false, Baby: false, Scarf: false, Opacity: 1, FrameMs: PetLiving.FrameMs(100), WalkTo: null));
        SaveWpf(hop, folder, "pet-reaction");
        // The failure mark, its why card and the right-click ring (switch: pet-ring).
        SaveWpf(SamplePet(PetPose.Idle, mark: true), folder, "pet-fail");
        var why = new PetWhyWindow(() => { });
        why.SetReason("What went wrong: There is no working AI key or provider.\nWhat to do: Run `friday setup-ai` and choose a provider or paste a key.");
        why.WindowStartupLocation = System.Windows.WindowStartupLocation.CenterScreen;
        SaveWpf(why, folder, "pet-why");
        var ring = new PetMenuWindow(PetRing.Items(true, keys[AskKind.Screen], keys[AskKind.Selection]), _ => { });
        ring.WindowStartupLocation = System.Windows.WindowStartupLocation.CenterScreen;
        SaveWpf(ring, folder, "pet-ring");
        // The typed box and the listening pet (switch: pet-bubble).
        var bubble = new PetAskWindow(_ => { });
        bubble.WindowStartupLocation = System.Windows.WindowStartupLocation.CenterScreen;
        SaveWpf(bubble, folder, "pet-bubble");
        var listening = SamplePet(PetPose.Idle);
        listening.SetTalking(true);
        SaveWpf(listening, folder, "pet-listening");
        // A held approval and the private pose (switches: pet-approvals, pet-etiquette).
        var held = SamplePet(PetPose.Idle);
        held.SetHeld(true, PetApprovals.Install);
        SaveWpf(held, folder, "pet-hold");
        var approval = new PetApprovalWindow(new PetApproval("r1a2b", "Claude Code", "C:\\work\\demo", "npm install left-pad", "wants to install a package"), 1, _ => { }, _ => { });
        approval.WindowStartupLocation = System.Windows.WindowStartupLocation.CenterScreen;
        SaveWpf(approval, folder, "pet-approval");
        var quiet = SamplePet(PetPose.Idle);
        quiet.SetPrivate(true, PetEtiquette.Look(baby: false, flip: false));
        SaveWpf(quiet, folder, "pet-private");
        // A drop on the pet staged on its card, and the progress pips and parcel (switches: pet-drop, pet-progress). Nothing is read or asked.
        var drop = new PetDropWindow(new PetDropItem(PetDropKind.Files, [@"C:\work\notes.txt", @"C:\work\todo.md"], "", ""), (_, _) => { });
        drop.WindowStartupLocation = System.Windows.WindowStartupLocation.CenterScreen;
        SaveWpf(drop, folder, "pet-drop");
        var pips = SamplePet(PetPose.Think);
        pips.SetProgress(2, "execute", parcel: false);
        SaveWpf(pips, folder, "pet-pips");
        var parcel = SamplePet(PetPose.Idle);
        parcel.SetProgress(0, "", parcel: true);
        SaveWpf(parcel, folder, "pet-parcel");
        // The agent badge, a speech bubble and a poke (switches: pet-agents, pet-speech, and the living pet's poke). Nothing is read or asked.
        var badge = SamplePet(PetPose.Idle);
        badge.SetAgents(PetAgents.Badge([new AgentRun("r1a2b", "claude", "C:\\work", Status: "waiting_for_you", Pending: new AgentPending("npm install left-pad", "wants to install a package"))]), true);
        SaveWpf(badge, folder, "pet-badge");
        var running = SamplePet(PetPose.Idle);
        running.SetAgents(PetAgents.Badge([new AgentRun("r1a2b", "claude", Status: "running"), new AgentRun("r3c4d", "opencode", Status: "running")]), true);
        SaveWpf(running, folder, "pet-badge-running");
        var talker = SamplePet(PetPose.Idle);
        var said = new PetSpeechWindow("claude is waiting for you");
        talker.Above(said);
        said.SizeChanged += (_, _) => talker.Above(said);
        SaveWpf(talker, folder, "pet-speech", said);
        var poked = LivingSample("teen");
        poked.SetPokeOffset(-PetPoke.FlinchPx);
        SaveWpf(poked, folder, "pet-poke");
        var pokeRing = new PetMenuWindow(PetRing.Items(true, keys[AskKind.Screen], keys[AskKind.Selection], pokeOn: true), _ => { });
        pokeRing.WindowStartupLocation = System.Windows.WindowStartupLocation.CenterScreen;
        SaveWpf(pokeRing, folder, "pet-poke-ring");
        // Eggs, hatching and the den (switches: pet-life, pet-eggs): the egg, the egg rocking and warm just before it hatches, and the den with a family of four. Nothing is asked.
        var egg = SamplePet(PetPose.Idle, species: "iris");
        egg.SetEgg(true, PetFamily.Warmth(hatchAt: 1_000_000 + 86_400, nowUnix: 1_000_000));
        SaveWpf(egg, folder, "pet-egg");
        var hatch = SamplePet(PetPose.Idle, species: "iris");
        hatch.SetEgg(true, 0.7);
        hatch.SetEggTilt(PetFamily.RockDegrees);
        SaveWpf(hatch, folder, "pet-hatch");
        var den = new PetDenWindow(_ => { }, (_, _) => { });
        den.SetEntries(
        [
            new("cookie", Egg: false, Active: true, Dormant: false, CanTurn: false, Stones: 7),
            new("iris", Egg: false, Active: false, Dormant: false, CanTurn: false, Stones: 2),
            new("kiri", Egg: true, Active: false, Dormant: false, CanTurn: true, Stones: 0),
            new("nox", Egg: true, Active: false, Dormant: true, CanTurn: false, Stones: 0),
        ]);
        den.WindowStartupLocation = System.Windows.WindowStartupLocation.CenterScreen;
        SaveWpf(den, folder, "pet-den");
        // The living Cookie (switch: pet-living): a baby, a teen, asleep, mid-walk, and with the scarf.
        SaveWpf(LivingSample("baby"), folder, "pet-baby");
        SaveWpf(LivingSample("teen"), folder, "pet-teen");
        SaveWpf(LivingSample("teen", asleep: true), folder, "pet-sleep");
        SaveWpf(LivingSample("teen", walk: true), folder, "pet-walk");
        SaveWpf(LivingSample("teen", scarf: true), folder, "pet-scarf");
        // The ring round a control with its label, the label flipped below at the top edge, and the answer beside a picked control
        // (switches: show-me, point-ask). A made-up "Save" button stands in for the app's control; nothing is read, asked or sent.
        SaveRing(folder, "ring", atTop: false);
        SaveRing(folder, "ring-label-below", atTop: true);
        SaveAnchored(folder, "answer-anchored");
        return 0;
    }

    /// <summary>A stand-in for one control of some app: a small "Save" button drawn in a window that takes no focus, at a physical place.</summary>
    private static System.Windows.Window SampleControl(PhysicalRect at, double scale)
    {
        var w = new System.Windows.Window
        {
            Title = "Sample control",
            WindowStyle = System.Windows.WindowStyle.None,
            ResizeMode = System.Windows.ResizeMode.NoResize,
            ShowInTaskbar = false,
            ShowActivated = false,
            Topmost = true,
            Width = at.Width / scale,
            Height = at.Height / scale,
            Background = new System.Windows.Media.SolidColorBrush(System.Windows.Media.Color.FromRgb(0x2B, 0x2F, 0x3A)),
            Content = new System.Windows.Controls.TextBlock
            {
                Text = "Save",
                Foreground = System.Windows.Media.Brushes.White,
                FontSize = 14,
                HorizontalAlignment = System.Windows.HorizontalAlignment.Center,
                VerticalAlignment = System.Windows.VerticalAlignment.Center,
            },
        };
        void Put(object? sender, EventArgs e) =>
            Native.SetWindowPos(new System.Windows.Interop.WindowInteropHelper(w).Handle, Native.HWND_TOPMOST, at.X, at.Y, at.Width, at.Height, Native.SWP_NOACTIVATE);
        w.SourceInitialized += Put;
        w.ContentRendered += Put;
        return w;
    }

    /// <summary>The first monitor's work area and scale, and where a 110 x 34 DIP control goes on it (a third of the way in, or at the top edge).</summary>
    private static (MonitorWork Screen, PhysicalRect Control) SampleSpot(bool atTop)
    {
        var screen = Native.Monitors()[0];
        var s = screen.Monitor.Scale;
        var w = (int)Math.Round(110 * s);
        var h = (int)Math.Round(34 * s);
        var x = screen.Work.X + screen.Work.Width / 3;
        var y = atTop ? screen.Work.Y + (int)Math.Round(4 * s) : screen.Work.Y + screen.Work.Height / 3;
        return (screen, new PhysicalRect(x, y, w, h));
    }

    private static void SaveRing(string folder, string name, bool atTop)
    {
        System.Windows.Window? control = null;
        RingOverlayWindow? ring = null;
        try
        {
            var (screen, at) = SampleSpot(atTop);
            control = SampleControl(at, screen.Monitor.Scale);
            ring = new RingOverlayWindow("Save", "In the top toolbar, next to Open");
            var label = ring.LabelSize();
            var plan = RingLayout.Plan(at, [screen], label.Width, label.Height)!;
            FluentApp.Show(control);
            // Still: the ring's pulse would make the picture depend on the moment it was taken.
            ring.Present(plan, pulse: false);
            Pump(_firstWpf ? 4000 : 1200);
            _firstWpf = false;
            Capture(folder, name, Union(plan.Window, at));
        }
        catch (Exception e)
        {
            Console.WriteLine($"[screenshots] {name} failed: {e.Message}");
        }
        finally
        {
            ring?.Close();
            control?.Close();
            Pump(200);
        }
    }

    private static void SaveAnchored(string folder, string name)
    {
        System.Windows.Window? control = null;
        AnswerWindow? answer = null;
        try
        {
            var (screen, at) = SampleSpot(atTop: false);
            control = SampleControl(at, screen.Monitor.Scale);
            answer = new AnswerWindow("What is this button for?", new AskOutcome(true,
                "**Save** writes the open file to disk. It sits in the toolbar next to Open.", null, false))
            {
                Anchor = at,
            };
            FluentApp.Show(control);
            FluentApp.Show(answer);
            Pump(_firstWpf ? 4000 : 1800);
            _firstWpf = false;
            var s = screen.Monitor.Scale;
            var top = answer.PointToScreen(new System.Windows.Point(0, 0));
            var card = new PhysicalRect((int)top.X, (int)top.Y, (int)Math.Round(answer.ActualWidth * s), (int)Math.Round(answer.ActualHeight * s));
            Capture(folder, name, Union(card, at));
        }
        catch (Exception e)
        {
            Console.WriteLine($"[screenshots] {name} failed: {e.Message}");
        }
        finally
        {
            answer?.Close();
            control?.Close();
            Pump(200);
        }
    }

    private static PhysicalRect Union(PhysicalRect a, PhysicalRect b)
    {
        var x = Math.Min(a.X, b.X);
        var y = Math.Min(a.Y, b.Y);
        return new PhysicalRect(x, y, Math.Max(a.Right, b.Right) - x, Math.Max(a.Bottom, b.Bottom) - y);
    }

    private static void Capture(string folder, string name, PhysicalRect area)
    {
        var b = new Rectangle(area.X, area.Y, area.Width, area.Height);
        using var bmp = new Bitmap(b.Width, b.Height);
        using (var g = Graphics.FromImage(bmp))
            g.CopyFromScreen(b.Location, Point.Empty, b.Size);
        bmp.Save(Path.Combine(folder, name + ".png"), ImageFormat.Png);
        Console.WriteLine($"[screenshots] {name}.png {b.Width}x{b.Height}");
    }

    /// <summary>The living pet at its default spot, as the engine's answer would make it (nothing is asked here).</summary>
    private static PetWindow LivingSample(string stage, bool asleep = false, bool walk = false, bool scarf = false)
    {
        var life = new LivingPet();
        life.Read(new PetLifeAnswer(false, "cookie", false, true, stage, stage == "baby" ? [] : ["play", "stretch", "dance"], scarf, "calm", 80, "", ""));
        if (asleep)
            life.Nap(calm: true, working: false);
        if (walk)
            life.Act("walk", calm: true, motion: true, working: false, walkable: true, walkX: 0, room: PetLiving.WalkMax);
        var pet = new PetWindow(() => { }, () => { }, (_, _) => { }, lively: true);
        var area = System.Windows.SystemParameters.WorkArea;
        var whole = new PetBox(area.Left, area.Top, area.Width, area.Height);
        var box = DesktopPet.Place(null, [whole], whole, PetLiving.Margin);
        pet.PlaceRest(box.Left, box.Top);
        pet.SetLook(life.Look());
        return pet;
    }

    /// <summary>The desktop pet in one pose, at its default spot (it asks and hides nothing here).</summary>
    private static PetWindow SamplePet(PetPose pose, bool mark = false, string species = PetChoice.Cookie)
    {
        var pet = new PetWindow(() => { }, () => { }, (_, _) => { }, species: species);
        pet.SetMark(mark);
        var area = System.Windows.SystemParameters.WorkArea;
        var box = DesktopPet.Place(null, [new(area.Left, area.Top, area.Width, area.Height)], new(area.Left, area.Top, area.Width, area.Height));
        pet.Left = box.Left;
        pet.Top = box.Top;
        pet.SetPose(pose);
        return pet;
    }

    private static void Save(Form form, string folder, string name)
    {
        try
        {
            form.StartPosition = FormStartPosition.CenterScreen;
            Console.WriteLine($"[screenshots] {name}: show");
            form.Show();
            Console.WriteLine($"[screenshots] {name}: shown");
            form.Activate();
            Pump(1000);
            Console.WriteLine($"[screenshots] {name}: settled");
            var b = form.Bounds;
            using var bmp = new Bitmap(b.Width, b.Height);
            using (var g = Graphics.FromImage(bmp))
                g.CopyFromScreen(b.Location, Point.Empty, b.Size);
            bmp.Save(Path.Combine(folder, name + ".png"), ImageFormat.Png);
            Console.WriteLine($"[screenshots] {name}.png {b.Width}x{b.Height}");
        }
        catch (Exception e)
        {
            Console.WriteLine($"[screenshots] {name} failed: {e.Message}");
        }
        finally
        {
            form.Close();
            form.Dispose();
        }
    }

    private static bool _firstWpf = true;

    /// <summary>The tray menu, opened at a fixed spot with sample entries (nothing runs).</summary>
    private static void SaveMenu(string folder, string name)
    {
        void Nothing() { }
        var menu = TrayMenu.Open(
        [
            new("Ask FRIDAY", Wpf.Ui.Controls.SymbolRegular.Sparkle24, Nothing, "Win+Y", Bold: true),
            new("Ask about selection", Wpf.Ui.Controls.SymbolRegular.TextQuote24, Nothing, "Win+Alt+Y"),
            new("Ask about the screen", Wpf.Ui.Controls.SymbolRegular.Desktop24, Nothing, "Win+Ctrl+Y"),
            null,
            new("Last answer", Wpf.Ui.Controls.SymbolRegular.ChatBubblesQuestion24, Nothing),
            new("Name the app when asking about a selection", Wpf.Ui.Controls.SymbolRegular.AppGeneric24, Nothing, Checked: true),
            null,
            new("Settings…", Wpf.Ui.Controls.SymbolRegular.Settings24, Nothing),
            new("Quit FRIDAY", Wpf.Ui.Controls.SymbolRegular.Dismiss24, Nothing),
        ], new System.Windows.Point(200, 150));
        try
        {
            Pump(1200);
            var toDevice = System.Windows.PresentationSource.FromVisual(menu)?.CompositionTarget?.TransformToDevice
                ?? System.Windows.Media.Matrix.Identity;
            var at = menu.PointToScreen(new System.Windows.Point(0, 0));
            var b = new Rectangle((int)at.X - 16, (int)at.Y - 16,
                (int)Math.Round(menu.ActualWidth * toDevice.M11) + 32, (int)Math.Round(menu.ActualHeight * toDevice.M22) + 32);
            using var bmp = new Bitmap(b.Width, b.Height);
            using (var g = Graphics.FromImage(bmp))
                g.CopyFromScreen(b.Location, Point.Empty, b.Size);
            bmp.Save(Path.Combine(folder, name + ".png"), ImageFormat.Png);
            Console.WriteLine($"[screenshots] {name}.png {b.Width}x{b.Height}");
        }
        catch (Exception e)
        {
            Console.WriteLine($"[screenshots] {name} failed: {e.Message}");
        }
        finally
        {
            menu.IsOpen = false;
            Pump(200);
        }
    }

    /// <summary>A WPF window: shown where it places itself, captured once its entrance has settled.</summary>
    /// <summary>Saves a picture of the window; with <paramref name="with"/>, of both (the pet and the bubble or ring beside it).</summary>
    private static void SaveWpf(System.Windows.Window window, string folder, string name, System.Windows.Window? with = null)
    {
        try
        {
            Console.WriteLine($"[screenshots] {name}: show");
            FluentApp.Show(window);
            if (with is not null)
                FluentApp.Show(with);
            window.Activate();
            // The entrance settles; the first WPF window also loads WPF itself.
            Pump(_firstWpf ? 4000 : 1400);
            _firstWpf = false;
            var toDevice = System.Windows.PresentationSource.FromVisual(window)?.CompositionTarget?.TransformToDevice
                ?? System.Windows.Media.Matrix.Identity;
            Rectangle Box(System.Windows.Window w) => new(
                (int)Math.Round(w.Left * toDevice.M11), (int)Math.Round(w.Top * toDevice.M22),
                (int)Math.Round(w.ActualWidth * toDevice.M11), (int)Math.Round(w.ActualHeight * toDevice.M22));
            var b = with is null ? Box(window) : Rectangle.Union(Box(window), Box(with));
            using var bmp = new Bitmap(b.Width, b.Height);
            using (var g = Graphics.FromImage(bmp))
                g.CopyFromScreen(b.Location, Point.Empty, b.Size);
            bmp.Save(Path.Combine(folder, name + ".png"), ImageFormat.Png);
            Console.WriteLine($"[screenshots] {name}.png {b.Width}x{b.Height}");
        }
        catch (Exception e)
        {
            Console.WriteLine($"[screenshots] {name} failed: {e.Message}");
        }
        finally
        {
            window.Close();
            with?.Close();
            Pump(200);
        }
    }

    /// <summary>Runs WPF's own loop (it also pumps the WinForms windows) for <paramref name="ms"/>.</summary>
    private static void Pump(int ms)
    {
        var frame = new System.Windows.Threading.DispatcherFrame();
        var timer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(ms) };
        timer.Tick += (_, _) =>
        {
            timer.Stop();
            frame.Continue = false;
        };
        timer.Start();
        System.Windows.Threading.Dispatcher.PushFrame(frame);
    }
}

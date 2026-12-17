using FridayTray.Core;
using FridayTray.Fluent;
using System.Net.NetworkInformation;
using Microsoft.Win32;

namespace FridayTray;

/// <summary>What the tray does once the hold time on the pet has passed.</summary>
internal enum PetTalkStart { No, NotSetUp, Go }

/// <summary>
/// Keeps the desktop pet (switch: desktop-pet) in step with the tray: it is
/// asked once on every tick of the tray's own 2-second status timer and when
/// an ask starts or ends, shows or hides the window by the etiquette rules,
/// picks the sprite, and remembers where it was dragged. With <c>pet-ring</c>
/// on it also holds the failure mark, opens the why card from it and offers the
/// right-click ring. With <c>pet-bubble</c> on, a click opens a small typed-ask box and
/// pressing and holding the pet listens while it is held (the tray's own hold-to-talk,
/// which also runs the wait: this class has no timer or loop). With <c>pet-living</c> on it
/// also lives (baby and teen, sleep, walks, play, dance, a scarf): the stage comes from
/// <c>friday-ctl pet</c>, asked on the same status tick (every half hour, when you are back,
/// after a good answer or a stroke) and the idle roll from <c>friday-ctl pet act</c> (every 45
/// seconds while nothing plays), with the rules of <see cref="LivingPet"/>; the walk, the sleep
/// and the rest stand still while it is hidden, a card or the typed box is open, it listens or
/// is dragged. With <c>pet-drop</c> on the pet takes a drop of files, text or a link: a card shows what it caught and
/// nothing is read or sent until a button on it is pressed (the ask then goes the typed box's way); with
/// <c>pet-progress</c> on, pips show the stage of a running goal and a parcel waits when it finished well, both from the
/// status tick's state.json read. With <c>pet-agents</c> (on unless switched off, the Linux default) a badge shows a coding agent that runs or
/// waits and the pet says when one waits or ends; with <c>pet-speech</c> (the same) and <c>pet-living</c> it speaks the lines the engine
/// gives within its own budget, in a bubble window that takes no focus and goes with the status tick when its time is up; with
/// <c>pet-living</c> a right click pokes it (the ring has a Poke line). Which of FRIDAY's six characters it is comes from Settings
/// (<see cref="PetChoice"/>; Cookie unless another is picked, the sheets are read from that pet's folder, and only Cookie lives). With
/// <c>pet-reactions</c> (on unless switched off, as on Linux) it notices the machine: a hop when the charger is plugged in, a stir when it
/// is unplugged or the network drops, a hop when the network comes back after a drop, from Windows' own events and by the rules of <see cref="PetReactions"/>. The lock, monitor, power and
/// network events are listened to only while the pet is on screen. With <c>pet-living</c> and <c>pet-life</c> on the engine's family decides
/// which pet it is (<see cref="PetFamily.Species"/>; Settings' pick is used when the engine is off or has not answered): an egg is drawn as an
/// egg, an egg that hatches rocks and says its first word once, and a middle click opens the den, the family on a shelf. All of it rides the
/// same status tick and the same <c>friday-ctl pet</c> asks (every half hour and when you are back); the hatching is one window animation.
/// </summary>
internal sealed class PetHost
{
    private readonly Install _install;
    private readonly Action<AskKind, string?, IntPtr> _ask;
    private readonly Func<AskKind, string?> _key;
    private readonly Action<string, IntPtr> _send;
    private readonly Action<int> _press;
    private readonly PetMood _mood = new();
    private readonly PetHold _hold = new();
    private readonly PetFailMark _fail = new();
    private readonly PetHeld _held = new();
    private readonly PetPips _progress = new();
    private readonly PetAgentWatch _agents = new();
    private readonly PetSpeaker _speaker = new();
    private PetSpeechWindow? _speech;
    private IReadOnlyList<AgentRun> _runs = [];
    private bool _runsFresh;
    private PetAgentBadge _badge = PetAgentBadge.None;
    private string? _engineLine;
    private int _persistMs;
    private readonly Action<PetDropBuilt, IntPtr> _dropAsk;
    private readonly Action _openLast;
    private readonly Action _quit;
    private PetDropWindow? _dropCard;
    private PetAskWindow? _dropBox;
    private PetApprovalWindow? _approval;
    private readonly SynchronizationContext _ui;
    private PetWindow? _window;
    private PetWhyWindow? _why;
    private PetMenuWindow? _menu;
    private PetAskWindow? _bubble;
    private int _polls;
    private DaemonState _state = new("offline", "");
    private bool _asking, _failed, _locked, _listening, _holding, _privPose;
    private DateTime _quietUntil = DateTime.MinValue;
    private readonly LivingPet _life = new();
    private PetPose _before = PetPose.Idle;
    private bool _lifeBusy, _actBusy, _away;
    private readonly PetReactor _reactor = new();
    private bool _machine, _online;
    private bool? _onBattery;
    private PetPose _poseNow = PetPose.Idle;
    private DateTime _wakeAt = DateTime.MinValue, _tickAt = DateTime.MinValue;
    // The family (switches pet-living and pet-life): what the engine last said, the egg that is hatching, and its first word.
    private PetLifeAnswer? _family;
    private readonly PetHatching _hatch = new();
    private bool _hatching, _eggShown;
    private int _hatchGen;
    private string _hatchSpecies = "", _debut = "";
    private PetDenWindow? _den;

    /// <param name="ask">Opens the ask box of that kind with the question filled in (when given); the window is the one it is about (zero: the one in front).</param>
    /// <param name="key">The hotkey label of an ask kind, or null.</param>
    /// <param name="send">Asks a question typed into the pet's box, through the same path as the ask box; the window is the one that was in front.</param>
    /// <param name="press">A press on the pet that may become a held talk: the tray waits the hold time and asks back (<see cref="TalkStart"/>).</param>
    /// <param name="dropAsk">Asks what a confirmed drop became, through the same path as the typed box (or says why it cannot).</param>
    /// <param name="openLast">Opens the last answer (the result parcel's click).</param>
    public PetHost(Install install, Action<AskKind, string?, IntPtr> ask, Func<AskKind, string?> key, Action<string, IntPtr> send, Action<int> press,
        Action<PetDropBuilt, IntPtr> dropAsk, Action openLast, Action quit)
    {
        _quit = quit;
        _dropAsk = dropAsk;
        _openLast = openLast;
        _install = install;
        _ask = ask;
        _key = key;
        _send = send;
        _press = press;
        _ui = SynchronizationContext.Current ?? new WindowsFormsSynchronizationContext();
    }

    /// <summary>From the tray's status tick, with the state.json it just read.</summary>
    public void Refresh(DaemonState state)
    {
        _state = state;
        Apply();
    }

    /// <summary>A typed ask is on its way (the pet thinks) or ended (a cheer, unless it failed).</summary>
    public void Asking(bool busy, bool failed = false)
    {
        _asking = busy;
        _failed = failed;
        // A new ask takes the parcel of the last one.
        if (busy)
            _progress.Take();
        Apply();
    }

    /// <summary>
    /// From the tray's status tick, with the agent runs it just read (switch: pet-approvals): the ones
    /// that wait for a yes or no, the longest-waiting first. The pet changes only when what it holds does.
    /// </summary>
    public void Approvals(IReadOnlyList<AgentRun> runs)
    {
        // The same read serves the agent badge (switch pet-agents): handed on once, by the next Apply.
        _runs = runs;
        _runsFresh = true;
        var before = (_held.Current?.Key, _held.Behind);
        _held.Update(runs, DateTime.UtcNow);
        if (before != (_held.Current?.Key, _held.Behind))
            Apply();
    }

    private bool _applying, _applyAgain;

    /// <summary>
    /// The pet follows the tray's tick and what the engine says. An answer that comes while this is drawing (a window being shown
    /// lets queued work run) must not draw under it with half-changed state: it asks for one more turn after this one.
    /// </summary>
    private void Apply()
    {
        if (_applying)
        {
            _applyAgain = true;
            return;
        }
        _applying = true;
        try
        {
            ApplyOnce();
            for (var turn = 0; turn < 3 && _applyAgain; turn++)
            {
                _applyAgain = false;
                ApplyOnce();
            }
        }
        finally
        {
            _applying = false;
            _applyAgain = false;
        }
    }

    private void ApplyOnce()
    {
        var paths = _install.Paths;
        // Off: one file check per tick, nothing else.
        if (!File.Exists(DesktopPet.FlagFile(paths)))
        {
            ForgetFamily();
            Close();
            return;
        }
        var env = EnvFile.Load(paths.EnvFile);
        // Which pet it is: Settings' pick ("off" there is the same as the switch off), unless the engine's family has one out.
        var pick = PetChoice.Pick(env);
        if (pick == PetChoice.Off)
        {
            ForgetFamily();
            Close();
            return;
        }
        var engineOn = PetLiving.IsOn(env, File.Exists(PetLiving.FlagFile(paths)));
        if (!engineOn)
        {
            ForgetFamily();
            CloseDen();
        }
        var species = PetFamily.Species(pick, _family, engineOn);
        // An egg until it hatches (and while it hatches): drawn as an egg, plain and silent, never the living pet.
        var showEgg = engineOn && (_hatching || (_family is { Egg: true } && _family.Active == species));
        _eggShown = showEgg;
        var around = Surroundings(env, _state);
        // The private pose (switch: pet-etiquette) keeps the pet on screen, still, in private mode; without it the pet steps aside.
        var privatePose = PetEtiquette.PrivatePose(around, PetEtiquette.IsOn(env, File.Exists(PetEtiquette.FlagFile(paths))));
        var visible = DesktopPet.Visible(around, privatePose);
        // A waiting approval (switch: pet-approvals): the pet holds it while it is on screen and not private.
        var approvalsOn = PetApprovals.IsOn(env, File.Exists(PetApprovals.FlagFile(paths)));
        var holding = PetApprovals.Holds(approvalsOn, around, _held.Current is null ? 0 : 1);
        // Agents (switch pet-agents): looked at once per read of the runs, whether or not the pet is on screen, so what ended while it was hidden is not news later.
        var agentsOn = PetAgents.IsOn(env);
        string? line = null;
        if (!agentsOn)
        {
            _agents.Reset();
            _badge = PetAgentBadge.None;
        }
        else if (_runsFresh)
        {
            var news = _agents.Update(_runs);
            _badge = news.Badge;
            line = news.Line;
        }
        _runsFresh = false;
        var lively = engineOn && PetChoice.CanLive(species) && !showEgg;
        // The switch flipped, or another pet was picked: the window changes size or sheets (it keeps its saved place), and a pet that no longer lives is plain.
        if (_window is not null && (_window.Lively != lively || _window.Species != species))
        {
            Close();
            _life.Reset();
            _wakeAt = _tickAt = DateTime.MinValue;
        }
        // A held talk ends the moment the pet is hidden or the switch goes (private mode and panic first).
        var bubble = BubbleOn(env);
        if (PetBubble.Blocker(around, bubble) is { } blocked)
            EndHold(blocked);
        else if (holding)
            EndHold(PetHoldEnd.Hidden);
        if (!bubble)
            CloseBubble();
        // Progress (switch: pet-progress): the pips follow the goal the daemon reports; a goal that ends while they may not be shown leaves no parcel.
        var progressOn = PetProgress.IsOn(env, File.Exists(PetProgress.FlagFile(paths)));
        var showProgress = PetProgress.Shown(progressOn, around, holding, _hold.Active, _away);
        _progress.Update(progressOn, _state.Mode == "working", _state.GoalId, _state.Phase, _state.LastOutcome, showProgress, DateTime.UtcNow);
        var dropOn = PetDrop.IsOn(env, File.Exists(PetDrop.FlagFile(paths)));
        var pose = _mood.Update(_asking || _state.Mode == "working", DateTime.UtcNow, _failed);
        _failed = false;
        // The failure mark follows state.json's last goal (switch: pet-ring); the Linux pet's rules.
        var ring = PetRing.IsOn(env, File.Exists(PetRing.FlagFile(paths)));
        _fail.Update(new PetFailInput(ring, _state.Mode != "offline", _asking || _state.Mode == "working",
            PrivateMode.On(_install.Paths), _state.LastCompletedMs, _state.LastOutcome));
        if (!ring)
            CloseCards(menu: false);
        // The charger and the network, as events, only while the pet is on and the switch is.
        ListenMachine(PetReactions.IsOn(env));
        if (!visible)
        {
            CloseCards(menu: true);
            CloseBubble();
            CloseApproval();
            CloseDrop();
            DropSpeech();
            _engineLine = null;
            _debut = "";
            // An egg that was hatching is a hatched pet now; nobody saw it, so there is no first word.
            if (_hatching)
            {
                _hatching = false;
                _hatchGen++;
                _window?.CancelHatch();
            }
            _holding = false;
            _life.End();
            if (_window is not null)
                _window.DropOn = false;
            _window?.Conceal();
            return;
        }
        if (_window is null)
        {
            Listen(true);
            var made = new PetWindow(OnClick, OpenMenu, Moved, lively, species);
            _window = made;
            // Closed by anyone but this class (the installer asking FRIDAY to close before
            // an upgrade or uninstall): FRIDAY quits too, instead of calling Show on a
            // closed window every tick until it is killed.
            made.Closed += (_, _) =>
            {
                if (!ReferenceEquals(_window, made))
                    return;
                _window = null;
                _quit();
            };
            _window.Pressed += Pressed;
            _window.MoveEnded += MoveEnded;
            _window.Released += () => EndHold(PetHoldEnd.Release);
            _window.Dropped += OnDropped;
            _window.ParcelClicked += OnParcel;
            _window.MiddleClicked += ToggleDen;
            if (lively)
            {
                _window.Stroked += Stroked;
                _window.DragStarted += _life.End;
                // The pointer arriving under a walking pet stops it where it is.
                _window.MouseEnter += (_, _) => { if (_life.Move == PetMove.Walk) { _window.StopMoving(); _life.End(); Apply(); } };
                _tickAt = DateTime.Now + PetLiving.TickEvery;
            }
        }
        // The lean toward the pointer over the pet (switch: pet-gaze): the window leans only from its own mouse messages.
        _window.GazeOn = PetGaze.IsOn(env, File.Exists(PetGaze.FlagFile(paths)));
        _window.SetMark(_fail.Marked);
        _window.SetEgg(showEgg, _hatching ? 0.7 : PetFamily.Warmth(_family?.HatchAt ?? 0, DateTimeOffset.UtcNow.ToUnixTimeSeconds()));
        if (_hatching && !_window.Hatching)
        {
            var gen = _hatchGen;
            _window.Hatch(() => HatchDone(gen));
        }
        if (!_window.IsVisible)
        {
            Reposition();
            FluentApp.Show(_window);
        }
        // A drop is taken only with the switch on, the pet on screen and not private, and no talk held; else a card goes.
        var dropAllowed = PetDrop.Accepts(dropOn, around, _hold.Active);
        _window.DropOn = dropAllowed;
        if (!dropAllowed)
            CloseDrop();
        _window.SetProgress(showProgress ? _progress.Stage : 0, _state.Phase, showProgress && _progress.Parcel);
        _privPose = privatePose;
        _window.SetAgents(_badge, PetAgents.Shown(agentsOn, privatePose));
        Speak(env, around, privatePose, holding, agentsOn ? line : null);
        if (privatePose)
        {
            // Inert: a still frame with its eyes shut and a lock; no card, no box, no move, nothing held.
            CloseCards(menu: true);
            CloseBubble();
            CloseApproval();
            _holding = false;
            _life.End();
            _window.SetHeld(false, "");
            _window.SetPrivate(true, PetEtiquette.Look(_life.Baby, _life.FacingLeft, species));
            return;
        }
        _window.SetPrivate(false, default);
        if (holding)
        {
            // It stops and holds an envelope; a card for another question than the first one waiting goes.
            var first = _held.Current!;
            if (!_holding)
                HoldStill();
            _holding = true;
            _window.SetHeld(true, PetApprovals.Kind(first.Step));
            if (_approval is { IsClosed: false } open && open.Approval.Key != first.Key)
                open.Close();
            if (lively)
            {
                _window.SetLook(_life.Look());
            }
            else
            {
                _life.End();
                _window.SetPose(PetPose.Idle);
            }
            return;
        }
        if (_holding)
        {
            _holding = false;
            CloseApproval();
            _window.SetHeld(false, "");
        }
        _poseNow = pose;
        if (lively)
            Live(pose, around);
        else
        {
            // Another pet or an egg, with the engine on: it is still asked (every half hour, and when you are back).
            if (engineOn)
                AskFamily(pose);
            if (showEgg)
                _life.End();   // an egg shows nothing but the egg: no pose, no reaction
            else if (_life.Move != PetMove.None && pose == PetPose.Idle)
                _window.SetLook(_life.Look());   // a reaction is playing, once
            else
            {
                _life.End();
                _window.SetPose(pose);
            }
        }
    }

    private bool CardOpen => _why is { IsClosed: false } || _menu is { IsClosed: false } || _bubble is { IsClosed: false } || _approval is { IsClosed: false } || _dropCard is { IsClosed: false } || _dropBox is { IsClosed: false } || _den is { IsClosed: false } || _holding;

    /// <summary>
    /// The living pet's part of the status tick: asks how it is every half hour and when you are back, dozes
    /// off when you have been away ten minutes, takes FRIDAY's pose, rolls the idle tick every 45 seconds while
    /// nothing plays and draws what the rules say. Nothing here waits: the answers come back through a task.
    /// </summary>
    private void Live(PetPose pose, PetSurroundings around)
    {
        var now = DateTime.Now;
        var motion = System.Windows.SystemParameters.ClientAreaAnimation;
        var working = _asking || _state.Mode == "working";
        var calm = PetLiving.Calm(around, CardOpen, _hold.Active, _window!.Dragging);
        if (!_lifeBusy && now >= _wakeAt)
        {
            _wakeAt = now + PetLiving.WakeEvery;
            _ = RunLifeAsync(["wake"]);
        }
        // Away ten minutes: it dozes off. Back: it wakes (and stretches), and the engine plays the time forward.
        var away = Native.IdleMilliseconds() >= PetLiving.AwayAfter.TotalMilliseconds;
        if (away != _away)
        {
            _away = away;
            if (away)
                _life.Nap(calm, working);
            else
            {
                _life.Rouse(quiet: false, calm, motion, now);
                _ = RunLifeAsync(["wake"]);
            }
        }
        // An answer that went well: the cheer, and the engine counts it toward its bond.
        if (pose == PetPose.Happy && _before != PetPose.Happy)
            _ = RunLifeAsync(["touch", _life.Plain ? "ask" : "cheer"]);
        _life.Pose(_before, pose, motion, now);
        _before = pose;
        // With animations off nothing plays out, so nothing may wait for a move to end.
        if (!motion && _life.Move is not (PetMove.None or PetMove.Think))
            _life.End();
        if (_life.Move == PetMove.None && motion && calm && now >= _tickAt)
        {
            _tickAt = now + PetLiving.TickEvery;
            if (_life.Tick(now, calm, working) == PetTick.Ask)
                _ = RunActAsync();
        }
        _window.SetLook(_life.Look());
    }

    /// <summary>The engine's answer (the stage, tricks, scarf and mood), asked a few milliseconds' worth: no model runs.</summary>
    private async Task RunLifeAsync(string[] args, bool poke = false)
    {
        if (_lifeBusy)
            return;
        _lifeBusy = true;
        try
        {
            var run = await Ctl.RunAsync(_install, ["pet", .. args], TimeSpan.FromSeconds(10));
            if (!run.Ok || PetLiving.Parse(run.Output) is not { } answer || _window is null)
                return;
            var now = DateTime.Now;
            var motion = System.Windows.SystemParameters.ClientAreaAnimation;
            // The family: which pet is out, whether it is an egg, and whether it hatched in this answer (once).
            _family = answer.Off ? null : answer;
            var hatched = _hatch.Observe(answer);
            _life.Read(answer);
            if (_window is { Lively: true })
            {
                _life.Cheer(answer.Cheer, motion, now);
                _life.Purr(answer.React, motion, now);
                _life.NapIfDrowsy(now, CalmNow(), _asking || _state.Mode == "working");
            }
            // A bubble line the engine gave (only within its own budget): shown by the next Apply if the rules allow it then.
            if (answer.PersistMs > 0)
                _persistMs = answer.PersistMs;
            if (PetSpeech.Clean(answer.Line) is { } engineLine)
                _engineLine = engineLine;
            if (hatched is not null && _window.IsVisible && !_privPose)
                StartHatch(hatched);
            // The answer to a poke, once.
            if (poke && _window is { } pet)
                pet.Poke(PetPoke.React(answer.React, motion));
            Apply();
        }
        finally
        {
            _lifeBusy = false;
        }
    }

    /// <summary>What it does next (the engine rolls: a walk only if one is possible now); something else may have started by the time it answers.</summary>
    private async Task RunActAsync()
    {
        if (_actBusy || _window is not { Lively: true } w)
            return;
        _actBusy = true;
        try
        {
            var room = Room(w);
            var can = CanWalk(w, room);
            var run = await Ctl.RunAsync(_install, can ? ["pet", "act", "walk"] : ["pet", "act"], TimeSpan.FromSeconds(10));
            if (_window is not { Lively: true } now)
                return;
            room = Room(now);
            _life.Act(run.Ok ? PetLiving.ParseMove(run.Output) : "idle", CalmNow(), System.Windows.SystemParameters.ClientAreaAnimation,
                _asking || _state.Mode == "working", CanWalk(now, room), now.WalkX, room);
            Apply();
        }
        finally
        {
            _actBusy = false;
        }
    }

    private bool EngineOn(IReadOnlyDictionary<string, string> env) => PetLiving.IsOn(env, File.Exists(PetLiving.FlagFile(_install.Paths)));

    /// <summary>The engine is off or the pet is: what it said about the family is forgotten, and Settings' pick decides again.</summary>
    private void ForgetFamily()
    {
        _family = null;
        _hatch.Forget();
        _debut = "";
        if (_hatching)
        {
            _hatching = false;
            _hatchGen++;
            _window?.CancelHatch();
        }
    }

    /// <summary>
    /// The part of the status tick for a pet that does not live (an egg, or another pet) with the engine on: the same asks as the
    /// living one makes (every half hour, and when you are back from ten minutes away, which is when an egg whose time is up hatches),
    /// and a good answer counts toward its bond (an egg too: that is a moment you are there, and the engine is the one that hatches it). Nothing waits: the answer comes back through a task.
    /// </summary>
    private void AskFamily(PetPose pose)
    {
        var now = DateTime.Now;
        if (!_lifeBusy && now >= _wakeAt)
        {
            _wakeAt = now + PetLiving.WakeEvery;
            _ = RunLifeAsync(["wake"]);
        }
        var away = Native.IdleMilliseconds() >= PetLiving.AwayAfter.TotalMilliseconds;
        if (away != _away)
        {
            _away = away;
            if (!away)
                _ = RunLifeAsync(["wake"]);
        }
        if (pose == PetPose.Happy && _before != PetPose.Happy)
            _ = RunLifeAsync(["touch", "ask"]);
        _before = pose;
    }

    /// <summary>
    /// An egg hatched while you are there: the next <see cref="Apply"/> has the window rock it and hold it still for 2.5 s (its one
    /// animation, and again on a new window if the pet changes meanwhile), and then the pet is itself and says its first word once
    /// (<see cref="PetFamily.DebutLine"/>). Nothing here waits, and a second answer about it starts nothing.
    /// </summary>
    private void StartHatch(string species)
    {
        if (_window is null || _hatching)
            return;
        _hatching = true;
        _hatchSpecies = species;
        _hatchGen++;
    }

    private void HatchDone(int gen)
    {
        if (gen != _hatchGen || !_hatching)
            return;
        _hatching = false;
        _debut = _hatchSpecies;
        Apply();
    }

    /// <summary>A middle click on the pet (FRIDAY Shell's gesture): the den opens, or shuts. Inert in the private pose, while it holds an approval and with the engine off.</summary>
    private void ToggleDen()
    {
        if (_window is null || _privPose || _holding || !EngineOn(EnvFile.Load(_install.Paths.EnvFile)))
            return;
        if (_den is { IsClosed: false })
        {
            _den.Close();
            return;
        }
        // One card at a time.
        CloseCards(menu: true);
        CloseBubble();
        CloseDrop();
        CloseApproval();
        HoldStill();
        var card = new PetDenWindow(species => _ = ChooseAsync(PetFamily.SwitchArgs(species)), (act, species) => _ = ChooseAsync(PetFamily.EggArgs(act, species)));
        _den = card;
        _window.Beside(card);
        // The family fills in when the engine answers and the card grows: its bottom edge stays level with the pet's.
        card.SizeChanged += (_, _) => _window?.AlignBottom(card);
        FluentApp.Show(card);
        card.Activate();
        _ = ReadDenAsync(card);
    }

    private void CloseDen()
    {
        if (_den is { IsClosed: false })
            _den.Close();
    }

    private async Task ReadDenAsync(PetDenWindow card)
    {
        var run = await Ctl.RunAsync(_install, ["pet", "den"], TimeSpan.FromSeconds(10));
        if (!card.IsClosed)
            card.SetEntries(run.Ok ? PetFamily.ParseDen(run.Output) : []);
    }

    /// <summary>
    /// A button on the den: the engine does it (<c>pet switch</c> or <c>pet egg</c>), then the family is asked again on the next status
    /// tick (so a pet brought out is the pet shown within two seconds) and the den lists it afresh.
    /// </summary>
    private async Task ChooseAsync(string[] args)
    {
        if (!EngineOn(EnvFile.Load(_install.Paths.EnvFile)))
            return;
        await Ctl.RunAsync(_install, args, TimeSpan.FromSeconds(10));
        _wakeAt = DateTime.MinValue;
        Apply();
        if (_den is { IsClosed: false } card)
            await ReadDenAsync(card);
    }

    private bool CanWalk(PetWindow w, double room) =>
        _life.CanWalk(CalmNow(), System.Windows.SystemParameters.ClientAreaAnimation, _asking || _state.Mode == "working", w.IsMouseOver, w.WalkX, room);

    /// <summary>How far left of its place the pet may walk from here without leaving its screen.</summary>
    private double Room(PetWindow w)
    {
        var (x, y) = w.Rest;
        return PetLiving.WalkRoom(new PetBox(x, y, DesktopPet.Size, DesktopPet.Size), WorkAreas().Areas);
    }

    private bool CalmNow() =>
        PetLiving.Calm(Surroundings(EnvFile.Load(_install.Paths.EnvFile), _state), CardOpen, _hold.Active, _window?.Dragging == true);

    /// <summary>A move that plays once has played out: back to one still frame, and the idle tick starts over.</summary>
    private void MoveEnded()
    {
        _life.End();
        _tickAt = DateTime.Now + PetLiving.TickEvery;
        Apply();
    }

    /// <summary>The pointer travelled over the pet: it wakes (with a stretch if it has learned it) and the engine counts a stroke.</summary>
    private void Stroked()
    {
        if (_window is not { Lively: true } || !CalmNow())
            return;
        _life.Rouse(quiet: false, calm: true, System.Windows.SystemParameters.ClientAreaAnimation, DateTime.Now);
        _ = RunLifeAsync(["touch", "pet"]);
        Apply();
    }

    /// <summary>A card, the typed box or a listening has the pet's attention: it wakes quietly and what it was playing stops where it is.</summary>
    private void HoldStill()
    {
        // A card, the typed box or a listening has the pet's attention: no bubble beside it.
        DropSpeech();
        if (_window is not { Lively: true } w)
            return;
        w.StopMoving();
        _life.Rouse(quiet: true, calm: false, System.Windows.SystemParameters.ClientAreaAnimation, DateTime.Now);
        _life.End();
    }

    private PetSurroundings Surroundings(IReadOnlyDictionary<string, string> env, DaemonState state)
    {
        var paths = _install.Paths;
        var screen = Native.NotificationState();
        return new PetSurroundings(
            DesktopPet.IsOn(env, File.Exists(DesktopPet.FlagFile(paths))),
            PrivateMode.On(paths),
            File.Exists(DesktopPet.PanicFile(paths)),
            DesktopPet.FullScreen(screen),
            _locked || DesktopPet.Locked(screen),
            DateTime.UtcNow < _quietUntil);
    }

    private bool BubbleOn(IReadOnlyDictionary<string, string> env) =>
        PetBubble.IsOn(env, File.Exists(PetBubble.FlagFile(_install.Paths)));

    /// <summary>
    /// A click asks, as the tray icon does; while the pet holds the failure mark it opens the why card
    /// instead; with <c>pet-bubble</c> on it opens the typed box.
    /// </summary>
    private void OnClick()
    {
        // Private pose: inert, a click does nothing. A held approval: a click opens its card.
        if (_privPose)
            return;
        if (_holding)
        {
            ToggleApproval();
            return;
        }
        // An egg rocks when it is clicked (and the click goes on as usual).
        _window?.Wobble();
        var click = PetBubble.Click(BubbleOn(EnvFile.Load(_install.Paths.EnvFile)), _fail.Marked);
        // A click wakes a sleeping pet (with a stretch, unless a card is about to open).
        if (_window is { Lively: true })
        {
            _life.Rouse(quiet: click != PetClick.Ask, calm: true, System.Windows.SystemParameters.ClientAreaAnimation, DateTime.Now);
            Apply();
        }
        switch (click)
        {
            case PetClick.Why: ToggleWhy(); break;
            case PetClick.Bubble: ToggleBubble(); break;
            default: _ask(AskKind.Plain, null, IntPtr.Zero); break;
        }
    }

    /// <summary>
    /// The typed box beside the pet. The window in front is noted before the box takes the keys,
    /// and the question is asked about it, through the same path as the ask box's Send.
    /// </summary>
    private void ToggleBubble()
    {
        if (_window is null)
            return;
        if (_bubble is { IsClosed: false })
        {
            _bubble.Close();
            return;
        }
        var target = Native.GetForegroundWindow();
        CloseCards(menu: true);
        CloseDrop();
        HoldStill();
        var box = new PetAskWindow(question => _send(question, target));
        _bubble = box;
        _window.Beside(box);
        FluentApp.Show(box);
        box.Activate();
    }

    private void CloseBubble()
    {
        if (_bubble is { IsClosed: false })
            _bubble.Close();
    }

    /// <summary>The left button went down on the pet. A second press while it listens ends the talk; otherwise the tray may start one after the hold time.</summary>
    private void Pressed(int press)
    {
        if (_hold.Active)
        {
            EndHold(PetHoldEnd.SecondPress);
            // That press ended a talk; letting it go is not a click.
            _window?.LongPress();
            return;
        }
        if (BubbleOn(EnvFile.Load(_install.Paths.EnvFile)))
            _press(press);
    }

    /// <summary>Is that press still down on the pet?</summary>
    public bool StillPressed(int press) => _window is { } w && w.StillPressed(press);

    /// <summary>
    /// The hold time has passed. Starts the talk when the press is still down and the surroundings and
    /// switches allow it; a press that is long but cannot listen is not a click when it is let go.
    /// </summary>
    public PetTalkStart TalkStart(int press)
    {
        if (_window is null || _holding || _privPose || !_window.StillPressed(press))
            return PetTalkStart.No;
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var bubble = BubbleOn(env);
        if (PetBubble.Blocker(Surroundings(env, DaemonState.Read(_install.Paths.StateFile)), bubble) is not null)
            return PetTalkStart.No;
        var gate = PetBubble.Gate(bubble, AppSettings.FeatureOn(env, "hold-to-talk"), Listening.Installed(_install.Paths));
        if (gate == PetTalkGate.Off)
            return PetTalkStart.No;
        _window.LongPress();
        if (gate == PetTalkGate.NotSetUp)
            return PetTalkStart.NotSetUp;
        CloseCards(menu: true);
        CloseBubble();
        CloseDrop();
        _hold.Begin(DateTime.UtcNow);
        HoldStill();
        _window.SetTalking(true);
        _polls = 0;
        return PetTalkStart.Go;
    }

    /// <summary>
    /// Asked on every turn of the tray's hold loop (the one Win+Y's hold runs): the button, Esc,
    /// and about every 300 ms the surroundings and the switch. False once the talk has ended.
    /// </summary>
    public bool TalkHeld()
    {
        if (!_hold.Active)
            return false;
        PetHoldEnd? blocker = null;
        if (_polls++ % 10 == 9)
        {
            var env = EnvFile.Load(_install.Paths.EnvFile);
            blocker = PetBubble.Blocker(Surroundings(env, DaemonState.Read(_install.Paths.StateFile)), BubbleOn(env));
        }
        var more = _hold.Poll(PetWindow.ButtonDown(), (Native.GetAsyncKeyState(0x1B) & 0x8000) != 0, blocker, DateTime.UtcNow);
        if (!more)
            _window?.SetTalking(false);
        return more;
    }

    /// <summary>Cancelled when the talk ends any way that must not send what was said.</summary>
    public CancellationToken TalkDiscard => _hold.Discard;

    /// <summary>The listening is over (however it ended): the pet looks as it did.</summary>
    public void TalkEnded()
    {
        _hold.End(PetHoldEnd.Timeout);
        _window?.SetTalking(false);
    }

    private void EndHold(PetHoldEnd why)
    {
        if (_hold.End(why))
            _window?.SetTalking(false);
    }

    /// <summary>The tray is quitting: no talk may outlive it.</summary>
    public void Shutdown()
    {
        EndHold(PetHoldEnd.TrayExit);
        DropSpeech();
        CloseBubble();
        CloseApproval();
        CloseDrop();
    }

    /// <summary>
    /// The approval card for the first question the pet holds. It decides nothing by opening; Deny and the
    /// Yes hold are the only ways to answer, through <see cref="Answer"/>.
    /// </summary>
    private void ToggleApproval()
    {
        if (_window is null || _held.Current is not { } question)
            return;
        if (_approval is { IsClosed: false })
        {
            _approval.Close();
            return;
        }
        CloseCards(menu: true);
        CloseBubble();
        CloseDrop();
        HoldStill();
        var card = new PetApprovalWindow(question, _held.Behind, a => Answer(a, allow: false), Approve);
        _approval = card;
        // The pointer is on the pet when it opens: the card starts at least 200 px from it.
        _window.Beside(card, Math.Max(0, 196 - _window.PointerFromLeft()));
        FluentApp.Show(card);
        card.Activate();
    }

    /// <summary>The Yes hold ran its second: it approves only the question the card showed, still held, with the card open and armed.</summary>
    private void Approve(PetApproval shown)
    {
        var open = _approval is { IsClosed: false } c && c.Approval.Key == shown.Key ? _approval : null;
        if (!PetApprovals.MayApprove(_holding, open is not null, open?.Armed == true, _held.Current?.Key == shown.Key, PetWindow.ButtonDown()))
            return;
        Answer(shown, allow: true);
    }

    /// <summary>
    /// The one place an approval is answered, the way the tray's prompt window answers a run (the answer file
    /// of <see cref="AgentRuns.Answer"/>): once per question, and only while the run still waits on exactly
    /// the step that was shown. Then the card closes and the pet is itself again.
    /// </summary>
    private void Answer(PetApproval shown, bool allow)
    {
        if (!_held.Claim(shown, DateTime.UtcNow))
            return;
        if (!AgentRuns.Answer(_install.Paths.AgentsDir, shown.RunId, allow ? "allow" : "deny", shown.Pending))
            _held.Release(shown);
        CloseApproval();
        Apply();
    }

    /// <summary>
    /// Something was dropped on the pet (switch pet-drop): what it caught is read from the drop's own names and
    /// text (no file is opened) and shown on a card beside the pet, at least 200 px from the pointer. Nothing is
    /// asked: only a button on the card does that, through <see cref="ChooseDrop"/>.
    /// </summary>
    private void OnDropped(System.Windows.IDataObject data, double pointerFromLeft)
    {
        if (_window is null || !DropAllowed())
            return;
        var (files, text, urls) = PetWindow.ReadDrop(data);
        if (PetDrop.Caught(files, text, urls, Directory.Exists) is not { } item)
            return;
        // Let the drop return to its source before a window opens.
        _ui.Post(_ =>
        {
            if (_window is null || !DropAllowed())
                return;
            CloseCards(menu: true);
            CloseBubble();
            CloseApproval();
            CloseDrop();
            HoldStill();
            var card = new PetDropWindow(item, (verb, pick) => ChooseDrop(item, verb, pick));
            _dropCard = card;
            _window.Beside(card, PetDrop.Extra(pointerFromLeft));
            FluentApp.Show(card);
            card.Activate();
        }, null);
    }

    /// <summary>Does the pet take a drop right now? Looked at again at every step: the switch, private mode, panic, hiding and a held talk.</summary>
    private bool DropAllowed()
    {
        var env = EnvFile.Load(_install.Paths.EnvFile);
        return PetDrop.Accepts(PetDrop.IsOn(env, File.Exists(PetDrop.FlagFile(_install.Paths))),
            Surroundings(env, DaemonState.Read(_install.Paths.StateFile)), _hold.Active);
    }

    /// <summary>A button on the drop card: the ask goes the typed box's way; Ask... opens the box about the item. Nothing is sent if private mode or panic began meanwhile.</summary>
    private void ChooseDrop(PetDropItem item, PetDropVerb verb, int pick)
    {
        if (!DropAllowed())
            return;
        if (PetDrop.Question(verb) is { } question)
        {
            _dropAsk(PetDrop.Build(item, pick, question), IntPtr.Zero);
            return;
        }
        // Opened while the card is still up: the card's own Deactivated then closes it, and the box keeps the keys.
        if (_window is null)
            return;
        CloseBubble();
        if (_dropBox is { IsClosed: false })
            _dropBox.Close();
        // Its own slot, not the typed box's: that one belongs to pet-bubble and goes when that switch is off.
        var box = new PetAskWindow(typed =>
        {
            if (DropAllowed())
                _dropAsk(PetDrop.Build(item, pick, typed), IntPtr.Zero);
        }, PetDrop.AskHint(item, pick));
        _dropBox = box;
        _window.Beside(box);
        FluentApp.Show(box);
        box.Activate();
    }

    private void CloseDrop()
    {
        if (_dropCard is { IsClosed: false })
            _dropCard.Close();
        if (_dropBox is { IsClosed: false })
            _dropBox.Close();
    }

    /// <summary>The result parcel was clicked (switch pet-progress): it goes, and the last answer opens, as the tray menu's Last answer does.</summary>
    private void OnParcel()
    {
        _progress.Take();
        _openLast();
        Apply();
    }

    private void CloseApproval()
    {
        if (_approval is { IsClosed: false })
            _approval.Close();
    }

    /// <summary>
    /// The pet's bubble (switches pet-agents, pet-speech): a line the agents brought or the engine gave is shown when the
    /// rules allow it now, and dropped when they do not; the one showing goes when its time is up (the status tick
    /// finds out) or the rules stop allowing it. One at a time, over the pet, in a window that takes no focus.
    /// </summary>
    private void Speak(IReadOnlyDictionary<string, string> env, PetSurroundings around, bool privatePose, bool holding, string? agentLine)
    {
        if (_window is null)
            return;
        var now = DateTime.UtcNow;
        var may = PetSpeech.May(around, privatePose, CardOpen || holding, _hold.Active, _window.Dragging);
        var stay = PetSpeech.Stay(_persistMs);
        // The engine's line needs pet-speech (and pet-life); an agent's needs pet-agents, which the caller checked.
        if (_engineLine is { } engine)
        {
            _engineLine = null;
            if (PetSpeech.IsOn(env))
                _speaker.Say(engine, stay, may, now);
        }
        if (_debut != "")
        {
            // The hatchling's first word, once: a bubble like any other (never spoken aloud), dropped when the rules say no.
            var first = _debut;
            _debut = "";
            if (PetFamily.DebutLine(first, PetSpeech.IsOn(env), may) is { } word)
                _speaker.Say(word, stay, may, now);
        }
        if (agentLine is not null)
            _speaker.Say(agentLine, stay, may, now);
        _speaker.Update(may, now);
        if (_speaker.Text is not { } text)
        {
            CloseSpeech();
            return;
        }
        if (_speech is not { IsClosed: false } || _speech.Line != text)
        {
            CloseSpeech();
            var bubble = new PetSpeechWindow(text);
            bubble.Dismissed += OnSpeechDismissed;
            _speech = bubble;
            _window.Above(bubble);
            bubble.SizeChanged += (_, _) => _window?.Above(bubble);
            FluentApp.Show(bubble);
        }
        _window.Above(_speech);
    }

    /// <summary>A click on the bubble: it goes, and the engine hears a shush (it speaks less after that).</summary>
    private void OnSpeechDismissed()
    {
        if (!_speaker.Dismiss())
            return;
        CloseSpeech();
        var env = EnvFile.Load(_install.Paths.EnvFile);
        if (_window is not null && EngineOn(env) && PetSpeech.IsOn(env))
            _ = RunLifeAsync(["touch", "shush"]);
    }

    private void CloseSpeech()
    {
        if (_speech is { IsClosed: false })
            _speech.Close();
        _speech = null;
    }

    /// <summary>The bubble goes and what it said is forgotten (a card opened, the pet hid, the switch went off).</summary>
    private void DropSpeech()
    {
        _speaker.Dismiss();
        CloseSpeech();
    }

    /// <summary>
    /// A poke (a right click on the living pet without the ring, or the ring's Poke line): a sleeping pet wakes,
    /// the engine counts it and the pet answers once with what the engine says. Inert under every etiquette rule
    /// (<see cref="PetPoke.Allowed"/>); a poke while the engine is still answering the last one is dropped.
    /// </summary>
    private void Poke()
    {
        if (_window is not { Lively: true } w)
            return;
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var around = Surroundings(env, _state);
        if (!PetLiving.IsOn(env, File.Exists(PetLiving.FlagFile(_install.Paths)))
            || !PetPoke.Allowed(true, around, _privPose, CardOpen, _hold.Active, w.Dragging))
            return;
        _life.Rouse(quiet: false, calm: true, System.Windows.SystemParameters.ClientAreaAnimation, DateTime.Now);
        _ = RunLifeAsync(PetPoke.Args, poke: true);
        Apply();
    }

    /// <summary>
    /// The why card: the reason is what <c>friday-ctl fix-it</c> says, read when the card opens
    /// and at no other time. Retry asks the question again in the ask box.
    /// </summary>
    private void ToggleWhy()
    {
        if (_window is null)
            return;
        if (_why is { IsClosed: false })
        {
            _why.Close();
            return;
        }
        CloseCards(menu: true);
        CloseBubble();
        CloseDrop();
        HoldStill();
        var question = PetRing.Question(_state.LastGoal);
        var card = new PetWhyWindow(() => _ask(AskKind.Plain, question == "" ? null : question, IntPtr.Zero));
        card.Cleared += () =>
        {
            _fail.Dismiss();
            _window?.SetMark(false);
        };
        _why = card;
        _window.Beside(card);
        FluentApp.Show(card);
        card.Activate();
        _ = ReadWhyAsync(card);
    }

    private async Task ReadWhyAsync(PetWhyWindow card)
    {
        var run = await Ctl.RunAsync(_install, ["fix-it"], TimeSpan.FromSeconds(10));
        if (!card.IsClosed)
            card.SetReason(PetRing.WhyText(run.Ok ? run.Output : null));
    }

    /// <summary>
    /// The right-click menu: the ring with <c>pet-ring</c> on, else the two first lines. The
    /// window in front is noted before the menu takes the focus, for the ask lines.
    /// </summary>
    private void OpenMenu()
    {
        if (_window is null || _hold.Active || _holding || _privPose)
            return;
        var ring = PetRing.IsOn(EnvFile.Load(_install.Paths.EnvFile), File.Exists(PetRing.FlagFile(_install.Paths)));
        // The living pet without the ring: a right click pokes it, as on Linux (no menu).
        if (!ring && _window.Lively)
        {
            // A right click that closed a card (a click away) is that click, not a poke.
            if (DateTime.UtcNow - _window.CardClosedAt > PetPoke.AfterCard)
                Poke();
            return;
        }
        // A second right click closes the open menu, as a click on the pet closes the why card.
        if (_menu is { IsClosed: false })
        {
            _menu.Close();
            return;
        }
        var target = Native.GetForegroundWindow();
        CloseCards(menu: false);
        CloseDen();
        CloseBubble();
        CloseDrop();
        HoldStill();
        var menu = new PetMenuWindow(PetRing.Items(ring, _key(AskKind.Screen), _key(AskKind.Selection), pokeOn: _window.Lively), id =>
        {
            switch (id)
            {
                case PetRing.Screen: _ask(AskKind.Screen, PetRing.ScreenQuestion, target); break;
                case PetRing.Selection: _ask(AskKind.Selection, PetRing.SelectionQuestion, target); break;
                case PetRing.Hide: HideForAnHour(); break;
                case PetRing.TurnOff: TurnOff(); break;
                case PetPoke.Id: Poke(); break;
            }
        });
        _menu = menu;
        _window.Beside(menu);
        FluentApp.Show(menu);
        menu.Activate();
    }

    /// <summary>Closes the why card, and the menu too when asked.</summary>
    private void CloseCards(bool menu)
    {
        if (_why is { IsClosed: false })
            _why.Close();
        if (menu && _menu is { IsClosed: false })
            _menu.Close();
        // The den is one of the cards (one at a time), but the ring's own tick (menu: false) leaves it alone.
        if (menu)
            CloseDen();
    }

    private void HideForAnHour()
    {
        _quietUntil = DateTime.UtcNow.AddHours(1);
        Apply();
    }

    /// <summary>The same as switching it off in Settings: its flag file goes; Settings turns it back on.</summary>
    private void TurnOff()
    {
        try { File.Delete(DesktopPet.FlagFile(_install.Paths)); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        Apply();
    }

    private void Close()
    {
        // The machine's events go even if the window never came up (the pet was hidden all along).
        ListenMachine(false);
        if (_window is null)
            return;
        Listen(false);
        EndHold(PetHoldEnd.SwitchOff);
        CloseCards(menu: true);
        CloseBubble();
        CloseApproval();
        CloseDrop();
        DropSpeech();
        _agents.Reset();
        _badge = PetAgentBadge.None;
        _engineLine = null;
        _progress.Reset();
        _holding = _privPose = false;
        var closing = _window;
        _window = null;
        closing.Close();
    }

    /// <summary>Where it was dragged: kept whole on its screen, and remembered.</summary>
    private void Moved(double x, double y)
    {
        Reposition((x, y));
        if (_window is null)
            return;
        try
        {
            Directory.CreateDirectory(_install.Paths.ConfigDir);
            var (rx, ry) = _window.Rest;
            File.WriteAllText(DesktopPet.PositionFile(_install.Paths), DesktopPet.FormatPosition(rx, ry));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    /// <summary>Puts it at <paramref name="at"/>, else where it was left, else the bottom-right corner of the primary screen.</summary>
    private void Reposition((double X, double Y)? at = null)
    {
        if (_window is null)
            return;
        var saved = at ?? (_window.IsVisible ? _window.Rest : ReadSaved());
        var (areas, primary) = WorkAreas();
        var box = DesktopPet.Place(saved, areas, primary, _window.Lively ? PetLiving.Margin : DesktopPet.Margin);
        _window.PlaceRest(box.Left, box.Top);
    }

    /// <summary>The screens' work areas and the main one's, in device-independent units (screens come in pixels, windows in those).</summary>
    private static (IReadOnlyList<PetBox> Areas, PetBox Primary) WorkAreas()
    {
        var scale = System.Windows.Forms.Screen.PrimaryScreen is { } p ? p.Bounds.Width / System.Windows.SystemParameters.PrimaryScreenWidth : 1;
        PetBox Area(System.Windows.Forms.Screen s) =>
            new(s.WorkingArea.Left / scale, s.WorkingArea.Top / scale, s.WorkingArea.Width / scale, s.WorkingArea.Height / scale);
        var areas = System.Windows.Forms.Screen.AllScreens.Select(Area).ToList();
        var primary = System.Windows.Forms.Screen.PrimaryScreen is { } ps ? Area(ps) : areas[0];
        return (areas, primary);
    }

    private (double X, double Y)? ReadSaved()
    {
        try { return DesktopPet.ParsePosition(File.ReadAllText(DesktopPet.PositionFile(_install.Paths))); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
    }

    /// <summary>The lock screen and a changed set of monitors, as events (no polling), only while the pet is on screen.</summary>
    private void Listen(bool on)
    {
        if (on == _listening)
            return;
        _listening = on;
        if (on)
        {
            SystemEvents.SessionSwitch += OnSession;
            SystemEvents.DisplaySettingsChanged += OnDisplay;
        }
        else
        {
            SystemEvents.SessionSwitch -= OnSession;
            SystemEvents.DisplaySettingsChanged -= OnDisplay;
        }
    }

    /// <summary>
    /// Windows' own events for the charger and the network, listened to only while the pet and its switch are on (no polling):
    /// what each one was is noted when listening starts, so only a change reacts.
    /// </summary>
    private void ListenMachine(bool on)
    {
        if (on == _machine)
            return;
        _machine = on;
        if (on)
        {
            _onBattery = OnBattery();
            _online = NetworkInterface.GetIsNetworkAvailable();
            _reactor.Forget();
            SystemEvents.PowerModeChanged += OnPower;
            NetworkChange.NetworkAvailabilityChanged += OnNetwork;
        }
        else
        {
            SystemEvents.PowerModeChanged -= OnPower;
            NetworkChange.NetworkAvailabilityChanged -= OnNetwork;
        }
    }

    /// <summary>
    /// Does the machine run on its battery? Null when Windows does not say (a desktop PC has no battery). A test can name a file in
    /// FRIDAY_PET_POWER_FILE ("battery" or "charger") to stand for the battery in a machine that has none; nothing else reads it.
    /// </summary>
    private static bool? OnBattery()
    {
        if (Environment.GetEnvironmentVariable("FRIDAY_PET_POWER_FILE") is { Length: > 0 } file)
        {
            try { return File.ReadAllText(file).Trim() switch { "battery" => true, "charger" => false, _ => null }; }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
        }
        return System.Windows.Forms.SystemInformation.PowerStatus.PowerLineStatus switch
        {
            System.Windows.Forms.PowerLineStatus.Offline => true,
            System.Windows.Forms.PowerLineStatus.Online => false,
            _ => null,
        };
    }

    private void OnPower(object? sender, PowerModeChangedEventArgs e)
    {
        // A battery level changing is a status change too: only the charger's own change reacts.
        if (e.Mode != PowerModes.StatusChange)
            return;
        var now = OnBattery();
        _ui.Post(_ =>
        {
            var reaction = PetReactions.ForPower(_onBattery, now);
            _onBattery = now;
            React(reaction);
        }, null);
    }

    private void OnNetwork(object? sender, NetworkAvailabilityEventArgs e)
    {
        var up = e.IsAvailable;
        _ui.Post(_ =>
        {
            var before = _online;
            _online = up;
            if (before && !up)
                _reactor.Dropped(DateTime.UtcNow);
            if (PetReactions.IsReturn(before, up))
                ReactBack();
            else
                React(PetReactions.ForNetwork(before, up));
        }, null);
    }

    /// <summary>
    /// The pet noticed the machine. It plays its own sheet once, if the switch is on, the rules allow it now (nothing else is
    /// playing, no card is open, it is visible, calm and not private) and five minutes have passed since the last one.
    /// </summary>
    private void React(PetReaction reaction)
    {
        if (_window is null || reaction == PetReaction.None)
            return;
        var (on, may, motion) = Reactable();
        if (_reactor.Take(reaction, on, may, DateTime.UtcNow) && _life.React(reaction, motion))
            Apply();
    }

    /// <summary>The network came back after a drop the pet saw: a hop by the return's own rules (<see cref="PetReactor.TakeBack"/>).</summary>
    private void ReactBack()
    {
        if (_window is null)
            return;
        var (on, may, motion) = Reactable();
        if (_reactor.TakeBack(on, may, DateTime.UtcNow) && _life.React(PetReaction.Hop, motion))
            Apply();
    }

    private (bool On, bool May, bool Motion) Reactable()
    {
        var env = EnvFile.Load(_install.Paths.EnvFile);
        var around = Surroundings(env, DaemonState.Read(_install.Paths.StateFile));
        var motion = System.Windows.SystemParameters.ClientAreaAnimation;
        var busy = _asking || _state.Mode == "working" || _poseNow != PetPose.Idle || _life.Move != PetMove.None;
        var may = PetReactions.May(around, CardOpen, _hold.Active, _window!.Dragging, _holding, _privPose, busy, _eggShown, motion);
        return (PetReactions.IsOn(env), may, motion);
    }

    private void OnSession(object? sender, SessionSwitchEventArgs e)
    {
        if (e.Reason is SessionSwitchReason.SessionLock or SessionSwitchReason.SessionUnlock or SessionSwitchReason.ConsoleDisconnect
            or SessionSwitchReason.ConsoleConnect or SessionSwitchReason.RemoteDisconnect or SessionSwitchReason.RemoteConnect)
        {
            var locked = e.Reason is SessionSwitchReason.SessionLock or SessionSwitchReason.ConsoleDisconnect or SessionSwitchReason.RemoteDisconnect;
            _ui.Post(_ => { _locked = locked; Apply(); }, null);
        }
    }

    private void OnDisplay(object? sender, EventArgs e) => _ui.Post(_ => Reposition(), null);
}

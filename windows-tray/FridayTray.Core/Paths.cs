namespace FridayTray.Core;

/// <summary>
/// Where FRIDAY keeps things for the current user on Windows. State (the
/// daemon's state.json, answers, logs) is per machine and goes under
/// %LOCALAPPDATA%; the AI key file is configuration and goes under %APPDATA%.
/// </summary>
public sealed class Paths
{
    public const string StateDirVar = "FRIDAY_STATE_DIR";
    public const string ConfigDirVar = "FRIDAY_CONFIG_DIR";

    public Paths(string localAppData, string appData)
        : this(Path.Combine(localAppData, "friday"), Path.Combine(appData, "friday"), direct: true)
    {
    }

    private Paths(string stateDir, string configDir, bool direct)
    {
        StateDir = stateDir;
        ConfigDir = configDir;
    }

    /// <summary>
    /// Resolves <see cref="StateDir"/> and <see cref="ConfigDir"/> from the
    /// Windows known-folder roots, honoring <c>FRIDAY_STATE_DIR</c> and
    /// <c>FRIDAY_CONFIG_DIR</c> overrides when set (used by isolated smoke/preflight runs).
    /// </summary>
    public static Paths FromEnvironment(string localAppData, string appData, Func<string, string?> getEnv)
    {
        var stateOverride = getEnv(StateDirVar);
        var configOverride = getEnv(ConfigDirVar);
        var stateDir = !string.IsNullOrWhiteSpace(stateOverride) ? stateOverride.Trim() : Path.Combine(localAppData, "friday");
        var configDir = !string.IsNullOrWhiteSpace(configOverride) ? configOverride.Trim() : Path.Combine(appData, "friday");
        return new Paths(stateDir, configDir, direct: true);
    }

    public static Paths ForCurrentUser() => FromEnvironment(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        Environment.GetEnvironmentVariable);

    public string StateDir { get; }
    public string ConfigDir { get; }
    public string StateFile => Path.Combine(StateDir, "state.json");
    public string MemoryDir => Path.Combine(StateDir, "data");
    public string LogDir => Path.Combine(StateDir, "logs");
    public string HistoryFile => Path.Combine(StateDir, "ask-history");
    public string LastAnswerFile => Path.Combine(StateDir, "last-answer.md");
    public string AnswersFile => Path.Combine(StateDir, "answers.md");
    public string EgressFile => Path.Combine(StateDir, "egress.jsonl");
    public string ActionsFile => Path.Combine(StateDir, "actions.jsonl");
    public string StandingFile => Path.Combine(StateDir, "standing.json");
    public string StandingDueFile => Path.Combine(StateDir, "standing-due.jsonl");
    public string AgentsDir => Path.Combine(StateDir, "agents");
    public string HooksFile => Path.Combine(AgentsDir, "hooks.jsonl");
    public string EnvFile => Path.Combine(ConfigDir, "friday.env");
    /// <summary>The MSIs of an update in flight and its plan (a bad update reverts itself).</summary>
    public string RollbackDir => Path.Combine(StateDir, "rollback");
    public string RollbackFile => Path.Combine(RollbackDir, "plan.json");
    /// <summary>What the person asked FRIDAY to remember (one "- " line each); every ask carries it.</summary>
    public string MemoryFile => Path.Combine(ConfigDir, "memory.md");
    public string NoAppContextFile => Path.Combine(ConfigDir, "no-app-context");
    public string PromptsFile => Path.Combine(ConfigDir, "prompts");
    public string AppInstructionsFile => Path.Combine(ConfigDir, "app-instructions");
    public string PrivateWindowsFile => Path.Combine(ConfigDir, "private-windows");
    public string SensitiveWindowsFile => Path.Combine(ConfigDir, "sensitive-windows");
    public string ObscuraDir => Path.Combine(StateDir, "obscura");
    public string ObscuraExe => Path.Combine(ObscuraDir, "obscura.exe");
}

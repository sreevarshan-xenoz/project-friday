using WindowsHost.Start;
using Xunit;

namespace WindowsHost.Tests;

/// <summary>One test per rule of the exact open's eligibility (docs/roadmap/friday-live.md, I2).</summary>
public class StartEligibilityTests
{
    private static readonly Func<char, bool> Fixed = c => c is 'C' or 'D';
    private static readonly Func<string, bool> Exists = _ => true;
    private static readonly Func<string, PathPart> Plain = _ => PathPart.Plain;
    // The rule tests run with every place allowed, so each one fails for its own rule; the place
    // tests give the real list.
    private static readonly string[] Anywhere = [@"C:\", @"D:\"];
    private static readonly string[] RealPlaces = [@"C:\Program Files", @"C:\Program Files (x86)", @"C:\Users\u\AppData\Local\Programs"];
    private static readonly HashSet<string> Accessories = new(StringComparer.OrdinalIgnoreCase)
        { @"C:\Windows\notepad.exe", @"C:\Windows\System32\mspaint.exe", @"C:\Windows\System32\calc.exe" };

    private static Probe P(Func<char, bool>? drive = null, Func<string, PathPart>? part = null, Func<string, bool>? exists = null,
        string[]? roots = null, HashSet<string>? accessories = null) =>
        new(drive ?? Fixed, part ?? Plain, exists ?? Exists, roots ?? Anywhere, accessories ?? new HashSet<string>());

    private static string? Reject(string name = "Notepad", string target = @"C:\Windows\System32\notepad.exe",
        string args = "", bool admin = false, bool unreadable = false, Func<char, bool>? drive = null, Func<string, bool>? exists = null,
        bool advertised = false, Func<string, PathPart>? part = null, string[]? roots = null, HashSet<string>? accessories = null) =>
        StartEligibility.Reject(new ShortcutFacts(name, target, args, admin, unreadable, advertised), P(drive, part, exists, roots, accessories));

    [Fact] public void A_plain_program_on_a_fixed_drive_is_eligible() => Assert.Null(Reject());
    [Fact] public void A_program_with_spaces_and_a_dot_in_its_path_is_eligible() =>
        Assert.Null(Reject("Visual Studio Code", @"D:\Apps\Microsoft VS Code\Code.EXE"));

    [Theory]
    [InlineData(@"\\server\share\app.exe")]
    [InlineData(@"\\?\C:\app.exe")]
    [InlineData(@"\\.\pipe\app.exe")]
    [InlineData(@"//server/share/app.exe")]
    public void A_network_or_device_path_is_refused(string target) => Assert.NotNull(Reject(target: target));

    [Theory]
    [InlineData(@"app.exe")]
    [InlineData(@"bin\app.exe")]
    [InlineData(@"\app.exe")]
    [InlineData(@"C:app.exe")]
    [InlineData(@"C:\a\..\app.exe")]
    [InlineData(@"C:\a\.\app.exe")]
    [InlineData(@"C:\a\app.exe:stream")]
    [InlineData(@"C:/a/app.exe")]
    [InlineData(@"C:\a\\app.exe")]
    public void A_relative_or_odd_path_is_refused(string target) => Assert.NotNull(Reject(target: target));

    [Fact] public void An_unresolved_environment_variable_is_refused() => Assert.NotNull(Reject(target: @"%ProgramFiles%\app\app.exe"));
    [Fact] public void A_network_drive_or_removable_drive_is_refused() => Assert.NotNull(Reject(target: @"Z:\app.exe"));

    [Fact]
    public void Every_text_rule_comes_before_the_first_file_access()
    {
        var touched = new List<string>();
        Func<string, bool> spy = p => { touched.Add(p); return true; };
        Func<string, PathPart> spyPart = p => { touched.Add(p); return PathPart.Plain; };
        foreach (var t in new[] { @"\\server\share\a.exe", @"\\?\C:\a.exe", @"Z:\a.exe", @"C:\a\..\a.exe", @"C:\x\a.txt", @"C:\Windows\System32\cmd.exe",
                                  @"C:\PROGRA~1\a.exe", @"C:\a.\a.exe", @"C:\a \a.exe", @"C:\Temp\a.exe", "" })
            Assert.NotNull(Reject(target: t, exists: spy, part: spyPart, roots: [@"C:\Program Files"]));
        Assert.Empty(touched);
        // Nothing is touched for a target outside every place, and parts are looked at before the file.
        Assert.Null(Reject(target: @"C:\Program Files\Acme\acme.exe", exists: spy, part: spyPart, roots: [@"C:\Program Files"]));
        Assert.Equal([@"C:\Program Files", @"C:\Program Files\Acme", @"C:\Program Files\Acme\acme.exe", @"C:\Program Files\Acme\acme.exe"], touched);
    }

    [Fact] public void A_missing_program_is_refused() => Assert.NotNull(Reject(exists: _ => false));
    [Theory]
    [InlineData(@"C:\x\readme.txt")]
    [InlineData(@"C:\x\run.bat")]
    [InlineData(@"C:\x\doc.pdf")]
    [InlineData(@"C:\x\a.exe.lnk")]
    [InlineData(@"C:\x\.exe")]
    public void Only_an_exe_is_a_program(string target) => Assert.NotNull(Reject(target: target));

    [Fact] public void Arguments_are_refused() => Assert.NotNull(Reject(args: "--safe-mode"));
    [Fact] public void Blank_arguments_are_no_arguments() => Assert.Null(Reject(args: "   "));
    [Fact] public void Run_as_administrator_is_refused() => Assert.NotNull(Reject(admin: true));
    [Fact] public void An_unreadable_shortcut_is_refused() => Assert.NotNull(Reject(unreadable: true));

    [Theory]
    [InlineData("cmd.exe")] [InlineData("PowerShell.exe")] [InlineData("pwsh.exe")] [InlineData("wscript.exe")]
    [InlineData("mshta.exe")] [InlineData("rundll32.exe")] [InlineData("msiexec.exe")] [InlineData("python.exe")]
    [InlineData("node.exe")] [InlineData("explorer.exe")] [InlineData("msbuild.exe")] [InlineData("winget.exe")]
    [InlineData("setup.exe")] [InlineData("unins000.exe")] [InlineData("regedit.exe")] [InlineData("wsl.exe")]
    public void A_shell_script_host_installer_or_system_tool_is_refused(string exe) =>
        Assert.NotNull(Reject("Calculator", @"C:\Windows\System32\" + exe));

    [Theory]
    [InlineData("Uninstall Acme")] [InlineData("Acme Help")] [InlineData("Acme Website")] [InlineData("Acme User Manual")]
    [InlineData("Readme")] [InlineData("Release Notes")] [InlineData("Acme Setup")] [InlineData("Install Acme")]
    [InlineData("Shut Down")] [InlineData("Restart Now")] [InlineData("Lock Screen")] [InlineData("Sign Out")]
    [InlineData("Remove Acme")] [InlineData("Run As Admin")]
    public void A_name_that_is_not_a_program_to_open_is_refused(string name) => Assert.NotNull(Reject(name));

    [Theory]
    [InlineData("Notepad++")] [InlineData("7-Zip File Manager")] [InlineData("Sudoku")] [InlineData("Text Formatter")] [InlineData("Brave Web Browser")]
    public void An_ordinary_name_is_eligible(string name) => Assert.Null(Reject(name));

    [Theory]
    [InlineData("Caf\u00e9")] [InlineData("Paint (classic)")] [InlineData("A&B")] [InlineData("")] [InlineData(" Notepad")]
    public void A_name_the_key_cannot_carry_is_refused(string name) => Assert.NotNull(Reject(name));

    [Fact]
    public void One_program_under_one_name_even_listed_twice_is_one_target()
    {
        var a = new ShortcutFacts("Paint", @"C:\p\paint.exe", "", false);
        var b = new ShortcutFacts("paint", @"c:\P\PAINT.EXE", "", false);
        Assert.Equal(@"C:\p\paint.exe", StartEligibility.OneTarget([a, b], P()));
    }

    [Fact]
    public void Two_programs_under_one_name_are_no_row()
    {
        var a = new ShortcutFacts("Notepad", @"C:\a\notepad.exe", "", false);
        var b = new ShortcutFacts("Notepad", @"C:\b\notepad.exe", "", false);
        Assert.Null(StartEligibility.OneTarget([a, b], P()));
    }

    [Fact]
    public void A_second_shortcut_of_the_name_that_is_not_eligible_makes_the_name_no_row()
    {
        var good = new ShortcutFacts("Editor", @"C:\a\editor.exe", "", false);
        var withArgs = new ShortcutFacts("Editor", @"C:\a\editor.exe", "--safe", false);
        var admin = new ShortcutFacts("Editor", @"C:\a\editor.exe", "", true);
        Assert.Null(StartEligibility.OneTarget([good, withArgs], P()));
        Assert.Null(StartEligibility.OneTarget([good, admin], P()));
        Assert.Null(StartEligibility.OneTarget([], P()));
    }

    [Fact]
    public void A_start_is_refused_unless_name_program_and_key_are_what_was_listed()
    {
        var key = StartEligibility.KeyOf("Notepad", @"C:\a\notepad.exe");
        Assert.True(StartEligibility.Same("notepad", key, @"c:\a\NOTEPAD.EXE", "Notepad", @"C:\a\notepad.exe"));
        Assert.False(StartEligibility.Same("Notepad", key, @"C:\a\notepad.exe", "Notepad", @"C:\b\notepad.exe"));
        Assert.False(StartEligibility.Same("Notepad", key, @"C:\a\notepad.exe", "Paint", @"C:\a\notepad.exe"));
        Assert.False(StartEligibility.Same("Notepad", "0000000000000000", @"C:\a\notepad.exe", "Notepad", @"C:\a\notepad.exe"));
        Assert.Equal(16, key.Length);
    }

    // ---- allowed by place ----

    [Theory]
    [InlineData(@"C:\Program Files\Acme\acme.exe")]
    [InlineData(@"C:\Program Files (x86)\Acme\acme.exe")]
    [InlineData(@"c:\program files\Acme\acme.exe")]
    [InlineData(@"C:\Users\u\AppData\Local\Programs\Acme\acme.exe")]
    public void A_program_under_a_known_programs_folder_is_eligible(string target) =>
        Assert.Null(Reject("Acme", target, roots: RealPlaces));

    [Theory]
    [InlineData(@"C:\Users\u\AppData\Local\Acme\Update.exe")]
    [InlineData(@"C:\Users\u\AppData\Local\Acme\app-1.0\acme.exe")]
    [InlineData(@"C:\Users\u\Downloads\acme.exe")]
    [InlineData(@"C:\Temp\acme.exe")]
    [InlineData(@"C:\Program Files Evil\acme.exe")]
    [InlineData(@"C:\Program Filesx\acme.exe")]
    [InlineData(@"D:\Program Files\acme.exe")]
    [InlineData(@"C:\Windows\System32\regedit.exe")]
    [InlineData(@"C:\Windows\System32\notepad.exe.exe")]
    [InlineData(@"C:\Users\u\AppData\Local\Microsoft\WindowsApps\python3.exe")]
    public void A_program_outside_the_known_places_is_the_models(string target) =>
        Assert.NotNull(Reject("Acme", target, roots: RealPlaces, accessories: Accessories));

    [Theory]
    [InlineData(@"C:\Windows\notepad.exe")]
    [InlineData(@"C:\Windows\System32\mspaint.exe")]
    [InlineData(@"c:\windows\system32\CALC.EXE")]
    public void A_listed_windows_accessory_is_eligible_by_its_full_path(string target) =>
        Assert.Null(Reject("Accessory", target, roots: RealPlaces, accessories: Accessories));

    // ---- the second layer: names that are never programs to start ----

    [Theory]
    [InlineData("logoff.exe")] [InlineData("shutdown.exe")] [InlineData("powercfg.exe")] [InlineData("Update.exe")]
    [InlineData("python3.exe")] [InlineData("python3.12.exe")] [InlineData("pythonw3.exe")] [InlineData("node18.exe")]
    [InlineData("php8.exe")] [InlineData("wt.exe")] [InlineData("wusa.exe")] [InlineData("regasm.exe")] [InlineData("ubuntu.exe")]
    public void The_forbidden_names_include_logoff_updaters_and_versioned_interpreters(string exe) =>
        Assert.NotNull(Reject("Acme", @"C:\Program Files\Acme\" + exe));

    // ---- the shape of the path ----

    [Theory]
    [InlineData(@"C:\PROGRA~1\Acme\acme.exe")]
    [InlineData(@"C:\Program Files\ACME~1\acme.exe")]
    [InlineData(@"C:\Windows\System32\WindowsPowerShell\v1.0\POWERS~1.EXE")]
    [InlineData(@"C:\Program Files\Acme.\acme.exe")]
    [InlineData(@"C:\Program Files\Acme \acme.exe")]
    [InlineData(@"C:\Program Files\.. \acme.exe")]
    public void A_short_name_or_a_part_ending_in_a_dot_or_space_is_refused(string target) =>
        Assert.NotNull(Reject("Acme", target, roots: RealPlaces));

    [Fact]
    public void Every_part_of_the_path_is_looked_at_without_following_it_and_a_link_anywhere_is_refused()
    {
        var seen = new List<string>();
        Func<string, PathPart> linkAt(string at) => p => { seen.Add(p); return p == at ? PathPart.Link : PathPart.Plain; };
        var target = @"C:\Program Files\Acme\bin\acme.exe";
        foreach (var at in new[] { @"C:\Program Files", @"C:\Program Files\Acme", @"C:\Program Files\Acme\bin", target })
        {
            seen.Clear();
            Assert.NotNull(Reject("Acme", target, part: linkAt(at), roots: RealPlaces));
            // Looked at from the drive down, and never past the first link.
            Assert.Equal(at, seen[^1]);
        }
        seen.Clear();
        Assert.Null(Reject("Acme", target, part: linkAt("never"), roots: RealPlaces));
        Assert.Equal([@"C:\Program Files", @"C:\Program Files\Acme", @"C:\Program Files\Acme\bin", target], seen);
    }

    [Fact]
    public void A_missing_part_of_the_path_is_refused_before_the_file_is_asked_about()
    {
        var asked = false;
        Assert.NotNull(Reject("Acme", @"C:\Program Files\Acme\acme.exe", roots: RealPlaces,
            part: p => p.EndsWith("Acme") ? PathPart.Missing : PathPart.Plain, exists: _ => { asked = true; return true; }));
        Assert.False(asked);
    }

    // ---- the shortcut's own flags ----

    [Fact] public void An_advertised_windows_installer_shortcut_is_refused() => Assert.NotNull(Reject(advertised: true));
}

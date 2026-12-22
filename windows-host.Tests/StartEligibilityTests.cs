using WindowsHost.Start;
using Xunit;

namespace WindowsHost.Tests;

/// <summary>One test per rule of the exact open's eligibility (docs/roadmap/friday-live.md, I2).</summary>
public class StartEligibilityTests
{
    private static readonly Func<char, bool> Fixed = c => c is 'C' or 'D';
    private static readonly Func<string, bool> Exists = _ => true;

    private static string? Reject(string name = "Notepad", string target = @"C:\Windows\System32\notepad.exe",
        string args = "", bool admin = false, bool unreadable = false, Func<char, bool>? drive = null, Func<string, bool>? exists = null) =>
        StartEligibility.Reject(new ShortcutFacts(name, target, args, admin, unreadable), drive ?? Fixed, exists ?? Exists);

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
        foreach (var t in new[] { @"\\server\share\a.exe", @"\\?\C:\a.exe", @"Z:\a.exe", @"C:\a\..\a.exe", @"C:\x\a.txt", @"C:\Windows\System32\cmd.exe", "" })
            Assert.NotNull(Reject(target: t, exists: spy));
        Assert.Empty(touched);
        Assert.Null(Reject(exists: spy));
        Assert.Single(touched);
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
        Assert.Equal(@"C:\p\paint.exe", StartEligibility.OneTarget([a, b], Fixed, Exists));
    }

    [Fact]
    public void Two_programs_under_one_name_are_no_row()
    {
        var a = new ShortcutFacts("Notepad", @"C:\a\notepad.exe", "", false);
        var b = new ShortcutFacts("Notepad", @"C:\b\notepad.exe", "", false);
        Assert.Null(StartEligibility.OneTarget([a, b], Fixed, Exists));
    }

    [Fact]
    public void A_second_shortcut_of_the_name_that_is_not_eligible_makes_the_name_no_row()
    {
        var good = new ShortcutFacts("Editor", @"C:\a\editor.exe", "", false);
        var withArgs = new ShortcutFacts("Editor", @"C:\a\editor.exe", "--safe", false);
        var admin = new ShortcutFacts("Editor", @"C:\a\editor.exe", "", true);
        Assert.Null(StartEligibility.OneTarget([good, withArgs], Fixed, Exists));
        Assert.Null(StartEligibility.OneTarget([good, admin], Fixed, Exists));
        Assert.Null(StartEligibility.OneTarget([], Fixed, Exists));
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
}

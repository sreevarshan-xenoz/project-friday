using FridayTray.Core;
using Xunit;

public class AskingTests
{
    [Theory]
    [InlineData("how do I change FRIDAY's hotkey", true)]
    [InlineData("what does friday do with screenshots", true)]
    [InlineData("which shortcut asks about the screen", true)]
    [InlineData("what is the capital of France", false)]
    [InlineData("TGIF, it's Fridays tomorrow", false)]
    public void Questions_about_friday_are_known(string q, bool about) =>
        Assert.Equal(about, Asking.AboutFriday(q));

    [Fact]
    public void The_guide_goes_with_the_question_only_when_there_is_some()
    {
        Assert.Equal("q", Asking.WithDocs("q", "  \n"));
        var with = Asking.WithDocs("q", "[FRIDAY guide: The three keys]\nWin+Y asks.\n");
        Assert.StartsWith("q\n\n[docs]\n", with);
        Assert.Contains("Win+Y asks.\n\"\"\"", with);
    }

    [Fact]
    public void Request_adds_selected_text_as_context()
    {
        Assert.Equal("why?", Asking.BuildRequest("why?", null));
        Assert.Equal("why?", Asking.BuildRequest("why?", "  \n "));
        var r = Asking.BuildRequest("summarise", "line one\nline two");
        Assert.Equal("summarise\n\nUse this text as context:\n\"\"\"\nline one\nline two\n\"\"\"", r);
    }

    [Theory]
    [InlineData("search the web for rust releases", "rust releases")]
    [InlineData("Search the Web For rust releases", "rust releases")]
    [InlineData("search latest stable rust", "latest stable rust")]
    [InlineData("look up rust docs", "rust docs")]
    public void Web_questions_are_asked_with_a_search_and_lose_the_prefix(string typed, string asked)
    {
        Assert.Equal((asked, true), Asking.WebQuestion(typed));
    }

    [Theory]
    [InlineData("what is rust")]
    [InlineData("searching for meaning")]
    [InlineData("research this")]
    [InlineData("search")]
    [InlineData("look up")]
    public void Other_questions_never_search_the_web(string typed)
    {
        Assert.Equal((typed, false), Asking.WebQuestion(typed));
    }

    [Fact]
    public void Ctl_arguments_carry_the_web_flag_and_the_retry_options()
    {
        Assert.Equal(["goal", "--wait", "-"], Asking.CtlArguments(AskKind.Plain, "q", "q"));
        // A standing task asks on its own: the daemon then runs only what can be undone.
        Assert.Equal(["goal", "--wait", "--scheduled", "-"],
            Asking.CtlArguments(AskKind.Plain, "q", "q", null, new AskOptions(Scheduled: true)));
        Assert.Equal(["goal", "--wait", "--web", "-"],
            Asking.CtlArguments(AskKind.Plain, "q", "q", null, new AskOptions(Web: true)));
        Assert.Equal(["goal", "--wait", "--thorough", "--avoid", "opencode/big-pickle", "-"],
            Asking.CtlArguments(AskKind.Plain, "q", "q", null, new AskOptions(Thorough: true, Avoid: "opencode/big-pickle")));
        // No model to avoid (or a malformed one): still thorough, nothing avoided.
        Assert.Equal(["goal", "--wait", "--thorough", "-"],
            Asking.CtlArguments(AskKind.Plain, "q", "q", null, new AskOptions(Thorough: true, Avoid: "nonsense")));
        Assert.Equal(["goal", "--wait", "--confirm", "git status", "--web", "-"],
            Asking.CtlArguments(AskKind.Plain, "q", "q", "git status", new AskOptions(Web: true)));
        // A screen ask goes through the screen path, whatever the options.
        Assert.Equal(["context", "screen", "--yes", "--ask", "q", "--stream"],
            Asking.CtlArguments(AskKind.Screen, "q", "q", null, new AskOptions(Thorough: true)));
    }

    [Fact]
    public void A_follow_up_carries_the_answer_it_follows_capped()
    {
        var r = Asking.BuildFollowUp("give an example", "A monad wraps a value.");
        Assert.Equal("give an example\n\n[follow-up]\nThis follows up on my previous question and your answer:\n\"\"\"\nA monad wraps a value.\n\"\"\"", r);
        Assert.DoesNotContain(new string('x', Asking.MaxFollowUpContextChars + 1), Asking.BuildFollowUp("q", new string('x', 15000)));
    }

    [Fact]
    public void The_model_to_avoid_comes_from_who_answered()
    {
        Assert.Equal("kilo/some/model", Asking.AvoidFor(new ServedByInfo("kilo", "some/model", 900)));
        Assert.Null(Asking.AvoidFor(null));
    }

    [Fact]
    public void Partial_answer_is_only_the_goal_in_flight()
    {
        const string live = """{"current":{"goal":"q","active":true,"partial":"The ans"}}""";
        Assert.Equal("The ans", Asking.PartialAnswer(live, "q"));
        Assert.Null(Asking.PartialAnswer(live, "another question"));
        Assert.Null(Asking.PartialAnswer("""{"current":{"goal":"q","active":false,"partial":"x"}}""", "q"));
        Assert.Null(Asking.PartialAnswer("""{"current":{"goal":"q","active":true,"partial":null}}""", "q"));
        Assert.Null(Asking.PartialAnswer("""{"current":null}""", "q"));
        Assert.Null(Asking.PartialAnswer("{ half a file", "q"));
    }

    [Fact]
    public void Partial_lines_are_the_answer_so_far()
    {
        Assert.Equal("The screen sh", Asking.PartialLine("""{"partial":"The screen sh"}"""));
        Assert.Null(Asking.PartialLine("""{"response":"done"}"""));
        Assert.Null(Asking.PartialLine("""{"partial": broken"""));
        Assert.Null(Asking.PartialLine("plain log line"));
    }

    [Fact]
    public void A_receipt_says_what_left_before_the_answer()
    {
        Assert.Equal("firefox · the window's text, 2.1k chars", Asking.ReceiptLine("""{"receipt":"firefox · the window's text, 2.1k chars"}"""));
        Assert.Null(Asking.ReceiptLine("""{"partial":"The screen sh"}"""));
        Assert.Null(Asking.ReceiptLine("""{"receipt": broken"""));
        Assert.Equal("your selection, 640 chars", Asking.SelectionReceipt(AskKind.Selection, new string('x', 640)));
        Assert.Equal("your selection, 2.1k chars", Asking.SelectionReceipt(AskKind.Selection, new string('x', 2100)));
        Assert.Null(Asking.SelectionReceipt(AskKind.Plain, "x"));
        Assert.Null(Asking.SelectionReceipt(AskKind.Selection, ""));
        // A result after a receipt is still the result.
        var outcome = Asking.Interpret(AskKind.Screen, "what is this?", 0,
            "{\"receipt\":\"a screenshot of the window\"}\n{\"partial\":\"It is\"}\n{\"response\":\"It is a dialog.\"}");
        Assert.True(outcome.Ok);
        Assert.Contains("It is a dialog.", outcome.Answer);
    }

    [Fact]
    public void Screen_result_is_the_final_object_not_a_partial()
    {
        var output = "{\"partial\":\"A ter\"}\n{\"partial\":\"A terminal\"}\n{\n  \"response\": \"A terminal with an error.\"\n}\n";
        var o = Asking.Interpret(AskKind.Screen, "what is this", true, output);
        Assert.True(o.Ok);
        Assert.Equal("A terminal with an error.", o.Answer);
    }

    [Fact]
    public void Request_caps_context_length()
    {
        var r = Asking.BuildRequest("q", new string('x', 15000));
        Assert.Contains(new string('x', Asking.MaxContextChars) + "\n" + Asking.Cut + "\n\"\"\"", r);
        Assert.DoesNotContain(new string('x', Asking.MaxContextChars + 1), r);
        var emoji = Asking.BuildRequest("q", new string('x', Asking.MaxContextChars - 1) + "😀 and more");
        Assert.DoesNotContain(emoji, char.IsSurrogate);
    }

    [Fact]
    public void Screen_asks_go_through_the_context_command()
    {
        Assert.Equal(["context", "screen", "--yes", "--ask", "what is this", "--stream"],
            Asking.CtlArguments(AskKind.Screen, "what is this", "ignored"));
        // The request goes on stdin ("-"), never on the command line.
        Assert.Equal(["goal", "--wait", "-"], Asking.CtlArguments(AskKind.Plain, "q", "req"));
    }

    [Theory]
    [InlineData("tok_A1b2C3d4E5f6G7h8", true)]
    [InlineData("hunter2hunter2hunter2", true)]
    [InlineData("hello world this is text", false)]
    [InlineData("onlyletterslongword", false)]
    [InlineData("short1", false)]
    [InlineData("https://github.com/x/y/issues/1234", false)]
    [InlineData(@"C:\Users\me\file2.txt", false)]
    [InlineData("/home/me/notes/file2.txt", false)]
    [InlineData("report2026.pdf", false)]
    [InlineData("abcdefghij1234567890.klmnopqrst0987654321.uvwxyzABC123def456", true)]
    [InlineData("https://api.x.com/v1?key=zz_abcd1234efgh5678ijkl", true)]
    [InlineData("https://x.com/cb?id=ab12ab12ab12ab12", true)]
    [InlineData("Zq8rTk2LmN0p/Wx4Yb7Vc1Ds/Ee9Ff3Gh5Jk6", true)]
    [InlineData("hunter2hunter2.", true)]
    [InlineData("pass/12345678abc", true)]
    [InlineData("com.example.app2.v3", false)]
    public void Clipboard_secrets_are_recognised(string text, bool secret) =>
        Assert.Equal(secret, Asking.LooksLikeSecret(text));

    [Fact]
    public void Json_objects_are_found_among_log_lines()
    {
        var output = "submitting goal\n{\"accepted\":true}\nwaiting...\n{\n \"outcome\": \"completed\",\n \"result\": \"Line one.\\nLine two.\"\n}\n";
        var objs = Asking.JsonObjects(output);
        Assert.Equal(2, objs.Count);
        Assert.Equal("completed", objs[1].GetProperty("outcome").GetString());
    }

    [Fact]
    public void Completed_goal_gives_the_full_answer()
    {
        var o = Asking.Interpret(AskKind.Plain, "q", true,
            "{\"accepted\":true}\n{\n \"outcome\": \"completed\",\n \"result\": \"Line one.\\nLast line.\"\n}");
        Assert.True(o.Ok);
        Assert.Equal("Line one.\nLast line.", o.Answer);
    }

    [Fact]
    public void Completed_goal_without_text_says_done() =>
        Assert.Equal("Done: tidy up", Asking.Interpret(AskKind.Plain, "tidy up", true, "{\"outcome\":\"completed\"}").Answer);

    [Fact]
    public void Free_tier_limit_is_explained()
    {
        var o = Asking.Interpret(AskKind.Plain, "q", false,
            "{\n \"outcome\": \"failed\",\n \"error\": \"provider opencode: 429 FreeUsageLimitError\"\n}");
        Assert.False(o.Ok);
        Assert.StartsWith("OpenCode Zen's free limit is used up", o.Answer);
        Assert.Contains("429", o.Details);
    }

    [Fact]
    public void Daemon_not_running_offers_to_start_it()
    {
        var o = Asking.Interpret(AskKind.Plain, "q", false, "no token found; daemon not running at C:\\x\\state.json");
        Assert.True(o.DaemonDown);
        Assert.StartsWith("FRIDAY isn't running", o.Answer);
        // friday-ctl's own message when the daemon's port refuses (Windows wording).
        Assert.True(Asking.Interpret(AskKind.Plain, "q", false,
            "cannot reach daemon at ws://127.0.0.1:18432: IO error: No connection could be made because the target machine actively refused it.").DaemonDown);
    }

    [Fact]
    public void A_model_server_refusing_is_not_friday_down()
    {
        var o = Asking.Interpret(AskKind.Plain, "q", false,
            "{\"outcome\":\"failed\",\"error\":\"Couldn't reach your AI provider. Check your internet connection (or that your local model server is running).\"}\n"
            + "provider llamacpp: tcp connect error: No connection could be made because the target machine actively refused it.");
        Assert.False(o.DaemonDown);
        Assert.StartsWith("Couldn't reach your AI provider", o.Answer);
    }

    [Fact]
    public void Slow_goal_says_it_may_still_be_working() =>
        Assert.StartsWith("This is taking longer",
            Asking.Interpret(AskKind.Plain, "q", false, "{\"accepted\":true}\ntimed out after 180s waiting").Answer);

    // K11: friday-ctl follows the ask by its request id; one FRIDAY has no record of (it
    // restarted) comes back as outcome "unknown", exit 6, with a plain sentence, and the
    // tray shows that sentence (it never sends the question again by itself).
    [Fact]
    public void An_unknown_ask_says_FRIDAY_restarted_and_is_not_an_answer()
    {
        var output = "{\"accepted\":true,\"request_id\":\"goal-1\"}\n"
            + "{\"outcome\":\"unknown\",\"result\":null,\"error\":\"FRIDAY restarted; I don't know whether it finished.\",\"request_id\":\"goal-1\"}";
        var o = Asking.Interpret(AskKind.Plain, "q", 6, output);
        Assert.False(o.Ok);
        Assert.Equal("FRIDAY restarted; I don't know whether it finished.", o.Answer);
    }

    [Fact]
    public void Other_failures_show_the_error() =>
        Assert.Equal("network unreachable",
            Asking.Interpret(AskKind.Plain, "q", false, "{\"outcome\":\"failed\",\"error\":\"network unreachable\"}").Answer);

    [Fact]
    public void Screen_answer_comes_from_the_response_field()
    {
        var o = Asking.Interpret(AskKind.Screen, "q", true, "{\n \"response\": \"The error says E0308.\\nFix the type.\"\n}");
        Assert.Equal("The error says E0308.\nFix the type.", o.Answer);
    }

    [Fact]
    public void Output_parsing_with_needs_confirmation()
    {
        const string terminalOutput = """
            submitting goal
            {"accepted":true}
            waiting...
            {
              "outcome": "failed",
              "error": "Confirm to run: git status",
              "needs_confirmation": {
                "tool": "terminal",
                "action": "git status"
              }
            }
            """;
        var conf = Asking.ParseConfirmation(terminalOutput);
        Assert.NotNull(conf);
        Assert.Equal("terminal", conf.Tool);
        Assert.Equal("git status", conf.Action);

        const string openOutput = """
            {
              "outcome": "failed",
              "error": "Confirm to run: notepad.exe",
              "needs_confirmation": {
                "tool": "windows.open",
                "action": "notepad.exe"
              }
            }
            """;
        var openConf = Asking.ParseConfirmation(openOutput);
        Assert.NotNull(openConf);
        Assert.Equal("windows.open", openConf.Tool);
        Assert.Equal("notepad.exe", openConf.Action);

        const string writeOutput = """
            {
              "outcome": "failed",
              "error": "Confirm to run: write C:\\notes.txt",
              "needs_confirmation": {
                "tool": "filesystem.write",
                "action": "write C:\\notes.txt"
              }
            }
            """;
        var writeConf = Asking.ParseConfirmation(writeOutput);
        Assert.NotNull(writeConf);
        Assert.Equal("filesystem.write", writeConf.Tool);
        Assert.Equal("write C:\\notes.txt", writeConf.Action);
        Assert.Null(writeConf.Preview);
    }

    [Fact]
    public void Parse_confirmation_with_preview()
    {
        const string output = """
            {
              "outcome": "failed",
              "error": "Confirm to run: write C:\\notes.txt",
              "needs_confirmation": {
                "tool": "filesystem.write",
                "action": "write C:\\notes.txt",
                "preview": "Replaces C:\\notes.txt (10 bytes now) with 20 bytes."
              }
            }
            """;
        var conf = Asking.ParseConfirmation(output);
        Assert.NotNull(conf);
        Assert.Equal("filesystem.write", conf.Tool);
        Assert.Equal("write C:\\notes.txt", conf.Action);
        Assert.Equal("Replaces C:\\notes.txt (10 bytes now) with 20 bytes.", conf.Preview);
    }

    [Fact]
    public void Output_parsing_without_needs_confirmation()
    {
        Assert.Null(Asking.ParseConfirmation("{\"outcome\":\"completed\",\"result\":\"All good\"}"));
        Assert.Null(Asking.ParseConfirmation("{\"outcome\":\"failed\",\"error\":\"Some other failure\"}"));
        Assert.Null(Asking.ParseConfirmation("plain log line without json"));
        Assert.Null(Asking.ParseConfirmation(""));
    }

    [Fact]
    public void Exit_code_3_maps_to_needs_confirmation()
    {
        const string output = """
            {
              "outcome": "failed",
              "error": "Confirm to run: git push --force",
              "needs_confirmation": {
                "tool": "terminal",
                "action": "git push --force"
              }
            }
            """;

        // Exit code 3 maps to confirmation
        var conf3 = Asking.ParseConfirmation(3, output);
        Assert.NotNull(conf3);
        Assert.Equal("terminal", conf3.Tool);
        Assert.Equal("git push --force", conf3.Action);

        var outcome3 = Asking.Interpret(AskKind.Plain, "push changes", 3, output);
        Assert.False(outcome3.Ok);
        Assert.NotNull(outcome3.Confirmation);
        Assert.Equal("terminal", outcome3.Confirmation.Tool);
        Assert.Equal("git push --force", outcome3.Confirmation.Action);
        Assert.Equal("FRIDAY wants to run: git push --force", outcome3.Answer);

        // Exit code 1 does not map to confirmation
        var conf1 = Asking.ParseConfirmation(1, output);
        Assert.Null(conf1);

        var outcome1 = Asking.Interpret(AskKind.Plain, "push changes", 1, output);
        Assert.False(outcome1.Ok);
        Assert.Null(outcome1.Confirmation);

        // Exit code 0 does not map to confirmation
        var conf0 = Asking.ParseConfirmation(0, output);
        Assert.Null(conf0);

        var outcome0 = Asking.Interpret(AskKind.Plain, "push changes", 0, "{\"outcome\":\"completed\",\"result\":\"Pushed\"}");
        Assert.True(outcome0.Ok);
        Assert.Null(outcome0.Confirmation);
    }

    [Fact]
    public void CtlArguments_with_confirm_adds_flag()
    {
        var args = Asking.CtlArguments(AskKind.Plain, "list files", "list files", "dir");
        Assert.Equal(["goal", "--wait", "--confirm", "dir", "-"], args);

        var argsNull = Asking.CtlArguments(AskKind.Plain, "list files", "list files", null);
        Assert.Equal(["goal", "--wait", "-"], argsNull);
    }

    [Fact]
    public void A_confirm_carries_the_cards_id_and_whether_it_was_the_apps_own_answer()
    {
        // A person's yes: the card's id goes with it, nothing says "act".
        Assert.Equal(["goal", "--wait", "--confirm", "dir", "--confirm-id", "0123456789abcdef0123456789abcdef", "-"],
            Asking.CtlArguments(AskKind.Plain, "q", "q", "dir", new AskOptions(ConfirmId: "0123456789abcdef0123456789abcdef")));
        // The app's own "Act, then tell me" answer says so: the daemon never takes it for a hard stop.
        Assert.Equal(["goal", "--wait", "--confirm", "dir", "--confirm-id", "abc", "--confirm-by", "act", "-"],
            Asking.CtlArguments(AskKind.Plain, "q", "q", "dir", new AskOptions(ConfirmId: "abc", ConfirmByAct: true)));
        // No confirmation, no id (a stray id never rides on a plain ask).
        Assert.Equal(["goal", "--wait", "-"],
            Asking.CtlArguments(AskKind.Plain, "q", "q", null, new AskOptions(ConfirmId: "abc", ConfirmByAct: true)));
    }

    [Fact]
    public void The_cards_approval_id_is_read_from_needs_confirmation()
    {
        var output = """
            {
              "outcome": "failed",
              "error": "Confirm to run: git push",
              "needs_confirmation": { "tool": "terminal", "action": "git push", "approval_id": "0123456789abcdef0123456789abcdef" }
            }
            """;
        var conf = Asking.ParseConfirmation(output);
        Assert.NotNull(conf);
        Assert.Equal("0123456789abcdef0123456789abcdef", conf!.ApprovalId);
        // An older daemon sends none: the tray then has nothing to present (the daemon asks again).
        var old = Asking.ParseConfirmation("""{"needs_confirmation":{"tool":"terminal","action":"dir"}}""");
        Assert.Null(old!.ApprovalId);
    }

    [Fact]
    public void CtlArguments_with_confirm_action_containing_quotes_and_spaces_stays_one_argument()
    {
        const string action = "git commit -m \"fix(tray): add confirmation\"";
        var args = Asking.CtlArguments(AskKind.Plain, "commit changes", "commit my changes", action);

        Assert.Equal(5, args.Length);
        Assert.Equal("goal", args[0]);
        Assert.Equal("--wait", args[1]);
        Assert.Equal("--confirm", args[2]);
        Assert.Equal(action, args[3]);
        Assert.Equal("-", args[4]);

        const string actionWithComplexQuotes = "cmd /c \"echo 'hello world' && exit 1\"";
        var args2 = Asking.CtlArguments(AskKind.Plain, "run script", "run script", actionWithComplexQuotes);
        Assert.Equal(5, args2.Length);
        Assert.Equal(actionWithComplexQuotes, args2[3]);
    }
}

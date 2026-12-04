using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class AnswerButtonsTests
{
    [Fact]
    public void Eligible_answer_shows_another_model_until_wrong_is_pressed_then_only_try_a_better_model()
    {
        var before = AnswerButtons.ForState(
            ok: true,
            daemonDown: false,
            canAskAnother: true,
            hasWrongHandler: true,
            hasTryAnotherHandler: true,
            wrongRetryOn: true,
            wrongNoted: false);

        Assert.True(before.ShowAnotherModel);
        Assert.True(before.ShowWrongButton);
        Assert.False(before.WrongNoted);
        Assert.False(before.ShowTryBetterModel);

        var after = AnswerButtons.ForState(
            ok: true,
            daemonDown: false,
            canAskAnother: true,
            hasWrongHandler: true,
            hasTryAnotherHandler: true,
            wrongRetryOn: true,
            wrongNoted: true);

        Assert.False(after.ShowAnotherModel);
        Assert.True(after.ShowWrongButton);
        Assert.True(after.WrongNoted);
        Assert.True(after.ShowTryBetterModel);
    }

    [Fact]
    public void Switch_off_keeps_existing_buttons_without_offering_try_a_better_model()
    {
        var after = AnswerButtons.ForState(
            ok: true,
            daemonDown: false,
            canAskAnother: true,
            hasWrongHandler: true,
            hasTryAnotherHandler: true,
            wrongRetryOn: false,
            wrongNoted: true);

        Assert.True(after.ShowAnotherModel);
        Assert.True(after.WrongNoted);
        Assert.False(after.ShowTryBetterModel);
    }

    [Fact]
    public void Screen_private_action_or_failed_answers_never_offer_retry_buttons()
    {
        foreach (var (ok, daemonDown, canAskAnother, hasTryAnother) in new[]
        {
            (false, false, true, true),
            (true, true, true, true),
            (true, false, false, true),
            (true, false, true, false),
        })
        {
            var after = AnswerButtons.ForState(
                ok,
                daemonDown,
                canAskAnother,
                hasWrongHandler: true,
                hasTryAnother,
                wrongRetryOn: true,
                wrongNoted: true);

            Assert.False(after.ShowAnotherModel);
            Assert.False(after.ShowTryBetterModel);
        }
    }

    [Fact]
    public void Private_mode_env_flag_is_recognized()
    {
        Assert.False(AppSettings.PrivateModeOn(EnvFile.Parse("")));
        Assert.False(AppSettings.PrivateModeOn(EnvFile.Parse("FRIDAY_PRIVATE=0\n")));
        Assert.True(AppSettings.PrivateModeOn(EnvFile.Parse("FRIDAY_PRIVATE=1\n")));
        Assert.True(AppSettings.PrivateModeOn(EnvFile.Parse("FRIDAY_PRIVATE=true\n")));
    }
}

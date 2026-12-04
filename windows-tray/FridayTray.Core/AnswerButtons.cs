namespace FridayTray.Core;

/// <summary>Which retry and wrong-feedback buttons show on an answer card.</summary>
public sealed record AnswerButtonState(
    bool ShowAnotherModel,
    bool ShowWrongButton,
    bool WrongNoted,
    bool ShowTryBetterModel);

/// <summary>
/// Pure visibility rules for "Another model", "That was wrong", and the
/// follow-up "Try a better model" button.
/// </summary>
public static class AnswerButtons
{
    public static AnswerButtonState ForState(
        bool ok,
        bool daemonDown,
        bool canAskAnother,
        bool hasWrongHandler,
        bool hasTryAnotherHandler,
        bool wrongRetryOn,
        bool wrongNoted)
    {
        if (daemonDown)
            return new(ShowAnotherModel: false, ShowWrongButton: false, WrongNoted: false, ShowTryBetterModel: false);

        var retryEligible = ok && canAskAnother && hasTryAnotherHandler;
        var showTryBetterModel = wrongNoted && wrongRetryOn && retryEligible;
        var showAnotherModel = retryEligible && !showTryBetterModel;
        return new(
            ShowAnotherModel: showAnotherModel,
            ShowWrongButton: hasWrongHandler,
            WrongNoted: wrongNoted && hasWrongHandler,
            ShowTryBetterModel: showTryBetterModel);
    }
}

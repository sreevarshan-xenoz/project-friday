namespace FridayTray.Core;

/// <summary>Where a new ask has got to while an earlier one is still being answered.</summary>
public enum AskStep { BoxOpened, BoxCancelled, LocalAnswered, ModelAsk }

/// <summary>
/// "The newest question wins" (the answer on its way is cancelled) applies only once a new question
/// is really sent to the model. Opening the ask box, pressing Esc and a local answer (the time, a sum)
/// leave the running ask and its answer window alone.
/// </summary>
public static class InflightPolicy
{
    public static bool CancelRunning(bool askRunning, AskStep step) => askRunning && step == AskStep.ModelAsk;
}

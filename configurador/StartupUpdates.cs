using System.IO;
using System.Net.Http;
using System.Text.Json;

namespace DesktopController;

// Keep the skipped version separate so an open editor cannot overwrite it with stale preferences.
internal sealed class StartupUpdates(string preferences)
{
    private readonly string skipped = Path.ChangeExtension(preferences, "skipped");

    internal void Skip(string version)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(skipped)!);
        File.WriteAllText(skipped, version);
    }

    internal async Task<InstallerRelease?> FindAsync(bool dev, string current,
        Func<string, CancellationToken, Task<InstallerRelease?>> find)
    {
        if (dev || !LocalSettings.Load(preferences, out _).AutoCheckUpdates) return null;
        try
        {
            var found = await find(current, CancellationToken.None);
            if (found == null || (File.Exists(skipped) && File.ReadAllText(skipped) == found.Version))
                return null;
            return found;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or HttpRequestException
            or JsonException or OperationCanceledException or InvalidDataException)
        {
            // Only explicit checks surface connectivity and release metadata errors.
            return null;
        }
    }
}
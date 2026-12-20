using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Net.Http.Json;
using System.Security.Cryptography;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace DesktopController;

internal sealed record ReleaseAsset(string Name, long Size, string? Digest);
internal sealed record ProjectRelease([property: JsonPropertyName("tag_name")] string Tag,
    bool Draft, bool Prerelease, ReleaseAsset[] Assets);

internal sealed record InstallerRelease(string Tag, string Version, bool Preview, ReleaseAsset Asset)
{
    internal const string Repository = "Wingtwz/PadPal";
    internal Uri NotesUrl => new($"https://github.com/{Repository}/releases/tag/{Tag}");

    internal void OpenNotes()
    {
        using var browser = Process.Start(new ProcessStartInfo(NotesUrl.AbsoluteUri) { UseShellExecute = true });
    }

    private static readonly HttpClient Client = new()
    {
        DefaultRequestHeaders = { { "User-Agent", ProductInfo.Name }, { "Accept", "application/vnd.github+json" } }
    };

    // GitHub's "latest" endpoint excludes prereleases and the list is not ordered by version.
    internal static async Task<InstallerRelease?> FindAsync(string current, CancellationToken stop)
    {
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(stop);
        limit.CancelAfter(TimeSpan.FromSeconds(30));
        InstallerRelease? best = null;
        for (int page = 1; ; page++)
        {
            var releases = await Client.GetFromJsonAsync<ProjectRelease[]>(
                $"https://api.github.com/repos/{Repository}/releases?per_page=100&page={page}", limit.Token)
                ?? throw new InvalidDataException();
            best = Select(releases, best?.Version ?? current) ?? best;
            if (releases.Length < 100) return best;
        }
    }

    private static readonly Regex TagPattern = new(
        @"\A[vV]?(?<version>[0-9]+\.[0-9]+\.[0-9]+(?:\.[0-9]+)?(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?)\z",
        RegexOptions.NonBacktracking);

    private static string InstallerName(string version, bool legacy = false) =>
        $"{(legacy ? "DesktopController" : ProductInfo.Name)}-{version}-x64.exe";

    internal static InstallerRelease? Select(IEnumerable<ProjectRelease> releases, string current)
    {
        InstallerRelease? best = null;
        foreach (var release in releases)
        {
            if (release.Draft || string.IsNullOrEmpty(release.Tag) || release.Assets == null) continue;
            var version = TagPattern.Match(release.Tag).Groups["version"].Value;
            if (version.Length == 0 || version.Contains("dev", StringComparison.OrdinalIgnoreCase)
                || !System.Version.TryParse(version.Split('-')[0], out _)
                || Compare(version, best?.Version ?? current) <= 0) continue;
            var asset = release.Assets.FirstOrDefault(a => a.Name == InstallerName(version))
                ?? release.Assets.FirstOrDefault(a => a.Name == InstallerName(version, legacy: true));
            if (asset != null) best = new(release.Tag, version, release.Prerelease, asset);
        }
        return best;
    }

    // Compare numeric prerelease identifiers numerically (alpha.10 follows alpha.2).
    internal static int Compare(string left, string right)
    {
        var a = left.Split('-', 2);
        var b = right.Split('-', 2);
        int order = System.Version.Parse(a[0]).CompareTo(System.Version.Parse(b[0]));
        if (order != 0) return order;
        if (a.Length != b.Length) return b.Length.CompareTo(a.Length);
        if (a.Length == 1) return 0;
        var x = a[1].Split('.');
        var y = b[1].Split('.');
        for (int i = 0; i < Math.Min(x.Length, y.Length); i++)
        {
            bool nx = x[i].All(char.IsAsciiDigit), ny = y[i].All(char.IsAsciiDigit);
            if (nx != ny) return nx ? -1 : 1;
            if (nx && x[i].Length != y[i].Length) return x[i].Length.CompareTo(y[i].Length);
            order = string.CompareOrdinal(x[i], y[i]);
            if (order != 0) return order;
        }
        return x.Length.CompareTo(y.Length);
    }

    internal async Task DownloadAsync(IProgress<int> progress, Action<string> launch, CancellationToken stop)
    {
        var version = TagPattern.Match(Tag).Groups["version"].Value;
        if (version.Length == 0 || (Asset.Name != InstallerName(version) && Asset.Name != InstallerName(version, legacy: true))
            || Asset.Size is <= 0 or > 536870912 || Asset.Digest is not string digest
            || !Regex.IsMatch(digest, @"\Asha256:[0-9a-fA-F]{64}\z")) throw new InvalidDataException();

        using var limit = CancellationTokenSource.CreateLinkedTokenSource(stop);
        limit.CancelAfter(TimeSpan.FromMinutes(10));
        var token = limit.Token;
        var url = $"https://github.com/{Repository}/releases/download/{Tag}/{Asset.Name}";
        using var response = await Client.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, token);
        response.EnsureSuccessStatusCode();
        await using var input = await response.Content.ReadAsStreamAsync(token);
        var folder = Directory.CreateTempSubdirectory(ProductInfo.Name + "-");
        var path = Path.Combine(folder.FullName, Asset.Name);
        try
        {
            await using (var output = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None, 81920, true))
                await CopyAsync(input, output, Asset.Size, progress, token);

            await VerifyAndLaunchAsync(path, digest[7..], launch, token);
        }
        catch
        {
            Cleanup(path);
            throw;
        }
    }

    internal static async Task VerifyAndLaunchAsync(string path, string expected, Action<string> launch, CancellationToken token)
    {
        // Keep the file locked against writes and replacement until Windows opens it.
        using var file = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Read);
        var actual = await SHA256.HashDataAsync(file, token);
        if (!actual.SequenceEqual(Convert.FromHexString(expected))) throw new InvalidDataException();
        token.ThrowIfCancellationRequested();
        launch(path);
    }

    internal static async Task CopyAsync(Stream input, Stream output, long size, IProgress<int> progress, CancellationToken stop)
    {
        byte[] buffer = new byte[81920];
        long received = 0;
        int previous = -1;
        int count;
        while ((count = await input.ReadAsync(buffer, stop)) != 0)
        {
            received += count;
            if (received > size) throw new InvalidDataException();
            await output.WriteAsync(buffer.AsMemory(0, count), stop);
            int percent = (int)(received * 100 / size);
            if (percent != previous) progress.Report(previous = percent);
        }
        if (received != size) throw new InvalidDataException();
    }

    internal static void Cleanup(string path)
    {
        try { File.Delete(path); Directory.Delete(Path.GetDirectoryName(path)!); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    internal async Task InstallAsync(IProgress<int> progress, Func<bool> canInstall, CancellationToken stop)
    {
        await DownloadAsync(progress, path =>
        {
            if (!canInstall()) throw new InvalidOperationException();
            var installer = Process.Start(new ProcessStartInfo(path)
            {
                UseShellExecute = true, Verb = "runas", WorkingDirectory = Environment.SystemDirectory
            }) ?? throw new IOException();
            _ = CleanupInstaller(installer, path);
        }, stop);
    }

    private static async Task CleanupInstaller(Process installer, string path)
    {
        using (installer)
        {
            try { await installer.WaitForExitAsync().ConfigureAwait(false); }
            catch (Exception e) when (e is Win32Exception or InvalidOperationException) { return; }
        }
        InstallerRelease.Cleanup(path);
    }
}

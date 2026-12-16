using DesktopController;
using System.Security.Cryptography;

internal static class ReleaseChecks
{
    internal static async Task Run(bool online)
    {
        static void Check(bool ok)
        {
            if (!ok) throw new Exception("Release check failed");
        }
        static ProjectRelease Item(string version, bool preview = false) => new("v" + version, false, preview,
            [new ReleaseAsset($"DesktopController-{version}-x64.exe", 4, "sha256:" + new string('0', 64))]);

        ProjectRelease[] releases = [Item("0.1.4", true), Item("0.1.2"), Item("0.1.7") with { Draft = true },
            Item("0.1.9-dev"), Item("0.1.9-dev-winlogon"), Item("0.1.9-test.DeV.2"),
            Item("0.1.5") with { Assets = [] }, Item("0.1.8") with { Tag = "../bad" }];
        Check(InstallerRelease.Select(releases, "0.1.3") is { Version: "0.1.4", Preview: true });
        Check(InstallerRelease.Select(releases, "0.1.4") == null);
        Check(InstallerRelease.Select(releases, "1.0.0") == null);
        Check(InstallerRelease.Compare("0.1.3-alpha.10", "0.1.3-alpha.2") > 0);
        Check(InstallerRelease.Compare("0.1.3", "0.1.3-rc.1") > 0);
        Check(InstallerRelease.Compare("0.1.10", "0.1.9") > 0);
        Check(InstallerRelease.Compare("0.2.0-beta", "0.1.9") > 0);

        var progress = new Progress<int>();
        foreach (var size in new[] { 3, 4, 5 })
        {
            using var input = new MemoryStream([1, 2, 3, 4]);
            using var output = new MemoryStream();
            try
            {
                await InstallerRelease.CopyAsync(input, output, size, progress, default);
                Check(size == 4 && output.Length == 4);
            }
            catch (InvalidDataException) when (size != 4) { Check(input.Position == 4); }
        }
        var sample = Path.GetTempFileName();
        try
        {
            await File.WriteAllTextAsync(sample, "incorrect digest");
            bool launched = false;
            try
            {
                await InstallerRelease.VerifyAndLaunchAsync(sample, new string('0', 64), _ => launched = true, default);
                throw new Exception("Invalid download accepted");
            }
            catch (InvalidDataException) { Check(!launched); }
        }
        finally { File.Delete(sample); }

        if (online)
        {
            var latest = await InstallerRelease.FindAsync("0.0.0", default) ?? throw new Exception("No release");
            Console.WriteLine($"GitHub: {latest.Tag} · prerelease={latest.Preview}");
            string? verified = null;
            // Do not execute anything in this test.
            await latest.DownloadAsync(progress, file => verified = file, default);
            try
            {
                Check(verified != null && File.Exists(verified));
                using var input = File.OpenRead(verified!);
                var hash = Convert.ToHexString(SHA256.HashData(input));
                Check(string.Equals(latest.Asset.Digest, "sha256:" + hash, StringComparison.OrdinalIgnoreCase));
                Console.WriteLine($"Verified {input.Length} bytes · {hash}");
            }
            finally { if (verified != null) InstallerRelease.Cleanup(verified); }
        }
        Console.WriteLine("PASS");
    }
}

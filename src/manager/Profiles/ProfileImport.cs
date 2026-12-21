using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;

namespace PadPal;

internal static class ProfileImport
{
    internal static async Task<(AppliedProfile Profile, bool Partial)> Read(string helper, string path, string current)
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var stop = limit.Token;
        await using var file = File.OpenRead(path);
        if (file.Length is <= 0 or > 256 * 1024) throw new InvalidDataException();
        byte[] source = new byte[file.Length];
        await file.ReadExactlyAsync(source, stop);
        var draft = Encoding.UTF8.GetBytes(current);
        using var process = Process.Start(new ProcessStartInfo(helper, "--import-profile")
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true,
            RedirectStandardOutput = true, StandardOutputEncoding = Encoding.UTF8,
            WorkingDirectory = AppContext.BaseDirectory
        }) ?? throw new IOException();
        try
        {
            var output = process.StandardOutput.ReadToEndAsync(stop);
            await using (var input = process.StandardInput.BaseStream)
            {
                await input.WriteAsync(BitConverter.GetBytes(draft.Length), stop);
                await input.WriteAsync(draft, stop);
                await input.WriteAsync(source, stop);
            }
            await process.WaitForExitAsync(stop);
            if (process.ExitCode != 0) throw new InvalidDataException();
            using var result = JsonDocument.Parse(await output);
            return (AppliedProfile.Parse(result.RootElement.GetProperty("profile")),
                result.RootElement.GetProperty("partial").GetBoolean());
        }
        finally
        {
            if (!process.HasExited) process.Kill();
        }
    }
}

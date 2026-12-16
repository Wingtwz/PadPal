using System.Diagnostics;
using System.IO;
using System.Security.Cryptography;
using System.Text.Json;

namespace DesktopController;

internal sealed record LocalSettings(string Theme = "Salvia", bool CustomFont = true, bool CustomSdl = false, string Language = "es",
    bool AutoCheckUpdates = true)
{
    // Only publish display flags. The service must not load files from a user's preferences.
    internal int KeyboardFlags => (Theme switch { "Lavanda" => 1, "Arena" => 2, "Grafito" => 3, _ => 0 })
        | (CustomFont ? 0 : 4) | (Language == "en" ? 8 : 0);

    internal void PublishKeyboard()
    {
        using var key = Microsoft.Win32.Registry.CurrentUser.CreateSubKey(@"Software\DesktopController");
        if (key.GetValue("KeyboardV1") is not int flags || flags != KeyboardFlags)
            key.SetValue("KeyboardV1", KeyboardFlags, Microsoft.Win32.RegistryValueKind.DWord);
    }

    internal static string FileName => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData,
        Environment.SpecialFolderOption.DoNotVerify), "DesktopController", "Preferences.json");

    internal static LocalSettings Load(string path, out string? warning)
    {
        warning = null;
        try
        {
            if (!File.Exists(path)) return new();
            if (new FileInfo(path).Length > 65536) throw new InvalidDataException();
            using var json = JsonDocument.Parse(File.ReadAllText(path));
            var settings = json.RootElement.Deserialize<LocalSettings>() ?? throw new InvalidDataException();
            // Older preferences stored the source path. Only retain whether a custom copy was installed.
            if (!json.RootElement.TryGetProperty(nameof(CustomSdl), out _) &&
                json.RootElement.TryGetProperty("SdlPath", out var legacy) && legacy.ValueKind == JsonValueKind.String)
                return settings with { CustomSdl = true };
            return settings;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException or InvalidDataException)
        {
            warning = T("No se pudieron leer las preferencias. Se utilizan los valores predeterminados.");
            return new();
        }
    }

    internal void Save(string path)
    {
        if (!Path.IsPathFullyQualified(path)) throw new IOException(T("No se encontró la carpeta de usuario."));
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        string temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            using (var stream = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                JsonSerializer.Serialize(stream, this);
                stream.Flush(true);
            }
            File.Move(temporary, path, true);
        }
        finally { File.Delete(temporary); }
    }
}

internal sealed record SdlCheck(string FileName, string Version, string Hash)
{
    internal static string Helper => Path.Combine(AppContext.BaseDirectory, "desktop-controller-agent.exe");
    internal static string Bundled => Path.Combine(AppContext.BaseDirectory, "SDL", "SDL3.dll");

    internal static async Task<SdlCheck> Inspect(string path, CancellationToken stop)
    {
        if (!Path.IsPathFullyQualified(path) || path.StartsWith(@"\\") ||
            !string.Equals(Path.GetFileName(path), "SDL3.dll", StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException(T("Selecciona SDL3.dll en una unidad local."));
        if (!File.Exists(path)) throw new FileNotFoundException(T("No se encuentra SDL3.dll en la ruta elegida."));
        if (!File.Exists(Helper)) throw new FileNotFoundException(T("Falta el ejecutable del agente junto al configurador."));
        using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 81920, true);
        if (file.Length > 128 * 1024 * 1024) throw new InvalidDataException(T("La DLL supera los 128 MiB."));
        using (var reader = new BinaryReader(file, System.Text.Encoding.UTF8, true))
        {
            if (file.Length < 64 || reader.ReadUInt16() != 0x5a4d) throw new InvalidDataException(T("El archivo no es una DLL de Windows."));
            file.Position = 60;
            file.Position = reader.ReadUInt32();
            if (file.Position > file.Length - 24 || reader.ReadUInt32() != 0x4550 || reader.ReadUInt16() != 0x8664)
                throw new InvalidDataException(T("Se necesita una biblioteca de Windows x64."));
            file.Position += 16;
            if ((reader.ReadUInt16() & 0x2000) == 0) throw new InvalidDataException(T("El archivo no es una DLL."));
        }
        file.Position = 0;
        var hash = Convert.ToHexString(await SHA256.HashDataAsync(file, stop));
        if (string.Equals(path, Bundled, StringComparison.OrdinalIgnoreCase))
        {
            using var manifest = typeof(SdlCheck).Assembly.GetManifestResourceStream("DesktopController.SDL3.json")!;
            using var json = JsonDocument.Parse(manifest);
            if (hash != json.RootElement.GetProperty("dllSha256").GetString())
                throw new InvalidDataException(T("La SDL incluida ha cambiado. Reinstala la aplicación o selecciona otra DLL."));
        }
        var info = new ProcessStartInfo(Helper)
        {
            CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = System.Text.Encoding.UTF8, StandardErrorEncoding = System.Text.Encoding.UTF8,
            WorkingDirectory = AppContext.BaseDirectory
        };
        info.ArgumentList.Add("--check-sdl");
        info.ArgumentList.Add(path);
        using var probe = Process.Start(info) ?? throw new IOException(T("No se pudo iniciar el diagnóstico."));
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(stop);
        timeout.CancelAfter(TimeSpan.FromSeconds(10));
        var output = probe.StandardOutput.ReadToEndAsync(timeout.Token);
        var errors = probe.StandardError.ReadToEndAsync(timeout.Token);
        try { await probe.WaitForExitAsync(timeout.Token); }
        catch (OperationCanceledException)
        {
            if (!probe.HasExited) probe.Kill();
            throw new IOException(T("SDL no respondió a tiempo."));
        }
        string version = (await output).Split(" | ")[0].Trim();
        string error = (await errors).Trim();
        if (probe.ExitCode != 0 || !version.StartsWith("SDL 3.", StringComparison.Ordinal))
            throw new InvalidDataException(T("SDL incompatible o con dependencias ausentes. ") + error[..Math.Min(error.Length, 280)]);
        return new(path, version, hash);
    }
}

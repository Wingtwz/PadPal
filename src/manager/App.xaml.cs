using System.Diagnostics;
using System.IO;

namespace DesktopController;

public partial class App : System.Windows.Application
{
    #if DEV
    internal const bool IsDev = true;
    #else
    internal const bool IsDev = false;
    #endif

    [System.Runtime.InteropServices.DllImport("shell32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, ExactSpelling = true)]
    private static extern int SetCurrentProcessExplicitAppUserModelID(string appId);

    protected override async void OnStartup(System.Windows.StartupEventArgs e)
    {
        // Keep the running window independent of the static Start menu shortcut icon.
        SetCurrentProcessExplicitAppUserModelID("DesktopController.Configurator");
        base.OnStartup(e);
        if (e.Args is ["--check-updates"])
        {
            ShutdownMode = System.Windows.ShutdownMode.OnExplicitShutdown;
            try { await UpdatePrompt.CheckAsync(); }
            finally { Shutdown(); }
            return;
        }
        if (e.Args is not ["--resident-editor"])
        {
            try
            {
                if (DesktopController.MainWindow.StartupMode is 2 or 3 && File.Exists(SdlCheck.Helper))
                {
                    using var start = Process.Start(new ProcessStartInfo(SdlCheck.Helper, "--start-installed")
                    {
                        UseShellExecute = false, CreateNoWindow = true,
                        WorkingDirectory = AppContext.BaseDirectory
                    });
                    if (start != null) await start.WaitForExitAsync();
                }
                bool started = await Task.Run(async () =>
                {
                    using var client = new AgentClient();
                    return await client.OpenEditor(CancellationToken.None);
                });
                if (started) { Shutdown(); return; }
            }
            catch (Exception)
            {
                // Keep offline preview and the normal connection diagnostics.
            }
        }
        new MainWindow().Show();
    }
}

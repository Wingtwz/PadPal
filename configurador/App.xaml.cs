namespace DesktopController;

public partial class App : System.Windows.Application
{
    protected override async void OnStartup(System.Windows.StartupEventArgs e)
    {
        base.OnStartup(e);
        if (e.Args is not ["--resident-editor"])
        {
            try
            {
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

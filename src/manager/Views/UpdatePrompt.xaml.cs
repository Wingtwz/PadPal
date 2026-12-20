using System.ComponentModel;
using System.IO;
using System.Net.Http;
using System.Runtime.InteropServices;
using System.Windows;

namespace DesktopController;

public partial class UpdatePrompt : Window
{
    private readonly InstallerRelease release;
    private CancellationTokenSource? download;
    private static readonly StartupUpdates Updates = new(LocalSettings.FileName);
    internal const string BusyMarker = @"Local\DesktopController.EditorBusy";

    [DllImport("shell32.dll")]
    private static extern int SHQueryUserNotificationState(out int state);

    private static bool CanInstall()
    {
        try
        {
            if (!EventWaitHandle.TryOpenExisting(BusyMarker, out var marker)) return true;
            marker.Dispose();
            return false;
        }
        catch (WaitHandleCannotBeOpenedException) { return false; }
    }

    internal static async Task CheckAsync()
    {
        try
        {
            using var single = new Mutex(false, @"Local\DesktopController.UpdatePrompt", out bool first);
            if (!first) return;
            var found = await Updates.FindAsync(App.IsDev, MainWindow.CurrentVersion, InstallerRelease.FindAsync);
            if (found == null) return;

            // Focus may have changed since the agent started the request.
            while (SHQueryUserNotificationState(out int state) == 0 && state is 1 or 2 or 3 or 4)
                await Task.Delay(TimeSpan.FromSeconds(3));

            var settings = LocalSettings.Load(LocalSettings.FileName, out _);
            if (!settings.AutoCheckUpdates) return;
            English = settings.Language == "en";
            new UpdatePrompt(found, settings).ShowDialog();
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or WaitHandleCannotBeOpenedException)
        {
            // An unavailable session should never produce a startup error dialog.
        }
    }

    internal UpdatePrompt(InstallerRelease release, LocalSettings settings)
    {
        this.release = release;
        InitializeComponent();
        MainWindow.StyleDialog(this, settings);
        Heading.Text = T("An update is available");
        CurrentLabel.Text = T("Current version");
        Current.Text = MainWindow.CurrentVersion;
        NewLabel.Text = T("New version");
        Latest.Text = release.Version + (release.Preview ? T(" · Prerelease") : "");
        Notes.Content = T("Release notes") + " ↗";
        Skip.Content = T("Skip this version");
        Later.Content = T("Not now");
        Install.Content = T("Update");
        Loaded += (_, _) => Later.Focus();
        Closing += (_, args) =>
        {
            if (download == null) return;
            args.Cancel = true;
            download.Cancel();
        };
    }

    private void Message(string text)
    {
        Status.Text = text;
        Status.Visibility = Visibility.Visible;
    }

    private void Ignore(object sender, RoutedEventArgs e)
    {
        try { Updates.Skip(release.Version); Close(); }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            Message(T("Could not save your preference."));
        }
    }

    private void OpenNotes(object sender, RoutedEventArgs e)
    {
        try { release.OpenNotes(); }
        catch (Win32Exception) { Message(T("Could not open the release notes.")); }
    }

    private async void Update(object sender, RoutedEventArgs e)
    {
        if (download != null) return;
        using var source = new CancellationTokenSource();
        download = source;
        Install.IsEnabled = Skip.IsEnabled = false;
        Later.Content = T("Cancel");
        Progress.Visibility = Visibility.Visible;
        Progress.Value = 0;
        Message(T("Downloading…"));
        bool done = false;
        try
        {
            if (!CanInstall()) throw new InvalidOperationException();
            await release.InstallAsync(new Progress<int>(value =>
            {
                if (download != source) return;
                Progress.Value = value;
                Message($"{T("Downloading…")} {value} %");
            }), CanInstall, source.Token);
            done = true;
        }
        catch (InvalidOperationException) { Message(T("Save or discard your changes before installing.")); }
        catch (Win32Exception error) when (error.NativeErrorCode == 1223) { Message(T("Installation cancelled.")); }
        catch (InvalidDataException) { Message(T("Could not verify the installer.")); }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or HttpRequestException
            or Win32Exception or OperationCanceledException)
        {
            Message(T("Could not download or open the installer."));
        }
        finally
        {
            download = null;
            Install.IsEnabled = Skip.IsEnabled = true;
            Progress.Visibility = Visibility.Collapsed;
            Later.Content = T("Not now");
            if (done || source.IsCancellationRequested) Close();
        }
    }
}
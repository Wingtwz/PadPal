using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;

namespace DesktopController;

public partial class MainWindow
{
    private static readonly string CurrentVersion =
        FileVersionInfo.GetVersionInfo(typeof(MainWindow).Assembly.Location).ProductVersion!;
    private InstallerRelease? availableUpdate;
    private bool checkingUpdates;
    private int? downloadPercent;
    private string? updateMessage;
    private ContentControl? updatePanel;

    private UIElement UpdateCard()
    {
        updatePanel = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch };
        RenderUpdates();
        return updatePanel;
    }

    private void RenderUpdates()
    {
        if (updatePanel == null) return;
        var busy = checkingUpdates || downloadPercent != null;
        string action = checkingUpdates ? T("Buscando…") :
            downloadPercent is int percent ? $"{T("Descargando…")} {percent} %" :
            availableUpdate == null ? T("Buscar actualizaciones") : T("Descargar e instalar");
        var button = CommandButton(action, RunUpdate, !App.IsDev && !busy);
        var hint = App.IsDev ? T("Búsqueda desactivada en desarrollo.") :
            updateMessage != null ? T(updateMessage) :
            availableUpdate is { } release ? $"{T("Disponible")} {release.Version}" +
                (release.Preview ? T(" · Preliminar") : "") : T("Incluye versiones preliminares.");
        var row = Row($"{T("Versión actual")} {CurrentVersion}", button, hint);
        var content = new StackPanel();
        content.Children.Add(row);
        if (downloadPercent is int value)
        {
            var bar = new ProgressBar { Height = 5, Value = value, Margin = new Thickness(0, 12, 0, 0) };
            bar.SetResourceReference(ProgressBar.ForegroundProperty, "Accent");
            content.Children.Add(bar);
        }
        var card = Card(T("Actualizaciones"), content);
        if (availableUpdate != null)
        {
            card.SetResourceReference(Border.BorderBrushProperty, "Accent");
            button.SetResourceReference(Button.BackgroundProperty, "Accent");
            button.SetResourceReference(Button.ForegroundProperty, "On");
        }
        updatePanel.Content = card;
    }

    private async void RunUpdate()
    {
        if (App.IsDev || checkingUpdates || downloadPercent != null) return;
        var stop = lifetime.Token;
        updateMessage = null;
        try
        {
            if (availableUpdate == null)
            {
                checkingUpdates = true;
                RenderUpdates();
                availableUpdate = await InstallerRelease.FindAsync(CurrentVersion, stop);
                if (availableUpdate == null) updateMessage = "Ya tienes la última versión.";
                return;
            }

            if (draft?.Dirty == true || saving || managing)
            {
                updateMessage = "Guarda o descarta los cambios antes de instalar.";
                return;
            }
            downloadPercent = 0;
            RenderUpdates();
            var progress = new Progress<int>(value =>
            {
                if (downloadPercent == null || stop.IsCancellationRequested) return;
                downloadPercent = value;
                RenderUpdates();
            });
            await availableUpdate.DownloadAsync(progress, path =>
            {
                if (draft?.Dirty == true || saving || managing) throw new InvalidOperationException();
                var installer = Process.Start(new ProcessStartInfo(path)
                {
                    UseShellExecute = true, Verb = "runas", WorkingDirectory = Environment.SystemDirectory
                }) ?? throw new IOException();
                _ = CleanupInstaller(installer, path);
            }, stop);
            updateMessage = "Instalador iniciado.";
            availableUpdate = null;
        }
        catch (Win32Exception e) when (e.NativeErrorCode == 1223) { updateMessage = "Instalación cancelada."; }
        catch (InvalidDataException) { updateMessage = "No se pudo verificar el instalador."; availableUpdate = null; }
        catch (InvalidOperationException) { updateMessage = "Guarda o descarta los cambios antes de instalar."; }
        catch (Exception e) when (e is HttpRequestException or JsonException or IOException or
            UnauthorizedAccessException or Win32Exception or OperationCanceledException)
        {
            updateMessage = checkingUpdates ? "No se pudo consultar GitHub. Vuelve a intentarlo." :
                "No se pudo descargar o abrir el instalador.";
        }
        finally
        {
            checkingUpdates = false;
            downloadPercent = null;
            if (!stop.IsCancellationRequested) RenderUpdates();
        }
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

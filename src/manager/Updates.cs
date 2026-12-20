using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;

namespace DesktopController;

public partial class MainWindow
{
    internal static readonly string CurrentVersion =
        FileVersionInfo.GetVersionInfo(typeof(MainWindow).Assembly.Location).ProductVersion!;
    private InstallerRelease? availableUpdate;
    private bool checkingUpdates;
    private int? downloadPercent;
    private string? updateMessage;
    private ContentControl? updatePanel;

    private EventWaitHandle? busyMarker;

    // Mirror the manual install guard for the independent startup prompt.
    private void UpdateInstallGuard()
    {
        if (lifetime.IsCancellationRequested || App.IsDev) return;
        if (draft?.Dirty == true || saving || managing || downloadPercent != null)
        {
            try { busyMarker ??= new(false, EventResetMode.ManualReset, UpdatePrompt.BusyMarker); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException or WaitHandleCannotBeOpenedException) { }
        }
        else
        {
            busyMarker?.Dispose();
            busyMarker = null;
        }
    }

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
        var hint = Label("", 13, false, true);
        if (!App.IsDev && updateMessage == null && availableUpdate is { } release)
        {
            var text = $"{T("Disponible")} {release.Version}" + (release.Preview ? T(" · Preliminar") : "");
            var link = new Hyperlink(new Run(text)) { NavigateUri = release.NotesUrl, ToolTip = T("Ver novedades") };
            link.SetResourceReference(Hyperlink.ForegroundProperty, "Accent");
            link.RequestNavigate += (_, e) =>
            {
                e.Handled = true;
                try { release.OpenNotes(); }
                catch (Win32Exception)
                {
                    updateMessage = "No se pudieron abrir las novedades.";
                    RenderUpdates();
                }
            };
            hint.Inlines.Add(link);
        }
        else
        {
            hint.Text = App.IsDev ? T("Búsqueda desactivada en desarrollo.") :
                T(updateMessage ?? "Incluye versiones preliminares.");
        }
        var row = RowWithHint($"{T("Versión actual")} {CurrentVersion}", button, hint);
        var content = new StackPanel();
        content.Children.Add(row);
        var automatic = T("Buscar actualizaciones al iniciar");
        var automaticRow = Row(automatic, Setting(automatic, !App.IsDev && preferences.AutoCheckUpdates,
            App.IsDev ? null : enabled => SavePreferences(preferences with { AutoCheckUpdates = enabled })));
        automaticRow.Margin = new Thickness(0, 14, 0, 0);
        content.Children.Add(automaticRow);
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
            UpdateInstallGuard();
            RenderUpdates();
            var progress = new Progress<int>(value =>
            {
                if (downloadPercent == null || stop.IsCancellationRequested) return;
                downloadPercent = value;
                RenderUpdates();
            });
            await availableUpdate.InstallAsync(progress, () => draft?.Dirty != true && !saving && !managing, stop);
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
            UpdateInstallGuard();
            if (!stop.IsCancellationRequested) RenderUpdates();
        }
    }
}

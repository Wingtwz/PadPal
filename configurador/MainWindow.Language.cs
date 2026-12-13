namespace DesktopController;

public partial class MainWindow
{
    private bool restoreLanguageFocus;

    private void SetLanguage()
    {
        English = preferences.Language == "en";
        Titles = SectionTitles();
        Language = System.Windows.Markup.XmlLanguage.GetLanguage(English ? "en-US" : "es-ES");
        UndoButton.Content = T("↶ Deshacer");
        RedoButton.Content = T("↷ Rehacer");
        ValidateButton.Content = T("Validar");
        ValidateButton.ToolTip = T("Comprobar el borrador sin aplicarlo");
        ApplyButton.Content = T("Guardar y aplicar");
        ApplyButton.ToolTip = T("Ctrl + S · Guardar y aplicar sin reiniciar");
        if (agent != null || lastConnectionError != null)
        {
            RenderAgent(agent, lastConnectionError ?? "", true);
            return;
        }
        AgentBadge.Text = T("Conectando…");
        AgentState.Text = T("Buscando agente");
        DeviceState.Text = T("Sin conexión");
        DeviceState.ToolTip = DeviceState.Text;
        SetConnection("Connecting", T("Conectando con el agente…"));
    }
}

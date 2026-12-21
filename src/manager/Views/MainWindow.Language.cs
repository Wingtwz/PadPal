namespace PadPal;

public partial class MainWindow
{
    private bool restoreLanguageFocus;

    private void SetLanguage()
    {
        English = preferences.Language == "en";
        UpdateCaption();
        Titles = SectionTitles();
        Language = System.Windows.Markup.XmlLanguage.GetLanguage(English ? "en-US" : "es-ES");
        UndoButton.Content = T("↶ Undo");
        RedoButton.Content = T("↷ Redo");
        DiscardButton.Content = Conflict ? T("Reload") : T("Discard");
        ValidateButton.Content = T("Validate");
        ValidateButton.ToolTip = T("Check draft without applying");
        ApplyButton.Content = T("Save and apply");
        ApplyButton.ToolTip = T("Ctrl + S · Save and apply without restarting");
        if (agent != null || lastConnectionError != null)
        {
            RenderAgent(agent, lastConnectionError ?? "", true);
            return;
        }
        AgentBadge.Text = T("Connecting…");
        AgentState.Text = T("Looking for agent");
        DeviceState.Text = T("Offline");
        DeviceState.ToolTip = DeviceState.Text;
        SetConnection("Connecting", T("Connecting to agent…"));
    }
}

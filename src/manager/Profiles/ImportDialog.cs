using System.ComponentModel;
using System.IO;
using System.Text.Json;
using Microsoft.Win32;

namespace PadPal;

public partial class MainWindow
{
    private async void ImportProfile()
    {
        string title = T("Import profile");
        if (!Editable || agent?.Apply != true || Conflict)
        {
            Prompt(title, T("Connect the authorized editor before importing a profile."), ["Close"]);
            return;
        }
        var picker = new OpenFileDialog { Filter = T("JSON profile|*.json"), Title = title, CheckFileExists = true };
        if (picker.ShowDialog(this) != true) return;
        var before = draft?.Current;
        if (before == null) return;
        try
        {
            var (profile, partial) = await ProfileImport.Read(SdlCheck.Helper, picker.FileName, before.Json);
            if (!Editable || agent?.Apply != true || Conflict || draft?.Current != before)
            {
                Prompt(title, T("The draft changed. Try importing again."), ["Close"]);
                return;
            }
            Change(d => d.Replace(profile));
            if (draft.Current == before) Prompt(title, T("No changes to import."), ["Close"]);
            else Feedback.Text = partial ? T("Valid settings imported. Review the draft before saving.")
                : T("Profile imported. Review the draft before saving.");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or Win32Exception
            or JsonException or InvalidOperationException or OperationCanceledException or InvalidDataException)
        {
            Prompt(title, T("Could not import the profile. Choose a JSON file with compatible settings (up to 256 KiB)."), ["Close"]);
        }
    }
}

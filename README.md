# PadPal

**English** · [Español](README.es.md)

Control the Windows desktop with your gamepad. Move the pointer, click, scroll and open the on-screen keyboard. The **Shift** layer keeps your shortcuts available even while you’re gaming. For example, hold **Guide** and press **A** to pause or resume your music.

![Desktop layer with the default gamepad controls and A set to hold Enter](docs/screenshots/desktop-en.png)

## Get started

1. Download the Windows x64 installer (`PadPal-<version>-x64.exe`) from [Releases](https://github.com/Wingtwz/PadPal/releases).
2. Run the installer and approve the Windows administrator prompt.
3. Connect your gamepad and open **PadPal** from the Start menu. Move the left stick to try it out.

To use your gamepad at the sign-in screen, enable **General → Start with Windows**.

![General settings for startup, full-screen behavior, updates, appearance and language](docs/screenshots/general-en.png)

## Default controls

| Gamepad | Action |
| --- | --- |
| Left stick | Move the pointer |
| Press the left stick | Open the on-screen keyboard |
| Right stick | Scroll |
| RT / LT | Left-click / right-click |
| D-pad | Arrow keys |
| A / B | Enter / Escape |
| Hold Guide and press A | Play or pause media |

Hold **Select + Start** (**View + Menu** on Xbox One and Series) for 0.7 seconds to pause or resume the **Desktop** layer. The **Shift** shortcuts still work while Desktop is paused. By default, PadPal also pauses Desktop when it detects a full-screen application.

![Shift layer with Guide as the modifier and A mapped to Play / Pause](docs/screenshots/shift-en.png)

## Customize your controls

To set the **Shift** modifier, open the modifier dialog, press an unassigned button on your gamepad and select **OK**. Hold that button to use the layer.

Open **Desktop** or **Shift**, select a control on the gamepad diagram or under **Additional controls** and choose an action. Select **Save and apply** or press **Ctrl + S**.

PadPal shows a matching diagram for supported Xbox, Nintendo Switch Pro, DualShock 4 and DualSense controllers. Other gamepads use a generic diagram. Assignments follow button positions. For example, the bottom button is **A** on Xbox, **B** on Switch Pro and **×** on PlayStation controllers.

To identify an extra button, open **Gamepad** and press it to see which label lights up. In **Desktop** and **Shift**, look under **Additional controls** to see what each button does. Hover over a button to read the full action.

To temporarily turn either layer on or off, right-click the PadPal icon in the system tray and choose **Desktop layer** or **Shift layer**. If you prefer to use the tray for Desktop, choose **Remove shortcut** in the **Desktop shortcut** dialog.

### Customize controls for one gamepad

PadPal uses the first active gamepad until it disconnects, then selects the next available one. Save your changes before switching gamepads. Switching configurations discards unsaved edits.

1. Make sure the gamepad you want to customize is active, then open **Desktop** or **Shift**.
2. Turn on **Custom settings**. The first time, PadPal copies the saved defaults for both layers. If a shortcut uses a button your gamepad lacks, choose another shortcut or remove it.
3. Adjust the controls and select **Save and apply**. For example, you can use Capture for Shift on one gamepad and Guide on another.

Turn off **Custom settings** to use or edit the shared defaults. Turn it back on to restore your saved controls. You can also edit the defaults with no gamepad connected. Full-screen and app-specific pause settings apply to all gamepads.

If PadPal recognizes two gamepads as the same device, they share custom settings. If you switch between wired and wireless connections, you may need to set up the same gamepad twice.

### Import and repair

Choose **General → Advanced → Import profile** and select a JSON file up to 256 KiB. A complete profile replaces the defaults and global settings. A partial profile updates only the valid settings it contains.

Importing replaces all custom settings for each gamepad in the file. Other gamepads keep their settings. You can undo the import before saving.

Use **Repair profile** only if you trust the saved file. PadPal replaces the file without keeping a backup. It keeps valid settings and restores defaults for the rest. If PadPal cannot read the file, it restores the entire default profile.

[Changelog](CHANGELOG.md)

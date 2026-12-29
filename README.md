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

Hold **Back + Start** for 0.7 seconds to pause or resume the **Desktop** layer. The **Shift** shortcuts still work while Desktop is paused. By default, PadPal also pauses Desktop when it detects a full-screen application.

![Shift layer with Guide as the modifier and A mapped to Play / Pause](docs/screenshots/shift-en.png)

## Customize your controls

To set the **Shift** modifier, open the modifier dialog, press an unassigned button on your gamepad and select **OK**. Hold that button to use the layer.

Open **Desktop** or **Shift**, select a control on the gamepad diagram or under **Additional controls** and choose an action. Select **Save and apply** or press **Ctrl + S**.

PadPal shows a matching diagram for recognized Xbox 360, Xbox One, Xbox Series X|S, Nintendo Switch Pro, DualShock 4 and DualSense controllers. Bindings follow button positions, so an action assigned to the bottom button appears on A on Xbox 360, Xbox One and Xbox Series X|S, B on Switch Pro and × on DualShock 4 and DualSense. Other controllers and connections that hide the model use a generic diagram that matches the selected theme.

When your controller reports L4, R4, L5 or R5, they appear under **Additional controls** below the diagram. Their physical positions vary by controller. Press a button in **Gamepad** to see which label lights up.

In **Desktop** and **Shift**, each assigned additional button has a tinted background and shows its action for that layer underneath. Hover over the button to read the full action if the text is cut off.

In **Gamepad**, the controller name includes the input API when available. `DirectInput?` indicates a probable match based on the device path and SDL identifier.

To turn either layer on or off temporarily, right-click the PadPal icon in the system tray and select **Desktop layer** or **Shift layer**. This leaves your saved profile unchanged.

Choose **General → Advanced → Import profile** to open a JSON file up to 256 KiB. A complete profile replaces your draft. Partial imports apply valid settings and keep current values for the rest. You can undo the import before saving.

Use **Repair profile** only if you trust the saved file. PadPal recovers valid settings, fills in defaults and replaces the file without keeping a backup. If the JSON cannot be parsed, PadPal uses the default profile.

[Changelog](CHANGELOG.md)

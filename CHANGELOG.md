# Changelog

## [Unreleased]

## [0.3.1] - 2027-01-02

### Fixed

- On the on-screen keyboard, holding the selected key, space or backspace now repeats at the Windows keyboard rate. Moving the selection stops the selected key from repeating.
- In **Hold** mode, typing, navigation and volume keys now repeat at the delay and speed set in Windows. Mute and playback controls still act once per press.
- Action labels in Desktop and Shift are easier to match to gamepad controls, with fewer crossing lines even when many actions are assigned.

## [0.3.0] - 2026-12-30

### Added

- Use **Custom settings** to personalize Desktop and Shift controls for a specific gamepad without changing the shared defaults.

### Changed

- **About** groups app and agent details alongside licenses and components. Find technical diagnostics in **General → Advanced**.
- Select or restore the SDL3 library in **General → Advanced**.
- Pause or resume Desktop and Shift from the system tray. The layer switches have been removed. Set Desktop startup behavior in **General**. Shift now works whenever a modifier is assigned, even if previously disabled.
- Choose a single Shift modifier by pressing it on your gamepad. Keyboard keys no longer activate Shift and PadPal no longer blocks them. If your profile used two buttons, the first now activates Shift and you can reassign the second.
- PadPal now shows the button layout and labels of supported gamepads. The redesigned generic diagram adapts to your theme.
- **Additional controls** now lists all detected extra buttons and shows their assigned actions in Desktop and Shift.

### Fixed

- A missing stick or Desktop shortcut button no longer prevents PadPal from using the rest of the gamepad.

## [0.2.2] - 2026-12-23

### Added

- Gamepad shows the input API next to each controller name. A question mark indicates a likely DirectInput match.

### Fixed

- Fixed an issue that could prevent games and other applications using DirectInput 8 from starting while PadPal was running. DirectInput gamepads remain available on the Windows sign-in screen and briefly reconnect at sign-in.

## [0.2.1] - 2026-12-22

### Added

- Choose up to five keys for a Desktop or Shift binding by clicking the visual keyboard or pressing the keys together. The picker follows the active Windows keyboard layout and lets you switch between ISO and ANSI.
- Set an optional keyboard key as an alternative Shift modifier in **General → Advanced**.

### Changed

- Media and browser controls are now under **Keyboard → Additional keys**. Existing bindings keep working. Choose **Open virtual keyboard** to bring up the on-screen keyboard.

### Fixed

- If the custom SDL folder’s permissions change unexpectedly, PadPal now warns you and lets you select a trusted DLL or restore the bundled SDL from the manager.

## [0.2.0] - 2026-12-21

### Added

- Toggle the Desktop and Shift layers independently from the system tray without changing the saved profile.
- Choose one or two buttons for the Desktop shortcut and set how long to hold them.
- Check for updates at startup, read release notes and verify downloaded installers before running them.
- Repair an installation or reinstall a different version, with the option to keep the profile when uninstalling.

### Changed

- Moved the shared profile to `%ProgramData%\PadPal\Profiles`. Preferences remain per user.
- Integrated the window controls into the manager's title bar and moved the agent and SDL versions to the bottom right of the status bar. Both bars now use a darker shade of the selected theme.
- The on-screen keyboard now supports eight-way navigation without returning the stick to the center between moves.
- The default Desktop shortcut now takes 700 ms to trigger. Distinct vibration patterns indicate whether the layer is on or off.
- In the default profile, Y now opens the Windows task switcher with Ctrl + Alt + Tab on both layers.

### Fixed

- Mouse buttons now stay down while you hold the mapped control, so you can drag items and select text with the stick.
- PadPal now starts with its built-in profile when the saved profile is missing, invalid or unsafe. Use **General → Repair profile** to restore saving without moving the data folder.
- **General → Advanced → Import profile** opens a JSON profile as an undoable draft. Partial imports keep existing values for invalid settings. Repair now recovers valid settings before replacing the old file and keeps the read-only editor open.
- Restored gamepad navigation and vibration on the lock screen and reduced duplicate input during sign-in and PIN entry.
- Kept the pointer and scrolling available in Shift when Desktop is paused or disabled.
- Kept the gamepad responsive while the system tray menu is open.
- Fixed service registration when a different administrator approves installation for a standard user.
- The service now retries after an unexpected agent exit and respects **Stop PadPal**.
- The manager now reports the SDL library the agent actually loaded, even after switching users or resetting preferences.

## [0.1.2] - 2026-12-14

### Changed

- On the on-screen keyboard, X now deletes the previous character and B inserts a space. The legend shows which stick moves the keyboard.

### Fixed

- Prevented the A button from also activating items in Windows Start or Search while typing with the on-screen keyboard.

## [0.1.1] - 2026-12-14

### Added

- Control the Windows desktop with a gamepad, including pointer movement, high-resolution scrolling and an on-screen keyboard.
- Customize Desktop and Shift actions on a gamepad diagram and pause Desktop automatically in full-screen applications.
- Start with Windows to use the gamepad on the lock screen, at sign-in and on UAC prompts.
- Install PadPal with a bundled SDL library and apply updates manually.

## [0.1.0] - 2026-12-07

### Added

- Added initial PadPal implementation with basic features.

[Unreleased]: https://github.com/Wingtwz/PadPal/compare/v0.3.1...HEAD
[0.3.1]: https://github.com/Wingtwz/PadPal/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/Wingtwz/PadPal/compare/v0.2.2...v0.3.0
[0.2.2]: https://github.com/Wingtwz/PadPal/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/Wingtwz/PadPal/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/Wingtwz/PadPal/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/Wingtwz/PadPal/compare/5a34cec45f56b426d2db7ff5828262a6deeae51c...f8b4628bd0f8bdaf001cc02cb92ae1f4fb85463c
[0.1.1]: https://github.com/Wingtwz/PadPal/compare/511e0dbd60c03c4fd43ede4ae061e47f65c974a8...5a34cec45f56b426d2db7ff5828262a6deeae51c
[0.1.0]: https://github.com/Wingtwz/PadPal/commit/511e0dbd60c03c4fd43ede4ae061e47f65c974a8

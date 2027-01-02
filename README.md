<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.png">
    <img src="docs/logo.png" width="84" alt="">
  </picture>
  <br>
  PadPal
</h1>

<p align="center">
  <strong>Control your PC with the same controller you use for gaming.</strong>
</p>

<p align="center">
  <a href="https://github.com/Wingtwz/PadPal/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Wingtwz/PadPal?label=release&amp;color=497454"></a>
  <img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-0078D4">
  <img alt="Languages EN / ES" src="https://img.shields.io/badge/languages-EN_%2F_ES-397A80">
  <a href="LICENSE"><img alt="License GPL 3.0" src="https://img.shields.io/badge/license-GPL_3.0-65558F"></a>
</p>

<p align="center"><strong>English</strong> · <a href="README.es.md">Español</a></p>

Playing PC games on the living room TV? With PadPal, you can sign in to Windows, close a window, search for a video, or launch another game without putting down your gamepad to reach for the mouse.

[Download PadPal for Windows x64](https://github.com/Wingtwz/PadPal/releases/latest) · [Changelog](CHANGELOG.md)

![Desktop with a generic gamepad and two unassigned buttons, L4 and R4, under Additional controls](docs/screenshots/desktop-en.png)

## From desktop to game

Move the pointer with the left stick and pull the right trigger to click. Need to type? Press the left stick to open the on-screen keyboard.

By default, PadPal pauses **Desktop** controls when it detects a full-screen app, so you can play without accidentally moving the pointer or sending keystrokes. The controls resume automatically when you return to the desktop.

On the desktop, the bottom face button acts as **Enter**. To pause or resume your music, hold **Guide** and press **A** on an Xbox controller, or hold **PS** and press **×** on a DualSense. That’s how **Shift** works. It gives you a second layer of shortcuts you can use while gaming, even when Desktop is paused.

![Shift on a DualSense with PS + × set to play or pause media](docs/screenshots/shift-en.png)

## Supported gamepads

PadPal works with a range of wired and wireless gamepads, including Xbox controllers, PlayStation controllers, and the Nintendo Switch Pro Controller.

![Xbox Series, DualShock 4, DualSense, Nintendo Switch Pro, and PadPal’s generic gamepad design](docs/gamepads.png)

When PadPal recognizes your model, it shows the matching layout and button labels. Other gamepads use a generic layout.

If your gamepad has extra buttons such as rear paddles, you can assign actions to them under **Additional controls** as long as PadPal detects them individually.

<details>
<summary>What if PadPal doesn’t recognize my gamepad yet?</summary>

PadPal uses SDL3 to recognize gamepads. If a newer version of the library adds support for your gamepad, you can select it under **General → Advanced → SDL3** without waiting for a PadPal update.

Choose an `SDL3.dll` file for Windows x64 from a trusted source. To switch back to the version that comes with PadPal, select **Use bundled SDL**.

</details>

## Get started

1. Download `PadPal-<version>-x64.exe` from the [latest release](https://github.com/Wingtwz/PadPal/releases/latest).
2. Run the installer and approve the Windows administrator prompt.
3. Connect your gamepad, open **PadPal** from the Start menu, and move the left stick. The pointer should follow along.

**From the moment you turn on your PC.** Turn on **General → Start with Windows** to use your gamepad on the lock screen, sign in, and respond to User Account Control (UAC) prompts.

## Default controls

The table uses Xbox button names. On other gamepads, go by button position. For example, the bottom face button is **A** on Xbox, **B** on a Switch Pro Controller, and **×** on PlayStation.

| Action | Control |
| --- | --- |
| Move the pointer | Left stick |
| Left-click | Right trigger (RT) |
| Right-click | Left trigger (LT) |
| Scroll | Right stick |
| Go back or forward in your browser | LB (back) or RB (forward) |
| Open the on-screen keyboard | Press the left stick |
| Navigate menus | D-pad |
| Press Enter or Escape | A (Enter) or B (Escape) |
| Pause or resume music | Guide + A |

**Playing in windowed mode?** Hold the shortcut on your gamepad to pause or resume **Desktop**. You can adjust the hold time under **Shortcut**.

## Customize your controls

Want to use the D-pad to adjust the volume and still use it to navigate menus? Add two shortcuts to **Shift** and keep your **Desktop** controls as they are.

1. Open **Shift** and select Up on the D-pad in the gamepad diagram.
2. Under **Action**, choose **Keyboard**. Turn on **Additional keys**, select **Vol+**, then click **OK**.
3. Repeat for Down on the D-pad and **Vol−**.
4. Click **Save and apply** or press **Ctrl + S**. Hold **Guide** on Xbox or **PS** on DualSense and try both directions.

![Keyboard with Additional keys enabled and Vol+ selected](docs/screenshots/volume-en.png)

Choose **Hold** to repeat a key while you hold the gamepad button. PadPal uses the keyboard repeat delay and speed set in Windows.

In **Shift**, select **Button** to choose which button to hold when using shortcuts.

To identify an extra button, open **Gamepad** and press it to see which label lights up. Look for that label under **Additional controls** in Desktop or Shift.

### Using multiple gamepads

PadPal uses the first active gamepad until you disconnect it. Save your changes before switching gamepads.

Turn on **Custom settings** in **Desktop** or **Shift** to customize both layers for that gamepad. For example, you can use **Capture** for Shift on a Switch Pro Controller and keep **Guide** on Xbox. Turn off **Custom settings** to go back to the shared defaults. PadPal keeps your custom controls in case you want to switch back.

<details>
<summary>Import or repair a profile</summary>

Choose **General → Advanced → Import profile** and select a JSON file up to 256 KiB. A complete profile replaces the defaults and global settings. A partial profile updates only the valid settings it contains.

Importing replaces all custom settings for each gamepad in the file. Other gamepads keep their settings. You can undo the import before saving.

Use **Repair profile** only if you trust the saved file. PadPal replaces the file without keeping a backup. It keeps valid settings and restores defaults for the rest. If PadPal cannot read the file, it restores the entire default profile.

</details>

## About the project

I started PadPal as a personal project to solve a simple problem. I wanted to control my PC from the couch with the gamepad I already owned, but none of the apps I tried supported it. My goal was to use the gamepad as soon as I turned on my PC, without having to reach for the keyboard and mouse to sign in, respond to a Windows prompt, or launch a game.

That’s why, from the start, I’ve made it a priority to support as many different gamepads as possible and let people tailor the controls to the way they use their computers.

I design PadPal, lead its development, and review every change. I also write code alongside AI agents.

PadPal is free software licensed under the [GNU GPL 3.0](LICENSE). If something goes wrong, please [open an issue](https://github.com/Wingtwz/PadPal/issues) and include your gamepad model, how you connect it, and the steps to reproduce the problem.

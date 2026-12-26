[← Manual](README.md) · [initd](../../README.md)

# Getting started

[Start](#start) · [Setting up a provider](#setting-up-a-provider) · [Update, repair or uninstall](#update-repair-or-uninstall) · [Common questions](#common-questions)

## Start

1. **Install initd.** On Windows, run the setup EXE for ARM64 or x64 and open **initd** from Start. On macOS 12 or later, unzip the setup ZIP and open **initd Setup.app**. Windows installers for this release are unsigned. Windows may show an unknown publisher warning. Check the source and published SHA-256 digest before running setup. Local macOS builds use ad hoc signing by default. If you have the source code, you can [build the installer](building.md#installers).
2. **Connect a coding agent when you need one.** Choose **Claude Code** or **Codex** on the welcome screen or in **Settings → Providers**. Select **Install & sign in**, or **Sign in** if the CLI is already installed. Install the CLI on the same OS as initd. Follow the browser prompts, then select **Use Claude** or **Use Codex**. [Set up both providers](#setting-up-a-provider) for group chat.
3. **Open a project.** Select **+** in the top tab bar. In **New session**, choose **+ Add folders**, **Clone from GitHub…** or **Find Git projects…**, then **Start session**. The first folder is the working directory.
4. **Try a first prompt.** Choose a provider in the model menu. You can switch providers between turns. Press Enter to send or Shift+Enter for a new line.

   > Where does this project define its tests, and how do I run one? Leave the files unchanged.

Select **Preview prompt** to see your outgoing message and any enabled model macro. FreeHand instructions appear separately. Your CLI may load its own instructions, project settings and tools. Use trusted folders. A normal turn works directly on disk according to its selected permissions. Save any editor changes you want the provider to see first.

## Setting up a provider

On macOS and Windows, setup checks for an existing CLI and login before each attempt. The [Claude Code](https://code.claude.com/docs/en/setup) and [Codex](https://developers.openai.com/codex/cli/) installers may update your user PATH. You can start chatting in initd without restarting it. The CLI handles sign-in and stores its credentials.

If the browser doesn’t open, choose **Open sign-in page** when the CLI supplies a link. If Claude displays a one-time code, paste it into the masked field and choose **Submit code**. Setup continues automatically after sign-in. **Hide** keeps setup running. Return through **Settings → Providers → View setup**. **Cancel setup** leaves completed installations in place. **Retry setup** picks up from the installed CLI or existing login.

Automatic setup checks the installer script against a SHA-256 digest included with this release. If the vendor changes the script, setup stops before running it. Use a newer verified initd release or install manually.

For a manual installation, expand **Set up manually**. Follow the vendor instructions, run `claude auth login` or `codex login` in a terminal, then select the provider under **Settings → Providers** and choose **Check now**.

## Update, repair or uninstall

Save your work and quit initd first. Open setup again to **Update** an older installation or **Repair** the same version. Repair replaces the program files and restores the Windows shortcut. Setup refuses to install an older version over a newer one. Your sessions, settings, browser profile, projects and CLI sign-ins stay on disk, including after uninstall.

- **Windows** installs for your account in `%LOCALAPPDATA%\Programs\initd`. To uninstall, choose **Settings → Apps → Installed apps → initd → Uninstall**.
- **macOS 12 or later** installs in `~/Applications/initd Rust.app`. If your only installed copy is in `/Applications`, setup maintains it there and needs write access to that folder. Keep **initd Setup.app** and open it again to choose **Uninstall**.

On Windows, setup and uninstall wait up to five seconds for initd to close. If a background service is still reading the previous uninstaller, setup allows about two minutes for Windows to release the file and continues automatically as soon as it can. Uninstall can take up to 30 additional seconds while Windows releases the uninstaller itself. A longer lock can leave an unregistered uninstaller file behind. Setup skips occupied slots, so you can reinstall without running or deleting that file. If Windows still reports a file in use, close any running copy of initd and any previous setup or uninstall window, then retry. If access is denied, check that your account can modify the installation folder.

Portable builds still work from their extracted folders. Setup leaves independent copies elsewhere alone. Use the installed app after switching from a portable build.

## Common questions

<picture><source media="(prefers-reduced-motion: reduce)" srcset="../../website/assets/flick-sleep.png"><img align="right" src="../../website/assets/flick-sleep.gif" width="144" alt=""></picture>

### Is initd a VS Code alternative?

If you use VS Code to edit files, run commands and review Git changes, you can do those tasks in initd alongside your coding agent. Open a local site in the [side panel](workspace.md#side-panel), mark a problem on the page and add the screenshot to chat. After a command fails in a supported shell, **Add to chat** brings the command, exit code and recent output into a draft you can review before sending.

Two limits matter when switching editors. There’s no integrated debugger, and the [editor](workspace.md#files-and-repositories) handles UTF-8 files up to 2 MiB.

### Looking for a Notepad++ alternative with AI?

initd is a standalone desktop app. You can open a folder of scripts or notes, edit a file, preview Markdown and ask about a saved file in chat. You don’t need a Git repository. If you want AI inside your existing Notepad++ window, you’ll need a Notepad++ plugin.

### Can I use Claude Code and Codex together?

Yes. In regular chat try `@Claude explain the change, then let @Codex check it against the tests.` Both reply in the same feed. Open **Preview prompt** before sending to inspect each message. See [group chat](workflows.md#group-chat) for context sharing and [background agents](chat.md#background-agents) for longer tasks.

---

[Manual](README.md) · [Editing and navigation →](workspace.md)

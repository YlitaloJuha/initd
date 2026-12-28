[← Manual](README.md) · [initd](../../README.md)

# Privacy and recovery

[Local data](#local-data) · [Privacy and removal](#privacy-and-removal)

## Local data

The Rust app allows one instance per data directory. Its default locations are `%LOCALAPPDATA%\initd\initd-rust\data` on Windows and `~/Library/Application Support/dev.initd.initd-rust` on macOS.

`sessions.json` stores drafts, comments on changes with the lines they quote, folders, project commands, macros, model preferences, queues, schedules, price overrides, release notes and the indexes for the session logs. Completed transcript entries and usage records go into separate JSONL files under `history`. Keep the accompanying `*.tool.txt` files in backups. These contain larger step results that initd loads on demand. Images are stored under `media`. Close initd before backing up the whole directory. These files are unencrypted. Login stays with the CLIs, which can retain their own history. There is no automatic migration from the Swift app.

`initd-scratch` holds the files of chats that were started without a folder, until you [keep them somewhere else](workspace.md#the-workspace). Deleting the profile folder deletes them too.

`changes` holds copies of the files that agents changed in your Git repositories, as they were before and after each reply, together with other uncommitted files found there and files that Git stores with other line endings than on disk. The changes under a reply are shown and undone from these copies. They are unencrypted like the chat history. Ignored files, files over 10 MB and files with a Git filter such as LFS are not copied, and no more than 200 MB for one project at a time. Nor are files whose names say that they usually hold keys or passwords, such as `.env`, `.env.local`, `prod.env`, `id_rsa`, `credentials.json`, `secrets.yaml` and `server.pem`. The name does not always tell, so `.npmrc`, `.envrc`, `.tfvars` files and public certificates in `.pem` files are not copied either. Templates such as `.env.example`, `.env.dist` and `sample.env` are, and so are Keynote's `.key` files. A file that gets exactly the content of a file for keys during a reply is not copied for that reply. This can also be an `.env.example` that is the same as `.env`. Otherwise initd goes by the name. A key in another file is copied with it, also when the agent changed or joined files for keys, and from the next message on when it moved one. initd deletes the copies of a reply after 30 days and the others 30 days after the last turn in that project, the oldest sooner when all of them take more than 1 GB. The reply then keeps its count of changed files, but they can no longer be shown or undone. **Files and media** again lists those that the agent named. You can also delete the folder yourself while initd is closed. Your repositories are only read for this.

When you use code intelligence, `code-usage.json` keeps daily counts by caller and operation, timing totals, last-use and update times, and match and availability counts for the local profile. No code, prompts, project paths, session identifiers or symbol names are included in this file. To reset these totals, quit initd and remove only `code-usage.json` from this profile.

`closed-sites.json` holds the names of the sites that are [closed to agents after a password](workspace.md#passwords-and-agents). It has no page addresses, user names or passwords, and no names from tabs with session-only cookies. Without this file, initd treats no site as closed.

On macOS, `WebKit/Rules` holds the [list of ads and trackers](workspace.md#ads-and-trackers) in WebKit's own format. It takes about 40 MB and says nothing about you. initd makes it again if it is missing.

**Notifications** are kept by macOS or Windows until they are cleared. initd clears its own when you open the chat, when you quit and, after a crash, at the next start. They hold a chat's internal number and a fixed text, and the title only with **Show chat names** on. On Windows initd also writes `notification.png` to this folder and registers its name, icon and program for the current user under `HKEY_CURRENT_USER\Software\Classes`, in `AppUserModelId\dev.initd.rust` and `CLSID\{43DA7345-9A5C-4F20-B6BF-7A3D803F7233}`. The uninstaller removes both keys. A portable copy leaves them.

`plugins-claude.json` and `plugins-codex.json` keep the last lists of plugins that the two CLIs offer, so that [Plugins](chat.md#plugins) opens at once. They hold public names, descriptions and addresses, and nothing about your account. You can delete them at any time. The plugins themselves, their settings and their logins stay with the CLIs.

`secrets.json` remembers what you marked as **Not a secret** in a [commit, push or pull request](workspace.md#keys-and-passwords). It holds hashes with a random salt and not the values, names or projects. Delete it while initd is closed to be asked about everything again.

### Windows profile permissions

When you open initd on Windows, it restricts the profile folder to your Windows account, SYSTEM and local Administrators. New files inherit these permissions. At startup initd also checks the session indexes, lock, recovery exports, history, media and legacy workflow records, including files moved back from a backup. Older files in third-party browser caches and reader installations can have separate permissions. The app does not change the permissions on LocalAppData or your project folders.

Back up the closed profile before upgrading. Keep projects outside that folder. Existing extra allow entries on managed records are replaced. If Windows reports a linked file, an unexpected owner or a custom access policy, initd stops before opening the profile. Check the named entry with your administrator. Avoid relaxing permissions on the whole profile. These controls do not encrypt the files or isolate them from programs running as your account.

## Privacy and removal

**Browser data.** Turn on [Session-only cookies](workspace.md#side-panel) before opening a new tab to use temporary storage. Close every temporary tab to end that session. This does not erase existing persistent cookies, chat messages or saved screenshots. On macOS, **Browser settings → Clear browser data** removes the saved cookies and website data. If sites are closed to agents after a password, it asks whether to clear that list too.

Before sending, review the project folders, prompt preview, attachments and permissions. A regular prompt goes to the selected CLI. [Group chat](workflows.md#group-chat) can send the question to both accounts and lets participants retrieve earlier chat text. Clearing context keeps the local transcript, queued snapshots and the other provider’s existing thread. Local sessions, attachment copies, legacy workflow receipts and saved output are unencrypted. Turning off detail retention affects future output. Closing a tab, clearing context and uninstalling keep earlier records.

The `linked` directory records [Git worktree](workspace.md#git-worktrees) ownership. Back it up with the profile. Checkouts live beside their source repositories and need separate backups. Deleting the records leaves the checkouts on disk and prevents initd from managing them.

To remove the local Rust profile without changing your projects:

1. Finish or stop jobs, save edited files and close all embedded browser tabs but one. On macOS, use **Browser settings → Clear browser data** in that tab (earlier in **Settings → About**) and wait for confirmation before removing the profile. WebKit stores cookies outside it. Windows WebView2 uses the WebView2 folder inside the profile.
2. Quit initd. On Windows, WebView2 can briefly keep files open after the window closes. If Windows reports a file in use, wait for the browser to finish closing and retry. Locate the exact [local data directory](#local-data). Check for any project you intentionally stored inside it and move that project to safety first. Back up the entire closed folder if you intend to recover it.
3. Move only that directory to Trash or Recycle Bin. This includes both session indexes, history and tool output, media, any legacy workflow backups, learned settings, private readers and local browser profile files. Relaunch to check for a blank profile. Permanently delete the moved folder only after checking the result. Review separate backups and exported files as well.
4. Sign out of provider CLIs separately. Their logs, accounts, remote retention, Git clones, shared files, exported skills and legacy Swift data are independent. Local deletion cannot retract material already sent.

If startup fails, the previous checkpoint can be exported as readable, unencrypted JSON when its logs are intact. The export lists each title, folders, draft, messages, queue and comments that were not sent. It is for manual recovery and never starts tasks. Preserve the originals and see [recovery and release verification](../release.md).

---

[Manual](README.md) · [Building and testing →](building.md)

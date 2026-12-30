# Checking notifications by hand

Automatic tests never show a notification, so go through this before a release.

## Hand test

About ten minutes on a Mac. It uses a test app with its own data folder and its own identifier (`dev.initd.notices-test`), so your chats, settings and installed initd stay as they are. You can leave the installed one open. Claude or Codex uses your normal sign-in and usage. The test works in the folder `~/initd-notices-test`, outside any repository.

Run all commands from the same checkout. The build and the first launch mark the folders they create. Both start and removal leave existing unmarked folders alone. If a folder from an earlier test is in the way, review its contents and move it aside before starting. The build needs Cargo in your PATH and opens nothing.

```bash
sh scripts/notices-test.sh build
```

Sign it with your Developer ID and open it. macOS may ask for your login password to use the certificate. Choose **Allow**, not **Always Allow**, which would let `codesign` use it from then on without asking.

```bash
sh scripts/notices-test.sh start
```

The story prompt is: `Write a 500-word story about a fox. Do not use any tools.`

| # | Do | You should see |
|---|---|---|
| 1 | Send the story prompt and stay in the test app | macOS asks once whether **initd** may send notifications. Allow it. No banner when Claude finishes. If the question says "initd Test", note it: then macOS goes by the file name. |
| 2 | Send it again and go to another app | A banner with sound: "Claude finished", "Click to open the chat." |
| 3 | Click the banner | The test app comes to the front with that chat, and the notification is gone |
| 4 | Send it, minimize the window and go to another app. Click the banner. Do the same with **⌘H** in place of minimizing. | The window comes back both times |
| 5 | Send `Create a file hello.txt with the word hi.` and go to another app | "Claude needs your approval", without the file name. Click it and choose **Deny** or allow it. |
| 6 | Send the story prompt and lock the screen at once with **⌃⌘Q**. Unlock after a minute. | "Claude finished" is waiting. If not, initd must also ask whether its window can be seen. |
| 7 | Send it, go to another app and leave the banner alone. Then right-click the Dock icon and choose **Quit**. | The notification is also gone from Notification Center |
| 8 | Once it has quit, run `start` again. In System Settings → Notifications turn the test app off, then open **Settings → Notifications** in the test app. | "Blocked by macOS." The button opens the page of the test app in System Settings. |

Quit the test app and remove it with its data and project folder. No setting has to be put back.

```bash
sh scripts/notices-test.sh remove
```

Two things stay. Its name can remain in System Settings → Notifications for a while. Claude and Codex keep their own transcripts of the test chats, in `~/.claude/projects` and `~/.codex/sessions`, as they do for every chat.

## Release check

### macOS

With the same test app:

- Two chats that finish within five seconds: two notifications and one sound.
- **Show chat names**: the title in place of the second line. **Also for other chats in initd**: a banner for another chat while you stay in one.
- A click with the window on another desktop and in full screen, and on an older notification in Notification Center.
- Do Not Disturb: no banner and no sound.
- With a notification waiting, `open -n "build/notices-test/initd Test.app"`: "already open", and the notification stays.

With the signed release: macOS asks once, under the name **initd**, and does not ask again after the next update. An older initd cannot be trusted with a newer profile, so first follow the [backup steps](release.md#containment-and-recovery).

Whether macOS lets ad hoc builds notify is not part of this. It needs a build with one more identifier of its own.

### Windows 10 and 11

This part has never run. Run the desktop workflow first, as it has the tests for the activator, the registry and the uninstaller. Then, with the unsigned installer on a machine or account without real chats:

- initd starts and works as before.
- Do 2 to 7 of the hand test and the macOS list above, with the name and icon of initd. Windows does not ask for permission.
- A notification stays in the notification centre after its banner, and a click there opens the chat.
- Turn initd off in Windows Settings. **Settings → Notifications** says "Blocked by Windows."
- Type in the built-in browser while its chat finishes, and have a file dialog open. Nothing shows or flashes.
- End initd in Task Manager with a notification waiting, then click it. initd starts, and the old notifications are gone.
- Run initd as administrator and click a notification. Windows may start a second copy that ends silently.
- The pinned taskbar button still belongs to the running window. A portable copy notifies too.
- Uninstall, and look for `AppUserModelId\dev.initd.rust` and `CLSID\{43DA7345-9A5C-4F20-B6BF-7A3D803F7233}` under `HKEY_CURRENT_USER\Software\Classes`. Both are gone.


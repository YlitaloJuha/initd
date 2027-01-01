[← Manual](README.md) · [initd](../../README.md)

# Editing and navigation

[The workspace](#the-workspace) · [Settings](#settings) · [Shortcuts](#shortcuts) · [Files and repositories](#files-and-repositories) · [Multi-repo projects](#multi-repo-projects) · [Side panel](#side-panel) · [A fast text editor, even on its own](#a-fast-text-editor-even-on-its-own)

## The workspace

Flick, the fox on the app icon, waves when you open a new chat. Flick sits beside the current step while an agent works and curls up below short replies when all agents are idle. Turn on **Reduce motion** in **Settings → Appearance** to keep Flick still and to open the pages in Settings without a slide. The fox on the left opens Agents, the terminal icon opens a shell, and a small grid of moving dots shows that something runs: a wave while an agent thinks or writes, a circle while a command runs or something changes, and a diagonal while something is read, searched or checked. The dots go when an agent waits for you, stops or has been silent for two minutes.

Dialogs and menus come up softly and leave even faster. An answer counts at once. When one question takes the place of another, or a permission request comes up in the chat, its buttons work after a moment, so a click or key meant for something else does not answer it. **Reduce motion** shows and hides them without movement.

Each top tab has its own draft, folder list and side panel. Drag a tab to change the order, or right-click it and choose **Move left** or **Move right**. From the keyboard, press **Tab** until a session tab has the focus and open its menu with **Shift+F10**. Tabs pointing to the same folder edit the same files. Manage folders in the **Files** sidebar. Use the folder-plus icon to add folders or **×** beside a folder to detach it from the session. Detaching leaves files on disk. A session with previous turns, queued work or schedules keeps its original folders. Selecting new folders then starts another session.

The folder list grows to fit your projects while leaving space for the file tree. Drag the divider below the list to adjust how many folders are visible. Double-click the divider to restore automatic sizing. Files and Git changes remember separate adjustments for each session while initd is open.

Double-click a top tab or right-click it and choose **Rename and color…**. Enter a name, pick a color or **None**, then select **Save changes**. The colored dot replaces the folder icon. Hover over the tab to see the full folder list.

A dot beside **×** shows what a tab is up to. Hover over the tab to read it.

| Dot | Meaning |
| --- | --- |
| Amber | **Needs you**. A request is waiting for an answer. |
| Green | **Working** or **Background work** |
| White, or black in Light mode | **Finished, unread** or **Failed, unread**. Opening the tab clears it. |
| Hollow amber | **Unsaved files** |

If more than one applies, the dot shows the most urgent and the tooltip lists them all. **Sessions** marks finished chats as **Unread** too, including those with a closed tab. Unread marks are gone after a restart.

Choose **+** in the top bar or press **⌘N** on Mac or **Ctrl+N** on Windows. Select **+ Add folders**, **Clone from GitHub…**, [**Find Git projects…**](#find-git-projects), **Use current folders** or a saved template. The tab name and color are optional. **Start session** opens the tab. Leave the fields empty to start blank.

**A chat needs no folder.** Ask right away, and it works in a temporary folder that initd keeps with its own data, so the files are there after a restart too. **Keep these files…** above the file list, or **Keep files…** above the message box, moves them into a new folder or one you have. You can also [ask the agent](chat.md#what-agents-know-about-initd) to find a place. Existing files are never replaced. If a name is taken, choose a different folder or rename the conflicting file. On another disk the files are copied first. An original then stays in the temporary folder if it is locked or in use, if its copy changed in the meantime, or, on a Mac, if the other disk cannot keep its access rules. initd names what stayed. On a Mac, an exFAT or FAT disk also needs free space for a second copy of the largest file that is not in a folder.

For moves between disks, initd checks the copies before removing the originals. If the other disk cannot keep a file’s extra data, try a destination on the original disk. If files change during a move, the warning may ask you to check both folders. Compare the copies before deleting either one.

Claude and Codex tie a conversation to its folder, so the next message starts a new one with the recent text of the chat. A slash command goes out as it is, without that text. Full access and similar modes go back to **Ask first**. The changes of earlier replies can still be shown and undone. Git worktrees can be made once the files have a folder of their own.

A warning names other sessions using the same files. Turn on **Use worktree** beside each Git root you want to isolate. Hover over **Git worktrees** or its info icon for an explanation. **Save template** remembers the source folders and isolation choices. Each start creates a fresh checkout for each selected repository.

Saved templates appear at the top of **New session**. Select one to fill in the name, color and folders, or choose **+ New template** to begin with the active tab’s folders. Use **−** to remove a folder and **+ Add folders** to browse. **Start session** uses your changes without updating the saved template.

Switching tabs keeps the original terminal running in its own project. An agent can still read its browser tabs there, but it clicks and types only in a page that you see. Closing a tab hides the session. Reopen it using the **Sessions** history icon on the left, or press **⇧⌘T** on Mac or **Ctrl+Shift+T** on Windows for the last one. The speech bubble on the right focuses the active chat or toggles it alongside the editor. The tab list, project folders and drafts survive an app restart. Live terminals, editor buffers, browser tabs and temporary notes belong to the running app.

Files and Git open on the left. Use **Add file** in the Files header to create a file at the selected project’s root, or hover over a folder and click its document-plus button to create one there. Selecting a file puts the editor in the centre and the conversation on the right. After a reply, the files it made or changed light up for a moment in the colors of a diff. A refresh does the same for new files and those that Git now sees differently. **Reduce motion** turns this off.

Open **Agents** to see background work across sessions. Use the chevron to collapse a session or select its name to switch to it. Each running agent shows elapsed time. The stop icon beside a task stops that agent when supported. **Stop all Codex work in this session** or **Stop all Claude work in this session** stops all background work for that provider in that session.

The [thumbnail stack and agent list](../chat-thumbnail-stack.md) sit inside chat. Thumbnails appear on the right when there’s space and form a compact row on narrow screens. Select one to preview the image or return to its message. The running turn’s status sits directly above the composer. A small grid of dots shows that something runs, with the same meaning everywhere: a wave when an agent thinks or writes, a circle when a command runs or something changes, and a diagonal when data loads. During a turn, the send button becomes **Stop**. The agent list shows each agent’s running time and a Stop control, and finished agents fold into one row. It sits in the right margin above the thumbnails, or above the composer when the chat is too narrow for a margin. Notices float just above the composer until you dismiss them, so nothing moves when one appears. Select an agent to see its status and recent steps. **Settings → Chat** shows or hides each one. Click the magnifying glass on the left or use **Ctrl+K** (**⌘K** on macOS) for search.

Search, `@` in the composer and the side panel list the closest file name first. An exact name leads, with or without its extension. Then come names that start with your text, names with a word that does, and names that contain it. Files that only match by folder come last, and shorter paths go before longer ones. Type a slash, as in `ui/chat`, to match the whole path. In search, an action goes first once you type a word of its name.

From three letters, search also finds messages by what you or an agent said in any chat. They come after the names: this chat first, then the chats used last, with up to five messages from each and 15 in all. Choose one to open the chat at that message, which is marked for a moment. To go through all matches in one chat, use [Find in this chat](chat.md#sending-and-reviewing). Tool output is not searched.

To reuse a project, open **Sessions** on the left and right-click a session to choose **New session with same folders**. A new session resets elevated permissions.

### Settings

Open the gear at the bottom right or type `/settings`. Select a section in the left sidebar. The content scrolls independently.

- **Appearance** lets you follow the system, select Light or Dark, pick a theme, adjust the frame glow and reduce motion. The default is **Neutral** in Dark mode. Light and Dark both use white highlights. Try **JetBrains Grey** in either mode. Colored themes tint the frame glow, Flick’s tail, the main Git branch, sliders and switches. Neutral keeps the tail and branch blue.
- **Interface scale** enlarges or shrinks everything from 80% to 150% of the default interface size, on top of the display’s own scaling. The new 100% matches the previous 110%. Use **Ctrl +** and **Ctrl −** (**⌘** on macOS), or **Ctrl 0** for 100%. The smallest window grows with the scale so layouts keep their room.
- **Scroll speed** sets how far the mouse wheel and trackpad move everything in initd, from 25% to 300% of the system speed. Ctrl or ⌘ with the wheel still zooms at its usual speed.
- **Chat** has the switches for image thumbnails, the agent list, [suggested replies](chat.md), saved tool output and staying awake. They were under **Appearance → In chat** before.
- **Notifications** chooses when macOS or Windows tells you about a [finished or waiting chat](chat.md), with or without its name and a sound.
- **Typography and layout** starts with 15 px Inter for chat, 13 px [JetBrains Mono](../../assets/fonts/OFL.txt) for code and an 840 px maximum chat width. Existing settings keep their saved sizes. **Restore defaults** resets looks and sizes and keeps your custom themes. Chinese, Japanese, Korean, Arabic, Hebrew, Thai and Hindi text uses fonts that come with macOS and Windows, with the Chinese, Japanese or Korean letter shapes of your system language. Arabic letters do not join yet, and Arabic and Hebrew run from left to right.
- **Providers** shows the status of [Claude and Codex](chat.md#keeping-up-with-providers), with a page for each and one for release notes.
- **Plugins** finds, installs, updates and turns off [plugins of Claude and Codex](chat.md#plugins) and offers their sign-in.
- **Learning** has [project rules and suggestions](workflows.md#project-rules-and-suggestions), called SkillOpt and Sleep before.
- **About** has the version, the update check and the licenses.

A line with an arrow opens a page over the settings. Press **Esc** or **×** to go back.

### Shortcuts

Hold **Ctrl** on Windows or **⌘** on macOS to see shortcut badges next to the controls. Release the key to hide them. Click the hint at the bottom left to keep the badges visible, then press **Esc** to dismiss them. The badges reflect what has focus. For example, the terminal keeps its shell commands.

If **Ctrl** only shows badges after a click in Parallels Desktop, the VM may be delaying the key press. On the Mac, open **Actions → Configure → Hardware → Mouse & Keyboard** and set **Keyboard** to [Optimize for games](https://kb.parallels.com/en/116994). Leave **Mouse** unchanged. This sends modifier keys to Windows immediately and can affect other shortcuts throughout the VM.

Use the same modifier with the keys below.

| Key | Action |
| --- | --- |
| K | Search files, sessions, messages and actions |
| Enter | Queue the current prompt in the composer. In a diff, send the [comments](#comments-on-changes) |
| F | Find in the open file, in the terminal when it has focus, or in the chat when no file is showing |
| L | Focus the active browser address bar or the main prompt |
| J | Go to the question or approval waiting in this chat. [Answer it from the keyboard](chat.md) |
| O | Show Files and choose session folders |
| 1 | Show Files |
| 2 | Show Git changes |
| 3 | Show Sessions |
| 5 | Open a terminal |
| 6 | Open a browser |
| 7 | Open notes |
| B | Toggle bold when writing formatted Markdown, otherwise toggle the sidebar |
| I | Toggle italics when writing formatted Markdown |
| + / − / 0 | Make the interface larger, smaller or 100% |
| S | Save the current file |
| N | New session |
| U | Open Usage |
| T | Open a side tab |
| W | Close the current side tab. With the side panel closed, close the open file |
| Shift+F | Find text in the project files |
| Shift+T | Reopen the last closed session tab or file |
| Alt+← / Alt+→ | Go back to where you were before a jump, or forward again |
| Shift+B | Toggle the side panel |
| Backtick | Open a terminal. On macOS, Control + backtick also works |

**Ctrl+Tab** goes to the next session tab and **Ctrl+Shift+Tab** to the previous one, with the Control key on Mac too. A terminal you are typing in keeps both, and so does a web page in the built-in browser.

Closing a file with unsaved edits asks first, whichever way you close it. **Shift+T** goes back through the last 20 session tabs and files you closed since starting initd. It skips anything already open, deleted or outside the session's folders.

**⌥⌘←** on macOS or **Ctrl+Alt+←** on Windows returns to the file and line you were at before you followed a link, chose another file or moved to a distant match in **Find**. The same keys with **→** go forward again. Moves of a few lines do not count. The back and forward buttons of a mouse work too, except over the built-in browser. Each session remembers up to 50 places until you quit. A terminal or a side panel field you are typing in keeps these keys.

## Code intelligence

Choose **Code index** (the database icon) beside the paperclip in the composer or search for **Code index** with **⌘K** on Mac or **Ctrl+K** on Windows. Check the folders and choose **Index this session**. You can use the tools locally without an AI account. Select a folder to limit the results to that project. The folder filter only changes your view. Sharing with agents still applies to the session.

- **Definitions** searches by part of a symbol name. Select a row to open the saved location. Use **Callers** or **Impact** on the row to investigate that exact name.
- **References** shows identifier uses. **Callers** narrows them to calls. **Impact** follows direct callers and one level above them. For types and constants, it starts with uses. Green test labels are hints based on names, files and attributes.
- In the editor, click **Explore** at the cursor or right-click a symbol. In **Git changes**, right-click a file and choose **Explore change impact**. initd compares the saved file with HEAD and checks declarations overlapping changed lines. Untracked files and unavailable diffs use the whole file. Removed declarations may be missing.
- **Add to chat** appends up to 32 results to the editable draft. Nothing is sent until you send the message. Multiple folders use the same numbering as chat.

Matches use names and syntax. Different modules, languages or worktrees can use the same name. Imports, aliases, macros, dynamic dispatch and generated code can hide relationships. Check the source before deciding what to change or which tests to run.

### Index scope and sharing

While the first index is on its way, the database icon moves and the page counts the files. Each tab starts with indexing and sharing off. initd reads saved Rust, JavaScript, TypeScript, TSX, Python and Go files, skips ignored and hidden entries, common build and dependency directories and symlinks, and holds the index in memory. It checks for changes every 30 seconds and on workspace refresh. Choose **Refresh** after an external edit to force a content check. Unsaved edits are excluded. The scan limits include 1 MiB per file, 8,000 files, 64 MiB total, 500,000 entries and one minute. A partial index can omit matches.

Open **Lifetime usage** or **Usage → Code index** for totals across sessions, including closed tabs. **All time** covers activity since tracking started in this profile. Choose a caller and period to compare daily counts and operations. Hover over the chart for exact counts. Index updates include new builds and changed scans, even when no searches were run. Unchanged refreshes add no activity. This report works with indexing off.

Open **Index activity** for this tab's search and tool usage. **Last checked** shows when a scan finished, even if it reused all files. **Last updated** changes when the index is first built or its contents or coverage change. **Last used** identifies the latest lookup. Hover over the times for the local clock time.

- **You** counts a nonempty search after you pause typing for 450 ms or use its results, plus file impact lookups. Refreshing the index and browsing the empty search do not count.
- **Agents** counts valid `explore_code` requests from Claude and Codex, including those marked **Unavailable** during indexing. Enabling sharing alone adds no calls. Match counts describe what the index found, before the tool shortens its reply.
- These recent totals cover the current tab since indexing was enabled. Only the last 32 lookups stay in memory, with the caller, mode, symbol, time, duration and outcome. File impact entries omit paths. The activity list stores no source text or prompts. Turning off indexing clears this list. The daily totals in Usage remain available.

**Share with Claude and Codex** lets new regular chat turns query this tab's index with the read-only `explore_code` tool. Tool results contain symbol names and relative locations and can go to the selected provider and into chat history. Sharing adds no source text to prompts automatically. Existing provider tools and their own permissions still apply. FreeHand and rule suggestions do not receive this tool.

Uncheck sharing to revoke new lookups, including from running turns. **Turn off**, closing the tab, changing its folders or quitting initd clears the index and its grant. Already shared results remain in drafts or conversations.

## Files and repositories

Install Git for **Git** status. **Files** and **Git** have separate trees for repositories, including nested repositories. The status bar shows changes and upstream counts for the selected repository. Saved, modified text files show changes against HEAD beside the line numbers. The editor wraps narrow panes automatically until you choose **Wrap** yourself.

The status bar shows the current branch beside the Git status. Right-click the branch to copy its name.

Right-click a changed file in **Files** or **Git changes** and choose **Review changes** to read what was added and removed since the last commit, with staged and unstaged changes together. Select another file on the left to step through the rest. You can also click a deleted file, or the **+** and **−** count above an open file. New files show every line as added. Binary files and changes over 2 MiB show a short message instead. Each line has its number before and after the change. The text is read-only and leaves out unsaved edits. It follows the folder as agents finish and you save files, and keeps your place. Choose **Refresh** in the view to check sooner.

To commit, choose **Review and commit…** above the changed files. Tick the files, write a message and press **Commit 2 files**. The line beside the button names the branch and repository. initd commits exactly the ticked files as they are on disk, and leaves what you staged for other files as it is. It never amends, and a commit never pushes by itself. If you staged only part of a ticked file, the whole file is committed. When a file changed after you read its changes, initd shows it again and waits for another press. The button is off while an agent works in that folder or files are [put back](chat.md#sending-and-reviewing) there, and messages you send there wait until the commit ends.

Your Git hooks and signing run as they do in a terminal, except that nothing can ask a question there. Use a graphical prompt for your signing key. You can close the view while the commit runs, or choose **Stop**. If it fails, the message stays and the view shows what Git or the hook reported, or the end of a very long report. The message and the ticks are kept until you quit initd.

### Keys and passwords

Before a commit, a push or a pull request, initd looks for keys and passwords in what is about to go out. If it finds something, nothing is committed, pushed or created yet. You see the file, the line and the kind, such as **GitHub token**. For a push you also see the commit, and for a pull request whether it is in the title or the description.

- Take the value out of the file and commit again. For a push, change the commit that added it, because a later commit that removes it does not take it out of the history.
- **Not a secret** is for a value that is only an example. initd does not ask about that value again, in any project. For a file that counts by its name, it means the file with that path and content.
- **Commit anyway**, **Push anyway** or **Create anyway** goes on with what is on the list. If something new turns up, it asks again. The list ends after 1,000 finds. Then, and when initd could not check the files, **Commit anyway** counts only while they stay as they are.

A Git hook can add something while the commit is made, or make more commits. Then the commit exists, and a warning stays in the view so that you can take it out before you push.

If a key was pushed before, replace it where it was made. Taking it out of the files is not enough.

This is a help and not a guarantee:

- initd knows the usual formats of 29 kinds of keys, passwords in web addresses, and tokens in an `Authorization` header.
- It also finds values that look random beside a word such as `password` or `token`. In code they need quotes and 16 characters. On a line of its own in scripts and settings, such as `.sh`, `.yml`, `.ini` or a `Dockerfile`, 12 characters without quotes are enough. The same goes for commit messages and pull requests. In a file such as `.env` any value beside such a word counts, except placeholders. Paths, `arn:` names and values such as `steps.auth.outputs.token` only say where a secret is and do not count. In a file such as `.env` only paths and `arn:` names are left out. A name with the word `public`, such as `publicKeyToken`, does not count either, unless it also says `secret`, `password` or `private`.
- It does not find a password made of words, a value without a digit or without a letter, or a key of an unknown kind that stands alone. When the name and the value are on two lines, such as `name: API_TOKEN` and `value: …` in a Kubernetes file, it finds the value only if it is one of the known kinds. A few random values also look like words, about 6 in 100 of those with 16 characters.
- A file such as `.env`, `.netrc`, `id_rsa` or `*.p12` counts by its name when it is new or gets that name. All but `.env` files also count when they change.
- Only added lines, the names of new files and the commit message are read, not the names of authors. A merge counts only for what is in none of the branches it joins.
- Files in Git LFS and in submodules are not read, and neither are archives.
- **Not checked for keys and passwords** means that Git could not show initd everything. Nothing is committed or pushed until you agree to that. Git does not show a picture or another binary file that a merge changed. A partial clone may not have a file, and initd does not download it. In that case run `git show` with the ID of the commit in a terminal, then press **Ask the server again** and push. You can also push anyway.
- What an agent commits is checked when you push it with initd. What an agent or a terminal pushes is not checked.

### Push

Choose **Push…** under **Git changes**, or after a commit in **Review changes**. initd asks the server what it has and lists the commits that are new there. **Push 3 commits** sends exactly those to the branch in the heading, with your own Git, so it works with GitHub, GitLab, Bitbucket, Gitea, Forgejo, Azure DevOps and any other Git server. It never sends tags, never replaces commits on the server and never creates a pull request by itself. The new commits are [checked for keys and passwords](#keys-and-passwords) first. If something is new since you looked, you see it and press again.

- Git's settings say which remote is used. When they do not, or when the branch follows one of another name, you choose. The choice is for that branch only.
- The server's default branch needs a tick at **Push straight to main** first, again for every push.
- When the server has commits that you do not have, push is off. Pull or merge in a terminal, or ask an agent.
- When others pushed since your last fetch, the list can have commits that are on the server already. initd says how many, and checks them for keys too. Run the `git fetch` that it names in a terminal, then look again.
- Your `pre-push` hooks run. They get the commit's ID where a push in a terminal gives the local branch name. A hook that looks only at that name may skip its check.
- Nothing can ask a question there. SSH keys must be in an agent, and passwords in a credential helper. If the sign-in fails, `git push` in a terminal shows what it asks.
- Push is off while an agent works in that folder, and messages you send there wait until it ends.
- After **Stop** or a broken connection, the server can still have taken the push. initd asks it again and says what it found. If the server does not answer or someone else changed the branch meanwhile, it says that it does not know.
- Some servers print the address of a page to open a pull or merge request. It is shown in full and opens when you click it.

### Pull and merge requests

When a branch is on the server, the view **Push** asks the Git host whether there is a pull request for it. An open one is shown with **Open #42**. Otherwise there is a form with the target, title and description. They start with your commits, or with the template of the project. Nothing is sent before you press the button.

| Host | What the button does |
| --- | --- |
| GitHub and GitLab, with their tool `gh` or `glab` installed and signed in | **Create pull request** or **Create merge request** creates it from initd |
| GitHub, GitLab and Gitea without a tool | **Open on …** opens the form in your browser with branches, title and description |
| Forgejo, Codeberg, Azure DevOps, Bitbucket | The same with the branches only |
| Any other server | Opens the page of the repository when initd knows it. A link that the server prints after a push is shown too. |

- initd uses the sign-in of `gh` or `glab` and never sees it. It installs neither, and shows the commands to do it yourself. A token that is only set as a variable in a terminal may not count as signed in.
- For your own server initd asks **What runs on git.example.com?** once, unless a signed-in tool knows it. With an SSH address it may also ask where the web pages are. **Change** corrects both.
- From a fork you choose the original or the fork as the target. On GitHub a tick lets the maintainers of the original push to your branch. Through the workflows of the fork they may then also reach its secrets. Without `gh`, add the original as a remote named `upstream`. On GitLab, Azure DevOps and Bitbucket you choose the original in the browser.
- When the host is slow, the button stays off until `gh` or `glab` ends, at most ten minutes. initd also waits with closing until then.
- GitLab runs description lines that start with a command such as `/label`. The view names them.
- The title and description are [checked for keys and passwords](#keys-and-passwords) before they go to the host or into the address for your browser. A find stops that, with **Create anyway** or **Open anyway**. What you paste with **Copy description** is not checked.
- Checks, comments, merging and closing are on the page of the host.

initd gives agents no tool to push or to create a pull request. An agent can still run `git push` or `gh` in its own shell when its permissions allow that.

Select a repository in the vertical list under **Git changes**. The **Commit tree** below the working files shows branches, merges and the current checkout. Drag its upper divider to resize it, click its heading to collapse it, or switch between all locally known branches and the current branch. Select a commit to inspect its message and individual file diffs, or copy its SHA. Merge diffs use the first parent. History reads local objects only. Use **Refresh** to pick up new commits.

### Comments on changes

Write what you think about lines of a diff, then send all comments together to Claude, Codex or both. This works in **Review changes**, in the [changes of a reply](chat.md#sending-and-reviewing) and in a commit.

1. Point at a line and click the **+** beside its number. For several lines, drag over the numbers or click the first one and **Shift**-click the last. They have to be in the same block of changes. Dragging over the text still selects it.
2. Write in the box under the lines. **Enter** closes it, **Shift+Enter** adds a line and **Esc** goes back to the lines. The text is kept each time, and a box without text goes away.
3. Choose who gets the comments beside **Add to draft**, and press **Send 3 comments**. The line below shows the model and permissions. They are the ones of this chat, and an agent that may not edit files can only answer.

**3 comments** lists all of them, also those on other files, replies and commits. Select one to go there, or delete it with **×**. The comments belong to the chat and stay until you send or delete them, also after a restart. Without the view open, a line above the message box says **3 comments not sent**.

- **Who gets them:** the chat keeps its own provider, and your draft stays as it is. With **Claude, then Codex checks**, Claude acts on the comments first. Then Codex gets the same comments and Claude's answer in a second turn, and says for each comment whether it is done. It is told not to edit files, but its permissions stay the same. This takes two turns. If the first one fails or you stop it, the second waits in the queue. If you remove the first from the queue, the second goes with it. Both choices of this kind need both providers signed in and FreeHand off. When you send to one provider, a comment that mentions the other, such as `@Codex`, invites it as in [group chat](workflows.md#group-chat), and the button names both.
- **While a turn runs** or prompts wait, the button says **Queue 3 comments**, and they wait in the queue like any other message. On a queue that is on hold they wait until you continue it.
- **Add to draft** puts the comments after what is in the message box instead, so you can add to them before you send.
- **When the file changes** after you wrote a comment, the comment moves with its lines. It says so when they were committed or are no longer part of a change. When the lines themselves have changed, or when it is not clear which of several similar places they are, initd shows the comment above the diff with the lines as they were. It looks once more when you press the button. If lines changed since you last saw them, or a repository cannot be read, nothing is sent and you see the comment first. Press again to send it anyway. Comments on a reply or a commit stay where they are.
- **What is sent:** the file, the line numbers, the lines you chose, and your text. Long ranges are cut after 2 KB. Characters that do not show are written out, such as `<U+202E>`. A chat holds up to 50 comments of 4 KB each.
- **Not everything takes comments:** binary files, files that are too large and the changes shown for a worktree have none.

From the keyboard, press **Tab** until the lines have the focus. **↑** and **↓** move, and with **Shift** they choose several lines. **Enter** or **Space** opens the box. **Alt+↑** and **Alt+↓** (**Option** on macOS) go to the previous and next comment. **⌘Enter** on macOS or **Ctrl+Enter** on Windows does what the button says. In the message box the same keys always add to the queue.

For HTML files, choose **Show as web page** to open a snapshot in the built-in Browser, including unsaved edits. Scripts and external assets are blocked. Open it again after editing to see the latest version.

Markdown files open in **Preview**. Click rendered text to edit it in place. Links still open their targets. Choose **Write** to edit with live formatting or **Source** to see all the Markdown and line numbers. The three views share unsaved changes. Use **Save** to write the Markdown file.

Choose **Split** in a wide editor to put the live preview on the right. From Preview, Split opens the Markdown source on the left. From Write, it keeps the rich text editor on the left. Scroll either pane to move both through the same sections. Switch between **Write** and **Source** on the left. Choose **Split** again to return to a single editor or **Preview** to read the rendered file.

In **Write** or **Source**, paste a screenshot with **⌘V** on macOS or **Ctrl+V** on Windows. If the clipboard also contains text, use the image button. initd saves a uniquely named PNG beside the Markdown file immediately and inserts a relative link. Undoing the link or discarding edits leaves the PNG in place. The preview loads relative PNG, JPEG and WebP images within the session folders. Remote images stay offline and show their alt text.

In wide Preview and Write panes, a single-page file with multiple headings opens with its outline on the left. Choose **Outline** to show or hide the heading hierarchy. The outline stays beside the document as you scroll. Select a heading to jump there, even on another page.

In **Write**, select text and use the toolbar for bold, italics, strikethrough, inline code or a link. With no selection, type over the highlighted placeholder. Heading, list and quote buttons apply to the current line or selected lines. Select text to reveal its Markdown markers.

- Press **Enter** to continue a list, checklist or quote. Numbered lists count up and new tasks start unchecked. Press **Enter** on an empty item to stop. **Shift+Enter** inserts a plain line break.
- Press **Tab** to nest a list item or quote and **Shift+Tab** to move it back. You can also select several items first.
- Choose **Edit table** in Preview or put the cursor in a table and choose **Table** in Write. Outside a table, **Table** inserts one below the current line. Edit the cells, use **+ Row** and **+ Column** to expand the grid, or use the × beside a row or column to remove it. The menus above the columns set text alignment. Changes go directly into the unsaved file. Choose **Done** to return to Write, where you can undo the grid edits together.

Return to **Preview** to see rendered tables or follow a link. Web links open in the built-in browser. Relative file links open within the workspace.

Press **⌘F** on macOS or **Ctrl+F** on Windows to find text in the open file, or choose **Find in file** with **⌘K** or **Ctrl+K**. The search ignores case and covers all pages of a long file. It starts at the cursor, and text selected on one line becomes the search text. **Enter** goes to the next match, **Shift+Enter** goes back, and **Esc** returns to the text at that match. When you move the cursor away from a match, the bar shows how many there are. In **Preview**, the first match opens **Source**. The search text stays when you switch files. Closing the file closes the bar.

Press **⇧⌘F** on macOS or **Ctrl+Shift+F** on Windows, or choose **Find in files** in search, to find text in all folders of the session. It is plain text and case does not matter. The lines are listed under their file. **Enter** or a click opens the file at that line. Press the shortcut again to go on with the same list, or type to replace the text.

In Git repositories, including nested ones and submodules, this covers tracked and new files but not ignored ones. A repository or submodule inside `vendor`, `node_modules` or another folder that search skips is left out. In other folders it covers the files that search lists, up to 2 MiB each. Binary files are left out, and so are files that `.gitattributes` marks as `binary` or `-diff`. The list holds up to 200 lines, with 20 from each file, and says when there are more. A search stops after 20 seconds. The files are read as they are on disk, so save your edits to find them.

The editor handles UTF-8 files up to 2 MiB. Pressing Save again during a write queues the last version you explicitly saved. Later edits stay in the editor. A failed write cancels the queued write and leaves your edits open. It pages large documents, checks for external changes before saving and pauses waiting queues on a save conflict. Generic `file:line[:column]` and `file#L12` links open files inside the workspace. Quote paths containing spaces. There is no debugger.

In **New session → Project folders**, choose **Clone from GitHub…**. The clone is added to the draft for review before you start the session. This uses the [GitHub CLI](https://cli.github.com/) after `gh auth login`. Nothing is listed until **Allow scan**. **Recent commits** is the default and uses [GitHub’s recent contribution history](https://docs.github.com/en/graphql/reference/users). **All accessible** includes personal, organisation and collaborator repositories. Results depend on the account’s access. Pages contain up to 50 names and visibility flags. Select a repository and parent folder to request a filtered clone into a new directory.

## Find Git projects

Open **+ → Find Git projects…** and choose a host. Nothing is listed until you click **List repositories**. Results depend on your account and token permissions.

| Host | What to enter |
| --- | --- |
| GitHub | Leave the token blank to use a signed-in GitHub CLI, or enter a GitHub access token. |
| GitLab | Enter the HTTPS server URL and access token to list projects you’re a member of. |
| Forgejo or Gitea | Enter your server’s HTTPS base URL and access token. Forgejo defaults to Codeberg. |
| Bitbucket Cloud | Enter your workspace slug, Atlassian account email and API token. |
| Azure DevOps | Enter your organization name and personal access token. |

Use **Filter loaded projects** to narrow the results or **Load more** for another page when available. Choose **Clone & add…** and select a parent folder. The repository needs a new directory under that folder. After cloning, review the folders and worktree settings, then choose **Start session**. Closing setup leaves the clone on disk.

For another host, choose **Git URL** and paste an HTTPS clone URL without credentials. For an existing checkout, choose **Local → Choose folder to search…**. initd checks that folder and its immediate subfolders. Choose **Add folder** to use an existing checkout.

**Credentials and privacy.** Check the server address before entering a token. Give it only the read access needed to list repositories. initd uses curl for token-based listings and sends the token to the selected service. It does not save that token in the session or pass it to Git. For private clones, configure Git credentials separately. If you listed repositories through GitHub CLI, initd uses that CLI to clone them too.

## Git worktrees

Reusing folders or opening a template shares the files on disk, even inside a linked checkout. Concurrent agents can overwrite each other’s work. Files warns about overlapping tabs and running chats. When sessions overlap, initd asks agents to use read-only actions in the affected folders and suggest a worktree before editing. This instruction does not lock the files.

To isolate an existing tab, right-click the session tab and choose **Switch to worktree…**. Select the repositories and confirm. Finish active work, resolve the queue, save files and close terminals first. Sessions tied to automations cannot switch. Your chat history and draft stay in the tab. Each selected repository starts at its last commit. Uncommitted edits stay in the original checkout. The affected editor tabs close, indexing turns off and unrestricted access resets. The next message starts a fresh provider conversation.

1. Use **+** to set up a tab. For branch review, cleanup or creation with a separate branch topic, choose **New chat…** in **Files**. The status beside it describes the current chat.
2. In **New chat with these folders**, leave **Share folder** selected for common resources. Choose **Isolate in Git** for each repository that needs separate edits. Select the repository root with a local branch and at least one commit. Non-Git folders stay shared.
3. Enter an optional branch topic and select **Start new chat**. Each isolated checkout starts at its source’s committed HEAD in a new sibling directory. The branch includes the repository, topic and a unique suffix. Keep the parent directory writable. The original retains all pending changes. Folder order determines the terminal’s starting directory.
4. Save and commit in the isolated checkout. Choose **Review commits** to see the patch and pending files. Stop agents and external writers, close project terminals and save both checkouts. **Fast-forward source to reviewed commit** updates one repository at a time. Review again if either tip changes.

If the combined patch exceeds 2 MiB, choose **Show first patch**, read each file with **Next file**, then choose **Finish file review**. If an individual patch exceeds the limit, use Git to review and integrate it. The app keeps fast-forward unavailable for that review.

A new worktree lacks ignored files such as `.env` and installed packages. To prepare it, open **Project commands** from **⌘K** or **Ctrl+K** and tick **Set up new worktrees** beside one of your saved [commands](#side-panel). When you create a worktree from that folder, initd shows the command and asks before running it in a terminal in the new folder. `INITD_SOURCE` holds the path of the original folder, so `cp "$INITD_SOURCE/.env" .` copies the file on macOS. In PowerShell, write `$env:INITD_SOURCE`. Tick **Always run this command in new worktrees** to skip the question until you change the command. The chat says that the setup is running, and shows it if it fails. Automations and **Open in new chat** never run it.

If histories diverge, start with a clean isolated checkout. In its terminal, run `git merge <source-branch>` using the target shown in the dialog. Resolve conflicts, stage the resolutions and commit, or run `git merge --abort` there. Review again before updating the source. No automatic push occurs. Git worktrees share refs and history. They do not restrict access to other files.

**Recovery and removal.** Restarting restores saved paths. If a linked checkout record is unreadable, initd names it and keeps the other valid records available. Check the named record before removing a checkout. An unreadable record could refer to a dependent checkout. If creation stopped before a tab was saved, check **Files → New chat… → Git worktrees → Open in new chat** for each completed checkout. If verification fails, inspect `git worktree list` in the source and preserve both folders. Check the original branches and paths before retrying. An interrupted creation may require manual Git repair. Never force removal to clear a warning.

After integration, close the isolated tabs, remove template references, stop external writers and review again from another tab. **Remove clean checkout · keep branch** requires a verified checkout with all commits integrated. Move untracked and ignored files to safety first. Saved conversations keep their previous paths. Closing a tab alone keeps its checkout.

## Multi-repo projects

<picture><source media="(prefers-reduced-motion: reduce)" srcset="../../website/assets/flick-code.png"><img align="right" src="../../website/assets/flick-code.gif" width="144" alt=""></picture>

**One feature can span several repositories.** Open `api` and `web` together in one session. Trace a shipping rule from the backend calculation to the amount shown at checkout. Switch repositories in **Git changes** to check each branch, history and diff separately.

1. Choose **+** to start a session. In **Files**, add the project folders before your first prompt. Put your primary working folder first. The terminal starts there.
2. Reference the relevant files and name the repositories in your request. For example, “Check how `api` calculates shipping and how `web` displays it. Report findings by repository. Leave the files unchanged.”
3. To get a second opinion, mention the other provider and name the repository to verify. Review each repository’s diff in **Git changes**.

With several folders, open **Preview prompt → Session folders** to see the numbered labels and Git guidance sent separately from your message. Folder numbers follow the order in Files. Two folders with the same name still have different numbers.

A folder can also contain nested Git repositories. Check the target repository before running a command, especially when two folders contain the same filename.

## Side panel

Press **Ctrl+T** or **⌘T** or click the split rectangle on the right rail. Enter a URL such as `localhost:5173`, find a workspace file, or choose **Terminal**, **Browser** or **Notes**. Use **↑** and **↓** to select a result, **Enter** to open it and **Esc** to clear the search. With the field empty, click **…** to search all files and actions.

Drag the left edge to resize. **Split below** opens a second launcher with its own tabs. Drag the horizontal divider to resize both panes. **Merge panes** keeps the tabs. Use **+** for another tab, **×** to close the selected tab, and **Ctrl+Shift+B** or **⇧⌘B** to hide or restore the panel.

- **Browser** uses Microsoft Edge WebView2 on Windows and Apple WebKit on macOS. Back, Forward, Reload, **Annotate**, the address bar (**Ctrl+L** or **⌘L**), **Copy link** and **Browser settings** share one row above the page. The address bar names the site. Select it to see and edit the whole address. Enter search terms or a web address. While a page loads, Reload stops it. In a narrow panel the buttons on the left make room while you type. Open **Browser settings** to choose the search engine for all browser tabs. **System default** uses the macOS web search preference when supported, otherwise Google on macOS and Bing on Windows. Use an explicit URL such as `https://intranet` for a single-word host. **Copy link** copies the loaded URL, including its query and fragment, even if you have started typing another address. HTTP and HTTPS links in replies open in a new tab when selected. By default, tabs share a persistent browser profile on this device. A site's pop-up links open in the current tab.
- **Browser settings → Session-only cookies** applies to new tabs. Existing tabs keep their current setting. Check **This tab** to see which mode is active. Temporary browser data clears when the last session-only tab closes. Switching modes leaves the persistent profile intact.
- **Browser settings → Clear browser data** (macOS) removes cookies and website data of all sites. Close your other browser tabs first.
- **Annotate** with the pen. Click an element or drag a rectangle on the captured viewport, add a comment, then select **Add to chat**. The main draft gets the marked screenshot, page address without the query or fragment, bounds, and a CSS selector when available. Review the full screenshot for private content before sending. Cancel leaves the draft unchanged.
- The **Agent** switch in **Browser settings** is off by default. Turn it on before you send a prompt in the main chat to share the browser tabs of this session. Then ask Claude or Codex to open, read, capture, scroll, click or fill in a page. They work in [tabs of their own](#see-where-an-agent-is) unless you ask for yours. Their questions [appear in the chat](#what-agents-may-do-in-your-browser). Handle sign-in and secrets yourself. Entering a password [closes the site to agents](#passwords-and-agents). FreeHand and scheduled prompts have no access to the browser. Finish any running background work before you turn the switch on. The next provider process receives the new connection.
- **Terminal** opens Windows PowerShell or your macOS shell in the first working folder, or your home directory when no folder is open. Use the toolbar to search, copy output or interrupt a running command. Choose **Restart** after the shell exits. The shell runs locally. Hiding or changing tabs keeps it alive. Closing its tab stops the shell and its child processes. Drag across text to copy it on release. Double-click to copy a single visible row. The selection stays highlighted for **Add to chat**. A blank selection leaves the clipboard unchanged. Hold **⌘** on macOS or **Ctrl** on Windows and point at a web address or a file with a line, such as `src/cart.ts:42`. If it is underlined, a click opens it. The full path or address shows first. Only files in the session folders are links, and only when the path can mean just one of them. Text that ends right at the edge of the panel may be cut off, so it stays plain. An address over several rows may also turn plain when the panel changes size. Press **⌘F** on macOS or **Ctrl+F** on Windows to search terminal output, including up to 2,000 rows of scrollback. **Enter** goes to the next match, **Shift+Enter** goes back, and **Esc** returns to the shell. After a failed command in zsh or a supported PowerShell session, **Add to chat** appends the command, exit code and recent output to your current draft. Starting another command clears the offer. Check for credentials before sending.
- **Commands** holds the commands you save for a project folder, such as `npm run dev`. Choose **+** beside the heading to add the first one and the pencil to edit or remove them. A name is optional. Select a command to run it in a terminal tab in that folder. When it has ended, the tab shows how, and **Run again** starts it once more. A failed command offers **Add to chat** in every shell. If the panel is too low to show them all, find the rest with **⌘K** or **Ctrl+K**. initd runs only commands that you typed there, and only when you choose one. A chat in a [worktree](#git-worktrees) has the commands of its project and runs them in the worktree.
- **Notes** is a temporary lined scratchpad. **Copy note** puts the text on your clipboard. **Add to chat** appends the note to the main draft without sending it. Closing a tab containing text asks you to **Keep editing** or **Discard note**. Empty tabs close immediately. When you quit, **Review note** takes you back to a note, even in another session. Notes are discarded when you exit.

### What agents may do in your browser

A question from Claude or Codex appears above the message box and names the agent, the action, the site and the full address. The bar above the page shows **Waiting for your answer** and a **Show question** button. A question waits up to 10 minutes and ends with the turn or when the page changes.

- **Allow once** covers this one action.
- **Allow for this session** lets this agent open and read this site without more questions. That includes screenshots and scrolling. It counts for the exact address before the first `/`, so `docs.example.org` and `example.org` are two sites. Claude and Codex are asked for separately. One answer covers all pages on `localhost` and other addresses of this computer.
- **Clicking, typing and answering a page’s question** ask every time, except in Bypass and Full access on macOS. The question shows the control in the page's own words, such as “Show password”, and where a link or form leads. A page can choose misleading words, and its code can do something else with a click, so check the page too. If the control, its words or that address changes while the question is open, nothing is clicked or typed.
- An address with a `?` or `#` part can carry data to a site, so it asks even on an allowed site, unless the open page links to it. The path of an address can carry data too, and that does not ask. Allow a site for the session only if you trust it with what the agent reads elsewhere.
- A **screenshot** of a page that shows a frame from a site the agent may not read asks each time and names that site, except in Bypass and Full access. Before macOS 15.4, initd can miss a frame that the page keeps in a closed shadow root, and then it does not ask. If a site in a frame is closed after a password, there is no screenshot.
- On a page where a card number or one-time code is filled in, reading, screenshots and scrolling ask each time, even on a site you allowed for the session, except in Bypass and Full access. That also counts if you fill it in while the agent is reading.

What happens without a question depends on the permission mode:

| Mode | Open, read and scroll | Click, type and answer a page |
| --- | --- | --- |
| Claude **Bypass**, Codex **Full access** | Never ask | Never ask on macOS, ask each time on Windows |
| Plan, Read only | Ask | Refused |
| Modes that deny prompts | Only what you allowed earlier in the session | Refused |
| All others | Ask | Ask each time |

If you choose a stricter mode during a reply, it counts at once, also for a question that is already open and an action that is still running. The same goes for a site that you remove in **Browser settings**. If the agent may not go on then, it does not get what it has just read, and you are asked again unless the mode never asks. What it has already clicked, typed or scrolled stays done. A looser mode counts from the next prompt.

**In Bypass and Full access a web page or file could trick an agent** into opening one of your signed-in sites, passing on what it reads there and, on macOS, clicking and typing there as you. It could send a message or buy something without a question. Share a tab in these modes only if you accept that. A site where you entered a password still [closes to agents](#passwords-and-agents) in these modes, and agents cannot click or type on a page that shows a password field.

- **Moves to another site.** For a minute after an agent's action, and as long as you do not use the page yourself, the page cannot move to a site that the agent may not read. The panel names the site, and the agent has to ask for the address. Bypass and Full access stop only moves to a site that is closed after a password.
- **You have to see the page** for an agent to change it. In a tab behind another one, or in another session, it can only read. Switching tabs or sessions does not end access.
- **The list of tabs** needs no question. It tells an agent the title and address only of pages that it may read, without the part after `?` or `#`.
- **To end access** of one agent, choose **Stop** above the page. To end it for both, turn **Agent** off or close the last browser tab or the session. **Browser settings → Allowed for this session** lists your answers, each with **Remove**. Answers are not saved and end when you quit initd.
- **Local pages without asking** in **Browser settings** lets agents open and read pages of this computer without a question. It is off by default and is saved. Other devices on your network do not count as local.

### See where an agent is

While **Agent** is on, a bar above the page names the site first and then who is there, such as **Claude is using this tab · Clicked “Save”**. The name of a button is in the page's own words. A line in the agent's colour runs around the page, and the tab has a dot, so you also find it behind another tab.

On macOS **a pointer with the agent's name** glides to a control before the agent clicks or types there. A ring shows the click. Claude's is orange. Codex's is white, or black in a light theme.

- It is not your mouse. Yours never moves, and clicks go through the pointer to the page.
- initd draws it above the page. The site cannot see, cover or fake it, and it is not in the agent's screenshots. A site decides where its buttons are, so it decides where the pointer goes.
- When it arrives, initd checks everything again. If the control has changed or moved meanwhile, nothing is clicked.
- With **Reduce motion** it jumps. On Windows there is no pointer yet.

**Tabs of their own.** An agent opens a new tab for its work unless you ask it to use yours. The new tab comes to the front, except while you type in the panel or the other agent works in the tab you see. Then it stays behind. An agent can have up to eight tabs. It closes only tabs that it opened and that you have not used.

**Claude and Codex together.** The one that clicks or types in a tab holds it until its turn ends or a minute passes. The other one can read there, but is told to use a tab of its own.

- **Take over** makes the agent wait in this tab. A click or key press in the page does the same, and so does opening an address, **Back**, **Forward** or **Reload**. On Windows not every click is noticed, so use the button there.
- **Give back** lets it go on. A new turn starts without the pause.
- **Stop** ends all browser access of that agent in this session, in every tab. **Let Claude in again** or **Let Codex in again** takes that back. The turn itself goes on. Stop that in the chat.

### When a page asks something

A message or question of a page appears in a bar between the address and the page and starts with the site, such as **example.org asks**. A page can draw a box that looks like a question of initd, but only inside the page.

- **Messages, yes or no, and a text:** choose **OK** or **Cancel**. From the second one on, **No more dialogs from this page** answers the rest with Cancel until you open another page.
- **Leave this page?** appears when you go on, reload or close the tab with something unsaved. Quitting initd does not ask. On Windows, closing a tab does not ask either.
- **Sign-in of a site or router:** enter the name and password in the bar. **Not encrypted** means that others on the way can read it. initd does not save it, and the site [closes to agents](#passwords-and-agents).
- **Choose file…** opens the file window of your system, for uploads. Your own click in the page opens it at once.
- **Camera and microphone** stay off in the browser on macOS. On Windows you can allow a permission once.

A question in a tab behind another one waits, and the tab gets a dot. The buttons work after a moment, so a click meant for the page does not answer.

**Agents** that may read the site see what the page asks. They can answer messages, yes or no and a text, under the same rules as a click. Only you can answer a sign-in, a permission, a file choice, a question that asks for a password and one that closes your tab, also in **Bypass** and **Full access**. From a closed site an agent hears nothing.

### Ads and trackers

The browser blocks ads and trackers from the start. initd carries a list of about 100,000 domains from [EasyList and EasyPrivacy](https://easylist.to/). When a page asks another site on that list for something, the request is never sent. On Windows, WebSocket connections are not covered. You can still open a listed site yourself.

Both switches are in **Browser settings**:

- **Block ads and trackers** is for all tabs and works from the next page you open.
- **On this site** is for the site of the open page. Turn it off if the site does not work or refuses you. The page reloads, and initd remembers the site by its name in your settings, also from a tab with session-only cookies.

Local addresses are never blocked, so your own pages keep all their files. That means `localhost`, names without a dot, names that end in `.localhost`, `.test`, `.local`, `.internal` or `.home.arpa`, and the addresses of private networks. HTML previews in chat work as before.

- Some empty boxes stay where ads were, and ads from the site's own address still get through. Some rules of the original lists are left out because they cover only single paths or pages.
- On macOS, WebKit prepares the list when you open the first browser tab after an update, which takes about two seconds. A page that you open in that time waits up to a second and then loads without blocking. **Browser settings** says so, and **Reload** blocks from then on.
- On Windows, frames from other sites are covered only with a recent WebView2 Runtime. **Browser settings** says when they are not.
- The list changes only with a new version of initd. The app never fetches it.

### Fill in a login on macOS

macOS does not offer logins by itself in initd's browser, so you open the list of the Passwords app yourself:

1. Click the name or password field of a sign-in page. A key button appears beside **Copy link**.
2. Choose the key button, then **AutoFill → Passwords…** in the menu that opens.
3. Choose the login. macOS puts it into the page.

A right-click in the field and **Edit** in the menu bar have the same **AutoFill → Passwords…**.

- The list belongs to macOS and may show your logins for other sites too. Check the address before you choose. initd sees nothing of the list.
- The key button is only there on `https` pages. It is missing on `localhost` and private addresses, because an agent may run the server there, and in a frame from another site. The other two ways work everywhere, so take care on such pages.
- Agents can neither open the list nor use a shared tab while you choose. They can again once you click or type in the page or elsewhere in initd. When the password arrives, the site [closes to agents](#passwords-and-agents).
- If nothing arrives, choose **Edit → Open Passwords App** and copy the login from there. Any program on your Mac can read the clipboard, also one that an agent runs, so copy something else afterwards.
- If your version of macOS has no AutoFill in the **Edit** menu, there is no key button either.
- initd does not save passwords. On Windows, copy them from your password manager.

### Passwords and agents

Once a password is entered on a site in the built-in browser, agents lose access to that site in every tab and session. This applies to Claude and Codex, whatever you allowed before and also with **Bypass** or **Full access**. A waiting or running browser request is refused, and agents cannot ask you to open the site.

To give access back, leave the page where the password was entered, open **Browser settings** and choose **Let agents in again**. Then turn on **Agent** and send a new prompt.

- A site is its registered name with everything below it, on every port. `login.example.org` also closes `app.example.org`, but `news.co.uk` and `bank.co.uk` are two sites. initd knows such endings from the [public suffix list](https://publicsuffix.org/). For `localhost` and numeric addresses it is the whole host. A password in a frame from another site closes both sites.
- Some sites keep a part of a page to themselves, in a closed shadow root. Before macOS 15.4, initd opens such parts as the page makes them, and the page's own code could notice that. It still misses one that comes with the page's HTML, or that a page makes in a way that gets around this. An agent can then click or type beside a password field there. Before macOS 27, any text that you type in a closed part can close the site, just in case.
- The page that holds the password stays closed for as long as it lives, also when you return to it with Back. **Annotate** is off there too.
- Agents cannot click or type on a page once a password field is on show there, even while it is empty. A click could show the password before you type it, and typing would move your keyboard to another field. They can still read the page, scroll and open other pages. A login box that is still closed does not count if the page has taken it out of view completely. One that is only transparent, off the screen or folded away in a closed section still counts.
- Before an agent clicks, types or opens a page, initd takes your keyboard out of the shared page, so that nothing you type lands there. On macOS, the page cannot take it back by itself, also not after you have clicked in it and gone back to the chat. The same goes for a page that opens within about ten seconds, or that the action started to load. It ends when that page has opened and you go into it. To go on typing, click in the page or reach it with **Tab** or VoiceOver. A page that you open from the address bar gets the keyboard as usual, unless you have gone on somewhere else before it is there, with a click or with the keyboard. A question above the page counts as somewhere else too. On Windows, a page may take the keyboard back, and none of this has been tried there yet. Look where you are typing before you enter anything secret beside a shared page.
- A password that the page filled in by itself, such as the details of a demo login, closes only that page, and only while it is there. The rest of the site stays open to agents.
- The site stays closed after a restart, because you may still be signed in. initd saves the names of closed sites and nothing else about them. Names from tabs with **Session-only cookies** are never saved, and those sites are open again after a restart. If it cannot read that list, every site is closed until you choose **Let agents in again** there. From a tab with session-only cookies, that lasts until you quit initd.
- Before each action, initd checks the page for a password. It checks again before an agent gets text or a screenshot. If a page does not answer within a second, the action is refused.
- On Windows, a page that has or had a password field is closed to agents even while the field is empty. Screenshots are also refused when the page shows a frame from another site. The check runs beside the page's own code there, so a hostile page can fake it. With an older WebView2 Runtime, a password in a frame inside another frame may not close its site.

This does not cover everything:

- The site itself receives the password. An agent that controls the site, such as a local server it wrote, can read it.
- initd knows a password field by its type, by names, labels and hints such as “Password”, and by a **Show password** button that puts a plain one in its place or gives it the same name. A plain text field without any such sign looks like any other field. So initd misses two kinds of **Show password**: a new field with its own, different words, such as “Visible” instead of “Password”, and a new field without any words that sits somewhere else on the page. Both are noticed if they keep the name of the password field, unless that field stays in plain view beside them. If you can still scroll back to it, a new field with the same name also needs different words of its own to count as another one.
- A page may fill its password field by its own code while you type. If that takes longer than half a second, the password is noticed only when an agent next tries to use the page.
- An agent's click on a page where the password field is still hidden is allowed. If that click makes the page draw the whole login box again with a plain field, initd may not notice.
- On a page that may not run scripts, a typed password is noticed only when an agent next tries to use that page.
- Signing in without a password, such as with a passkey or a code from an e-mail, closes nothing. Agents then act as you there.
- Signing in through another service closes the site where you typed the password, not every site that uses that sign-in.
- After **Let agents in again**, an agent acts as you on that site.
- The rule covers the built-in browser. Programs that an agent runs on your computer run as you and could change or delete the saved list.

## A fast text editor, even on its own

A quick edit should feel instant. Open a script, fix a typo or preview a Markdown file without signing into an AI provider. The editor runs natively in Rust. The side browser uses WebKit on macOS and WebView2 on Windows, so the app ships without a separate browser engine.

- **From a failing test to a draft.** In a supported shell, select **Add to chat** to bring the command, exit code and recent output into a draft. Check it before sending.
- **From a page to a precise request.** Mark the affected control in the [built-in browser](#side-panel), add a comment and send the annotated screenshot.
- **From a fix to a second opinion.** Let Claude Code fix the free shipping cutoff and ask Codex to check what happens after a discount. You can [reverse their roles](workflows.md#group-chat) or use either agent on its own.

Open [website/index.html](../../website/index.html) in a browser for the product tour and guides. The site works offline.

---

[Manual](README.md) · [Chat and agents →](chat.md)

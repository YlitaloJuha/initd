[← Manual](README.md) · [initd](../../README.md)

# Editing and navigation

[The workspace](#the-workspace) · [Settings](#settings) · [Shortcuts](#shortcuts) · [Files and repositories](#files-and-repositories) · [Multi-repo projects](#multi-repo-projects) · [Side panel](#side-panel) · [A fast text editor, even on its own](#a-fast-text-editor-even-on-its-own)

## The workspace

Flick, the fox on the app icon, waves when you open a new chat. Flick types beside the current step while an agent works and curls up below short replies when all agents are idle. Turn on **Reduce motion** in **Settings → Appearance** to keep Flick still. The fox on the left opens Agents, the terminal icon opens a shell, and the blinking cursor indicates work in progress.

Each top tab has its own draft, folder list and side panel. Tabs pointing to the same folder edit the same files. Manage folders in the **Files** sidebar. Use the folder-plus icon to add folders or **×** beside a folder to detach it from the session. Detaching leaves files on disk. A session with previous turns, queued work or schedules keeps its original folders. Selecting new folders then starts another session.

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

A warning names other sessions using the same files. Turn on **Use worktree** beside each Git root you want to isolate. Hover over **Git worktrees** or its info icon for an explanation. **Save template** remembers the source folders and isolation choices. Each start creates a fresh checkout for each selected repository.

Saved templates appear at the top of **New session**. Select one to fill in the name, color and folders, or choose **+ New template** to begin with the active tab’s folders. Use **−** to remove a folder and **+ Add folders** to browse. **Start session** uses your changes without updating the saved template.

Switching tabs keeps the original terminal running in its own project and revokes agent access to the browser. Closing a tab hides the session. Reopen it using the **Sessions** history icon on the left, or press **⇧⌘T** on Mac or **Ctrl+Shift+T** on Windows for the last one. The speech bubble on the right focuses the active chat or toggles it alongside the editor. The tab list, project folders and drafts survive an app restart. Live terminals, editor buffers, browser tabs and temporary notes belong to the running app.

Files and Git open on the left. Use **Add file** in the Files header to create a file at the selected project’s root, or hover over a folder and click its document-plus button to create one there. Selecting a file puts the editor in the centre and the conversation on the right.

Open **Agents** to see background work across sessions. Use the chevron to collapse a session or select its name to switch to it. Each running agent shows elapsed time. The stop icon beside a task stops that agent when supported. **Stop all Codex work in this session** or **Stop all Claude work in this session** stops all background work for that provider in that session.

The [thumbnail stack and agent list](../chat-thumbnail-stack.md) sit inside chat. Thumbnails appear on the right when there’s space and form a compact row on narrow screens. Select one to preview the image or return to its message. The running turn’s status, with a spinner, sits directly above the composer, and the send button becomes **Stop** until the turn ends. The agent list shows each agent’s running time and a Stop control, and finished agents fold into one row. It sits in the right margin above the thumbnails, or above the composer when the chat is too narrow for a margin. Notices float just above the composer until you dismiss them, so nothing moves when one appears. Select an agent to see its status and recent steps. **Settings → Appearance** shows or hides each one. Click the magnifying glass on the left or use **Ctrl+K** (**⌘K** on macOS) for search.

Search, `@` in the composer and the side panel list the closest file name first. An exact name leads, with or without its extension. Then come names that start with your text, names with a word that does, and names that contain it. Files that only match by folder come last, and shorter paths go before longer ones. Type a slash, as in `ui/chat`, to match the whole path. In search, an action goes first once you type a word of its name.

From three letters, search also finds messages by what you or an agent said in any chat. They come after the names: this chat first, then the chats used last, with up to five messages from each and 15 in all. Choose one to open the chat at that message, which is marked for a moment. To go through all matches in one chat, use [Find in this chat](chat.md#sending-and-reviewing). Tool output is not searched.

To reuse a project, open **Sessions** on the left and right-click a session to choose **New session with same folders**. A new session resets elevated permissions.

### Settings

Open the gear at the bottom right or type `/settings`. Select a section in the left sidebar. The content scrolls independently.

- **Appearance** lets you follow the system, select Light or Dark, pick a theme, adjust the frame glow and reduce motion. The default is **Neutral** in Dark mode. Light and Dark both use white highlights. Try **JetBrains Grey** in either mode. Colored themes tint the frame glow, Flick’s tail, the main Git branch, sliders and switches. Neutral keeps the tail and branch blue.
- **Interface scale** enlarges or shrinks everything from 80% to 150% of the default interface size, on top of the display’s own scaling. The new 100% matches the previous 110%. Use **Ctrl +** and **Ctrl −** (**⌘** on macOS), or **Ctrl 0** for 100%. The smallest window grows with the scale so layouts keep their room.
- **Scroll speed** sets how far the mouse wheel and trackpad move everything in initd, from 25% to 300% of the system speed. Ctrl or ⌘ with the wheel still zooms at its usual speed.
- **Typography and layout** starts with 15 px Inter for chat, 13 px [JetBrains Mono](../../assets/fonts/OFL.txt) for code and an 840 px maximum chat width. Existing settings keep their saved sizes. Both stacks can be hidden. Restore defaults keeps your custom themes.

### Shortcuts

Hold **Ctrl** on Windows or **⌘** on macOS to see shortcut badges next to the controls. Release the key to hide them. Click the hint at the bottom left to keep the badges visible, then press **Esc** to dismiss them. The badges reflect what has focus. For example, the terminal keeps its shell commands.

If **Ctrl** only shows badges after a click in Parallels Desktop, the VM may be delaying the key press. On the Mac, open **Actions → Configure → Hardware → Mouse & Keyboard** and set **Keyboard** to [Optimize for games](https://kb.parallels.com/en/116994). Leave **Mouse** unchanged. This sends modifier keys to Windows immediately and can affect other shortcuts throughout the VM.

Use the same modifier with the keys below.

| Key | Action |
| --- | --- |
| K | Search files, sessions, messages and actions |
| Enter | Queue the current prompt in the composer |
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

Each tab starts with indexing and sharing off. initd reads saved Rust, JavaScript, TypeScript, TSX, Python and Go files, skips ignored and hidden entries, common build and dependency directories and symlinks, and holds the index in memory. It checks for changes every 30 seconds and on workspace refresh. Choose **Refresh** after an external edit to force a content check. Unsaved edits are excluded. The scan limits include 1 MiB per file, 8,000 files, 64 MiB total, 500,000 entries and one minute. A partial index can omit matches.

Open **Lifetime usage** or **Usage → Code index** for totals across sessions, including closed tabs. **All time** covers activity since tracking started in this profile. Choose a caller and period to compare daily counts and operations. Hover over the chart for exact counts. Index updates include new builds and changed scans, even when no searches were run. Unchanged refreshes add no activity. This report works with indexing off.

Open **Index activity** for this tab's search and tool usage. **Last checked** shows when a scan finished, even if it reused all files. **Last updated** changes when the index is first built or its contents or coverage change. **Last used** identifies the latest lookup. Hover over the times for the local clock time.

- **You** counts a nonempty search after you pause typing for 450 ms or use its results, plus file impact lookups. Refreshing the index and browsing the empty search do not count.
- **Agents** counts valid `explore_code` requests from Claude and Codex, including those marked **Unavailable** during indexing. Enabling sharing alone adds no calls. Match counts describe what the index found, before the tool shortens its reply.
- These recent totals cover the current tab since indexing was enabled. Only the last 32 lookups stay in memory, with the caller, mode, symbol, time, duration and outcome. File impact entries omit paths. The activity list stores no source text or prompts. Turning off indexing clears this list. The daily totals in Usage remain available.

**Share with Claude and Codex** lets new regular chat turns query this tab's index with the read-only `explore_code` tool. Tool results contain symbol names and relative locations and can go to the selected provider and into chat history. Sharing adds no source text to prompts automatically. Existing provider tools and their own permissions still apply. FreeHand and Sleep do not receive this tool.

Uncheck sharing to revoke new lookups, including from running turns. **Turn off**, closing the tab, changing its folders or quitting initd clears the index and its grant. Already shared results remain in drafts or conversations.

## Files and repositories

Install Git for **Git** status. **Files** and **Git** have separate trees for repositories, including nested repositories. The status bar shows changes and upstream counts for the selected repository. Saved, modified text files show changes against HEAD beside the line numbers. The editor wraps narrow panes automatically until you choose **Wrap** yourself.

The status bar shows the current branch beside the Git status. Right-click the branch to copy its name.

Right-click a changed file in **Files** or **Git changes** and choose **Review changes** to read what was added and removed since the last commit, with staged and unstaged changes together. Select another file on the left to step through the rest. You can also click a deleted file, or the **+** and **−** count above an open file. New files show every line as added. Binary files and changes over 2 MiB show a short message instead. The text is read-only and leaves out unsaved edits. It follows the folder as agents finish and you save files, and keeps your place. Choose **Refresh** in the view to check sooner.

To commit, choose **Review and commit…** above the changed files. Tick the files, write a message and press **Commit 2 files**. The line beside the button names the branch and repository. initd commits exactly the ticked files as they are on disk, and leaves what you staged for other files as it is. It never pushes or amends. If you staged only part of a ticked file, the whole file is committed. When a file changed after you read its changes, initd shows it again and waits for another press. The button is off while an agent works in that folder or files are [put back](chat.md#sending-and-reviewing) there, and messages you send there wait until the commit ends.

Your Git hooks and signing run as they do in a terminal, except that nothing can ask a question there. Use a graphical prompt for your signing key. You can close the view while the commit runs, or choose **Stop**. If it fails, the message stays and the view shows what Git or the hook reported, or the end of a very long report. The message and the ticks are kept until you quit initd.

Select a repository in the vertical list under **Git changes**. The **Commit tree** below the working files shows branches, merges and the current checkout. Drag its upper divider to resize it, click its heading to collapse it, or switch between all locally known branches and the current branch. Select a commit to inspect its message and individual file diffs, or copy its SHA. Merge diffs use the first parent. History reads local objects only. Use **Refresh** to pick up new commits.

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

The editor handles UTF-8 files up to 2 MiB. It pages large documents, checks for external changes before saving and pauses waiting queues on a save conflict. Generic `file:line[:column]` and `file#L12` links open files inside the workspace. Quote paths containing spaces. There is no debugger.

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

A new worktree lacks ignored files such as `.env` and installed packages. To prepare it, open **Project commands** from **⌘K** or **Ctrl+K** and tick **Set up new worktrees** beside one of your saved [commands](#side-panel). When you create a worktree from that folder, initd shows the command and asks before running it in a terminal in the new folder. `INITD_SOURCE` holds the path of the original folder, so `cp "$INITD_SOURCE/.env" .` copies the file on macOS. In PowerShell, write `$env:INITD_SOURCE`. Tick **Always run this command in new worktrees** to skip the question until you change the command. The chat says that the setup is running, and shows it if it fails. Automations and **Open in new chat** never run it.

If histories diverge, start with a clean isolated checkout. In its terminal, run `git merge <source-branch>` using the target shown in the dialog. Resolve conflicts, stage the resolutions and commit, or run `git merge --abort` there. Review again before updating the source. No automatic push occurs. Git worktrees share refs and history. They do not restrict access to other files.

**Recovery and removal.** Restarting restores saved paths. If creation stopped before a tab was saved, check **Files → New chat… → Git worktrees → Open in new chat** for each completed checkout. If verification fails, inspect `git worktree list` in the source and preserve both folders. Check the original branches and paths before retrying. An interrupted creation may require manual Git repair. Never force removal to clear a warning.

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
- **Annotate** with the pen. Click an element or drag a rectangle on the captured viewport, add a comment, then select **Add to chat**. The main draft gets the marked screenshot, page address without the query or fragment, bounds, and a CSS selector when available. Review the full screenshot for private content before sending. Cancel leaves the draft unchanged.
- The **Agent** switch in **Browser settings** is off by default. Turn it on before you send a prompt in the main chat to share that browser tab. Then ask Claude or Codex to open, read, capture, scroll, click or fill in a page. Their questions [appear in the chat](#what-agents-may-do-in-your-browser). Handle sign-in and secrets yourself. Entering a password [closes the site to agents](#passwords-and-agents). FreeHand and scheduled prompts have no access to the browser. Finish any running background work before you turn the switch on. The next provider process receives the new connection.
- **Terminal** opens Windows PowerShell or your macOS shell in the first working folder, or your home directory when no folder is open. Use the toolbar to search, copy output or interrupt a running command. Choose **Restart** after the shell exits. The shell runs locally. Hiding or changing tabs keeps it alive. Closing its tab stops the shell and its child processes. Drag across text to copy it on release. Double-click to copy a single visible row. The selection stays highlighted for **Add to chat**. A blank selection leaves the clipboard unchanged. Hold **⌘** on macOS or **Ctrl** on Windows and point at a web address or a file with a line, such as `src/cart.ts:42`. If it is underlined, a click opens it. The full path or address shows first. Only files in the session folders are links, and only when the path can mean just one of them. Text that ends right at the edge of the panel may be cut off, so it stays plain. An address over several rows may also turn plain when the panel changes size. Press **⌘F** on macOS or **Ctrl+F** on Windows to search terminal output, including up to 2,000 rows of scrollback. **Enter** goes to the next match, **Shift+Enter** goes back, and **Esc** returns to the shell. After a failed command in zsh or a supported PowerShell session, **Add to chat** appends the command, exit code and recent output to your current draft. Starting another command clears the offer. Check for credentials before sending.
- **Commands** holds the commands you save for a project folder, such as `npm run dev`. Choose **+** beside the heading to add the first one and the pencil to edit or remove them. A name is optional. Select a command to run it in a terminal tab in that folder. When it has ended, the tab shows how, and **Run again** starts it once more. A failed command offers **Add to chat** in every shell. If the panel is too low to show them all, find the rest with **⌘K** or **Ctrl+K**. initd runs only commands that you typed there, and only when you choose one. A chat in a [worktree](#git-worktrees) has the commands of its project and runs them in the worktree.
- **Notes** is a temporary lined scratchpad. **Copy note** puts the text on your clipboard. **Add to chat** appends the note to the main draft without sending it. Closing a tab containing text asks you to **Keep editing** or **Discard note**. Empty tabs close immediately. Notes are not saved across app restarts.

### What agents may do in your browser

A question from Claude or Codex appears above the message box and names the agent, the action, the site and the full address. The browser panel shows **Waiting for your answer** and a **Show question** button. A question waits up to 10 minutes and ends with the turn or when the page changes.

- **Allow once** covers this one action.
- **Allow for this session** lets this agent open and read this site without more questions. That includes screenshots and scrolling. It counts for the exact address before the first `/`, so `docs.example.org` and `example.org` are two sites. Claude and Codex are asked for separately. One answer covers all pages on `localhost` and other addresses of this computer.
- **Clicking and typing** ask every time, except in Bypass and Full access on macOS. The question shows the control in the page's own words, such as “Show password”, and where a link or form leads. A page can choose misleading words, and its code can do something else with a click, so check the page too. If the control, its words or that address changes while the question is open, nothing is clicked or typed.
- An address with a `?` or `#` part can carry data to a site, so it asks even on an allowed site, unless the open page links to it. The path of an address can carry data too, and that does not ask. Allow a site for the session only if you trust it with what the agent reads elsewhere.
- A **screenshot** of a page that shows a frame from a site the agent may not read asks each time and names that site, except in Bypass and Full access. Before macOS 27, initd can miss a frame that the page keeps in a closed shadow root, and then it does not ask. If a site in a frame is closed after a password, there is no screenshot.
- On a page where a card number or one-time code is filled in, every action asks.

What happens without a question depends on the permission mode:

| Mode | Open, read and scroll | Click and type |
| --- | --- | --- |
| Claude **Bypass**, Codex **Full access** | Never ask | Never ask on macOS, ask each time on Windows |
| Plan, Read only | Ask | Refused |
| Modes that deny prompts | Only what you allowed earlier in the session | Refused |
| All others | Ask | Ask each time |

If you choose a stricter mode during a reply, it counts from the next action, also for a question that is already open. A looser one counts from the next prompt.

**In Bypass and Full access a web page or file could trick an agent** into opening one of your signed-in sites, passing on what it reads there and, on macOS, clicking and typing there as you. It could send a message or buy something without a question. Share a tab in these modes only if you accept that. A site where you entered a password still [closes to agents](#passwords-and-agents) in these modes, and agents cannot click or type on a page that shows a password field.

- **Moves to another site.** For a minute after an agent's action, and as long as you do not use the page yourself, the page cannot move to a site that the agent may not read. The panel names the site, and the agent has to ask for the address. Bypass and Full access stop only moves to a site that is closed after a password.
- **You have to see the page.** An action on a page that is hidden is refused. It works again when you return to the tab. Switching tabs or sessions does not end access.
- **To end access**, turn **Agent** off or close the tab or the session. **Browser settings → Allowed for this session** lists your answers, each with **Remove**. Answers are not saved and end when you quit initd.
- **Local pages without asking** in **Browser settings** lets agents open and read pages of this computer without a question. It is off by default and is saved. Other devices on your network do not count as local.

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
- The page that holds the password stays closed for as long as it lives, also when you return to it with Back. **Annotate** is off there too.
- Agents cannot click or type on a page once a password field is on show there, even while it is empty. A click could show the password before you type it, and typing would move your keyboard to another field. They can still read the page, scroll and open other pages. A login box that is still closed does not count if the page has taken it out of view completely. One that is only transparent, off the screen or folded away in a closed section still counts.
- Before an agent clicks, types or opens a page, initd takes your keyboard out of the shared page, so that nothing you type lands there. This also covers the next page that opens. Click in the page to go on typing.
- A password that the page filled in by itself, such as the details of a demo login, closes only that page, and only while it is there. The rest of the site stays open to agents.
- The site stays closed after a restart, because you may still be signed in. initd saves the names of closed sites and nothing else about them. Names from tabs with **Session-only cookies** are never saved, and those sites are open again after a restart. If it cannot read that list, every site is closed until you choose **Let agents in again** there.
- Before each action, initd checks the page for a password. It checks again before an agent gets text or a screenshot. If a page does not answer within a second, the action is refused.
- On Windows, a page that has or had a password field is closed to agents even while the field is empty. Screenshots are also refused when the page shows a frame from another site. The check runs beside the page's own code there, so a hostile page can fake it. With an older WebView2 Runtime, a password in a frame inside another frame may not close its site.

This does not cover everything:

- The site itself receives the password. An agent that controls the site, such as a local server it wrote, can read it.
- initd knows a password field by its type, by names, labels and hints such as “Password”, and by a **Show password** button that puts a plain one in its place or gives it the same name. A plain text field without any such sign looks like any other field. That also goes for one that a **Show password** button puts somewhere else on the page.
- A page may fill its password field by its own code while you type. If that takes longer than half a second, the password is noticed only when an agent next tries to use the page.
- An agent's click on a page where the password field is still hidden is allowed. If that click makes the page draw the whole login box again with a plain field, initd may not notice.
- On a page that may not run scripts, a typed password is noticed only when an agent next tries to use that page.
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

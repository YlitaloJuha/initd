[← Manual](README.md) · [initd](../../README.md)

# Editing and navigation

[The workspace](#the-workspace) · [Settings](#settings) · [Shortcuts](#shortcuts) · [Files and repositories](#files-and-repositories) · [Multi-repo projects](#multi-repo-projects) · [Side panel](#side-panel) · [A fast text editor, even on its own](#a-fast-text-editor-even-on-its-own)

## The workspace

Flick, the fox on the app icon, waves when you open a new chat. Flick types beside the current step while an agent works and curls up below short replies when all agents are idle. Turn on **Reduce motion** in **Settings → Appearance** to keep Flick still. The fox on the left opens Agents, the terminal icon opens a shell, and the blinking cursor indicates work in progress.

Each top tab has its own draft, folder list and side panel. Tabs pointing to the same folder edit the same files. Manage folders in the **Files** sidebar. Use **+** to add folders or **×** beside a folder to detach it from the session. Detaching leaves files on disk. A session with previous turns, queued work or schedules keeps its original folders. Selecting new folders then starts another session.

Double-click a top tab or right-click it and choose **Rename and color…**. Enter a name, pick a color or **None**, then select **Save changes**. The colored dot replaces the folder icon. Hover over the tab to see the full folder list.

Choose **+** in the top bar or press **⌘N** on Mac or **Ctrl+N** on Windows. Select **+ Add folders**, [**Find Git projects…**](#find-git-projects), **Use current folders** or a saved template. The tab name and color are optional. **Start session** opens the tab. Leave the fields empty to start blank.

A warning names other sessions using the same files. Turn on **Use worktree** beside each Git root you want to isolate. **(?)** explains how it works. **Save template** remembers the source folders and isolation choices. Each start creates a fresh checkout for each selected repository.

The arrow beside **+** offers these shortcuts.

- **Start session with previous folders** opens a fresh chat with the active tab’s folders.
- **Git worktrees…** lets you [isolate selected repositories](#git-worktrees) in a new chat.
- **Start session with label template…** opens saved templates. Select one to fill in the name, color and folders, or choose **+ New template** to begin with the active tab’s folders. Use **−** to remove a folder and **+ Add folders** to browse. **Save template** stores the setup for reuse. **Start session** uses the displayed settings without saving edits to the template.

Switching tabs keeps the original terminal running in its own project and revokes agent access to the browser. Closing a tab hides the session. Reopen it using the **Sessions** history icon on the left. The speech bubble on the right focuses the active chat or toggles it alongside the editor. The tab list, project folders and drafts survive an app restart. Live terminals, editor buffers, browser tabs and temporary notes belong to the running app.

Files and Git open on the left. Use **Add file** in the Files header to create a file at the selected project’s root, or hover over a folder and click its document-plus button to create one there. Selecting a file puts the editor in the centre and the conversation on the right.

The [thumbnail stack and agent list](../chat-thumbnail-stack.md) sit inside chat. Thumbnails appear on the right when there’s space and form a compact row on narrow screens. Select one to preview the image or return to its message. The running turn’s status, with a spinner, sits directly above the composer, and the send button becomes **Stop** until the turn ends. The agent list shows each agent’s running time and a Stop control, and finished agents fold into one row. It sits in the right margin above the thumbnails, or above the composer when the chat is too narrow for a margin. Notices float just above the composer until you dismiss them, so nothing moves when one appears. Select an agent to see its status and recent steps. **Settings → Appearance** shows or hides each one. Click the magnifying glass on the left or use **Ctrl+K** (**⌘K** on macOS) for search.

To reuse a project, open **Sessions** on the left and right-click a session to choose **New session with same folders**. A new session resets elevated permissions.

### Settings

Open the gear at the bottom right or type `/settings`.

- **Appearance** lets you follow the system, select Light or Dark, pick a theme, adjust the frame glow and reduce motion. The default is **initd blue** in Dark mode. Create a theme using your own light glow, dark glow and accent. Copy and import theme JSON to share it.
- **Interface scale** enlarges or shrinks everything from 80% to 150%, on top of the display's own scaling. Use **Ctrl +** and **Ctrl −** (**⌘** on macOS), or **Ctrl 0** for 100%. The smallest window grows with the scale so layouts keep their room.
- **Scroll speed** sets how far the mouse wheel and trackpad move everything in initd, from 25% to 300% of the system speed. Ctrl or ⌘ with the wheel still zooms at its usual speed.
- **Typography and layout** starts with 15 px chat, 13 px [JetBrains Mono](../../assets/fonts/OFL.txt) for code and an 840 px maximum chat width. Existing settings keep their saved sizes. Both stacks can be hidden. Restore defaults keeps your custom themes.
- **Providers → New chats** starts with your last provider or a fixed choice of Claude or Codex. Expand a provider to select a default model, supported reasoning, Fast mode and permissions. Existing chats keep their settings. Unrestricted access always requires confirmation in the session.

### Shortcuts

Hold **Ctrl** on Windows or **⌘** on macOS to see shortcut badges next to the controls. Release the key to hide them. Click the hint at the bottom left to keep the badges visible, then press **Esc** to dismiss them. The badges reflect what has focus. For example, the terminal keeps its shell commands.

If **Ctrl** only shows badges after a click in Parallels Desktop, the VM may be delaying the key press. On the Mac, open **Actions → Configure → Hardware → Mouse & Keyboard** and set **Keyboard** to [Optimize for games](https://kb.parallels.com/en/116994). Leave **Mouse** unchanged. This sends modifier keys to Windows immediately and can affect other shortcuts throughout the VM.

Use the same modifier with the keys below.

| Key | Action |
| --- | --- |
| K | Search files, sessions and actions |
| Enter | Queue the current prompt in the composer |
| L | Focus the active browser address bar or the main prompt |
| O | Show Files and choose session folders |
| 1 | Show Files |
| 2 | Show Git changes |
| 3 | Show Sessions |
| 4 | Start a side chat |
| 5 | Open a terminal |
| 6 | Open a browser |
| 7 | Open notes |
| B | Toggle the sidebar |
| + / − / 0 | Make the interface larger, smaller or 100% |
| S | Save the current file |
| N | New session |
| U | Open Usage |
| T | Open a side tab |
| W | Close the current side tab |
| Shift+B | Toggle the side panel |
| Backtick | Open a terminal. On macOS, Control + backtick also works |

## Code intelligence

Choose **Paperclip → Code intelligence** or search for **Code intelligence** with **⌘K** on Mac or **Ctrl+K** on Windows. Check the folders and choose **Index this session**. You can use the tools locally without an AI account.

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

**Share with Claude and Codex** lets new regular chat turns query this tab's index with the read-only `explore_code` tool. Tool results contain symbol names and relative locations and can go to the selected provider and into chat history. Sharing adds no source text to prompts automatically. Existing provider tools and their own permissions still apply. FreeHand, managed workflows and Sleep do not receive this tool.

Uncheck sharing to revoke new lookups, including from running turns. **Turn off**, closing the tab, changing its folders or quitting initd clears the index and its grant. Already shared results remain in drafts or conversations.

## Files and repositories

Install Git for **Git** status. **Files** and **Git** have separate trees for repositories, including nested repositories. The status bar shows changes and upstream counts for the selected repository. Saved, modified text files show changes against HEAD beside the line numbers. The editor wraps narrow panes automatically until you choose **Wrap** yourself.

Select a repository in the vertical list under **Git changes**. The **Commit tree** below the working files shows branches, merges and the current checkout. Drag its upper divider to resize it, click its heading to collapse it, or switch between all locally known branches and the current branch. Select a commit to inspect its message and individual file diffs, or copy its SHA. Merge diffs use the first parent. History reads local objects only. Use **Refresh** to pick up new commits.

Markdown files open in **Formatted** view. Switch to **Edit** for source text. Switching views preserves edits and renders the unsaved buffer. Use **Save** to write changes. Web links open in the built-in browser when clicked. Relative file links open within the workspace.

The editor handles UTF-8 files up to 2 MiB. It pages large documents, checks for external changes before saving and pauses waiting queues on a save conflict. Generic `file:line[:column]` and `file#L12` links open files inside the workspace. Quote paths containing spaces. There is no debugger.

**Clone from GitHub** uses the [GitHub CLI](https://cli.github.com/) after `gh auth login`. Nothing is listed until **Allow scan**. **Recent commits** is the default and uses [GitHub’s recent contribution history](https://docs.github.com/en/graphql/reference/users). **All accessible** includes personal, organisation and collaborator repositories. Results depend on the account’s access. Pages contain up to 50 names and visibility flags. Select a repository and parent folder to request a filtered clone into a new directory.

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

Reusing folders, opening a template or starting a side chat shares the files on disk, even inside a linked checkout. Concurrent agents can overwrite each other’s work. Files warns about overlapping tabs and running chats. Managed workflow worker copies have a separate lifecycle.

1. Use **+** to set up a tab. For branch review, cleanup or creation with a separate branch topic, open the arrow beside **+** and choose **Git worktrees…**. You can also click the mode or overlap warning in Files.
2. In **Git worktrees…**, leave **Share folder** selected for common resources. Choose **Isolate in Git** for each repository that needs separate edits. Select the repository root with a local branch and at least one commit. Non-Git folders stay shared.
3. Enter an optional branch topic and select **Start new chat**. Each isolated checkout starts at its source’s committed HEAD in a new sibling directory. The branch includes the repository, topic and a unique suffix. Keep the parent directory writable. The original retains all pending changes. Folder order determines the terminal’s starting directory.
4. Save and commit in the isolated checkout. Choose **Review commits** to see the patch and pending files. Stop agents and external writers, close project terminals and save both checkouts. **Fast-forward source to reviewed commit** updates one repository at a time. Review again if either tip changes.

If histories diverge, start with a clean isolated checkout. In its terminal, run `git merge <source-branch>` using the target shown in the dialog. Resolve conflicts, stage the resolutions and commit, or run `git merge --abort` there. Review again before updating the source. No automatic push occurs. Git worktrees share refs and history. They do not restrict access to other files.

**Recovery and removal.** Restarting restores saved paths. If creation stopped before a tab was saved, check **Git worktrees… → Open in new chat** for each completed checkout. If verification fails, inspect `git worktree list` in the source and preserve both folders. Check the original branches and paths before retrying. An interrupted creation may require manual Git repair. Never force removal to clear a warning.

After integration, close the isolated tabs, remove template references, stop external writers and review again from another tab. **Remove clean checkout · keep branch** requires a verified checkout with all commits integrated. Move untracked and ignored files to safety first. Saved conversations keep their previous paths. Closing a tab alone keeps its checkout.

## Multi-repo projects

<picture><source media="(prefers-reduced-motion: reduce)" srcset="../../website/assets/flick-code.png"><img align="right" src="../../website/assets/flick-code.gif" width="144" alt=""></picture>

**One feature can span several repositories.** Open `api` and `web` together in one session. Trace a shipping rule from the backend calculation to the amount shown at checkout. Switch repositories in **Git changes** to check each branch, history and diff separately.

1. Choose **+** to start a session. In **Files**, add the project folders before your first prompt. Put your primary working folder first. The terminal starts there.
2. Reference the relevant files and name the repositories in your request. For example, “Check how `api` calculates shipping and how `web` displays it. Report findings by repository. Leave the files unchanged.”
3. For a managed review with several folders, prefix each shared path with its folder number. If you added `api` first and `web` second, use `1/src/main.rs` and `2/src/checkout.ts`.

With several folders, open **Preview prompt → Session folders** to see the numbered labels and Git guidance sent separately from your message. Folder numbers follow the order in Files. Two folders with the same name still have different numbers.

A folder can also contain nested Git repositories. Check the target repository before running a command, especially when two folders contain the same filename.

## Side panel

Press **Ctrl+T** or **⌘T** or click the split rectangle on the right rail. Enter a URL such as `localhost:5173`, find a workspace file, or choose **Browser**, **Terminal**, **Side chat** or **Notes**. Drag the left edge to resize. **Split below** opens a second launcher with its own tabs. Drag the horizontal divider to resize both panes. **Merge panes** keeps the tabs. Use **+** for another tab, **×** to close the selected tab, and **Ctrl+Shift+B** or **⇧⌘B** to hide or restore the panel.

- **Browser** uses Microsoft Edge WebView2 on Windows and Apple WebKit on macOS. Each tab has back, forward, reload and an address bar (**Ctrl+L** or **⌘L**). HTTP and HTTPS links in replies open in a new tab when selected. Tabs share a persistent browser profile on the device. A site's pop-up links open in the current tab.
- **Annotate** with the pen. Click an element or drag a rectangle on the captured viewport, add a comment, then select **Add to chat**. The main draft gets the marked screenshot, page address without the query or fragment, bounds, and a CSS selector when available. Review the full screenshot for private content before sending. Cancel leaves the draft unchanged.
- **Agent off** is the default. To share one visible browser tab, turn on **Agent** before sending a prompt in the main chat. Ask Claude or Codex to use the `initd_browser` tools to navigate, inspect, capture, click, fill a text field or scroll. Check the site and action, then choose **Allow once** or **Deny**. Requests expire after 50 seconds. Handle sign-in and secrets yourself. Sharing stops when you hide or close that tab, hide the panel, switch sessions or turn the toggle off. FreeHand and local workflows have no access to the side-panel browser. Finish any running background work before changing tools. The next provider process receives the new connection.
- **Terminal** opens Windows PowerShell or your macOS shell in the first working folder, or your home directory when no folder is open. The shell runs locally. Hiding or changing tabs keeps it alive. Closing its tab stops the shell and its child processes. After a failed command in zsh or a supported PowerShell session, **Add to chat** appends the command, exit code and recent output to your current draft. Starting another command clears the offer. Select a passage in any shell to add just that text instead. Check for credentials before sending.
- **Side chat** starts a separate session in the same folders. Open it in the main chat to review approvals, attachments and settings. **Notes** is a temporary scratchpad. Copy a note into the main draft with **Add to chat** before closing its tab if you need to keep it.

## A fast text editor, even on its own

A quick edit should feel instant. Open a script, fix a typo or preview a Markdown file without signing into an AI provider. The editor runs natively in Rust. The side browser uses WebKit on macOS and WebView2 on Windows, so the app ships without a separate browser engine.

- **From a failing test to a draft.** In a supported shell, select **Add to chat** to bring the command, exit code and recent output into a draft. Check it before sending.
- **From a page to a precise request.** Mark the affected control in the [built-in browser](#side-panel), add a comment and send the annotated screenshot.
- **From a fix to a second opinion.** Let Claude Code fix the free shipping cutoff and ask Codex to check what happens after a discount. You can [reverse their roles](workflows.md#local-workflows) or use either agent on its own.

Open [website/index.html](../../website/index.html) in a browser for the product tour and guides. The site works offline.

---

[Manual](README.md) · [Chat and agents →](chat.md)

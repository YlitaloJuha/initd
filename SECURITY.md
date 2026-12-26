# Reporting a security issue

Please use [GitHub’s private vulnerability report form](https://github.com/YlitaloJuha/initd/security/advisories/new). If the form is unavailable, open an issue asking only for a private reporting channel. Keep vulnerability details, proof of concept code and logs private.

Include the app version or commit, operating system, affected feature, expected and observed behavior, impact and minimal steps using a disposable project. Remove credentials, private paths, prompts, attachments and personal information. Please allow time to investigate and coordinate a fix before disclosure.

## Scope and updates

Reports about the editor, installers, provider integrations, automations, browser controls and Git operations are welcome. Fixes target the current development branch and the next release. Older builds have no guaranteed support period.

## Using initd

- Review the project and provider permissions before starting an agent. Inspect commands, file access and browser requests before approving them.
- Agents use the sign-ins of your browser tabs while **Agent** is on in **Browser settings**. It covers all browser tabs of the session. The bar above a page names the site and the agent, and **Take over** and **Stop** are there. **Allow for this session** lets one agent open and read one site until you remove it. In **Bypass** and **Full access** agents open, read and use any site without asking, so a web page or file could trick them into passing on private content or acting as you. They also answer a page's plain questions there. Sign-ins, permissions, file choices and questions for a password stay yours in every mode. On Windows, clicking and typing still ask in these modes. Read [what agents may do in your browser](docs/manual/workspace.md#what-agents-may-do-in-your-browser).
- Entering a password in the built-in browser ends agent access to that site until you choose **Let agents in again**. Read [what this does not cover](docs/manual/workspace.md#passwords-and-agents) before you share a signed-in page.
- Git worktrees separate checked-out files. They share repository metadata and do not sandbox commands. Review scheduled prompts and folders before enabling unattended work.
- initd looks for keys and passwords before you commit, push or create a pull request with it. It knows common formats only and does not see what an agent or a terminal pushes. Replace a key that was pushed, even if you removed it later.
- Local history and attachments are unencrypted. Review screenshots and tool output before sharing. Provider requests are subject to the selected provider’s data policies.
- Use the [official releases](https://github.com/YlitaloJuha/initd/releases) and compare installer SHA-256 values with the published checksums. A checksum alone cannot verify the publisher. Keep operating system protections enabled.

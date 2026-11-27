import Foundation

/// Creates a new home repo: a few small files and one commit. It runs only when the user presses "Create home repo";
/// the press is the consent. It never overwrites anything and refuses a `home` folder that already has something in it.
enum HomeSetup {
    enum Outcome: Equatable {
        /// Files written and committed.
        case created(URL)
        /// Files written, but git could not commit them (git's first line of complaint, for example no user.name).
        case createdWithoutCommit(URL, String)
        case refused(String)
    }

    static let folderName = "home"
    static let commitMessage = "Start the home repo"

    /// Every file the new home repo starts with, by path relative to the repo. Empty folders get a `.gitkeep`, so
    /// they survive a clone.
    static let files: [(path: String, text: String)] = [
        ("README.md", """
            # Home

            The home repo holds what is yours rather than a project's. initd gives `house-rules.md` to every Claude \
            session, `projects/<repo>.md` to sessions in that repo, and lists the skills in `skills/`; skills in \
            `.claude/skills` reach every session through Claude Code itself. `initd.json` holds the rules for your \
            repos: files no session may create, which skills each repo uses, its wiki folder, and whether commit \
            messages must be short summaries (edit it in initd's Settings ▸ Repos). `wiki/learned.md` keeps the \
            lessons you chose to remember until you review them. Keep the rules short: one line per rule, only what \
            Claude can't learn from the code. It is an ordinary git repo, so you can share it with your team.

            """),
        ("house-rules.md", "# House rules\n\n- \n"),
        ("initd.json", """
            {
              "defaults" : {
                "commitSummaries" : true,
                "forbiddenFiles" : [],
                "keepWikiUp" : true,
                "skills" : null,
                "wiki" : "wiki"
              },
              "repos" : {}
            }

            """),
        ("projects/.gitkeep", ""),
        ("skills/.gitkeep", ""),
        (".claude/skills/.gitkeep", ""),
        ("wiki/learned.md", "# Lessons\n\n## To review\n"),
    ]

    /// Why the folder can't be used, or nil when it is missing or empty.
    static func refusal(_ folder: URL, fileManager fm: FileManager = .default) -> String? {
        var isDirectory: ObjCBool = false
        guard fm.fileExists(atPath: folder.path, isDirectory: &isDirectory) else { return nil }
        guard isDirectory.boolValue else { return "\(folder.lastPathComponent) exists and is a file." }
        let contents = (try? fm.contentsOfDirectory(atPath: folder.path)) ?? []
        // Finder's .DS_Store alone doesn't make a folder someone's work.
        return contents.contains(where: { $0 != ".DS_Store" }) ? "\(folder.lastPathComponent) already has files in it." : nil
    }

    /// Writes the files into `root/home` and makes the first commit with `git`, which runs git with the given
    /// arguments in the given folder and returns (exit status, standard error).
    static func create(in root: URL, fileManager fm: FileManager = .default, git: (_ arguments: [String], _ folder: URL) -> (status: Int32, error: String) = runGit) -> Outcome {
        let home = root.appendingPathComponent(folderName, isDirectory: true)
        if let reason = refusal(home, fileManager: fm) { return .refused(reason) }
        do {
            for file in files {
                let url = home.appendingPathComponent(file.path)
                try fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                // `withoutOverwriting`: if something appeared in between, fail rather than replace it.
                try Data(file.text.utf8).write(to: url, options: .withoutOverwriting)
            }
        } catch {
            return .refused("Couldn't write the files: \(error.localizedDescription)")
        }
        for step in [["init", "-q", "-b", "main"], ["add", "--all"], ["commit", "-q", "-m", commitMessage]] {
            let result = git(step, home)
            if result.status != 0 {
                let line = result.error.split(whereSeparator: \.isNewline).first.map(String.init) ?? "git \(step[0]) failed."
                return .createdWithoutCommit(home, line)
            }
        }
        return .created(home)
    }

    /// Runs git through `/usr/bin/env`, never waiting for a password.
    static func runGit(_ arguments: [String], in folder: URL) -> (status: Int32, error: String) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git"] + arguments
        process.currentDirectoryURL = folder
        var environment = ProcessInfo.processInfo.environment
        environment["GIT_TERMINAL_PROMPT"] = "0"
        process.environment = environment
        let errors = Pipe()
        process.standardError = errors
        process.standardOutput = FileHandle.nullDevice
        do { try process.run() } catch { return (-1, error.localizedDescription) }
        let data = errors.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return (process.terminationStatus, String(data: data, encoding: .utf8) ?? "")
    }
}

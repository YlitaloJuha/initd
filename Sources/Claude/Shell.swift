import Foundation

/// Runs a command to completion and returns its output. Used for git, gh and one-shot model calls.
enum Shell {
    struct Result {
        let status: Int32
        let output: String
        let error: String
        var ok: Bool { status == 0 }
    }

    static func run(_ tool: String, _ arguments: [String], in directory: URL? = nil, input: String? = nil, timeout: TimeInterval? = nil) async -> Result {
        ClaudeSession.ignoreBrokenPipes()
        return await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let process = Process()
                let stdout = Pipe(), stderr = Pipe(), stdin = Pipe()
                process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
                process.arguments = [tool] + arguments
                process.currentDirectoryURL = directory
                process.environment = ClaudeSession.environment
                process.standardOutput = stdout
                process.standardError = stderr
                process.standardInput = input == nil ? FileHandle.nullDevice : stdin
                do { try process.run() } catch {
                    continuation.resume(returning: Result(status: -1, output: "", error: error.localizedDescription))
                    return
                }
                if let timeout {
                    DispatchQueue.global().asyncAfter(deadline: .now() + timeout) { if process.isRunning { process.terminate() } }
                }
                if let input {
                    try? stdin.fileHandleForWriting.write(contentsOf: Data(input.utf8))
                    try? stdin.fileHandleForWriting.close()
                }
                var errorData = Data()
                let group = DispatchGroup()
                group.enter()
                DispatchQueue.global().async {
                    errorData = stderr.fileHandleForReading.readDataToEndOfFile()
                    group.leave()
                }
                let outputData = stdout.fileHandleForReading.readDataToEndOfFile()
                group.wait()
                process.waitUntilExit()
                continuation.resume(returning: Result(
                    status: process.terminationStatus,
                    output: String(data: outputData, encoding: .utf8) ?? "",
                    error: String(data: errorData, encoding: .utf8) ?? ""
                ))
            }
        }
    }
}

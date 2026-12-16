import Foundation

/// Runs a command to completion and returns its output. Used for git, gh and one-shot model calls.
enum Shell {
    struct Result {
        let status: Int32
        let output: String
        let error: String
        var ok: Bool { status == 0 }
    }

    static func run(_ tool: String, _ arguments: [String], in directory: URL? = nil, input: String? = nil, timeout: TimeInterval? = nil, environment: [String: String]? = nil) async -> Result {
        ClaudeSession.ignoreBrokenPipes()
        return await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let process = Process()
                let stdout = Pipe(), stderr = Pipe(), stdin = Pipe()
                process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
                process.arguments = [tool] + arguments
                process.currentDirectoryURL = directory
                process.environment = environment ?? ClaudeSession.environment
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
                // Standard error is read on a thread of its own, at the same time as standard output, so neither pipe
                // fills up and stalls the command. Not on a dispatch queue: with many commands at once (a hundred
                // turns ending together, a scan of many repos) every worker thread could be waiting here for a reader
                // that never gets a thread to run on, and nothing would ever finish.
                var errorData = Data()
                let errorRead = DispatchSemaphore(value: 0)
                let reader = Thread {
                    errorData = stderr.fileHandleForReading.readDataToEndOfFile()
                    errorRead.signal()
                }
                reader.stackSize = 64 * 1024
                reader.start()
                let outputData = stdout.fileHandleForReading.readDataToEndOfFile()
                errorRead.wait()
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

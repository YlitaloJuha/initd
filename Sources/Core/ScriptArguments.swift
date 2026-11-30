import Foundation

/// One argument a script declares (argparse, click, typer, a Makefile target, an npm script), as the run form shows it.
struct ScriptArgument: Identifiable, Hashable {
    let name: String // "--region" or "customer"
    let positional: Bool
    let help: String
    let choices: [String]
    let defaultValue: String?
    let kind: String // "flag", "int", "float", "str", "choice"
    let required: Bool
    /// Takes several values (`nargs`): its field's text is split into words.
    var multi = false
    var id: String { name }
}

/// An argparse subcommand ("seed", "fit"): its name goes first, then its own arguments.
struct ScriptCommand: Identifiable, Hashable {
    let name: String
    let help: String
    let arguments: [ScriptArgument]
    var id: String { name }
}

/// The command line the run form builds from what was filled in: the main parser's arguments, the chosen command and
/// its arguments, then anything typed under "Other arguments". A flag is "on" or not; an empty field and a value equal
/// to its default are left out, so the command stays as short as what was changed.
enum ScriptCommandLine {
    static func build(_ arguments: [ScriptArgument], command: ScriptCommand? = nil, values: [String: String], extra: String = "") -> [String] {
        words(arguments, values) + (command.map { [$0.name] + words($0.arguments, values) } ?? []) + ArgumentWords.split(extra)
    }

    /// Whether a required value is still empty, which keeps Run from running.
    static func missing(_ arguments: [ScriptArgument], command: ScriptCommand? = nil, values: [String: String]) -> Bool {
        (arguments + (command?.arguments ?? [])).contains {
            $0.required && $0.kind != "flag" && values[$0.name, default: ""].trimmingCharacters(in: .whitespaces).isEmpty
        }
    }

    private static func words(_ arguments: [ScriptArgument], _ values: [String: String]) -> [String] {
        arguments.flatMap { argument -> [String] in
            let value = values[argument.name, default: ""].trimmingCharacters(in: .whitespaces)
            if argument.kind == "flag" { return value == "on" ? [argument.name] : [] }
            if value.isEmpty { return [] }
            let given = argument.multi ? ArgumentWords.split(value) : [value]
            if argument.positional { return given }
            return value == argument.defaultValue ? [] : [argument.name] + given
        }
    }
}

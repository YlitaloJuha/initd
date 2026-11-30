import SwiftUI

// MARK: - What can be run, and with what

struct Runnable {
    enum Kind { case python, shell, npm, make }

    let file: URL
    let kind: Kind
    /// True when the file declares parameters worth a form.
    let takesParameters: Bool

    /// True for names that may run, decided from the name alone, so the tree only reads the files that might.
    static func mightRun(_ name: String) -> Bool {
        name == "package.json" || name == "Makefile" || name.hasSuffix(".py") || name.hasSuffix(".sh")
    }

    /// Reads Python and package.json files: call it off the main thread.
    init?(file: URL) {
        let name = file.lastPathComponent
        switch (file.pathExtension, name) {
        case ("py", _):
            kind = .python
            let source = Self.read(file) ?? ""
            takesParameters = ["add_argument", "click.option", "click.argument", "typer."].contains { source.contains($0) }
        case ("sh", _):
            kind = .shell
            takesParameters = false
        case (_, "package.json"):
            guard Self.read(file)?.contains("\"scripts\"") == true else { return nil }
            kind = .npm
            takesParameters = true
        case (_, "Makefile"):
            kind = .make
            takesParameters = true
        default:
            return nil
        }
        self.file = file
    }

    private static func read(_ file: URL) -> String? {
        guard let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size < 400_000 else { return nil }
        return try? String(contentsOf: file, encoding: .utf8)
    }

    var directory: URL { file.deletingLastPathComponent() }

    /// The command without any parameters.
    func baseCommand(repo: URL) -> [String] {
        switch kind {
        case .python:
            let venv = repo.appendingPathComponent(".venv/bin/python").path
            return [FileManager.default.isExecutableFile(atPath: venv) ? venv : "python3", file.path]
        case .shell: return ["sh", file.path]
        case .npm: return ["npm", "run"]
        case .make: return ["make"]
        }
    }

    /// Reads the parameters without running the file.
    func inspect() async -> (summary: String, arguments: [ScriptArgument], commands: [ScriptCommand]) {
        switch kind {
        case .shell:
            return ("", [], [])
        case .npm:
            let data = (try? Data(contentsOf: file)) ?? Data()
            let scripts = ((try? JSONSerialization.jsonObject(with: data)) as? [String: Any])?["scripts"] as? [String: Any] ?? [:]
            let names = scripts.keys.sorted()
            return ("Scripts from package.json", [ScriptArgument(name: "script", positional: true, help: "", choices: names, defaultValue: names.first, kind: "choice", required: true)], [])
        case .make:
            let text = Self.read(file) ?? ""
            let targets = text.split(separator: "\n").compactMap { line -> String? in
                guard let colon = line.firstIndex(of: ":"), !line.hasPrefix("\t"), !line.hasPrefix("."), !line.hasPrefix("#") else { return nil }
                let name = line[..<colon]
                return name.allSatisfy { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" } && !name.isEmpty ? String(name) : nil
            }
            return ("Targets from the Makefile", [ScriptArgument(name: "target", positional: true, help: "", choices: targets, defaultValue: targets.first, kind: "choice", required: true)], [])
        case .python:
            let result = await Shell.run("python3", ["-", file.path], input: Self.argparseReader)
            guard let data = result.output.data(using: .utf8), let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return ("", [], []) }
            func arguments(_ list: Any?) -> [ScriptArgument] {
                (list as? [[String: Any]] ?? []).map { a in
                    ScriptArgument(
                        name: a["name"] as? String ?? "", positional: a["positional"] as? Bool ?? false, help: a["help"] as? String ?? "",
                        choices: a["choices"] as? [String] ?? [], defaultValue: a["default"] as? String,
                        kind: a["kind"] as? String ?? "str", required: a["required"] as? Bool ?? false, multi: a["multi"] as? Bool ?? false
                    )
                }
            }
            let commands = (object["commands"] as? [[String: Any]] ?? []).map {
                ScriptCommand(name: $0["name"] as? String ?? "", help: $0["help"] as? String ?? "", arguments: arguments($0["args"]))
            }
            // Docstrings often mark code with reStructuredText's double backticks; the form shows plain words.
            let doc = (object["doc"] as? String ?? "").replacingOccurrences(of: "``", with: "")
            return (doc, arguments(object["args"]), commands)
        }
    }

    /// Finds argparse, click and typer parameters by parsing the file; the script itself never runs. A script that
    /// declares none but hands over to a module of its own folder (`from tool.__main__ import main`) is read through
    /// that module. Argparse subcommands (`add_subparsers`, `add_parser`) come out as commands, each with its own
    /// arguments; arguments of the main parser stay in `args`.
    private static let argparseReader = #"""
    import ast, json, os, sys
    path = sys.argv[1]
    def parse(p):
        try: return ast.parse(open(p, encoding="utf-8", errors="replace").read())
        except Exception: return None
    tree = parse(path)
    out = {"doc": (ast.get_docstring(tree) or "").strip().split("\n")[0], "args": [], "commands": []}
    def lit(node):
        try: return ast.literal_eval(node)
        except Exception: return None
    def name_of(node):
        node = node.func if isinstance(node, ast.Call) else node
        return getattr(node, "attr", getattr(node, "id", ""))
    def text(value):
        return None if value is None or isinstance(value, bool) else str(value)
    def declares(t):
        for node in ast.walk(t):
            if isinstance(node, ast.Call) and name_of(node) in ("add_argument", "option", "argument", "Option", "Argument"): return True
        return False
    # A script with nothing declared that imports a module of its own folder: read that module instead (one step).
    if tree is not None and not declares(tree):
        base = os.path.dirname(os.path.abspath(path))
        for node in tree.body:
            names = [node.module] if isinstance(node, ast.ImportFrom) and node.module and not node.level else \
                    [a.name for a in node.names] if isinstance(node, ast.Import) else []
            for module in names:
                stem = os.path.join(base, *module.split("."))
                for candidate in (stem + ".py", os.path.join(stem, "__main__.py"), os.path.join(stem, "__init__.py")):
                    other = parse(candidate) if os.path.isfile(candidate) else None
                    if other is not None and declares(other):
                        tree = other
                        if not out["doc"]: out["doc"] = (ast.get_docstring(other) or "").strip().split("\n")[0]
                        break
                else: continue
                break
            else: continue
            break
    if tree is None:
        print(json.dumps(out)); sys.exit()
    def entry(name, positional, kw, kind, choices, required):
        return {"name": name, "positional": positional, "help": (lit(kw["help"]) or "") if "help" in kw else "",
            "choices": choices, "default": text(lit(kw["default"])) if "default" in kw else None,
            "kind": kind, "required": required, "multi": "nargs" in kw and lit(kw["nargs"]) not in (None, 1, "?")}
    def add(name, positional, kw, kind, choices, required):
        out["args"].append(entry(name, positional, kw, kind, choices, required))
    def use_doc(fn):
        if not out["doc"]: out["doc"] = (ast.get_docstring(fn) or "").strip().split("\n")[0]

    # Subcommands: `s = sub.add_parser("seed", help=…)` makes `s` the parser of the command "seed".
    commands = {}
    for node in sorted((n for n in ast.walk(tree) if isinstance(n, ast.Assign)), key=lambda n: n.lineno):
        value = node.value
        if isinstance(value, ast.Call) and name_of(value) == "add_parser" and value.args and isinstance(lit(value.args[0]), str):
            kw = {k.arg: k.value for k in value.keywords if k.arg}
            command = {"name": lit(value.args[0]), "help": (lit(kw["help"]) or "") if "help" in kw else "", "args": []}
            out["commands"].append(command)
            for target in node.targets:
                if isinstance(target, ast.Name): commands[target.id] = command

    calls = sorted((n for n in ast.walk(tree) if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute)
                    and n.func.attr == "add_argument"), key=lambda n: (n.lineno, n.col_offset))
    for node in calls:
        # argparse: parser.add_argument("--flag", ...)
        names = [lit(a) for a in node.args if isinstance(lit(a), str)]
        if not names: continue
        kw = {k.arg: k.value for k in node.keywords if k.arg}
        action = lit(kw["action"]) if "action" in kw else None
        if action in ("help", "version"): continue
        choices = [str(c) for c in (lit(kw["choices"]) or [])] if "choices" in kw else []
        kind = "flag" if action in ("store_true", "store_false") else "choice" if choices else getattr(kw.get("type"), "id", "str")
        positional = not names[0].startswith("-")
        long = [n for n in names if n.startswith("--")]
        item = entry(long[0] if long else names[0], positional, kw, kind, choices,
                     positional or bool(lit(kw["required"]) if "required" in kw else False))
        owner = node.func.value
        command = commands.get(owner.id) if isinstance(owner, ast.Name) else None
        (command["args"] if command is not None else out["args"]).append(item)
    for node in ast.walk(tree):
        if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)): continue
        decorators = [d for d in node.decorator_list if isinstance(d, ast.Call)]
        # click: @click.option("--flag", ...) / @click.argument("name")
        for d in decorators:
            which = name_of(d)
            if which not in ("option", "argument"): continue
            names = [lit(a) for a in d.args if isinstance(lit(a), str)]
            if not names: continue
            use_doc(node)
            kw = {k.arg: k.value for k in d.keywords if k.arg}
            kind_node = kw.get("type")
            choices = [str(c) for c in (lit(kind_node.args[0]) or [])] if isinstance(kind_node, ast.Call) and name_of(kind_node) == "Choice" and kind_node.args else []
            flag = bool(lit(kw["is_flag"])) if "is_flag" in kw else False
            long = [n for n in names if n.startswith("--")]
            name = long[0].split("/")[0] if long else names[0]
            kind = "flag" if flag else "choice" if choices else {"INT": "int", "FLOAT": "float"}.get(name_of(kind_node), name_of(kind_node) or "str") if kind_node is not None else "str"
            add(name, which == "argument", kw, kind, choices, which == "argument" or bool(lit(kw["required"]) if "required" in kw else False))
        # typer: def main(name: str, count: int = typer.Option(1, help="…"), loud: bool = False)
        if any(name_of(d) == "command" for d in node.decorator_list) and not any(name_of(d) in ("option", "argument") for d in decorators):
            use_doc(node)
            params = node.args.args
            defaults = [None] * (len(params) - len(node.args.defaults)) + list(node.args.defaults)
            for param, default in zip(params, defaults):
                kind = getattr(param.annotation, "id", "str")
                kw, value, which = {}, default, None
                if isinstance(default, ast.Call) and name_of(default) in ("Option", "Argument"):
                    which = name_of(default)
                    kw = {k.arg: k.value for k in default.keywords if k.arg}
                    value = default.args[0] if default.args else None
                has_default = value is not None and not (isinstance(value, ast.Constant) and value.value is Ellipsis)
                positional = which == "Argument" or (which is None and default is None)
                if has_default: kw["default"] = value
                add(param.arg if positional else "--" + param.arg.replace("_", "-"), positional, kw, "flag" if kind == "bool" else kind, [], not has_default)
    print(json.dumps(out))
    """#
}

// MARK: - Parameters

/// The script's own arguments as a form: text for values, a picker for choices, switches for flags.
/// The exact command builds underneath as you fill it in.
struct ParameterForm: View {
    let file: URL
    let runnable: Runnable
    let repo: Repo
    var submit: ([String]) -> Void

    @State private var summary = ""
    @State private var arguments: [ScriptArgument] = []
    /// Argparse subcommands; when there are any, one is picked and its own arguments show under it.
    @State private var commands: [ScriptCommand] = []
    @State private var commandName = ""
    @State private var values: [String: String] = [:]
    @State private var loaded = false
    /// Arguments the script does not declare (or all of them, for one that declares none), typed as on a command line.
    @State private var extra = ""
    private static let extraKey = "\u{1}other"
    private static let commandKey = "\u{1}command"

    private var command: ScriptCommand? { commands.first { $0.name == commandName } }
    private var shown: [ScriptArgument] { arguments + (command?.arguments ?? []) }
    private var built: [String] { ScriptCommandLine.build(arguments, command: command, values: values, extra: extra) }
    private var missing: Bool { ScriptCommandLine.missing(arguments, command: command, values: values) }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(file.lastPathComponent).font(.headline)
                if !summary.isEmpty { Text(summary).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true) }
            }

            if !loaded {
                ProgressView().controlSize(.small)
            }

            if !commands.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Command").font(.callout)
                    Picker("", selection: $commandName) {
                        ForEach(commands) { Text($0.name).tag($0.name) }
                    }
                    .labelsHidden()
                    .pickerStyle(.menu)
                    .accessibilityLabel("Command")
                    if let help = command?.help, !help.isEmpty { Text(help).font(.caption).foregroundStyle(.secondary) }
                }
            }

            // A command with many options scrolls rather than running off the screen.
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(shown) { argument in
                        field(argument)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: shown.isEmpty ? 0 : Metric.parameterFieldsMax)
            .fixedSize(horizontal: false, vertical: shown.count < 8)

            if loaded {
                VStack(alignment: .leading, spacing: 4) {
                    Text(shown.isEmpty ? "Arguments" : "Other arguments").font(.callout)
                    TextField("As on a command line", text: $extra)
                        .textFieldStyle(.roundedBorder)
                        .font(.body.monospaced())
                        .accessibilityLabel(shown.isEmpty ? "Arguments" : "Other arguments")
                }
            }

            Divider()
            Text((runnable.baseCommand(repo: repo.url).map { ($0 as NSString).lastPathComponent } + built).joined(separator: " "))
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)

            HStack {
                if !shown.isEmpty { Text("Defaults are left out of the command").font(.caption).foregroundStyle(.tertiary) }
                Spacer()
                Button("Run") {
                    UserDefaults.standard.set(built, forKey: "run:" + file.path)
                    UserDefaults.standard.set(values.merging([Self.extraKey: extra, Self.commandKey: commandName]) { $1 }, forKey: "values:" + file.path)
                    submit(built)
                }
                .buttonStyle(.flat(.secondary))
                .keyboardShortcut(.defaultAction)
                .disabled(missing)
            }
        }
        .padding(16)
        .frame(width: 400)
        .task {
            let (doc, found, subcommands) = await runnable.inspect()
            summary = doc
            arguments = found
            commands = subcommands
            let saved = UserDefaults.standard.dictionary(forKey: "values:" + file.path) as? [String: String] ?? [:]
            for argument in found + subcommands.flatMap(\.arguments) where values[argument.name] == nil {
                values[argument.name] = saved[argument.name] ?? argument.defaultValue ?? ""
            }
            extra = saved[Self.extraKey] ?? ""
            let last = saved[Self.commandKey] ?? ""
            commandName = subcommands.contains { $0.name == last } ? last : subcommands.first?.name ?? ""
            loaded = true
        }
    }

    @ViewBuilder
    private func field(_ argument: ScriptArgument) -> some View {
        let binding = Binding(get: { values[argument.name, default: ""] }, set: { values[argument.name] = $0 })
        if argument.kind == "flag" {
            Toggle(isOn: Binding(get: { binding.wrappedValue == "on" }, set: { binding.wrappedValue = $0 ? "on" : "" })) {
                label(argument)
            }
            .toggleStyle(.switch)
            .controlSize(.small)
        } else {
            VStack(alignment: .leading, spacing: 4) {
                label(argument)
                if !argument.choices.isEmpty, argument.choices.count <= 4 {
                    Picker("", selection: binding) {
                        ForEach(argument.choices, id: \.self) { Text($0).tag($0) }
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                } else if !argument.choices.isEmpty {
                    Picker("", selection: binding) {
                        ForEach(argument.choices, id: \.self) { Text($0).tag($0) }
                    }
                    .labelsHidden()
                    .pickerStyle(.menu)
                } else {
                    TextField(argument.defaultValue.map { "default \($0)" } ?? (argument.required ? "required" : ""), text: binding)
                        .textFieldStyle(.roundedBorder)
                }
            }
        }
    }

    private func label(_ argument: ScriptArgument) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(argument.name).font(.callout.monospaced())
            Text([argument.required && argument.kind != "flag" ? "required" : nil, argument.kind == "int" || argument.kind == "float" ? "number" : nil, argument.help.isEmpty ? nil : argument.help]
                .compactMap { $0 }.joined(separator: " · "))
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(2)
        }
    }
}

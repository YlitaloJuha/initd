import SwiftUI

// MARK: - What can be run, and with what

struct ScriptArgument: Identifiable, Hashable {
    let name: String // "--region" or "customer"
    let positional: Bool
    let help: String
    let choices: [String]
    let defaultValue: String?
    let kind: String // "flag", "int", "float", "str", "choice"
    let required: Bool
    var id: String { name }
}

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
    func inspect() async -> (summary: String, arguments: [ScriptArgument]) {
        switch kind {
        case .shell:
            return ("", [])
        case .npm:
            let data = (try? Data(contentsOf: file)) ?? Data()
            let scripts = ((try? JSONSerialization.jsonObject(with: data)) as? [String: Any])?["scripts"] as? [String: Any] ?? [:]
            let names = scripts.keys.sorted()
            return ("Scripts from package.json", [ScriptArgument(name: "script", positional: true, help: "", choices: names, defaultValue: names.first, kind: "choice", required: true)])
        case .make:
            let text = Self.read(file) ?? ""
            let targets = text.split(separator: "\n").compactMap { line -> String? in
                guard let colon = line.firstIndex(of: ":"), !line.hasPrefix("\t"), !line.hasPrefix("."), !line.hasPrefix("#") else { return nil }
                let name = line[..<colon]
                return name.allSatisfy { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" } && !name.isEmpty ? String(name) : nil
            }
            return ("Targets from the Makefile", [ScriptArgument(name: "target", positional: true, help: "", choices: targets, defaultValue: targets.first, kind: "choice", required: true)])
        case .python:
            let result = await Shell.run("python3", ["-", file.path], input: Self.argparseReader)
            guard let data = result.output.data(using: .utf8), let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return ("", []) }
            let arguments = (object["args"] as? [[String: Any]] ?? []).map { a in
                ScriptArgument(
                    name: a["name"] as? String ?? "", positional: a["positional"] as? Bool ?? false, help: a["help"] as? String ?? "",
                    choices: a["choices"] as? [String] ?? [], defaultValue: a["default"] as? String,
                    kind: a["kind"] as? String ?? "str", required: a["required"] as? Bool ?? false
                )
            }
            return (object["doc"] as? String ?? "", arguments)
        }
    }

    /// Finds argparse, click and typer parameters by parsing the file; the script itself never runs.
    private static let argparseReader = #"""
    import ast, json, sys
    tree = ast.parse(open(sys.argv[1], encoding="utf-8", errors="replace").read())
    out = {"doc": (ast.get_docstring(tree) or "").strip().split("\n")[0], "args": []}
    def lit(node):
        try: return ast.literal_eval(node)
        except Exception: return None
    def name_of(node):
        node = node.func if isinstance(node, ast.Call) else node
        return getattr(node, "attr", getattr(node, "id", ""))
    def text(value):
        return None if value is None or isinstance(value, bool) else str(value)
    def add(name, positional, kw, kind, choices, required):
        out["args"].append({"name": name, "positional": positional, "help": (lit(kw["help"]) or "") if "help" in kw else "",
            "choices": choices, "default": text(lit(kw["default"])) if "default" in kw else None,
            "kind": kind, "required": required})
    def use_doc(fn):
        if not out["doc"]: out["doc"] = (ast.get_docstring(fn) or "").strip().split("\n")[0]

    for node in ast.walk(tree):
        # argparse: parser.add_argument("--flag", ...)
        if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute) and node.func.attr == "add_argument":
            names = [lit(a) for a in node.args if isinstance(lit(a), str)]
            if not names: continue
            kw = {k.arg: k.value for k in node.keywords if k.arg}
            action = lit(kw["action"]) if "action" in kw else None
            choices = [str(c) for c in (lit(kw["choices"]) or [])] if "choices" in kw else []
            kind = "flag" if action in ("store_true", "store_false") else "choice" if choices else getattr(kw.get("type"), "id", "str")
            positional = not names[0].startswith("-")
            add(names[-1], positional, kw, kind, choices, positional or bool(lit(kw["required"]) if "required" in kw else False))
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
    @State private var values: [String: String] = [:]
    @State private var loaded = false
    /// Arguments the script does not declare (or all of them, for one that declares none), typed as on a command line.
    @State private var extra = ""
    private static let extraKey = "\u{1}other"

    private var built: [String] {
        declared + ArgumentWords.split(extra)
    }

    private var declared: [String] {
        arguments.flatMap { argument -> [String] in
            let value = values[argument.name, default: ""].trimmingCharacters(in: .whitespaces)
            if argument.kind == "flag" { return value == "on" ? [argument.name] : [] }
            if value.isEmpty { return [] }
            if argument.positional { return [value] }
            return value == argument.defaultValue ? [] : [argument.name, value] // defaults are left out
        }
    }

    private var missing: Bool {
        arguments.contains { $0.required && $0.kind != "flag" && values[$0.name, default: ""].trimmingCharacters(in: .whitespaces).isEmpty }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(file.lastPathComponent).font(.headline)
                if !summary.isEmpty { Text(summary).font(.callout).foregroundStyle(.secondary) }
            }

            if !loaded {
                ProgressView().controlSize(.small)
            }

            ForEach(arguments) { argument in
                field(argument)
            }

            if loaded {
                VStack(alignment: .leading, spacing: 4) {
                    Text(arguments.isEmpty ? "Arguments" : "Other arguments").font(.callout)
                    TextField("As on a command line", text: $extra)
                        .textFieldStyle(.roundedBorder)
                        .font(.body.monospaced())
                        .accessibilityLabel(arguments.isEmpty ? "Arguments" : "Other arguments")
                }
            }

            Divider()
            Text((runnable.baseCommand(repo: repo.url).map { ($0 as NSString).lastPathComponent } + built).joined(separator: " "))
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)

            HStack {
                if !arguments.isEmpty { Text("Defaults are left out of the command").font(.caption).foregroundStyle(.tertiary) }
                Spacer()
                Button("Run") {
                    UserDefaults.standard.set(built, forKey: "run:" + file.path)
                    UserDefaults.standard.set(values.merging([Self.extraKey: extra]) { $1 }, forKey: "values:" + file.path)
                    submit(built)
                }
                .keyboardShortcut(.defaultAction)
                .disabled(missing)
            }
        }
        .padding(16)
        .frame(width: 400)
        .task {
            let (doc, found) = await runnable.inspect()
            summary = doc
            arguments = found
            let saved = UserDefaults.standard.dictionary(forKey: "values:" + file.path) as? [String: String] ?? [:]
            for argument in found { values[argument.name] = saved[argument.name] ?? argument.defaultValue ?? "" }
            extra = saved[Self.extraKey] ?? ""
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

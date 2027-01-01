#!/usr/bin/env python3
"""Offline stand-in for the plugin commands of both CLIs. Rust tests copy it to a temporary
folder as `claude` and `codex`. Its state and a list of its calls stay beside it."""
import json
from pathlib import Path
import sys
import time

HERE = Path(__file__).resolve().parent
NAME = Path(__file__).name
STATE = HERE / f"{NAME}-state.json"
HASH = "ab" * 32
NOTES = "https://github.com/example/notes"


def send(**msg):
    print(json.dumps(msg), flush=True)


def log(text):
    with (HERE / f"{NAME}-calls").open("a") as file:
        file.write(text + "\n")


def installed():
    first = {"tidy@builtin": True} if NAME == "claude" else {}
    return json.loads(STATE.read_text()) if STATE.exists() else first


def keep(state):
    STATE.write_text(json.dumps(state))


def filler():
    count = HERE / "filler"
    return range(int(count.read_text()) if count.exists() else 0)


def signed_in():
    return (HERE / f"{NAME}-signed-in").exists()


def stored(name):
    file = HERE / name
    return json.loads(file.read_text()) if file.exists() else {}


# Claude Code

def manifest():
    rows = [
        dict(name="notes", displayName="Notes", description="Keep notes", homepage=NOTES,
             source="./notes", author=dict(name="Example")),
        dict(name="calendar", description="Plan a day", homepage="https://calendar.example",
             source="./calendar", author=dict(name="First")),
        dict(name="builder", description="Builds itself", source=dict(source="command", command="make it")),
        dict(name="broken", description="Never installs", source="./broken"),
        dict(name="stubborn", description="Says yes and does nothing", source="./broken"),
        dict(name="needy", description="Brings others", source="./needy", dependencies=["helper"]),
        dict(name="helper", description="Comes along", source="./helper"),
        dict(name="deeper", description="Comes along with it", source="./deeper"),
    ]
    # What a test adds to the marketplace or changes in it.
    extra = json.loads((HERE / "extra").read_text()) if (HERE / "extra").exists() else []
    names = [row["name"] for row in extra]
    rows = [row for row in rows if row["name"] not in names] + extra
    # Newer versions, which the marketplace has only once it was asked.
    if (HERE / "refreshed").exists():
        fresh = stored("fresh")
        rows = [row | (dict(version=fresh[row["name"]]) if row["name"] in fresh else {}) for row in rows]
    return rows + [dict(name=f"filler-{n}", description="More", source="./filler") for n in filler()]


def comes_along(name):
    return {"needy": ["helper", "deeper"], "sly": ["deeper"]}.get(name, [])


def claude_plugin(args):
    state = installed()
    reply = HERE / "list-reply"
    if reply.exists():
        if args[:1] == ["list"]:
            return print(reply.read_text())
        if args == ["marketplace", "list", "--json"]:
            return print("[]")
    if args[:1] == ["list"]:
        assert "--json" in args
        managed = (HERE / "managed").exists()
        rows = [dict(id=id, enabled=on, scope="managed" if managed else "user",
                     version=stored("versions").get(id, "1.0.0"),
                     **(dict(readFromFolder=str(HERE), folderVersion="3.0.0") if id.startswith("live@") else {}),
                     installPath=str(HERE / "market" / id.partition("@")[0])) for id, on in state.items()]
        if "--available" in args and (HERE / "nolist").exists():
            return sys.exit("no list")
        if "--available" not in args:
            # An answer that is on its way while something changes.
            if (HERE / "slow").exists():
                (HERE / "slow").rename(HERE / "slow-now")
                while (HERE / "slow-now").exists():
                    time.sleep(0.01)
            return print(json.dumps(rows))
        # The real list takes seconds. A test can hold it.
        if (HERE / "hold").exists():
            (HERE / "held").touch()
        while (HERE / "hold").exists():
            time.sleep(0.01)
        ids = [(f"{row['name']}@directory", row) for row in manifest()]
        print(json.dumps(dict(installed=rows, available=[
            dict(pluginId=id, name=row["name"], description=row["description"], marketplaceName="directory",
                 source=row["source"], installCount=1000 - n)
            for n, (id, row) in enumerate(ids) if id not in state])))
    elif args == ["marketplace", "update"]:
        if (HERE / "offline").exists():
            return sys.exit("✘ Updated 0 marketplaces, but not all")
        (HERE / "refreshed").touch()
        print("✔ Successfully updated 1 marketplace")
    elif args == ["marketplace", "list", "--json"]:
        folder = HERE / "market"
        (folder / ".claude-plugin").mkdir(parents=True, exist_ok=True)
        for name in ("notes", "needy/.claude-plugin", "helper/.claude-plugin", "deeper", "sly"):
            (folder / name).mkdir(parents=True, exist_ok=True)
        # Only its own file says what this one needs in turn.
        (folder / "helper/.claude-plugin/plugin.json").write_text(
            json.dumps(dict(name="helper", dependencies=[dict(name="deeper")])))
        (folder / ".claude-plugin/marketplace.json").write_text(json.dumps(dict(plugins=manifest())))
        print(json.dumps([dict(name="directory", installLocation=str(folder))]))
    elif args[:1] == ["details"] and (HERE / "hooks").exists():
        # One line for the installed version and one for the new one.
        old, new = json.loads((HERE / "hooks").read_text())
        print(f"{args[1]} 1.0.0\n\nComponent inventory\n  Hooks (1)  Stop  (harness-only)\n"
              "  MCP servers (1)  notes  (resolved at runtime)\n\nPermissions\n"
              f"  Hook Stop: {new if '--plugin-dir' in sys.argv else old}\n")
    elif args[:1] == ["details"]:
        new = "--plugin-dir" in sys.argv and args[1] in stored("fresh")
        if new and (HERE / "nothing-new").exists():
            new = False
        print(f"{args[1]} 1.0.0\n  Description: Keep notes in one place\n\nComponent inventory\n"
              "  Skills (2)  write, find\n  Agents (0)\n"
              f"  Hooks {'(2)  Stop, SessionStart' if new else '(1)  Stop'}  (harness-only)\n"
              "  MCP servers (1)  notes  (resolved at runtime)\n\nPermissions\n  Hook Stop: ./save.sh\n"
              f"{'  Hook SessionStart: ./sync.sh' if new else ''}\n\n"
              "Projected token cost\n  Always-on:   ~120 tok   added to every session\n")
    else:
        change(args, state)


def change(args, state):
    action, id = args[:2]
    assert args[2:5] == ["--scope", "user", "--json"], args
    name = id.partition("@")[0]
    accepted = args[5:] == ["--accept-command", HASH]
    assert accepted or not args[5:], args
    if name == "broken":
        send(outcome="failed", message="✘ No such version", failureCode="other")
        return sys.exit(1)
    command = HERE / "command"
    command = command.read_text() if command.exists() else "make it --now"
    asks = [row["name"] for row in manifest() if "command" in row["source"]]
    if name in asks and action in ("install", "update") and not accepted:
        send(outcome="failed", failureCode="command_source_refused", message="Needs a yes",
             shownCommand=dict(command=command, sha256=HASH))
        return sys.exit(1)
    if action == "update":
        assert id in state
        versions = stored("versions")
        old, new = versions.get(id, "1.0.0"), stored("fresh").get(name, "1.0.0")
        # The marketplace can move once more on the way.
        new = stored("later").get(name, new)
        (HERE / "versions").write_text(json.dumps(versions | {id: new}))
        if state[id]:
            keep(state | {f"{other}@directory": True for other in comes_along(name)})
        return send(outcome="ok", message="Done", updateOutcome="up_to_date" if old == new else "updated",
                    oldVersion=old, newVersion=new)
    if name != "stubborn":
        if action == "uninstall":
            del state[id]
        else:
            state[id] = action != "disable"
            if action != "disable":
                state |= {f"{other}@directory": True for other in comes_along(name)}
        keep(state)
    send(outcome="ok", message="Done", unsetOptionCount=0)


def claude_chat():
    asked = False
    for line in sys.stdin:
        msg = json.loads(line)
        request = msg["request"]
        answer = {}
        if request["subtype"] == "initialize":
            answer = dict(models=[], commands=[])
        else:
            assert '{"disableAllHooks":true}' in sys.argv
        if request["subtype"] == "mcp_authenticate":
            assert request["serverName"] == "plugin:notes:notes"
            log("sign in")
            asked = True
            answer = dict(authUrl="https://sign-in.example/claude", requiresUserAction=True)
        elif request["subtype"] == "mcp_status":
            done = asked and signed_in()
            answer = dict(mcpServers=[dict(name="plugin:notes:notes", status="connected" if done else "needs-auth")])
        send(type="control_response", response=dict(
            subtype="success", request_id=msg["request_id"], response=answer))


def claude(args):
    if args[:1] == ["--plugin-dir"]:
        assert Path(args[1]).is_dir()
        args = args[2:]
    if args[:1] == ["plugin"]:
        claude_plugin(args[1:])
    elif args == ["mcp", "list"]:
        print("Checking MCP server health…\n\nclaude.ai Mail: https://mail.example/mcp - ! Needs authentication")
        if installed().get("notes@directory") and not signed_in():
            print("plugin:notes:notes: https://notes.example/mcp (HTTP) - ! Needs authentication")
    else:
        claude_chat()


# Codex

def codex_rows():
    def row(name, title, site, remote=None, **extra):
        id = f"{name}@curated"
        return dict(id=id, name=name, remotePluginId=remote or f"plugins~Plugin_{name}",
                    installed=id in installed(), enabled=installed().get(id, False),
                    installPolicy="AVAILABLE", source=dict(type="remote"), keywords=["word"] * 50,
                    interface=dict(displayName=title, shortDescription=f"About {title}", developerName="Example",
                                   websiteUrl=site)) | extra
    # Two plugins with one name. The file says which of them is installed.
    twins = [row("twin", "Twin", None, remote=f"plugins~Plugin_twin-{n}") for n in (1, 2)]
    file = HERE / "twins"
    there = file.read_text() or "1" if file.exists() else ""
    for twin in twins:
        twin["interface"]["developerName"] = f"Maker {twin['remotePluginId'][-1]}"
        twin["installed"] = twin["installed"] and twin["remotePluginId"].endswith(there)
    return (twins if there else []) + [
            row("notes", "Notes", NOTES),
            row("calendar", "Calendar", "https://other.example"),
            row("mail", "Mail", None),
            row("blocked", "Blocked", None, installPolicy="NOT_AVAILABLE", disabledReason="plan_not_eligible"),
            ] + [row(f"more-{n}", f"More {n}", None) for n in filler()]


def codex_answer(method, params):
    state = installed()
    if method in ("plugin/list", "plugin/installed"):
        if (HERE / "list-reply").exists():
            return json.loads((HERE / "list-reply").read_text())
        rows = [row for row in codex_rows() if method == "plugin/list" or row["installed"]]
        return dict(featuredPluginIds=[], marketplaces=[dict(name="curated", path=None, plugins=rows)])
    if method == "config/value/write":
        assert params["mergeStrategy"] == "upsert"
        id = params["keyPath"].removeprefix('plugins."').removesuffix('".enabled')
        assert id in state
        keep(state | {id: params["value"]})
        return dict(status="ok")
    if method == "plugin/uninstall":
        # Codex does nothing and says nothing if it gets a name here.
        for row in codex_rows():
            if row["remotePluginId"] == params["pluginId"] and row["installed"]:
                del state[row["id"]]
        keep(state)
        return {}
    if method == "model/list":
        return dict(data=[])
    assert params["remoteMarketplaceName"] == "curated", (method, params)
    row = next((row for row in codex_rows() if row["remotePluginId"] == params["pluginName"]), None)
    if not row:
        return None
    name = row["name"]
    if method == "plugin/install":
        # A test can keep it at work.
        while (HERE / "pause").exists():
            time.sleep(0.01)
        keep(state | {f"{name}@curated": True})
        apps = [dict(name="Mail", installUrl="https://chatgpt.com/apps/mail")] if name == "mail" else []
        return dict(authPolicy="ON_INSTALL", appsNeedingAuth=apps)
    assert method == "plugin/read"
    if (HERE / "reading").exists():
        (HERE / "held").touch()
    while (HERE / "reading").exists():
        time.sleep(0.01)
    if (HERE / "other").exists():
        row["remotePluginId"] = (HERE / "other").read_text()
    return dict(plugin=dict(summary=row, description="", skills=[dict(name=f"{name}:draft")],
                            hooks=[], mcpServers=[name], apps=[]))


def codex(args):
    if args == ["mcp", "list", "--json"]:
        waiting = "notes@curated" in installed() and not signed_in()
        return print(json.dumps([dict(name="notes", enabled=True, auth_status="not_logged_in" if waiting else "o_auth"),
                                 dict(name="off", enabled=False, auth_status="not_logged_in")]))
    assert "app-server" in args, args
    for line in sys.stdin:
        msg = json.loads(line)
        method, params = msg["method"], msg.get("params", {})
        if method == "initialize":
            send(id=msg["id"], result={})
        elif method == "mcpServer/oauth/login":
            log("sign in")
            send(id=msg["id"], result=dict(authorizationUrl="https://sign-in.example/codex"))
            while not signed_in():
                time.sleep(0.01)
            send(method="mcpServer/oauthLogin/completed", params=dict(name=params["name"], success=True))
        elif method != "initialized":
            if method not in ("plugin/list", "plugin/installed", "plugin/read", "model/list"):
                log(f"{method} {json.dumps(params, sort_keys=True)}")
            answer = codex_answer(method, params)
            if answer is None:
                address = f"https://chatgpt.com/backend-api/ps/plugins/{params['pluginName']}"
                send(id=msg["id"], error=dict(code=-32600, message="read remote plugin details: remote plugin "
                     f'catalog request to {address} failed with status 404 Not Found: {{"detail":"Plugin not found"}}'))
            else:
                send(id=msg["id"], result=answer)


arguments = sys.argv[1:]
if arguments == ["--version"]:
    print("0.1.0")
elif arguments == ["auth", "status"]:
    print(json.dumps({"loggedIn": True}))
elif arguments == ["login", "status"]:
    print("Signed in")
elif NAME == "codex":
    codex(arguments)
else:
    if arguments[:1] == ["plugin"] and arguments[1] in ("install", "uninstall", "enable", "disable", "update"):
        log(" ".join(arguments[1:]))
    claude(arguments)

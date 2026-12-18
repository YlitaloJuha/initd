"""Local stream-JSON / app-server stand-in. Never invokes a provider."""
import json
import re
import socket
import uuid
import sys
import time
from pathlib import Path


def send(**msg):
    print(json.dumps(msg), flush=True)


def read():
    return json.loads(sys.stdin.readline())


if "--help" in sys.argv:
    print("--append-system-prompt --restricted --tools --strict-mcp-config")
    sys.exit()

if "generate-json-schema" in sys.argv:
    directory = Path(sys.argv[-1]) / "v2"
    directory.mkdir()
    schema = dict(properties=dict(additionalContext=dict(additionalProperties={
        "$ref": "#/definitions/AdditionalContextEntry"})), definitions=dict(
        AdditionalContextEntry=dict(properties=dict(value=dict(type="string"))),
        AdditionalContextKind=dict(enum=["application", "untrusted"])))
    (directory / "TurnStartParams.json").write_text(json.dumps(schema))
    sys.exit()

def call(server, name, arguments):
    port, client, expected = server["env"]["INITD_WORKFLOW_CONNECTION"].split(":")
    with socket.create_connection(("127.0.0.1", int(port)), timeout=5) as conn:
        conn.sendall(uuid.UUID(client).bytes)
        stream = conn.makefile("rb")
        assert stream.read(16) == uuid.UUID(expected).bytes
        conn.sendall((json.dumps(dict(name=name, arguments=arguments)) + "\n").encode())
        return json.loads(json.loads(stream.readline())["Ok"])


def capabilities(config):
    global server
    server = config
    caps = call(server, "initd_capabilities", {})
    assert caps["granted_paths"] == ["bounds.rs"]
    assert [p["target"] for p in caps["providers"]] == ["claude", "codex"]


claude = "--print" in sys.argv
if claude:
    assert sys.argv.count("--append-system-prompt") == 1
    rules = sys.argv[sys.argv.index("--append-system-prompt") + 1]
    req = read()
    if "--tools" in sys.argv:
        assert sys.argv[sys.argv.index("--tools") + 1] == ""
        assert "--restricted" in sys.argv
    else:
        for response in [{}, dict(added=["initd"])]:
            if "added" in response:
                capabilities(req["request"]["servers"]["initd"])
            send(type="control_response", response=dict(subtype="success",
                 request_id=req["request_id"], response=response))
            req = read()
    text = req["message"]["content"]
    send(type="system", subtype="init", session_id="claude-parent")
    assert ("--resume" in sys.argv) == ("Quoted result" in text)
    send(type="system", subtype="compact_boundary", compact_metadata={"post_tokens": 22})
else:
    assert read()["method"] == "initialize"
    send(id=1, result={})
    assert read()["method"] == "initialized"
    assert read()["method"] == "config/read"
    send(id=2, result=dict(config={"mcp_servers": {"other": {}}}))
    thread = read()["params"]
    assert not thread["config"]["mcp_servers"]["other"]["enabled"]
    readonly = thread["sandbox"] == "read-only"
    assert readonly != ("initd" in thread["config"]["mcp_servers"])
    if not readonly:
        capabilities(thread["config"]["mcp_servers"]["initd"])
    sandbox = dict(type="readOnly" if readonly else "workspaceWrite",
                   writableRoots=[], excludeSlashTmp=True, excludeTmpdirEnvVar=True, networkAccess=False)
    send(id=3, result=dict(thread=dict(id="codex-parent"), cwd=thread["cwd"],
                           approvalPolicy=thread["approvalPolicy"], sandbox=sandbox))
    turn = read()["params"]
    ctx = turn["additionalContext"]
    assert all(len(entry["value"].encode()) <= 4000 for entry in ctx.values())
    rules = "".join(entry["value"] for entry in ctx.values() if entry["kind"] == "application")
    text = turn["input"][0]["text"] + "".join(
        entry["value"] for entry in ctx.values() if entry["kind"] == "untrusted")
    assert ("threadId" in thread) == ("Quoted result" in text)
    send(id=4, result=dict(turn=dict(id="turn")))
    send(method="turn/started", params=dict(threadId="codex-parent", turn=dict(id="turn")))


def finish(reply):
    if claude:
        send(type="result", subtype="success", user_message_uuid=req["uuid"],
             is_error=False, result=reply)
    else:
        send(method="turn/completed", params=dict(threadId="codex-parent",
             turn=dict(id="turn", status="completed", items=[dict(
                 id="reply", type="agentMessage", text=reply)])))


    send(method="thread/compacted", params=dict(threadId="codex-parent", turnId="turn"))

assert rules.count("You participate in initd workflow") == 1
assert "Fix bounds" not in rules
if "role Review" in rules:
    assert "saved last edit" in text
    assert "Fix bounds" not in text
    revision = re.search("Saved revision ([a-f0-9]+)", text)[1]
    findings = [] if "fixed zero" in text else [
        dict(location="bounds.rs:1", evidence="zero fails", action="handle zero")]
    finish(json.dumps(dict(verdict="concerns" if findings else "agree", revision=revision,
                           findings=findings, checks=["inspected bounds"], uncertainties=[],
                           feedback="Verify zero.")))
elif "No tools or delegation" in rules:
    finish("Independent evidence")
elif any(f'"policy":"{policy}"' in text for policy in ("Swarm", "Collaborate", "Delegate")):
    swarm = '"policy":"Swarm"' in text
    delegate = '"policy":"Delegate"' in text
    if "Quoted result" in text:
        count = 3 if swarm else 2
        assert text.count("Independent evidence") == count
        finish("Combined the evidence")
    else:
        if swarm or delegate:
            # Delegate starts with one worker. Ask Codex for an additional
            # check, exercising the lead's real tool connection and delivery.
            target = "claude" if claude and swarm else "codex"
            args = dict(request_key="extra", target=target,
                        role="research", paths=["bounds.rs"], brief="Check duplicates",
                        access="read_only", acceptance=["report observations"])
            task = call(server, "initd_delegate", args)
            assert call(server, "initd_delegate", args)["task_id"] == task["task_id"]
        finish("Workers dispatched")
elif "Quoted result" in text:
    if "zero fails" in text:
        Path("bounds.rs").write_text("saved last edit, fixed zero")
        finish("Reproduced zero and fixed it.")
    else:
        assert "agree" in text
        finish("Verified zero. Checks passed.")
else:
    if claude:
        for name, kind in [("web", "dev_server"), ("writer", "local_agent")]:
            send(type="system", subtype="task_started", task_type=kind, task_id=name,
                 description=name, run_id=name, is_backgrounded=True)
    else:
        info = dict(threadId="codex-parent", turnId="turn")
        send(method="item/started", params=dict(**info, item=dict(
            type="commandExecution", id="web", processId="web", command="npm run dev")))
        send(method="item/started", params=dict(**info, item=dict(
            type="subAgentActivity", kind="started", id="writer", agentThreadId="writer")))
        send(method="turn/started", params=dict(threadId="writer", turn=dict(id="write")))
    finish("Early foreground reply")
    deadline = time.monotonic() + 15
    while not Path("release").exists():
        assert time.monotonic() < deadline
        time.sleep(0.01)
    Path("bounds.rs").write_text("saved last edit")
    if claude:
        send(type="system", subtype="task_notification", status="completed",
             task_id="writer", run_id="writer", summary="Saved")
    else:
        send(method="turn/completed", params=dict(threadId="writer",
             turn=dict(id="write", status="completed", items=[])))

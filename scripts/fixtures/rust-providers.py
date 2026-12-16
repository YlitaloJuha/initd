#!/usr/bin/env python3
"""Offline stdio fixture. The file is copied into a temporary bin by Rust tests."""
import json
from pathlib import Path
import sys
import time


def read():
    return json.loads(sys.stdin.readline())


def send(**msg):
    print(json.dumps(msg), flush=True)


def edit(prompt, provider):
    if prompt == "stop":
        time.sleep(45)
        raise AssertionError("child should have been stopped")
    if prompt == "Implement the change.\n":
        assert Path("app.txt").read_text() == "original\n"
        Path("app.txt").write_text(f"solution from {provider}\n")
        return f"Updated the file with {provider}."
    return prompt


def claude():
    assert "--append-system-prompt" not in sys.argv
    req = read()
    if req.get("type") == "control_request":
        assert req["request"]["subtype"] == "initialize"
        send(type="control_response", response=dict(request_id=req["request_id"],
             subtype="success", response=dict(current_permission_mode="acceptEdits", models=[
                 dict(value="first", displayName="First", supportedEffortLevels=["high"])])))
        if req["request_id"] == "catalog":
            return
        req = read()
    assert req["message"]["role"] == "user"
    content = req["message"]["content"]
    if isinstance(content, list):
        assert content[0]["source"]["data"].startswith("iVBOR")
        content = content[1]["text"]
    if content == "Implement the change.\n":
        assert "--restricted" in sys.argv
        assert "--strict-mcp-config" in sys.argv
        assert "--resume" not in sys.argv
        assert "acceptEdits" in sys.argv
    elif content == "resume":
        assert sys.argv[sys.argv.index("--resume") + 1] == "claude-thread"
    send(type="system", subtype="init", session_id="claude-thread")
    send(type="rate_limit_event", rate_limit_info=dict(rateLimitType="five_hour", utilization=.4,resetsAt=2000000000))
    if content == "permission":
        send(type="control_request", request_id="q", request=dict(
            subtype="can_use_tool", tool_name="Edit", input=dict(file_path="app.txt")))
        response = read()["response"]
        assert response["request_id"] == "q"
        assert response["response"]["behavior"] == "deny"
    text = edit(content, "Claude")
    send(type="system", subtype="task_started", task_id="child", description="Check")
    send(type="stream_event", event=dict(type="message_start", message=dict(id="a")))
    send(type="stream_event", event=dict(type="content_block_delta",
         delta=dict(type="text_delta", text=text)))
    send(type="assistant", message=dict(id="a", content=[dict(type="text", text=text)],
         usage=dict(input_tokens=32, cache_read_input_tokens=10)))
    send(type="result", subtype="success", is_error=False, result=text,
         modelUsage={"sim": {"contextWindow":100000, "inputTokens":32, "cacheReadInputTokens":10,
                              "outputTokens":3, "costUSD":0.012}})


def codex():
    assert read()["method"] == "initialize"
    send(id=1, result={})
    assert read()["method"] == "initialized"
    msg = read()
    if msg["method"] == "account/rateLimits/read":
        send(id=2, result={"rateLimits": {"primary": {"usedPercent": 13, "windowDurationMins": 300}},
                           "rateLimitsByLimitId": {"codex": {"limitId":"codex","primary": {"usedPercent":13,"windowDurationMins":300}}}})
        return
    if msg["method"] == "model/list":
        if "cursor" not in msg["params"]:
            send(id=2, result=dict(data=[dict(model="first")], nextCursor="next"))
        else:
            raise AssertionError("Expected first page")
        msg = read()
        assert msg["params"]["cursor"] == "next"
        send(id=2, result=dict(data=[dict(model="second")]))
        return
    if msg["method"] == "config/read":
        send(id=2, result=dict(config={"mcp_servers": {"extra": {}}}))
        msg = read()
    args = msg["params"]
    assert "developerInstructions" not in args and "baseInstructions" not in args
    if args.get("ephemeral"):
        assert args["approvalPolicy"] == "never"
        assert args["config"]["mcp_servers"]["extra"]["enabled"] is False
        assert msg["method"] == "thread/start"
        assert "hooks" in sys.argv
    send(id=3, result=dict(thread=dict(id="codex-thread"), model="fixture-codex",cwd=str(Path.cwd()), approvalPolicy=args["approvalPolicy"],
         sandbox=dict(type="workspaceWrite", networkAccess=False,
                      writableRoots=args.get("config",{}).get("sandbox_workspace_write",{}).get("writable_roots",[]),
                      excludeSlashTmp=True, excludeTmpdirEnvVar=True)))
    message = read()
    if message["method"] == "thread/compact/start":
        content = "/compact"
    else:
        assert message["method"] == "turn/start"
        parts = message["params"]["input"]
        if len(parts) == 2:
            assert parts[0]["type"] == "localImage" and Path(parts[0]["path"]).exists()
        content = parts[-1]["text"]
    if content == "resume":
        assert msg["method"] == "thread/resume"
        assert args["threadId"] == "codex-thread" and args["excludeTurns"]
    if content == "Implement the change.\n":
        assert args["ephemeral"]
        assert message["params"]["sandboxPolicy"]["type"] == "workspaceWrite"
    send(id=4, result={"turn": {"id": "turn"}})
    info = dict(threadId="codex-thread", turnId="turn")
    if content == "permission":
        send(id=73, method="item/commandExecution/requestApproval",
             params=dict(**info, command="check"))
        assert read() == {"id": 73, "result": {"decision": "decline"}}
    text = edit(content, "Codex")
    send(method="item/agentMessage/delta", params=dict(
        threadId="other", turnId="turn", itemId="x", delta="ignore"))
    send(method="item/agentMessage/delta", params=dict(**info, itemId="x", delta=text[:3]))
    send(method="item/completed", params=dict(**info, item=dict(id="x", type="agentMessage", text=text)))
    send(method="item/completed", params=dict(**info, item=dict(id="y", type="collabAgentToolCall",
         receiverThreadIds=["child"], agentsStates={"child": {"status": "running"}})))
    send(method="thread/tokenUsage/updated", params=dict(**info,
         tokenUsage=dict(last=dict(totalTokens=42, inputTokens=40, cachedInputTokens=4, outputTokens=2), modelContextWindow=100000)))
    send(method="turn/completed", params=dict(**info, turn=dict(status="completed", id="turn")))


if sys.argv[1:] == ["--version"]:
    print("0.1.0")
elif sys.argv[1:] == ["auth", "status"]:
    print(json.dumps({"loggedIn": True}))
elif sys.argv[1:] == ["login", "status"]:
    print("Signed in")
elif sys.argv[1:] == ["update"]:
    print("Updated fixture")
elif "app-server" in sys.argv:
    codex()
else:
    claude()

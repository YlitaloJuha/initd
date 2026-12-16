#!/usr/bin/env python3
"""Offline stdio fixture. The file is copied into a temporary bin by Rust tests."""
import json
from pathlib import Path
import select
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


def choices():
    return [dict(label="Src", description="Only the source folder"),
            dict(label="Tests", description="Only the test folder")]


def claude_interaction(content):
    if content == "cancel":
        send(type="control_request", request_id="old", request=dict(
            subtype="can_use_tool", tool_name="Edit", input=dict(file_path="old.txt")))
        send(type="control_cancel_request", request_id="old")
    send(type="control_request", request_id="current", request=dict(
        subtype="can_use_tool", tool_name="AskUserQuestion", tool_use_id="tool-1",
        input=dict(questions=[dict(question="Which folders?", options=choices(), multiSelect=True)])))
    response = read()["response"]
    assert response["request_id"] == "current"
    result = response["response"]
    assert result["toolUseID"] == "tool-1"
    if content == "cancel":
        assert result["behavior"] == "deny"
    else:
        assert result["behavior"] == "allow"
        assert result["updatedInput"]["answers"] == {"Which folders?": "Src, Tests"}
        assert result["updatedInput"]["questions"][0]["multiSelect"]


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
    if content == "never-started":
        send(type="command_lifecycle", command_uuid=req["uuid"], state="completed")
        return
    if content == "peer-only":
        send(type="assistant", message=dict(content=[dict(type="text", text="unrelated response")]))
        send(type="result", subtype="success", origin={"kind": "peer"}, result="unrelated response")
        return
    if content == "wrong-session":
        send(type="system", subtype="init", session_id="unrelated")
        return
    send(type="command_lifecycle", command_uuid=req["uuid"], state="queued")
    if content == "queued-error":
        send(type="result", user_message_uuid=req["uuid"], subtype="success",
             terminal_reason="api_error", api_error_status=429)
        return
    if content == "foreign":
        send(type="assistant", message=dict(content=[dict(type="text", text="peer")]))
        send(type="result", subtype="success", user_message_uuid="peer", result="peer")
    send(type="command_lifecycle", command_uuid=req["uuid"], state="started")
    send(type="system", subtype="init", session_id="claude-thread", claude_code_version="2.1.332")
    if content == "native-stop":
        stop = read()
        assert stop["request"]["subtype"] == "interrupt"
        Path("stopped").write_text("Claude")
        send(type="control_response", response=dict(request_id=stop["request_id"], subtype="success"))
        return
    if content in ("question", "cancel"):
        claude_interaction(content)
    if content == "foreign":
        send(type="result", subtype="success", num_turns=0, origin={"kind": "task-notification"},
             result="stale")
        send(type="result", subtype="success", user_message_uuids=["another"], result="wrong")
        send(type="assistant", parent_tool_use_id="child", message=dict(content=[dict(type="text", text="child")]))
    if content == "api-failure":
        send(type="result", subtype="success", is_error=False, terminal_reason="api_error",
             api_error_status=529, result="Overloaded")
        return
    if content == "aborted":
        send(type="result", subtype="success", terminal_reason="aborted_streaming")
        return
    if content == "tools":
        send(type="assistant", message=dict(id="t", content=[
            dict(type="tool_use", id="a", name="Agent", input=dict(description="Check")),
            dict(type="tool_use", id="e", name="Edit", input=dict(file_path="never-written")),
            dict(type="tool_use", id="w", name="Write", input=dict(file_path="app.txt"))]))
        send(type="system", subtype="task_started", task_id="child", tool_use_id="a")
        send(type="system", subtype="task_notification", task_id="child", tool_use_id="a", status="completed")
        send(type="system", subtype="task_progress", task_id="child")
        send(type="user", message=dict(content=[
            dict(type="tool_result", tool_use_id="e", is_error=True),
            dict(type="tool_result", tool_use_id="w", is_error=False)]))
    send(type="rate_limit_event", rate_limit_info=dict(rateLimitType="five_hour", utilization=.4,resetsAt=2000000000))
    if content in ("permission", "duet-permission"):
        send(type="control_request", request_id="q", request=dict(
            subtype="can_use_tool", tool_name="Edit", input=dict(file_path="app.txt")))
        response = read()["response"]
        assert response["request_id"] == "q"
        assert response["response"]["behavior"] == "deny"
        if content == "duet-permission":
            send(type="control_request", request_id="ask", request=dict(
                subtype="can_use_tool", tool_name="AskUserQuestion",
                input=dict(questions=[dict(question="Which?", options=choices())])))
            assert read()["response"]["response"]["behavior"] == "deny"
    text = edit(content, "Claude")
    if content != "tools":
        send(type="system", subtype="task_started", task_id="child", description="Check")
    if content == "retry":
        send(type="stream_event", event=dict(type="message_start", message=dict(id="draft")))
        send(type="stream_event", event=dict(type="content_block_delta",
             delta=dict(type="text_delta", text="incomplete")))
        send(type="system", subtype="api_retry", attempt=1)
    send(type="stream_event", event=dict(type="message_start", message=dict(id="a")))
    send(type="stream_event", event=dict(type="content_block_delta",
         delta=dict(type="text_delta", text=text[:3])))
    send(type="assistant", message=dict(id="a", content=[dict(type="text", text=text)],
         usage=dict(input_tokens=32, cache_read_input_tokens=10)))
    send(type="result", subtype="success", is_error=False, result=text, user_message_uuid=req["uuid"],
         usage=dict(input_tokens=32, cache_read_input_tokens=10, output_tokens=3),
         modelUsage={"sim": {"contextWindow":100000, "inputTokens":32, "cacheReadInputTokens":10,
                              "outputTokens":3, "costUSD":0.012}})


def codex_interaction(content, info):
    if content == "cancel":
        send(id=0, method="item/commandExecution/requestApproval", params=dict(**info, itemId="old", command="old"))
        send(method="serverRequest/resolved", params=dict(threadId=info["threadId"], requestId=0))
    send(id="q", method="item/tool/requestUserInput", params=dict(**info, itemId="call",
         isBlocking=True, questions=[dict(id=" key ", question="Which folder?",
                                        header="Scope", options=choices(), isOther=True)]))
    answers = {} if content == "cancel" else {" key ": {"answers": ["Tests"]}}
    assert read() == {"id": "q", "result": {"answers": answers}}


def codex_approvals(info):
    for who, tid in [("unrelated", "turn"), ("codex-thread", "other")]:
        send(id=1, method="item/commandExecution/requestApproval",
             params=dict(threadId=who, turnId=tid, itemId="old", command="old"))
        assert read() == {"id": 1, "result": {"decision": "decline"}}
    for sub in ("child", "grandchild"):
        send(method="item/started", params=dict(**info, item=dict(
            type="subAgentActivity", kind="started", agentThreadId=sub, agentPath=f"/root/{sub}", id=sub)))
        info = dict(threadId=sub, turnId=f"turn-{sub}")
        send(method="turn/started", params=dict(threadId=sub, turn=dict(id=info["turnId"])))
        send(method="item/agentMessage/delta", params=dict(**info, itemId="x", delta="ignore child"))
    for which in ("first", "second"):
        send(method="item/started", params=dict(**info, item=dict(type="fileChange", id=which,
             changes=[dict(kind=dict(type="update", movePath=f"{which}.md"), path=f"{which}.txt")])))
    for which in ("second", "first"):
        send(method="item/fileChange/requestApproval", id=which, params=dict(**info, itemId=which))
    replies = [read(), read()]
    assert {v["id"]: v["result"]["decision"] for v in replies} == {"first": "accept", "second": "decline"}
    send(method="turn/completed", params=dict(threadId=info["threadId"], turn=dict(id=info["turnId"], status="completed")))


def codex():
    init = read()
    assert init["method"] == "initialize"
    assert "turn/diff/updated" in init["params"]["capabilities"]["optOutNotificationMethods"]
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
    if args.get("threadId") == "closing":
        send(id=3, error=dict(code=-32600, message="thread closing is closing"))
        send(method="thread/closed", params=dict(threadId="closing"))
        assert read() == msg
    if args.get("threadId") == "busy":
        send(id=3, error=dict(code=-32600, message="thread busy already has an active writer"))
        return
    assert "developerInstructions" not in args and "baseInstructions" not in args
    if args.get("ephemeral"):
        assert args["approvalPolicy"] == "never"
        assert args["config"]["mcp_servers"]["extra"]["enabled"] is False
        assert msg["method"] == "thread/start"
        assert "hooks" in sys.argv
    thread_id = args.get("threadId", "codex-thread")
    send(id=3, result=dict(thread=dict(id=thread_id), model="fixture-codex",cwd=str(Path.cwd()), approvalPolicy=args["approvalPolicy"],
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
    if content == "early":
        send(method="turn/started", params=dict(threadId=thread_id, turn=dict(id="turn")))
        send(method="turn/completed", params=dict(threadId=thread_id, turn=dict(id="turn",
             status="completed", items=[dict(id="final", type="agentMessage", text="early")])))
        send(id=4, result={"turn": {"id": "turn"}})
        return
    if content == "/compact":
        send(id=4, result={})
        send(method="turn/started", params=dict(threadId="codex-thread", turn=dict(id="turn")))
    else:
        send(id=4, result={"turn": {"id": "turn"}})
    info = dict(threadId=thread_id, turnId="turn")
    if content == "native-stop":
        # A queued acknowledgement isn't a native start. Interrupting too
        # early can be ignored by the actual server.
        assert not select.select([sys.stdin], [], [], 0.1)[0]
        send(method="turn/started", params=dict(threadId=thread_id, turn=dict(id="turn")))
        stop = read()
        assert stop["method"] == "turn/interrupt" and stop["params"] == info
        Path("stopped").write_text("Codex")
        send(method="turn/completed", params=dict(**info, turn=dict(id="turn", status="interrupted")))
        return
    if content in ("question", "cancel"):
        codex_interaction(content, info)
    if content == "approvals":
        codex_approvals(info)
    if content == "retry":
        send(method="item/completed", params=dict(**info, item=dict(
            type="agentMessage", id="progress", phase="commentary", text="Checking")))
        for item_id in ("x", "y"):
            send(method="item/agentMessage/delta", params=dict(**info, itemId=item_id, delta="Incomplete"))
            send(method="error", params=dict(**info, willRetry=True, error=dict(message="Retrying")))
        send(method="model/rerouted", params=dict(**info, toModel="rerouted-model"))
    if content == "api-failure":
        send(method="error", params=dict(**info, willRetry=False, error=dict(message="Usage limit reached")))
        send(method="turn/completed", params=dict(**info, turn=dict(status="failed", id="turn")))
        return
    if content == "private-error":
        send(method="turn/completed", params=dict(**info, turn=dict(
            status="failed", id="turn", error=dict(message="Error: Authorization: Bearer private"))))
        return
    if content == "async":
        send(method="turn/completed", params=dict(**info, turn=dict(status="completed", id="turn", items=[
             dict(id="question", type="agentMessage", text="Pick a folder", delivery="async",
                  questions=[dict(title="Which folder?", options=["Src", "Tests"])])])))
        return
    if content in ("permission", "duet-permission"):
        send(id=73, method="item/commandExecution/requestApproval",
             params=dict(**info, command="check"))
        assert read() == {"id": 73, "result": {"decision": "decline"}}
        if content == "duet-permission":
            send(id=74, method="item/tool/requestUserInput", params=dict(**info,
                questions=[dict(id="pick", question="Which?", options=choices())]))
            assert read() == {"id": 74, "result": {"answers": {}}}
    text = edit(content, "Codex")
    send(method="item/agentMessage/delta", params=dict(
        threadId="other", turnId="turn", itemId="x", delta="ignore"))
    send(method="item/agentMessage/delta", params=dict(**info, itemId="x", delta=text[:3]))
    send(method="item/completed", params=dict(**info, item=dict(id="x", type="agentMessage", text=text)))
    if content == "late-status":
        send(method="thread/started", params=dict(thread=dict(id="child", parentThreadId=thread_id)))
        send(method="turn/started", params=dict(threadId="child", turn=dict(id="child-turn")))
        send(method="turn/completed", params=dict(threadId="child", turn=dict(id="child-turn", status="completed")))
        send(method="thread/closed", params=dict(threadId="child"))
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

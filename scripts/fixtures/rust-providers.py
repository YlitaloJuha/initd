#!/usr/bin/env python3
"""Offline stdio fixture. The file is copied into a temporary bin by Rust tests."""
import json
from pathlib import Path
import select
import subprocess
import sys
import time


def read():
    return json.loads(sys.stdin.readline())


def send(**msg):
    print(json.dumps(msg), flush=True)


def check_code_servers(servers):
    assert set(servers) == {"initd_browser", "initd_code"}
    code = servers["initd_code"]
    assert code["args"] == ["--initd-code-mcp"]
    assert set(code["env"]) == {"INITD_CODE_CONNECTION"}
    assert "INITD_CODE_CONNECTION" not in servers["initd_browser"]["env"]


def hold():
    """The user acts again now. The provider must not hear of it before it is done here."""
    Path("held").touch()
    deadline = time.monotonic() + 6
    while not Path("acted").exists():
        assert time.monotonic() < deadline
        time.sleep(0.01)
    assert not select.select([sys.stdin], [], [], 0.1)[0]


# Reading the chat needs no approval. Nothing else may be added to the list.
CHAT_TOOLS = ["chat_history", "chat_search", "chat_wait"]
BROWSER_TOOLS = ("tabs", "open_tab", "select_tab", "close_tab", "inspect", "screenshot", "navigate", "click", "type", "scroll", "answer_dialog")


APP_TOOLS = ("initd_help", "keep_files")


def about_the_app(note):
    """Every message says how initd works. What is left is for the reason that the test is about."""
    before, about, after = note.partition("You run inside initd")
    return bool(about), (before + after if before.strip() or "You are in initd chat" in after else "")


def reported_servers():
    return json.loads(Path("servers").read_text()) if Path("servers").exists() else []


def echo(prompt):
    if prompt == "stop":
        time.sleep(45)
        raise AssertionError("child should have been stopped")
    # In a group chat other text comes first.
    script = ("\n" + prompt).partition("\nsh ")[2]
    subprocess.run(script, shell=True, check=True, stdout=subprocess.DEVNULL)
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


# What the provider says about its limits, by default that there is room.
def limits(default=()):
    return json.loads(Path("limits.json").read_text()) if Path("limits.json").exists() else default


def claude_run_grant():
    cargo = dict(type="addRules", behavior="allow", destination="localSettings",
                 rules=[dict(toolName="Bash", ruleContent="cargo test:*", note="unknown")])
    suggestions = [dict(type="setMode", mode="acceptEdits", destination="session"), cargo,
                   dict(type="addDirectories", directories=["/"], destination="session")]
    session = [dict(type="addRules", behavior="allow", destination="session",
                    rules=[dict(toolName="Bash", ruleContent="cargo test:*")])]
    for tool, granted in [("Bash", {}), ("Bash", dict(updatedPermissions=session)), ("ExitPlanMode", {})]:
        params = dict(command="cargo test --locked") if tool == "Bash" else dict(plan="Run the tests.")
        send(type="control_request", request_id=tool, request=dict(
            subtype="can_use_tool", tool_name=tool, input=params, permission_suggestions=suggestions))
        response = read()["response"]
        assert response["request_id"] == tool
        assert response["response"] == dict(behavior="allow", updatedInput=params, **granted)


# Asks until a plan is allowed. The answer is what it was told until then.
def claude_plan():
    said = []
    while True:
        plan = f"## Cart plan {len(said) + 1}\n\n1. Round **once**.\n\n<!-- skip tests -->\n\nEnd\u202e."
        send(type="control_request", request_id=f"plan-{len(said)}", request=dict(
            subtype="can_use_tool", tool_name="ExitPlanMode",
            input=dict(plan=plan, allowedPrompts=[dict(tool="Bash", prompt="run tests")])))
        answer = read()["response"]["response"]
        if answer["behavior"] == "allow":
            return "\n".join(said)
        said.append(answer["message"])


TODOS = [("Read the rules", "completed"), ("Update the parser", "in_progress"), ("Write tests", "pending")]


def claude_todos():
    def call(name, said, **asked):
        send(type="assistant", message=dict(id=said, content=[
            dict(type="tool_use", id=said, name=name, input=asked)]))
        send(type="user", message=dict(content=[
            dict(type="tool_result", tool_use_id=said, content=said)]))

    for n, (subject, status) in enumerate(TODOS, 1):
        call("TaskCreate", f"Task #{n} created successfully: {subject}", subject=subject)
        call("TaskUpdate", f"Updated task #{n} status", taskId=str(n), status=status)
    hold()


def codex_todos(info):
    plan = [dict(step=step, status=status.replace("in_p", "inP")) for step, status in TODOS]
    send(method="turn/plan/updated", params=dict(**info, explanation=None, plan=plan))
    hold()


def wait_to_answer():
    # A test that looks at a correction on its way removes the file afterwards.
    while Path("unanswered").exists():
        time.sleep(0.01)


def claude_background(content, req, thread_id):
    def finish(reply, total, **extra):
        send(type="result", subtype="success", is_error=False, result=reply,
             usage=dict(input_tokens=8, output_tokens=2),
             modelUsage={"sim": {"contextWindow":100000, "inputTokens":8*total,
                                 "outputTokens":2*total, "costUSD":0.01*total}}, **extra)

    def start(child, name):
        kind = "local_bash" if content == "bg-server" else "local_agent"
        send(type="system", subtype="task_started", task_id=child, run_id="run-" + child,
             tool_use_id="tool-" + child, description=name, task_type=kind, is_backgrounded=True)

    if content == "bg-snapshot":
        send(type="system", subtype="background_tasks_changed",
             tasks=[dict(task_id="worker", description="Check the cart totals"),
                    dict(task_id="internal", description="Internal watcher", ambient=True)])
    elif content == "bg-early-list":
        for tasks in [[dict(task_id="worker")], []]:
            send(type="system", subtype="background_tasks_changed", tasks=tasks)
    else:
        start("worker", "Check the cart totals")
    if content == "bg-early":
        send(type="system", subtype="task_notification", task_id="worker", run_id="run-worker",
             status="completed", summary="Totals verified.")
    if content in ("bg-siblings", "bg-task-cancel"):
        start("sibling", "Review the discount rules")
    if content == "bg-parent-failed" or limits():
        for info in limits():
            send(type="rate_limit_event", rate_limit_info=info)
        finish("", 1, user_message_uuid=req["uuid"], terminal_reason="api_error", api_error_status=429)
    else:
        finish("Started the review.", 1, user_message_uuid=req["uuid"])
    if content == "bg-disconnect":
        return
    if content in ("bg-stay", "bg-server"):
        stop = read()
        assert stop["request"]["subtype"] == "interrupt"
        Path("stopped").write_text("Claude")
        send(type="control_response", response=dict(request_id=stop["request_id"], subtype="success"))
        return
    if content == "bg-ask":
        claude_interaction("question")
    if content == "bg-task-cancel":
        for task in ["sibling", "worker"]:
            send(type="control_request", request_id=task, request=dict(
                subtype="can_use_tool", agent_id=task, tool_name="Edit", input=dict(file_path=task)))
        send(type="control_request", request_id="other", parent_tool_use_id="tool-worker",
             request=dict(subtype="can_use_tool", tool_name="Read", input=dict(file_path="other")))
        send(type="control_cancel_request", request_id="other")
        # A peer's turn can end with its own request still open.
        send(type="control_request", request_id="peer", request=dict(
            subtype="can_use_tool", tool_name="Edit", input=dict(file_path="peer")))
        send(type="result", subtype="success", origin=dict(kind="peer"), result="peer")
        send(type="system", subtype="task_notification", task_id="sibling",
             run_id="run-sibling", status="stopped")
        response = read()["response"]
        assert response["request_id"] == "worker"
        assert response["response"]["behavior"] == "deny"
    if content == "bg-refused":
        stop = read()
        assert stop["request"] == dict(subtype="stop_task", task_id="worker")
        hold()
        send(type="control_response", response=dict(request_id=stop["request_id"], subtype="error"))
    if content == "bg-siblings":
        stop = read()
        assert stop["request"] == dict(subtype="stop_task",task_id="sibling")
        send(type="control_response", response=dict(request_id=stop["request_id"], subtype="success"))
        send(type="system", subtype="task_notification", task_id="sibling", run_id="run-sibling",
             status="stopped", summary="Discount review stopped.")
        # Its report shows up while the other agent still works.
        time.sleep(0.1)
    if content == "bg-race":
        follow = read()
        assert follow["message"]["content"] == "Follow up now."
        send(type="command_lifecycle", command_uuid=follow["uuid"], state="queued")
        send(type="system", subtype="task_notification", task_id="worker", run_id="run-worker",
             status="completed", summary="Totals verified.")
        send(type="assistant", message=dict(content=[dict(type="text",text="Provisional.")]))
        finish("Review complete.", 2, origin=dict(kind="task-notification"))
        send(type="command_lifecycle", command_uuid=follow["uuid"], state="started")
        finish("Discounts checked.", 2, origin=dict(kind="task-notification"))
        finish("Same conversation.", 3, user_message_uuid=follow["uuid"])
        return
    if content in ("bg-reuse", "bg-batch"):
        follow = read()
        expected = "Stay brief.\n\nFirst." if content == "bg-batch" else "Follow up now."
        assert follow["type"] == "user" and follow["message"]["content"] == expected
        assert follow["uuid"] != req["uuid"]
        Path("followed").touch()
        send(type="command_lifecycle", command_uuid=follow["uuid"], state="started")
        finish("Same conversation.", 2, user_message_uuid=follow["uuid"])
        if content == "bg-batch":
            third = read()
            assert third["type"] == "user" and third["message"]["content"] == "Stay brief.\n\nSecond."
            assert third["uuid"] != follow["uuid"]
            send(type="command_lifecycle", command_uuid=third["uuid"], state="started")
            finish("Another turn.", 3, user_message_uuid=third["uuid"])
    if content == "bg-snapshot":
        send(type="system", subtype="background_tasks_changed", tasks=[])
    elif not content.startswith("bg-early"):
        send(type="assistant", parent_tool_use_id="tool-worker", message=dict(content=[
            dict(type="tool_use", id="edit",name="Write",input=dict(file_path="review.txt"))]))
        send(type="user", parent_tool_use_id="tool-worker",message=dict(content=[
            dict(type="tool_result",tool_use_id="edit",is_error=False)]))
        send(type="system",subtype="task_updated",task_id="worker",run_id="run-worker",
             patch=dict(status="completed"))
        if content == "bg-no-notification":
            return
        send(type="system",subtype="task_notification",task_id="worker",run_id="run-worker",
             status="completed",summary="Totals verified.")
        send(type="system",subtype="task_progress",task_id="worker",run_id="run-worker")
    send(type="system",subtype="init",session_id=thread_id,claude_code_version="2.1.332")
    send(type="assistant",message=dict(id="late",content=[dict(type="text",text="Review complete.")]))
    finish("Review complete.", {"bg-reuse": 3, "bg-batch": 4}.get(content, 2), origin=dict(kind="task-notification"))
    if content == "bg-busy":
        send(type="assistant",message=dict(id="more",content=[dict(type="text",text="Nothing to add.")]))
        hold()
        finish("Nothing to add.", 3, origin=dict(kind="task-notification"))
        finish("Same conversation.", 4, user_message_uuid=read()["uuid"])
    if content == "bg-standby":
        finish("Nothing to add.", 3, origin=dict(kind="task-notification"))
        assert not sys.stdin.readline()
        Path("released").write_text("Claude")


def replay_background(req):
    # Only feed recorded JSON to initd. No recorded commands or user prompts
    # are run. The native UUID belongs to the prompt initd actually offered.
    for index, (old, frames) in enumerate(json.loads(Path("frames.json").read_text())):
        if index:
            req = read()
        assert req["message"]["content"] == "replay-background"
        for frame in frames:
            if old:
                for key in ["command_uuid", "user_message_uuid"]:
                    if frame.get(key) == old:
                        frame[key] = req["uuid"]
                if isinstance(frame.get("user_message_uuids"), list):
                    frame["user_message_uuids"] = [
                        req["uuid"] if item == old else item for item in frame["user_message_uuids"]]
            send(**frame)


def check_folders(note, extras):
    assert "Folder 1" in note
    for i, folder in enumerate([Path.cwd(), *extras], 1):
        assert f"{i} = {json.dumps(Path(folder).name, ensure_ascii=False)}" in note


def claude():
    freehand = "--system-prompt" in sys.argv
    extras = [v for k, v in zip(sys.argv, sys.argv[1:]) if k == "--add-dir"]
    appended = sys.argv.count("--append-system-prompt")
    if appended and not extras:
        assert not freehand and appended == 1
        note = sys.argv[sys.argv.index("--append-system-prompt") + 1]
        about, note = about_the_app(note)
        assert about or note
        if note:
            assert "Use the built-in Browser first" in note
            assert "Codex CLI consultation" in note or "You are in initd chat" in note
    else:
        assert appended == int(bool(extras) and not freehand)
    if extras:
        flag = "--system-prompt" if freehand else "--append-system-prompt"
        check_folders(sys.argv[sys.argv.index(flag) + 1], extras)
    thread_id = "claude-freehand" if freehand else "claude-thread"
    if freehand:
        assert "FreeHand" in sys.argv[sys.argv.index("--system-prompt") + 1]
        assert sys.argv[sys.argv.index("--system-prompt-snapshot") + 1] == "off"
        assert "--strict-mcp-config" in sys.argv
        assert sys.argv.count("--tools") == 1
        assert sys.argv[sys.argv.index("--tools") + 1] == "Bash"
        assert "--no-session-persistence" not in sys.argv
    resumed = sys.argv[sys.argv.index("--resume") + 1] if "--resume" in sys.argv else ""
    if resumed.startswith("lost"):
        missing = f"No conversation found with session ID: {resumed}"
        if resumed == "lost-stderr":
            read()
            sys.exit(missing)
        send(type="result", subtype="error_during_execution", is_error=True, errors=[missing], session_id=resumed)
        read()
        sys.exit("Closing")
    if resumed == "broken":
        send(type="result", subtype="error_during_execution", is_error=True,
             errors=["Failed to resume session: broken"], session_id=resumed)
        read()
        sys.exit("Closing")
    servers = {}
    req = read()
    if req.get("type") == "control_request":
        assert req["request"]["subtype"] == "initialize"
        send(type="control_response", response=dict(request_id=req["request_id"],
             subtype="success", response=dict(current_permission_mode="acceptEdits", models=[
                 dict(value="first", displayName="First", supportedEffortLevels=["high"])])))
        if req["request_id"] == "catalog":
            return
        req = read()
    # A CLI that takes no servers, or an organisation that allows none.
    refuses = Path("no-servers").exists()
    if refuses and req.get("type") == "control_request":
        send(type="control_response", response=dict(request_id=req["request_id"],
             subtype="error", error="Not allowed here"))
        req = read()
    if req.get("type") == "control_request" and req["request"]["subtype"] == "mcp_set_servers":
        servers = req["request"]["servers"]
        send(type="control_response", response=dict(request_id=req["request_id"],
             subtype="success", response=dict(added=list(servers))))
        allowed = sys.argv[sys.argv.index("--allowedTools") + 1:] if "--allowedTools" in sys.argv else []
        tools = dict(initd_app=APP_TOOLS, initd_chat=CHAT_TOOLS, initd_browser=BROWSER_TOOLS)
        assert allowed == [f"mcp__{server}__{tool}" for server, names in tools.items()
                           for tool in names if server in servers]
        req = read()
    assert req["message"]["role"] == "user"
    content = req["message"]["content"]
    if content == "code-and-browser":
        check_code_servers(servers)
        assert all(v["type"] == "stdio" for v in servers.values())
    if content == "replay-background":
        return replay_background(req)
    if isinstance(content, list):
        assert content[0]["source"]["data"].startswith("iVBOR")
        content = content[1]["text"]
    if content.startswith("This chat moved to another folder"):
        content = content.rpartition("User message\n")[2]
    if content == "resume" or (freehand and content == "/compact"):
        assert sys.argv[sys.argv.index("--resume") + 1] == thread_id
    if content == "never-started":
        send(type="command_lifecycle", command_uuid=req["uuid"], state="completed")
        return
    if content == "dropped":
        send(type="command_lifecycle", command_uuid=req["uuid"], state="dropped")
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
    if content.startswith("You are the invited participant"):
        content = "native-stop"
        deadline = time.monotonic() + 6
        while not Path("join").exists():
            assert time.monotonic() < deadline
            time.sleep(0.01)
    send(type="system", subtype="init", session_id=thread_id, claude_code_version="2.1.332",
         mcp_servers=reported_servers())
    if content.startswith("bg-"):
        return claude_background(content, req, thread_id)
    if content.startswith("steer-"):
        msg = read()
        wait_to_answer()
        assert msg["priority"] == "next" and msg["message"] == dict(role="user",content="Use dry run")
        uid = msg["uuid"]
        assert uid != req["uuid"]
        send(type="command_lifecycle",command_uuid=uid,state="queued")
        if content == "steer-stop":
            Path("ack").touch()
            assert read()["request"]["subtype"] == "interrupt"
            send(type="control_response",response=dict(request_id="stop",subtype="success"))
            return
        if content in ("steer-late", "steer-exit"):
            # The turn was already over. Claude never starts the correction.
            send(type="result",subtype="success",user_message_uuid=req["uuid"],result="Done")
            assert content == "steer-exit" or not sys.stdin.readline()
            return
        if content == "steer-reject":
            send(type="command_lifecycle",command_uuid=uid,state="refused")
            uid = req["uuid"]
        else:
            send(type="result",subtype="success",user_message_uuid=req["uuid"],result="Original")
            send(type="command_lifecycle",command_uuid=uid,state="started")
        send(type="result",subtype="success",user_message_uuid=uid,result="Done")
        return
    if content == "native-stop":
        stop = read()
        assert stop["request"]["subtype"] == "interrupt"
        # Output already on its way doesn't mean the CLI recorded the stop.
        send(type="assistant", message=dict(content=[]))
        assert not select.select([sys.stdin], [], [], 0.1)[0]
        Path("stopped").write_text("Claude")
        send(type="control_response", response=dict(request_id=stop["request_id"], subtype="success"))
        return
    if content in ("question", "cancel"):
        claude_interaction(content)
    if content == "run-grant":
        claude_run_grant()
    if content == "todos":
        claude_todos()
    if content == "foreign":
        send(type="result", subtype="success", num_turns=0, origin={"kind": "task-notification"},
             result="stale")
        send(type="result", subtype="success", user_message_uuids=["another"], result="wrong")
        send(type="assistant", parent_tool_use_id="child", message=dict(content=[dict(type="text", text="child")]))
    for info in limits([dict(rateLimitType="five_hour", utilization=.4, resetsAt=2000000000)]):
        send(type="rate_limit_event", rate_limit_info=info)
    if content == "limit":
        send(type="result", subtype="success", is_error=True, terminal_reason="api_error",
             api_error_status=429, result="You've hit your limit")
        return
    if content == "api-failure":
        send(type="result", subtype="success", is_error=False, terminal_reason="api_error",
             api_error_status=529, result="Overloaded")
        return
    if content == "aborted":
        send(type="result", subtype="success", terminal_reason="aborted_streaming")
        return
    if content.startswith("tools"):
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
    if Path("compaction").exists():
        result = Path("compaction").read_text()
        send(type="system", subtype="status", status="compacting")
        if result != "success":
            send(type="system", subtype="status", status=None, compact_result="failed",
                 compact_error="Not enough messages to compact.")
        if result != "failed":
            send(type="system", subtype="status", status=None, compact_result="success")
            send(type="system", subtype="compact_boundary",
                 compact_metadata=dict(trigger="manual", pre_tokens=240000, post_tokens=9000))
        if content == "/compact":
            send(type="result", subtype="success", is_error=False, num_turns=0, result="",
                 local_command="compact", user_message_uuid=req["uuid"])
            return
    if content == "permission":
        send(type="control_request", request_id="q", request=dict(
            subtype="can_use_tool", tool_name="Bash" if freehand else "Edit",
            input=dict(command="echo test") if freehand else dict(file_path="app.txt")))
        response = read()["response"]
        assert response["request_id"] == "q"
        assert response["response"]["behavior"] == "deny"
    text = claude_plan() if content == "plan" else echo(content)
    if content != "tools":
        send(type="system", subtype="task_started", task_id="child", description="Check")
        send(type="system", subtype="task_notification", task_id="child", status="completed")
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
    def change(which, **more):
        return dict(type="fileChange", id=which, **more, changes=[dict(
            kind=dict(type="update", move_path=f"{which}.md"), path=f"{which}.txt")])

    for which in ("first", "second"):
        send(method="item/started", params=dict(**info, item=change(which)))
    for which in ("second", "first"):
        send(method="item/fileChange/requestApproval", id=which, params=dict(**info, itemId=which))
    replies = [read(), read()]
    assert {v["id"]: v["result"]["decision"] for v in replies} == {"first": "accept", "second": "decline"}
    send(method="item/completed", params=dict(**info, item=change("first", status="completed")))
    send(method="item/completed", params=dict(**info, item=change("second", status="declined")))
    send(method="turn/completed", params=dict(threadId=info["threadId"], turn=dict(id=info["turnId"], status="completed")))


def codex_run_grant(info):
    plain = dict(command="cargo test --locked", cwd="shop")
    network = dict(plain, networkApprovalContext=dict(host="crates.io", protocol="https"))
    for params, decision in [(plain, "accept"), (plain, "acceptForSession"), (network, "accept")]:
        send(id=decision, method="item/commandExecution/requestApproval", params=dict(
            **info, **params, itemId="run", availableDecisions=["accept", "acceptForSession", "cancel"]))
        assert read() == {"id": decision, "result": {"decision": decision}}


def codex_interrupted_shell(content):
    """A child turn can be interrupted before its shell actually exits."""
    child = dict(threadId="sibling", turnId="turn-sibling")
    stop = read()
    assert stop["method"] == "turn/interrupt" and stop["params"] == child
    send(id=stop["id"], result={})
    send(method="turn/completed", params=dict(threadId="sibling", turn=dict(
        id="turn-sibling", status="interrupted")))

    def listing():
        query = read()
        assert query["method"] == "thread/backgroundTerminals/list"
        assert query["params"] == dict(threadId="sibling")
        return query["id"]

    unrelated = dict(itemId="external", processId="leave-alone")
    terminal = dict(itemId="command", processId="ours")
    first = listing()
    if content == "bg-shell-old":
        send(id=first, error=dict(code=-32601, message="unknown method"))
        return
    entries = [unrelated, terminal]
    if content == "bg-shell-stop":
        entries.append(dict(itemId="second", processId="also-ours"))
    send(id=first, result=dict(data=entries))

    def terminate():
        command = read()
        assert command["method"] == "thread/backgroundTerminals/terminate"
        assert command["params"]["threadId"] == "sibling"
        return command["params"]["processId"], command["id"]

    commands = dict(terminate() for _ in entries[1:])
    assert set(commands) == {entry["processId"] for entry in entries[1:]}
    assert len(set(commands.values())) == len(commands)
    if "also-ours" in commands:
        send(id=commands["also-ours"], result={})
    command = commands["ours"]
    if content in ("bg-shell-race", "bg-shell-restart"):
        if content == "bg-shell-restart":
            send(method="turn/started", params=dict(threadId="sibling", turn=dict(id="new")))
        send(method="item/completed", params=dict(**child, item=dict(
            id="command", type="commandExecution", status="failed")))
        send(id=command, error=dict(code=-1, message="already exited"))
        if content == "bg-shell-restart":
            stop = read()
            assert stop["method"] == "turn/interrupt"
            assert stop["params"] == dict(threadId="sibling", turnId="new")
            send(id=stop["id"], result={})
            send(method="turn/completed", params=dict(threadId="sibling", turn=dict(
                id="new", status="interrupted")))
        return
    if content == "bg-shell-retry":
        send(id=command, error=dict(code=-1, message="still running"))
        send(id=listing(), result=dict(data=[unrelated, terminal]))
        process, command = terminate()
        assert process == "ours"
    send(id=command, result={})
    send(id=listing(), result=dict(data=[unrelated, terminal]))
    check = listing()
    Path("checking").touch()
    deadline = time.monotonic() + 6
    while not Path("gone").exists():
        assert time.monotonic() < deadline
        time.sleep(0.01)
    send(id=check, result=dict(data=[unrelated]))


def codex_background(content, info):
    thread = info["threadId"]

    def finish(tid, reply, total):
        send(method="thread/tokenUsage/updated",params=dict(threadId=thread,turnId=tid,
             tokenUsage=dict(last=dict(totalTokens=10,inputTokens=8,outputTokens=2),
                             total=dict(totalTokens=10*total,inputTokens=8*total,outputTokens=2*total),
                             modelContextWindow=100000)))
        send(method="turn/completed",params=dict(threadId=thread,turn=dict(id=tid,status="completed",
             items=[dict(id="reply",type="agentMessage",text=reply)])))

    def start(child, name):
        send(method="item/started",params=dict(**info,item=dict(type="subAgentActivity",
             kind="started", id=child,agentPath=name,agentThreadId=child)))
        if content != "bg-final-only":
            send(method="turn/started",params=dict(threadId=child,turn=dict(id="turn-"+child)))

    if content.startswith("bg-terminal"):
        send(method="item/started", params=dict(**info, item=dict(
            id="run", type="commandExecution", processId="shell", status="inProgress")))
        finish("turn", "Started the review.", 1)
        query = read()
        assert query["method"] == "thread/backgroundTerminals/list"
        assert query["params"] == {"threadId": thread}
        if content == "bg-terminal-old":
            send(id=query["id"], error=dict(code=-32601, message="unknown method"))
            return
        unrelated = dict(itemId="other", processId="external")
        send(id=query["id"], result=dict(data=[unrelated], nextCursor="next"))
        page = read()
        assert page["params"] == {"threadId": thread, "cursor": "next"}
        if content == "bg-terminal-stale":
            send(id=page["id"], result=dict(data=[dict(itemId="run", processId="reused")]))
            return
        send(id=page["id"], result=dict(data=[dict(itemId="run",processId="shell")]))
        if content == "bg-terminal-exit":
            send(method="item/completed", params=dict(**info, item=dict(
                id="run", type="commandExecution", processId="shell", status="completed")))
            return
        stop = read()
        assert stop["method"] == "thread/backgroundTerminals/terminate"
        assert stop["params"] == {"threadId": thread, "processId": "shell"}
        if content == "bg-terminal-killed":
            send(method="item/completed", params=dict(**info, item=dict(
                id="run", type="commandExecution", status="failed", exitCode=-1)))
        send(id=stop["id"], result={})
        if content == "bg-terminal-killed":
            return
        check = read()
        assert check["method"] == "thread/backgroundTerminals/list"
        assert "cursor" not in check["params"]
        send(id=check["id"], result=dict(data=[unrelated]))
        return
    start("worker", "Check the cart totals")
    if content == "bg-siblings" or content.startswith("bg-shell-"):
        start("sibling", "Review the discount rules")
    if content == "bg-reuse":
        start("helper", "Look up the prices")
    if content.startswith("bg-shell-"):
        send(method="item/started", params=dict(threadId="sibling", turnId="turn-sibling",
             item=dict(type="commandExecution", id="command", status="inProgress")))
        if content == "bg-shell-stop":
            send(method="item/started", params=dict(threadId="sibling", turnId="turn-sibling",
                 item=dict(type="commandExecution", id="second", processId="also-ours",
                           status="inProgress")))
    if content == "bg-parent-failed":
        send(method="turn/completed", params=dict(threadId=thread, turn=dict(
            id="turn", status="failed", error=dict(message="Model unavailable"))))
    else:
        finish("turn", "Started the review.", 1)
    if content == "bg-disconnect":
        return
    if content == "bg-stay":
        stop = read()
        assert stop["method"] == "turn/interrupt" and stop["params"]["threadId"] == "worker"
        Path("stopped").write_text("Codex")
        return
    if content == "bg-ask":
        codex_interaction("question",dict(threadId="worker",turnId="turn-worker"))
    if content.startswith("bg-shell-"):
        codex_interrupted_shell(content)
    if content == "bg-refused":
        stop = read()
        assert stop["params"] == dict(threadId="worker", turnId="turn-worker")
        hold()
        send(id=stop["id"], error=dict(code=-1, message="busy"))
    if content == "bg-siblings":
        stop = read()
        assert stop["method"] == "turn/interrupt"
        assert stop["params"] == dict(threadId="sibling", turnId="turn-sibling")
        send(id=stop["id"], result={})
        send(method="turn/completed", params=dict(threadId="sibling",turn=dict(
            id="turn-sibling",status="interrupted")))
    worker = "turn-worker"
    owner = info
    if content in ("bg-reuse", "bg-batch"):
        follow = read()
        assert follow["method"] == "turn/start" and follow["params"]["threadId"] == thread
        expected = "Stay brief.\n\nFirst." if content == "bg-batch" else "Follow up now."
        assert follow["params"]["input"] == [dict(type="text",text=expected)]
        assert follow["id"] != 4
        Path("followed").touch()
        # A reply initd has stopped waiting for says nothing about this turn.
        send(id=999, result={})
        send(id=follow["id"], result=dict(turn=dict(id="second")))
        send(method="turn/started", params=dict(threadId=thread,turn=dict(id="second")))
        # A previous root turn must not settle or leak into this one.
        send(method="turn/completed", params=dict(threadId=thread,turn=dict(id="turn",status="failed")))
        worker = "turn-worker-2"
        owner = dict(threadId=thread, turnId="second")
        send(method="turn/started", params=dict(threadId="worker",turn=dict(id=worker)))
        send(method="item/completed",params=dict(**info,item=dict(type="subAgentActivity",
             kind="completed",id="stale",agentThreadId="worker")))
        send(method="turn/started", params=dict(threadId="worker",turn=dict(id="turn-worker")))
        if content == "bg-reuse":
            # Work the parent waited for belongs to its own answer.
            helper = dict(threadId="helper", turn=dict(id="turn-helper-2", status="completed"))
            send(method="turn/started", params=helper)
            send(method="turn/completed", params=helper)
        finish("second", "Same conversation.", 2)
        if content == "bg-batch":
            third = read()
            assert third["method"] == "turn/start" and third["params"]["threadId"] == thread
            assert third["params"]["input"] == [dict(type="text",text="Stay brief.\n\nSecond.")]
            assert third["id"] != follow["id"]
            owner = dict(threadId=thread, turnId="third")
            send(id=third["id"], result=dict(turn=dict(id="third")))
            send(method="turn/started", params=dict(threadId=thread,turn=dict(id="third")))
            finish("third", "Another turn.", 3)
    # In v2 item/started can describe a completion before the native child turn settles.
    done = dict(**owner, item=dict(type="subAgentActivity", kind="completed", id="done",
                agentThreadId="worker", agentPath="Check the cart totals"))
    send(method="item/started", params=done)
    send(method="turn/completed", params=dict(threadId="worker",turn=dict(id=worker,
         status="completed",items=[
             dict(id="edit", type="fileChange",status="completed",changes=[dict(path="review.txt")]),
             dict(id="final", type="agentMessage",text="Totals verified.")])))
    send(method="item/completed", params=done)
    send(method="thread/closed", params=dict(threadId="worker"))
    send(method="turn/started",params=dict(threadId=thread,turn=dict(id="wake")))
    finish("wake", "Review complete.", {"bg-reuse": 3, "bg-batch": 4}.get(content, 2))
    if content == "bg-busy":
        send(method="turn/started", params=dict(threadId=thread, turn=dict(id="more")))
        send(method="item/completed", params=dict(threadId=thread, turnId="more",
             item=dict(id="reply", type="agentMessage", text="Nothing to add.")))
        hold()
        finish("more", "Nothing to add.", 3)
        send(id=read()["id"], result=dict(turn=dict(id="next")))
        send(method="turn/started", params=dict(threadId=thread, turn=dict(id="next")))
        finish("next", "Same conversation.", 4)
    if content == "bg-standby":
        send(method="turn/started",params=dict(threadId=thread,turn=dict(id="again")))
        finish("again", "Nothing to add.", 3)
        assert not sys.stdin.readline()
        Path("released").write_text("Codex")


def replay_codex_children(thread_id):
    frames = json.loads(Path("frames.json").read_text())
    parent = frames[0]["params"]
    send(id=4, result={"turn": {"id": parent["turn"]["id"]}})
    root = parent["threadId"]
    for frame in frames:
        params = frame.get("params", {})
        if params.get("threadId") == root:
            params["threadId"] = thread_id
        send(**frame)
        if frame.get("id") is not None:
            assert frame["method"] == "item/commandExecution/requestApproval"
            reply = read()
            assert reply["id"] == frame["id"] and reply["result"]["decision"] == "decline"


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
        assert "cursor" not in msg["params"]
        send(id=2, result=dict(data=[dict(model="first")], nextCursor="next"))
        msg = read()
        assert msg["params"]["cursor"] == "next"
        send(id=2, result=dict(data=[dict(model="second")]))
        return
    config_read = msg if msg["method"] == "config/read" else None
    if config_read:
        send(id=2, result=dict(config={"mcp_servers": {"extra": {}}}))
        msg = read()
    args = msg["params"]
    if args.get("threadId") == "closing":
        send(id=3, error=dict(code=-32600, message="thread closing is closing"))
        send(method="thread/closed", params=dict(threadId="closing"))
        if config_read:
            assert read() == config_read
            send(id=2, result=dict(config={"mcp_servers": {"extra": {}}}))
        assert read() == msg
    if args.get("threadId") == "busy":
        send(id=3, error=dict(code=-32600, message="thread busy already has an active writer"))
        return
    refused = {"lost": "no rollout found for thread id lost",
               "lost-archived": "session lost-archived is archived. Run `codex unarchive lost-archived` first.",
               "other": "no rollout found for thread id another"}
    if args.get("threadId") in refused:
        send(id=3, error=dict(code=-32600, message=refused[args["threadId"]]))
        return
    assert "developerInstructions" not in args
    freehand = "baseInstructions" in args
    if freehand:
        assert "FreeHand" in args["baseInstructions"]
        assert config_read and config_read["params"]["cwd"] == args["cwd"]
        assert args["config"]["web_search"] == "disabled"
        assert args["config"]["mcp_servers"] == {"extra": {"enabled": False}}
        disabled = {v for k, v in zip(sys.argv, sys.argv[1:]) if k == "--disable"}
        assert {"apps", "plugins", "computer_use", "in_app_browser", "multi_agent",
                "multi_agent_v2", "image_generation", "view_image"} <= disabled
        assert "hooks" not in disabled
        assert "--enable" not in sys.argv
    assert "ephemeral" not in args
    chat = args.get("config", {}).get("mcp_servers", {}).get("initd_chat")
    if chat:
        assert chat["tools"] == {tool: dict(approval_mode="writes") for tool in CHAT_TOOLS}
        assert chat["tool_timeout_sec"] == 610
    browser = args.get("config", {}).get("mcp_servers", {}).get("initd_browser")
    if browser:
        assert browser["tools"] == {tool: dict(approval_mode="approve") for tool in BROWSER_TOOLS}
        assert browser["tool_timeout_sec"] == 610
    app = args.get("config", {}).get("mcp_servers", {}).get("initd_app")
    if app:
        assert app["tools"] == {tool: dict(approval_mode="approve") for tool in APP_TOOLS}
    expected_thread = "codex-freehand" if freehand else "codex-thread"
    thread_id = args.get("threadId", expected_thread)
    # Servers start on their own time, before the thread is known or after.
    for server in reported_servers():
        if "threadId" not in server:
            send(method="mcpServer/startupStatus/updated", params=server)
    send(id=3, result=dict(thread=dict(id=thread_id), model="fixture-codex",cwd=str(Path.cwd()), approvalPolicy=args["approvalPolicy"],
         sandbox=dict(type="workspaceWrite", networkAccess=False,
                      writableRoots=args.get("config",{}).get("sandbox_workspace_write",{}).get("writable_roots",[]),
                      excludeSlashTmp=True, excludeTmpdirEnvVar=True)))
    message = read()
    assert message["params"]["threadId"] == thread_id
    if freehand:
        assert "summary" not in message["params"]
    if message["method"] == "thread/compact/start":
        content = "/compact"
    else:
        assert message["method"] == "turn/start"
        policy = message["params"]["sandboxPolicy"]
        if policy["type"] == "workspaceWrite":
            if policy["writableRoots"]:
                note = message["params"]["additionalContext"]["initd-application-00000"]
                assert note["kind"] == "application"
                check_folders(note["value"], policy["writableRoots"])
            elif "additionalContext" in message["params"]:
                note = message["params"]["additionalContext"]["initd-application-00000"]
                assert note["kind"] == "application"
                about, note = about_the_app(note["value"])
                assert about or note
                if note:
                    assert "Use the built-in Browser first" in note or "Only perform read-only actions" in note
        parts = message["params"]["input"]
        if len(parts) == 2:
            assert parts[0]["type"] == "localImage" and Path(parts[0]["path"]).exists()
        content = parts[-1]["text"]
    if content == "code-and-browser":
        check_code_servers(args["config"]["mcp_servers"])
    if content == "replay-codex-children":
        return replay_codex_children(thread_id)
    if content == "resume" or (freehand and content == "/compact"):
        assert msg["method"] == "thread/resume"
        assert args["threadId"] == expected_thread and args["excludeTurns"]
    if content == "early":
        send(method="turn/started", params=dict(threadId=thread_id, turn=dict(id="turn")))
        send(method="turn/completed", params=dict(threadId=thread_id, turn=dict(id="turn",
             status="completed", items=[dict(id="final", type="agentMessage", text="early")])))
        send(id=4, result={"turn": {"id": "turn"}})
        return
    if content == "/compact":
        send(id=4, result={})
        send(method="turn/started", params=dict(threadId=thread_id, turn=dict(id="turn")))
    else:
        send(id=4, result={"turn": {"id": "turn"}})
    info = dict(threadId=thread_id, turnId="turn")
    for server in reported_servers():
        if "threadId" in server:
            send(method="mcpServer/startupStatus/updated", params=server)
    for snapshot in limits():
        send(method="account/rateLimits/updated", params=dict(rateLimits=snapshot))
    if content.startswith("hook-"):
        why = "Authorization: Bearer private" if content == "hook-private" else (
            "\x1b[1mSave a checkpoint first.\x1b[0m\n    at check (hook.js:3)")
        send(method="hook/completed", params=dict(**info, run=dict(
            id="pre-compact:0", eventName="preCompact", status="stopped",
            entries=[dict(kind="warning", text="Two files\nchanged"), dict(kind="stop", text=why)])))
        status = "interrupted"
        if content == "hook-tool":  # Only the output of a tool was held back.
            status = "completed"
            for step in ("started", "completed"):
                send(method=f"item/{step}", params=dict(**info, item=dict(type="agentMessage", id="m", text="Done.")))
        send(method="turn/completed", params=dict(**info, turn=dict(status=status, id="turn")))
        return
    if Path("compaction").exists():
        kind = Path("compaction").read_text()
        if kind != "old":
            for step in ("started", "completed"):
                send(method=f"item/{step}", params=dict(**info, item=dict(type="contextCompaction", id="c")))
        if kind != "new":
            send(method="thread/compacted", params=info)
        send(method="turn/completed", params=dict(**info, turn=dict(status="completed", id="turn")))
        return
    if content.startswith("bg-"):
        return codex_background(content, info)
    if content.startswith("steer-"):
        msg = read()
        wait_to_answer()
        assert msg["method"] == "turn/steer"
        params = msg["params"]
        assert params["threadId"] == thread_id and params["expectedTurnId"] == "turn"
        assert params["input"] == [dict(type="text",text="Use dry run")]
        if content == "steer-reject":
            send(id=msg["id"],error=dict(message="Already finished",code=-1))
        else:
            send(id=msg["id"],result=dict(turnId="turn"))
            if content == "steer-stop":
                Path("ack").touch()
                assert read()["method"] == "turn/interrupt"
            elif content == "steer-read":
                send(method="item/started",params=dict(**info,item=dict(type="userMessage",
                     id="steer",clientId=params["clientUserMessageId"])))
        send(method="turn/completed",params=dict(**info,turn=dict(id="turn",status="completed",
             items=[dict(id="final", type="agentMessage", text="Done")])))
        return
    if content.startswith("native-stop"):
        # A queued acknowledgement isn't a native start. Interrupting too
        # early can be ignored by the actual server.
        assert not select.select([sys.stdin], [], [], 0.1)[0]
        send(method="turn/started", params=dict(threadId=thread_id, turn=dict(id="turn")))
        stop = read()
        assert stop["method"] == "turn/interrupt" and stop["params"] == info
        Path("stopped").write_text("Codex")
        send(method="turn/completed", params=dict(**info, turn=dict(id="turn", status="interrupted")))
        # An interrupt leaves commands running in sessions of their own.
        # The actual server ends them when its input closes.
        assert not sys.stdin.readline()
        Path("released").write_text("Codex")
        return
    if content in ("question", "cancel"):
        codex_interaction(content, info)
    if content == "approvals":
        codex_approvals(info)
    if content == "run-grant":
        codex_run_grant(info)
    if content == "todos":
        codex_todos(info)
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
    if content == "limit":
        error = dict(codexErrorInfo="usageLimitExceeded", message="Upgrade at https://chatgpt.com/explore/plus")
        send(method="turn/completed", params=dict(threadId=thread_id, turn=dict(status="failed", id="turn", error=error)))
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
    if content == "permission":
        send(id=73, method="item/commandExecution/requestApproval",
             params=dict(**info, command="check"))
        assert read() == {"id": 73, "result": {"decision": "decline"}}
    text = echo(content)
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
         receiverThreadIds=["child"], agentsStates={"child": {"status": "running" if content == "late-status" else "completed"}})))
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

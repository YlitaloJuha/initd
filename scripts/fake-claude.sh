#!/bin/zsh
# A stand-in for the claude CLI that plays a recorded stream, so every state of a conversation can be shown and tested
# without a model. Debug builds use it with:
#   -claudeExecutable "$PWD/scripts/fake-claude.sh" -fakeStream "$PWD/scripts/fixtures/stream/slash-model.jsonl" [-fakeLog <file>]
#
# INITD_FAKE_STREAM  a .jsonl file of lines the real CLI printed (scripts/fixtures/stream/). The fake reads the first line
#                    the app writes (its first message), then prints the fixture one line every 30 ms. Two kinds of
#                    fixture line are instructions instead:
#                      {"fake":"await"}           wait for the app's next line (an answer, an interrupt, a message),
#                                                 passing over the get_context_usage request sent after each turn
#                      {"fake":"sleep","s":2}     pause that many seconds
#                      {"fake":"take-in"}         the message the last await read is taken into the turn, as
#                                                 the CLI does with a message sent mid-turn: its command_lifecycle
#                                                 queued and started lines and its replayed echo, under its uuid
#                      {"fake":"rewrite-root"}    from here on, print /Users/dev/demo as the folder the fake runs in
#                      {"fake":"sh","cmd":"…"}    run a shell command in that folder (no double quotes or
#                                                 backslashes in it), so a tool call really changes files
#                      {"fake":"rewind-dry","response":{…}}   the answer to a rewind_files dry run
#                      {"fake":"rewind-run","cmd":"…"}        what a real rewind_files does; it answers canRewind
#                    After the fixture it keeps reading until the app closes its input, answering rewind_files
#                    control requests from the two lines above (or with an error when the fixture has none).
# INITD_FAKE_LOG     when set, gets the arguments and every line the app wrote, one per line ("argv: …", "in: …").
#
# Given --resume with an id that starts with "expired-", it fails the way the CLI does for a session it no longer has.
log=${INITD_FAKE_LOG:-/dev/null}
print -r -- "argv: ${(j: :)${(q-)@}}" >> "$log"

args=("$@")
for ((i = 1; i < $#args; i++)); do
  if [[ ${args[i]} == --resume && ${args[i+1]} == expired-* ]]; then
    print -u2 -r -- "No conversation found with session ID: ${args[i+1]}"
    exit 1
  fi
done

stream=$INITD_FAKE_STREAM
[[ -r $stream ]] || { print -u2 "fake-claude: INITD_FAKE_STREAM must name a fixture file"; exit 2; }

rewrite=0; rewind_dry=''; rewind_run=''
answer() { # answers a rewind_files control request from the app
  local line=$1 id
  [[ $line == *'"subtype":"rewind_files"'* ]] || return 0
  [[ $line =~ '"request_id":"([^"]*)"' ]] && id=$match[1]
  if [[ -z $rewind_dry ]]; then
    print -r -- "{\"type\":\"control_response\",\"response\":{\"subtype\":\"error\",\"request_id\":\"$id\",\"error\":\"No file checkpoint found for this message.\"}}"
  elif [[ $line == *'"dry_run":true'* ]]; then
    print -r -- "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"$id\",\"response\":$rewind_dry}}"
  else
    [[ -n $rewind_run ]] && eval "$rewind_run"
    print -r -- "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"$id\",\"response\":{\"canRewind\":true,\"skippedLinks\":0}}}"
  fi
}

take() { # read one line from the app into the log; fails when the app has closed its input
  local line
  IFS= read -r line || return 1
  print -r -- "in: $line" >> "$log"
  answer "$line"
  last=$line
}

await_line() { # the app's next line, passing over the context-usage question it asks after every turn
  while take; do
    [[ $last == *'"subtype":"get_context_usage"'* ]] || return 0
  done
  return 1
}

take || exit 0
exec 3< "$stream"
while IFS= read -r -u 3 out || [[ -n $out ]]; do
  case $out in
    *'"fake":"await"'*) await_line || exit 0 ;;
    *'"fake":"sleep"'*) s=${out##*\"s\":}; sleep ${s%%[,\}]*} ;;
    *'"fake":"take-in"'*)
      id=''; content=''
      [[ $last =~ '"uuid":"([^"]*)"' ]] && id=$match[1]
      [[ $last =~ '"content":"(([^"\\]|\\.)*)"' ]] && content=$match[1]
      for state in queued started; do
        print -r -- "{\"type\":\"command_lifecycle\",\"command_uuid\":\"$id\",\"state\":\"$state\",\"uuid\":\"00000000-0000-4000-8000-0000000000f$#state\",\"session_id\":\"fake\"}"
      done
      print -r -- "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"$content\"},\"session_id\":\"fake\",\"parent_tool_use_id\":null,\"uuid\":\"$id\",\"isReplay\":true}"
      ;;
    *'"fake":"rewrite-root"'*) rewrite=1 ;;
    *'"fake":"sh"'*) cmd=${out#*\"cmd\":\"}; eval "${cmd%\"\}}" ;;
    *'"fake":"rewind-dry"'*) r=${out#*\"response\":}; r=${r%\}}; rewind_dry=${r//\/Users\/dev\/demo/$PWD} ;;
    *'"fake":"rewind-run"'*) cmd=${out#*\"cmd\":\"}; rewind_run=${cmd%\"\}} ;;
    '') ;;
    *) (( rewrite )) && out=${out//\/Users\/dev\/demo/$PWD}; print -r -- "$out"; sleep 0.03 ;;
  esac
done
exec 3<&-
while take; do :; done
exit 0

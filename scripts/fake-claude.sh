#!/bin/zsh
# A stand-in for the claude CLI that plays a recorded stream, so every state of a conversation can be shown and tested
# without a model. Debug builds use it with:
#   -claudeExecutable "$PWD/scripts/fake-claude.sh" -fakeStream "$PWD/scripts/fixtures/stream/slash-model.jsonl" [-fakeLog <file>]
#
# INITD_FAKE_STREAM  a .jsonl file of lines the real CLI printed (scripts/fixtures/stream/). The fake reads the first line
#                    the app writes (its first message), then prints the fixture one line every 30 ms. Two kinds of
#                    fixture line are instructions instead:
#                      {"fake":"await"}           wait for the app's next line (an answer, an interrupt, a message)
#                      {"fake":"sleep","s":2}     pause that many seconds
#                    After the fixture it keeps reading until the app closes its input.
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

take() { # read one line from the app into the log; fails when the app has closed its input
  local line
  IFS= read -r line || return 1
  print -r -- "in: $line" >> "$log"
}

take || exit 0
exec 3< "$stream"
while IFS= read -r -u 3 out || [[ -n $out ]]; do
  case $out in
    *'"fake":"await"'*) take || exit 0 ;;
    *'"fake":"sleep"'*) s=${out##*\"s\":}; sleep ${s%%[,\}]*} ;;
    '') ;;
    *) print -r -- "$out"; sleep 0.03 ;;
  esac
done
exec 3<&-
while take; do :; done
exit 0

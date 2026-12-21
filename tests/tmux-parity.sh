#!/bin/sh
# Runs the Go and the Rust maestro side by side in tmux panes of equal size, sends both the same
# keys, and compares what each pane shows after every step: its text, its styled text and its cursor.
# Each binary gets its own copy of one temporary home. rex, claude and gh are fakes, and $EDITOR
# rewrites a task title. The script never touches ~/.maestro or ~/bin.
#
# The Go tree is gone from this repo, so the script builds Go from the baseline commit. A change of
# behavior after the port shows up here as a difference.
#
# It needs tmux, go, cargo and python3 (tests/tmux-cells.py reads the styled panes).
#
# Usage: sh tests/tmux-parity.sh [size ...]    sizes are WxH; the default is 80x24 and 120x40
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
SOCK=maestro-parity-$$
FAILS=0
STEPS=0

cleanup() {
	tmux -L "$SOCK" kill-server 2>/dev/null || true
	rm -rf "$T"
}
trap cleanup EXIT INT TERM

cd "$ROOT"
mkdir -p "$T/bin"
mkdir -p "$T/go-src"
git archive c0de052 cmd internal go.mod go.sum | tar -x -C "$T/go-src"
go build -C "$T/go-src" -o "$T/maestro-go" ./cmd/maestro
cargo build -q
RUST="${CARGO_TARGET_DIR:-$ROOT/target}/debug/maestro"
test -x "$RUST"

# Fakes first on PATH: nothing here may reach a real rex, claude or gh.
for tool in rex claude gh; do
	printf '#!/bin/sh\necho "fake %s: not available" >&2\nexit 1\n' "$tool" >"$T/bin/$tool"
	chmod +x "$T/bin/$tool"
done
cat >"$T/bin/editor" <<'SH'
#!/bin/sh
sed 's/^title: .*/title: Edited by the editor/' "$1" >"$1.new" && mv "$1.new" "$1"
SH
chmod +x "$T/bin/editor"
printf 'set -g default-terminal "xterm-256color"\nset -ga terminal-overrides ",*:RGB"\nset -g escape-time 0\n' >"$T/tmux.conf"

task() { # home project id title status [done]
	mkdir -p "$1/projects/$2"
	{
		printf -- '---\ntitle: %s\nstatus: %s\nproject: %s\ncreated: 2026-12-08T18:30:00-03:00\n' "$4" "$5" "$2"
		if [ "${6:-}" ]; then printf 'done: %s\n' "$6"; fi
		printf -- '---\n\nA description of %s.\n' "$3"
	} >"$1/projects/$2/$3.md"
}

fixture() { # home
	mkdir -p "$1/home"
	cat >"$1/config.yml" <<'YML'
projects:
  maestro:
    repo: /r/maestro
    prefix: MAE
  quiet:
    repo: /r/quiet
    prefix: QUI
  workbench:
    repo: /r/workbench
    prefix: WOR
YML
	now=$(date +%Y-%m-%dT%H:%M:%S%z | sed 's/\(..\)$/:\1/')
	task "$1" maestro MAE-1 "Write the README" todo
	task "$1" maestro MAE-2 "Fix the login redirect" in-progress
	task "$1" maestro MAE-3 "Try a dark theme" backlog
	task "$1" maestro MAE-4 "Ship v0" done "$now"
	task "$1" workbench WOR-1 "Clean the inbox" todo
	i=1
	while [ $i -le 30 ]; do
		task "$1" workbench "WOR-$((i + 1))" "Scroll task $i" todo
		i=$((i + 1))
	done
}

# start NAME BINARY HOME WIDTH HEIGHT
start() {
	tmux -L "$SOCK" -f "$T/tmux.conf" new-session -d -s "$1" -x "$4" -y "$5" \
		"env -i HOME=$3/home MAESTRO_HOME=$3 PATH=$T/bin:/usr/bin:/bin EDITOR=$T/bin/editor TERM=xterm-256color COLORTERM=truecolor LANG=en_US.UTF-8 $2"
}

pane() { tmux -L "$SOCK" "$@"; }

wait_for() { # session text
	n=0
	while [ $n -lt 100 ]; do
		if pane capture-pane -p -t "$1" | grep -q "$2"; then return 0; fi
		sleep 0.1
		n=$((n + 1))
	done
	echo "no '$2' in $1 after 10 s" >&2
	pane capture-pane -p -t "$1" >&2
	return 1
}

# snap SESSION FILE: the text, the styled text and the cursor of a pane
snap() {
	{
		# The Stats view shows when each program read the usage, which can be a second apart.
		pane capture-pane -e -p -t "$1" | python3 "$ROOT/tests/tmux-cells.py" |
			sed '/Read.*at/s/[0-9][0-9]:[0-9][0-9]:[0-9][0-9]/HH:MM:SS/'
		echo "--- cursor"
		# The cursor shows only in a text field; a hidden cursor has no place to compare.
		pane display-message -p -t "$1" '#{cursor_flag} #{cursor_x},#{cursor_y}' | sed 's/^0 .*/hidden/'
	} >"$2"
}

# send SESSION KEY...: a key that starts with "t:" is typed as text, any other is a tmux key name
send() {
	s=$1
	shift
	for k in "$@"; do
		case $k in
		t:*) pane send-keys -t "$s" -l -- "${k#t:}" ;;
		*) pane send-keys -t "$s" "$k" ;;
		esac
	done
}

# step LABEL KEY...: sends the keys to both panes, waits, and compares the panes
step() {
	label=$1
	shift
	send go "$@"
	send rs "$@"
	sleep "${WAIT:-0.35}"
	snap go "$T/go.snap"
	snap rs "$T/rs.snap"
	STEPS=$((STEPS + 1))
	if [ -n "${PARITY_DUMP:-}" ]; then
		{ echo "== $SIZE $label"; cat "$T/rs.snap"; } >>"$PARITY_DUMP"
	fi
	if ! cmp -s "$T/go.snap" "$T/rs.snap"; then
		FAILS=$((FAILS + 1))
		echo "DIFF at $SIZE: $label (go < > rust)"
		diff "$T/go.snap" "$T/rs.snap" | head -${DIFFLINES:-12} | cat -v | LC_ALL=C cut -c1-220
		cp "$T/go.snap" "$T/fail-$FAILS-go.txt"
		cp "$T/rs.snap" "$T/fail-$FAILS-rust.txt"
	fi
}

slow() { WAIT=1.6 step "$@"; }

scenario() {
	SIZE=$1
	w=${1%x*}
	h=${1#*x}
	rm -rf "$T/home-go" "$T/home-rs"
	fixture "$T/home-go"
	fixture "$T/home-rs"
	start go "$T/maestro-go" "$T/home-go" "$w" "$h"
	start rs "$RUST" "$T/home-rs" "$w" "$h"
	wait_for go "Tasks"
	wait_for rs "Tasks"
	sleep 0.5

	step "start"
	step "down" Down
	step "up" Up
	step "j k" t:j t:k
	step "backlog view" t:2
	step "done view" t:3
	step "stats view" t:4
	step "stats scroll" Down Down
	step "stats help" t:'?'
	step "stats help close" Escape
	step "tasks view" t:1
	step "scroll to the end" Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down
	step "scroll back" Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up
	step "filter form" t:/
	step "filter typed" t:wor
	step "filter keys" Right Left
	step "filter apply" Enter
	step "filter view" t:2
	step "filter back" t:1
	step "filter clear" Escape
	step "help" t:'?'
	step "help scroll" Down Down Down
	step "help close" t:'?'
	step "new form" t:n
	step "new title" t:'Port the task store to Rust and keep every file it writes the same as the Go store writes it'
	step "new project field" Tab
	step "new project filter" t:qu
	step "new project choose" Right
	step "new description" Tab
	step "new description text" t:'Read the Go store first. Task files keep their front matter keys in order, and comments keep their time stamps.'
	step "new word keys" M-b M-b M-Left C-a
	step "new delete word" M-d C-e C-w
	step "new focus back" BTab Up
	step "new cancel" Escape
	step "blank title" t:n Enter
	step "blank title cancel" Escape
	step "new project form" t:N
	step "new project name" t:new-app
	step "new project repo" Tab t:'~/code/new-app'
	step "new project cancel" Escape
	step "all projects" Escape t:1
	step "backlog" t:2
	step "move form" t:P
	step "move form type" t:wor
	step "move form cancel" Escape
	step "tasks again" t:1 Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up
	step "edit" t:e
	slow "after the editor" Enter
	step "select a todo task" Down
	slow "launch refused" Enter
	step "grill refused" t:g
	slow "move to backlog" t:b
	step "backlog after" t:2
	slow "move to todo" t:t
	step "tasks after" t:1
	slow "create flight" t:n t:Animated Enter
	step "select in progress" Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up Up
	step "done question" t:d
	step "done question cancel" t:n
	step "done question again" t:d
	slow "done question yes" t:y
	step "done view after" t:3
	# q quits both programs: the pane's process ends and tmux closes the session.
	send go t:1 t:q
	send rs t:1 t:q
	sleep 1
	STEPS=$((STEPS + 1))
	for session in go rs; do
		if pane has-session -t "$session" 2>/dev/null; then
			FAILS=$((FAILS + 1))
			echo "DIFF at $SIZE: q does not quit $session"
		fi
	done
	pane kill-server 2>/dev/null || true
}

if [ $# -eq 0 ]; then set -- 80x24 120x40; fi
for size in "$@"; do
	scenario "$size"
done
echo "$STEPS steps, $FAILS differing"
if [ "$FAILS" -ne 0 ]; then
	mkdir -p "${PARITY_OUT:-/tmp/maestro-parity}"
	cp "$T"/fail-* "${PARITY_OUT:-/tmp/maestro-parity}/" 2>/dev/null || true
	exit 1
fi

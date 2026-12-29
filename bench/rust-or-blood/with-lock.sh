#!/bin/sh
set -u
lock=${RVB_LOCK:-$HOME/.cache/bench-run.lock}
queue=${RVB_QUEUE:-$HOME/.cache/bench-run.queue}
line=$1
label=$2
shift 2
may_start() {
  minute=$(date +%M)
  minute=${minute#0}
  [ "$minute" -ge 10 ] && [ "$minute" -lt 55 ] && sysctl -n vm.loadavg | awk '{exit !($2 < 6)}'
}
mkdir -p "$(dirname "$lock")"
touch "$queue"
grep -qxF "$line" "$queue" || echo "$line" >> "$queue"
while :; do
  if [ "$(head -1 "$queue")" = "$line" ] && may_start && mkdir "$lock" 2>/dev/null; then break; fi
  echo "$(date '+%F %T') waiting: head of queue '$(head -1 "$queue")', holder '$(head -1 "$lock/owner" 2>/dev/null)'"
  sleep 300
done
trap 'rm -f "$lock/owner"; rmdir "$lock"' EXIT
trap 'exit 1' INT TERM HUP
sed -i '' "/^$line\$/d" "$queue"
printf '%s\nstarted %s\n' "$label" "$(date '+%F %T %Z')" > "$lock/owner"
echo "$(date '+%F %T') lock taken"
RUN_LOCK_HELD=1 "$@"

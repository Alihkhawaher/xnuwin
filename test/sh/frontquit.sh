# When the front application quits, does another one come to the front? Runs inside the Mac's login as root (ROOT=1 mac.sh sh 60):
#   frontquit.sh: ends Calculator TIMES times and says who is in front after it
TIMES=${TIMES:-4}; bad=0
l() { /bin/launchctl asuser 501 /usr/bin/lsappinfo "$@" 2>/dev/null; }
who() { l info -only name $(l front) | sed 's/.*=//' | tr -d '"\n'; }
n=0; while [ $n -lt $TIMES ]; do
  /bin/launchctl asuser 501 /usr/bin/open -a Calculator; i=0; until [ "$(who)" = Calculator ] || [ $i -gt 12 ]; do i=$((i+1)); sleep 0.5; done
  sleep 1.5; a=$(who); kill $(pgrep -x Calculator); sleep 1.5; b=$(who)
  [ -n "$b" ] && [ "$b" != Calculator ] && r="ok  " || { r=FAIL; bad=1; }
  echo "$r front: $a, after it quit: ${b:-nobody}"; n=$((n+1))
done; exit $bad

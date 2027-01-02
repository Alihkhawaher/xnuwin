#!/bin/sh
# desktop-agents.sh [uid]: as root, after the login: the agents a Mac's own login starts and launchd leaves here
# Finder, the Dock and the widgets ask for their helpers one after another, and each is started only when it is asked for: about a second each time, with most
# processors idle. So these are asked for together with Finder; they all run a moment later anyway. (The system's ones too, while the window server comes up: tried, 4 s slower.)
warm() { for a; do /bin/launchctl kickstart "$a" >/dev/null 2>&1 & done; }
uid=${1:-501}
g=gui/$uid/com.apple; u=user/$uid/com.apple
n=0; until /bin/launchctl kickstart $g.Finder; do n=$((n + 1)); [ $n -gt 200 ] && break; sleep 0.3; done
warm $g.Dock.agent $g.iconservices.iconservicesagent $g.xtyped $g.FontWorker $g.coreservices.sharedfilelistd $g.pboard $g.usernoted $g.FileProvider $g.quicklook.ThumbnailsAgent $u.pluginkit.pkd $u.containermanagerd $u.ViewBridgeAuxiliary $u.hiservices-xpcservice
for a in Finder Dock.agent wallpaper.agent notificationcenterui.agent controlcenter; do
    n=0; until /bin/launchctl kickstart gui/$uid/com.apple.$a; do n=$((n + 1)); [ $n -gt 60 ] && break; sleep 2; done
    echo "$a: started after $n tries"
done
# a Retina screen (XNUWIN_DISPLAY_SCALE=2) starts in its small-text mode: the double-pixel one, if there is one. Only once
# an app is in front and has settled: with the switch in the middle of Finder's start, it and the menu bar never showed
if [ -f /Library/Xnuwin/modes.rb ]; then
    n=0; until /bin/launchctl asuser $uid /usr/bin/lsappinfo front 2>/dev/null | grep -q ASN; do n=$((n + 1)); [ $n -gt 60 ] && break; sleep 2; done
    echo "an app is in front after $n tries, $(date +%T)"; sleep 12
    n=0; while [ $n -lt 10 ]; do
        /bin/launchctl asuser $uid /usr/bin/ruby /Library/Xnuwin/modes.rb retina 2>&1 && break
        n=$((n + 1)); sleep 3
    done
fi

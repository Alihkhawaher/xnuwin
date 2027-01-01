#!/bin/sh
# Photos' library: its helper photolibraryd is not switched off, launchd has it, and it answers. In a Mac with a login, as root or the user:  sh photolib.sh [UID]
# (with it off: "The library could not be opened. (4103)")
u=${1:-501}; bad=0; say() { if [ "$1" = 0 ]; then echo "ok   $2"; else echo "FAIL $2"; bad=1; fi; }
/bin/launchctl print-disabled gui/$u | grep -E '"com.apple.photolibraryd" => (true|disabled)' >/dev/null; [ $? != 0 ]; say $? "photolibraryd is not switched off"
/bin/launchctl print gui/$u/com.apple.photolibraryd >/dev/null 2>&1; say $? "launchd has it in the login"
/bin/launchctl kickstart gui/$u/com.apple.photolibraryd >/dev/null 2>&1; sleep 5
/bin/launchctl print gui/$u/com.apple.photolibraryd 2>/dev/null | grep -q 'state = running'; say $? "it runs, and stays for 5 s"
# the import first asks for free space on the Data volume, which CacheDelete takes only by its role (0x40)
/usr/sbin/ioreg -c AppleAPFSVolume -r -w0 | grep -A40 'disk1s2' | grep -q '"RoleValue" = 64'; say $? "the Data volume has the role Data"
# diskarbitrationd knows that volume with its UUID (it matched a file system, whose tool answered with a negative exit code)
A=/System/Library/Filesystems/apfs.fs/Contents/Resources/apfs.util; $A -k disk1s2 >/dev/null; [ $? -ge 240 ]; say $? "Apple's volume tool ends with a code, not as a crash"
launchctl print-disabled system | grep -q 'fskitd" => disabled'; say $? "fskitd (needs a kernel part) is off"
[ "$(readlink "/Volumes/Macintosh HD")" = / ] && [ ! -e /Volumes/Untitled ]; say $? "the start disk has its name in /Volumes"
exit $bad

#!/bin/zsh
# xcode-parts.sh [APP=/Applications/Xcode.app [checked]]: the four packages Xcode installs at its first launch ("needs a component"), put in place without Apple's
# installer, which xnuwin cannot run yet (it finds no volume "/"). As root; the Mac's other services need not run. It accepts no licence.
# Only packages signed by Apple: "checked" says that the caller has checked them (Mac Apps.exe does), else pkgutil is asked, which needs a running macOS.
# What is there already stays (macOS's own is newer); the driver for iPhones is left out (nothing loads it here) and the packages' scripts do not run.
# Every item copied is listed in /Library/Developer/xnuwin-parts.txt, so it can be taken out again.
A=${1:-/Applications/Xcode.app}; P=$A/Contents/Resources/Packages; D=/private/tmp/xparts; L=/Library/Developer/xnuwin-parts.txt; all=(CoreTypes MobileDevice MobileDeviceDevelopment XcodeSystemResources)
setopt null_glob; [ -d $P ] || { echo "xcode-parts: no packages in $A"; exit 1; }
rm -rf $D; mkdir -p $D /Library/Developer /private/var/db/receipts && touch $L || exit 1
for n in $all; do (
    [ "$2" = checked ] || pkgutil --check-signature $P/$n.pkg | grep -q "Status: signed Apple Software" || { echo "$n: not signed by Apple, or not checked"; exit; }
    pkgutil --expand-full $P/$n.pkg $D/$n > $D/$n.log 2>&1 || { echo "$n: unpacking failed"; cat $D/$n.log; rm -rf $D/$n; }
) & done; wait
for n in $all; do [ -d $D/$n/Payload -a -f $D/$n/PackageInfo -a -f $D/$n/Bom ] || { echo "xcode-parts: $n is not there, nothing was changed"; rm -rf $D; exit 1; }; done
bad=0
put() {                                                    # put FROM TO: the whole item, unless there is one
    [ -e "$2" -o -L "$2" ] && return
    mkdir -p "${2%/*}" && cp -RPp "$1" "$2" && chown -R 0:0 "$2" && echo "$2" >> $L || { bad=1; echo "FAILED $2"; }
}
for n in MobileDevice MobileDeviceDevelopment; do cd $D/$n/Payload || exit 1
    for f in System/Library/*/* Library/*/* usr/*/* usr/local/*/*; do case $f in */AppleMobileDevice.kext|usr/local/bin|usr/local/lib) ;; *) put $f /Library/Apple/$f;; esac; done; done
cd $D/CoreTypes/Payload || exit 1; for f in System/Library/CoreServices/CoreTypes.bundle/Contents/Library/*; do put "$f" "/$f"; done
cd $D/XcodeSystemResources/Payload || exit 1; for f in Library/Developer/PrivateFrameworks/*; do put "$f" "/$f"; done
find . \( -type f -o -type l \) -not -path "./Library/Developer/PrivateFrameworks/*" | sed 's/^\.//' > $D/rest     # the many small files, in one go
for f in Library/*; do [ "$f" = Library/Developer ] || cp -RPpn "$f" /Library/; done; for f in Library/Developer/*; do [ "$f" = Library/Developer/PrivateFrameworks ] || cp -RPpn "$f" /Library/Developer/; done; for f in *; do [ "$f" = Library ] || cp -RPpn "$f" /; done
while IFS= read -r f; do [ -e "$f" -o -L "$f" ] || { bad=1; echo "MISSING $f"; }; done < $D/rest
cd /; sort -u $D/rest $L > $L.new && mv $L.new $L
# macOS's record of them (what the installer would write), which Xcode compares: identifier, version, list of files
[ $bad = 0 ] && for n in $all; do
    i=$(sed -n 's/.*[ <]identifier="\([^"]*\)".*/\1/p' $D/$n/PackageInfo | head -1); v=$(grep -o '<pkg-info [^>]*>' $D/$n/PackageInfo | sed 's/.* version="\([^"]*\)".*/\1/'); r=/private/var/db/receipts/$i
    [ -n "$i" -a -n "$v" ] || { bad=1; echo "$n: no name or version"; continue; }
    case $n in Mobile*) w=Library/Apple;; *) w=/;; esac
    [ -f $r.plist ] && continue; cp $D/$n/Bom $r.bom || bad=1
    /usr/libexec/PlistBuddy -c "Add :InstallDate date $(date)" -c "Add :InstallPrefixPath string $w" -c "Add :InstallProcessName string xnuwin" -c "Add :PackageFileName string $n.pkg" -c "Add :PackageIdentifier string $i" -c "Add :PackageVersion string $v" $r.plist >/dev/null || bad=1
    chown 0:0 $r.plist $r.bom; chmod 644 $r.plist $r.bom; echo "record $i $v"
done
rm -rf $D; echo "xcode-parts: $(wc -l < $L | tr -d ' ') items, $([ $bad = 0 ] && echo complete || echo NOT complete)"; exit $bad

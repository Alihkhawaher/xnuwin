#!/bin/sh
# admin-user.sh [uid]: the account of /etc/passwd (501) in macOS's own directory too, as an administrator without a password,
# and the folder for helpers that run as root. As root, before a first start (no opendirectoryd running).
# Without it macOS's window for administrator rights has nobody to ask, and Xcode's "Agree" does nothing. The window still
# comes each time and wants OK, with the password left empty; a wrong password is refused. To set one: passwd
uid=${1:-501}; n=/var/db/dslocal/nodes/Default; pb=/usr/libexec/PlistBuddy
# only root may enter it, or xpcroleaccountd starts no helper (such as Xcode's, which keeps the licence)
s=/var/db/com.apple.xpc.roleaccountd.staging; [ -d $s ] || mkdir $s; chown 0:0 $s && chmod 700 $s && echo "admin-user: $s"
line=$(grep "^[^:]*:[^:]*:$uid:" /etc/passwd | head -1); u=${line%%:*}; [ -n "$u" ] || exit 0
[ -f "$n/users/$u.plist" ] && { echo "admin-user: $u is there already"; exit 0; }
id=$(uuidgen); [ -n "$id" ] || exit 1
# ShadowHashData: the hash of an empty password (PBKDF2-SHA512, 25000 rounds, a fixed salt: there is nothing to hide)
cat > "$n/users/$u.plist" <<END || exit 1
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>ShadowHashData</key><array><data>YnBsaXN0MDDRAQJfEBRTQUxURUQtU0hBNTEyLVBCS0RGMtMDBAUGBwhXZW50cm9weVppdGVyYXRpb25zVHNhbHRPEIBk2GnvMry5qXmekf1pqAOmzd1uGBTvJCCjjbIf/x92/iR9DyB51SiLBqSal0k4jlBNYvwEqFS0W2AslvqRLujplmjdidshINz7ksmXsaxizVrOU689csbJ/cloDEmSUj86AkW6xMaV/Z/aMegTpXKDk21yOaK9ZhVrI1e6fn/dzxFhqE8QINEzHpWBfR2msmri1zobtFS2ubTvSy7LfUNniye2m/43CAsiKTE8QcTHAAAAAAAAAQEAAAAAAAAACQAAAAAAAAAAAAAAAAAAAOo=</data></array>
<key>authentication_authority</key><array><string>;ShadowHash;HASHLIST:&lt;SALTED-SHA512-PBKDF2&gt;</string></array>
<key>generateduid</key><array><string>$id</string></array>
<key>gid</key><array><string>20</string></array>
<key>home</key><array><string>/Users/$u</string></array>
<key>name</key><array><string>$u</string></array>
<key>passwd</key><array><string>********</string></array>
<key>realname</key><array><string>$u</string></array>
<key>shell</key><array><string>/bin/zsh</string></array>
<key>uid</key><array><string>$uid</string></array>
</dict></plist>
END
chown 0:0 "$n/users/$u.plist" && chmod 600 "$n/users/$u.plist"
g=$n/groups/admin.plist
for k in "users $u" "groupmembers $id"; do
    $pb -c "Print :${k% *}" $g >/dev/null 2>&1 || $pb -c "Add :${k% *} array" $g
    $pb -c "Add :${k% *}: string ${k#* }" $g || exit 1
done
rm -f $n/sqlindex*          # opendirectoryd makes its index again when it starts
echo "admin-user: $u is an administrator"

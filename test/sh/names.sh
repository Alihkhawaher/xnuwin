# names.sh: names Windows cannot have (loader/bsd.c, bsd_names_win): made, listed, read, renamed, removed as on a Mac. Prints "names: all right", or what is wrong.
d=/private/tmp/xwnames; /bin/rm -rf $d; /bin/mkdir -p "$d/a:b/c?d" && cd $d || exit 1
bad=0; is() { [ "$2" = "$3" ] || { bad=1; echo "WRONG $1: [$2], not [$3]"; }; }
echo one > "$d/Foo::Bar.3"; echo two > 'a:b/c?d/x*y"z<1>|2'; echo three > "end."; echo four > "end "; echo five > "end"; echo six > "Icon"$'\r'
is read "$(/bin/cat 'Foo::Bar.3')" one; is deep "$(/bin/cat $d/a:b/c?d/x*)" two; is dot "$(/bin/cat end.)" three; is space "$(/bin/cat 'end ')" four; is plain "$(/bin/cat end)" five; is cr "$(/bin/cat Icon$'\r')" six
is list "$(/bin/ls | /usr/bin/wc -l | /usr/bin/tr -d ' ')" 6; is glob "$(echo Foo*)" "Foo::Bar.3"; is find "$(/usr/bin/find . -name '*:*' | LC_ALL=C /usr/bin/sort | /usr/bin/tr '\n' ' ')" "./Foo::Bar.3 ./a:b "
is stat "$(/usr/bin/stat -f %N%z 'a:b/c?d/x*y"z<1>|2')" 'a:b/c?d/x*y"z<1>|24'
cd "a:b/c?d" && is pwd "$(/bin/pwd -P)" "$d/a:b/c?d"; cd $d
/bin/ln -s "Foo::Bar.3" "l:1"; is link "$(/bin/cat l:1)" one; is readlink "$(/usr/bin/readlink l:1)" "Foo::Bar.3"
/bin/mv "Foo::Bar.3" "New:Name" && is moved "$(/bin/cat New:Name)" one; /bin/cp -Rp "a:b" "copy:b" && is copied "$(/bin/cat copy:b/c?d/x*)" two
/usr/bin/xattr -w user.t v "New:Name"; is xattr "$(/usr/bin/xattr -p user.t New:Name)" v; /bin/chmod 600 "New:Name"; is mode "$(/usr/bin/stat -f %Lp New:Name)" 600
printf '#!/bin/sh\necho ran $0\n' > "run:me"; /bin/chmod 755 "run:me"; is run "$("$d/run:me")" "ran $d/run:me"
for n in "Café" "برنامج" "e:o"; do /bin/cp /bin/echo "$n"; is "program $n" "$("./$n" hello)" hello; done
/usr/bin/tar cf t.tar "./a:b" && /bin/mkdir u && /usr/bin/tar xf t.tar -C u && is tar "$(/bin/cat u/a:b/c?d/x*)" two
cd /; /bin/rm -rf $d; [ -e $d ] && { bad=1; echo "WRONG: not removed"; }
[ $bad = 0 ] && echo "names: all right"

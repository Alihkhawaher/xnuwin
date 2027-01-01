#!/bin/bash
# Builds test/copies.c with the whole loader, and a xnuwin-server for it alone (its pipe has another name, so a running
# Mac is not disturbed), then runs it with the copies as views and without:  bash test/copies.sh OUT_FOLDER [CLANG]
# Only what changed since the last time is compiled again.
O=${1:?usage: copies.sh OUT_FOLDER [CLANG]}; CC=${2:-x86_64-w64-mingw32-clang}
cd "$(dirname "$0")/.." || exit 1
S=$PWD; mkdir -p "$O/src" "$O/o" && O=$(cd "$O" && pwd) && cp -ru --preserve=timestamps common loader server test "$O/src/" && cd "$O/src" || exit 1
grep -rlE 'xnuwin-(session-%|shm-|tty-|exec-|sem-|pty-|sig-|sigev-|dump-|mounts-)' --include=*.[ch] . | xargs sed -i -E "s/xnuwin-(session-%|shm-|tty-|exec-|sem-|pty-|sig-|sigev-|dump-|mounts-)/xnuwincopies-\1/g"
head=$(ls -t "$S"/{common,loader,server}/*.h | head -1)     # the newest header
objs() {                                                     # objs PREFIX FILE...: their objects, in list
  list=(); local p=$1 c b; shift
  for c in "$@"; do
    b=$O/o/$p-$(basename "$c" .c).o; list+=("$b")
    [ "$b" -nt "$S/$c" ] && [ "$b" -nt "$head" ] && [ "$c" != test/copies.c ] && continue
    while [ "$(jobs -rp | wc -l)" -ge 8 ]; do wait -n; done
    "$CC" -O2 -w -c -o "$b" "$c" || rm -f "$b" &
  done
}
objs s server/{server,vfs,ondemand,shreg,sysvol,apfs,dnssd}.c; srv=("${list[@]}")
objs l $(ls loader/*.c | grep -vE '/(xnuwin|kern)\.c') common/inject_scan.c test/copies.c; ldr=("${list[@]}")   # (those two: in copies.c)
wait
"$CC" -o "$O/xnuwin-server.exe" "${srv[@]}" -ladvapi32 -luser32 -lwinmm -lws2_32 || exit 1
"$CC" -o "$O/copies.exe" "${ldr[@]}" -lbcrypt -lsynchronization -lpsapi -lwinmm -lws2_32 || exit 1
cd "$O" && ./copies.exe; a=$?; XNUWIN_COPY_VIEWS=0 ./copies.exe; b=$?     # one after the other: they measure memory
exit $((a | b))

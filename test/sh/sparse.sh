# A file grown far beyond its data takes only its data of the disk (stat's blocks), reads as zeros, keeps what is written; a small one is as before.
cd "${TMPDIR:-/tmp}" && rm -f sparse.a sparse.b
/usr/bin/perl -e '
  open F, "+>", "sparse.a" or die; truncate F, 3 << 30 or die "grow: $!"; seek F, 2 << 30, 0; print F "hello"; close F;
  open F, "+>", "sparse.b" or die; print F "abc"; close F; truncate "sparse.b", 100000 or die;
  @a = stat "sparse.a"; @b = stat "sparse.b"; $k = $a[12] / 2;
  print $a[7] == 3 << 30 ? "ok" : "FAIL", " size $a[7]\n", $k < 2048 ? "ok" : "FAIL", " on the disk: $k KB\n";
  open F, "<", "sparse.a"; seek F, 2 << 30, 0; read F, $x, 5; seek F, 1 << 30, 0; read F, $z, 4096;
  print $x eq "hello" && $z eq "\0" x 4096 ? "ok" : "FAIL", " content\n", $b[7] == 100000 && $b[12] >= 196 ? "ok" : "FAIL", " small file $b[7], $b[12] blocks\n";
  truncate "sparse.a", 10; print -s "sparse.a" == 10 ? "ok" : "FAIL", " cut back\n"'
rm -f sparse.a sparse.b

# An empty path names nothing: ENOENT from every call that takes one (loader/bsd.c, bsd_syscall), in a thread with its own folder too.   /usr/bin/ruby emptypath.rb
require "fiddle"
V=Fiddle::TYPE_VOIDP; I=Fiddle::TYPE_INT; L=Fiddle::TYPE_LONG; $bad = 0
def f(n, a, *v) Fiddle::Function.new(Fiddle::Handle::DEFAULT[n], a, I).call(*v) end
b = "\0" * 4096; al = [5, 0, 1, 0, 0, 0, 0].pack("SSLLLLL"); x = "/private/tmp/emptypath.#{$$}"; File.write(x, "x")
T = { "access" => [[V,I], "", 0], "open" => [[V,I], "", 0], "stat" => [[V,V], "", b], "lstat" => [[V,V], "", b], "statfs" => [[V,V], "", b], "unlink" => [[V], ""],
  "rmdir" => [[V], ""], "mkdir" => [[V,I], "", 0755], "chdir" => [[V], ""], "chmod" => [[V,I], "", 0644], "readlink" => [[V,V,L], "", b, 4096], "truncate" => [[V,L], "", 0],
  "getattrlist" => [[V,V,V,L,I], "", al, b, 4096, 0], "faccessat" => [[I,V,I,I], -2, "", 0, 0], "openat" => [[I,V,I], -2, "", 0], "rename" => [[V,V], "", x + "b"], "rename to" => [[V,V], x, ""] }
run = lambda { |w| T.each { |n, (a, *v)| r = f(n.split[0], a, *v); e = Fiddle.last_error; ok = r == -1 && e == 2; $bad += 1 unless ok; puts "#{ok ? 'ok  ' : 'FAIL'} #{w}#{n}#{ok ? '' : ": #{r}, errno #{e}"}" } }
run.call(""); Thread.new { f("pthread_chdir_np", [V], "/private/tmp"); run.call("own folder: "); f("pthread_fchdir_np", [I], -1) }.join
File.delete(x); puts $bad == 0 ? "all ok" : "#{$bad} WRONG"; exit $bad

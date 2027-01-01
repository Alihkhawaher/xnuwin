# A listing goes on where it stopped (loader/bsd.c, dirstop): it must stay right over fork, rewind, removal and renaming
# halfway, and with more folders open at once than are kept.   /usr/bin/ruby dirkeep.rb
d = "/private/tmp/dirkeep.#{$$}"; N = 1200; Dir.mkdir d; $bad = 0
def ok(what, got, want) puts "#{got == want ? 'ok  ' : 'FAIL'} #{what}#{got == want ? '' : ": #{got.inspect[0, 200]}, not #{want.inspect[0, 200]}"}"; $bad += 1 if got != want end
name = lambda { |i| "a file with quite a long name, number %05d" % i }
all = (1..N).map(&name); all.each { |n| File.write "#{d}/#{n}", '' }; full = Dir.entries(d).sort
ok 'whole', full - %w[. ..], all
rest = lambda { |h| r = []; while (e = h.read); r << e; end; r }
h = Dir.new d; a = (1..700).map { h.read }; ok 'in two parts', (a + rest[h]).sort, full
h.rewind; ok 'again after rewind', rest[h].sort, full; h.rewind
a = (1..900).map { h.read }; h.rewind; ok 'and after rewind halfway', rest[h].sort, full; h.close
h = Dir.new d; a = (1..700).map { h.read }; rd, wr = IO.pipe
pid = fork { rd.close; mine = Dir.new(d); one = (1..5).map { mine.read }; wr.write [(one + rest[mine]).sort == full, Dir.children(d).size].inspect; wr.close; exit! 0 }
wr.close; Process.wait pid; ok 'a fork halfway: the child lists', rd.read, [true, N].inspect; ok 'and the parent goes on', (a + rest[h]).sort, full; h.close
hs = (1..12).map { Dir.new d }; got = hs.map { [] }; 25.times { hs.each_with_index { |x, i| 50.times { (e = x.read) && got[i] << e } } }
ok '12 at once, in turns', got.map(&:sort).uniq == [full], true; hs.each(&:close)
h = Dir.new d; a = (1..700).map { h.read }; File.rename d, d + 'x'; ok 'renamed halfway', File.directory?(d + 'x'), true
r = (rest[h] rescue $!.class); ok 'and the rest comes', r.is_a?(Array) && (a + r).sort == full, true; h.close; File.rename d + 'x', d if File.exist? d + 'x'
h = Dir.new d; seen = []; while (e = h.read); seen << e; File.unlink "#{d}/#{e}" if e[0] == 'a'; end
ok 'each removed as it comes: all seen', seen.sort, full; ok 'and none is left', Dir.children(d).size, 0
ok 'the folder removed while it is open', (Dir.rmdir(d); File.exist? d), false; h.close
Dir.mkdir d; ok 'and made again', Dir.children(d), []; Dir.rmdir d
ok '/dev', %w[null zero tty urandom] - Dir.children('/dev'), []; ok '/dev twice', Dir.children('/dev').sort == Dir.children('/dev').sort, true
exit $bad

# Links that lead in a circle: 32 in one path are followed, wherever they stand in it, then ELOOP, as on a Mac.   /usr/bin/ruby linkloop.rb
# Apple's SDK has one (Ruby.framework's Headers/ruby/ruby -> "."), and clang-stat-cache, which walks into links, never came back from it.
require 'timeout'
d = "/private/tmp/linkloop.#{$$}"; Dir.mkdir d; Dir.mkdir d + '/in'; File.write(d + '/f', 'x'); File.write(d + '/in/f', 'y'); $bad = 0
def ok(what, got, want) puts "#{got == want ? 'ok  ' : 'FAIL'} #{what}#{got == want ? '' : ": #{got.inspect}, not #{want.inspect}"}"; $bad += 1 if got != want end
try = lambda { |&b| begin; b.call; rescue SystemCallError => e; e.class.name.sub('Errno::', ''); end }
File.symlink '.', d + '/l'
ok '32 links to the same folder', try.() { File.read(d + '/l' * 32 + '/f') }, 'x'
ok '33: too many', try.() { File.read(d + '/l' * 33 + '/f') }, 'ELOOP'
ok '33, stat', try.() { File.stat(d + '/l' * 33 + '/f').size }, 'ELOOP'
ok '100, a listing', try.() { Dir.entries(d + '/l' * 100).size }, 'ELOOP'
ok '32 and the last one asked for itself', try.() { File.lstat(d + '/l' * 33).symlink? }, true
ok '33 and a new file', try.() { File.write(d + '/l' * 33 + '/new', '') }, 'ELOOP'
File.symlink 'b', d + '/a'; File.symlink 'a', d + '/b'
ok 'a to b to a', try.() { File.read(d + '/a') }, 'ELOOP'; ok 'and below it', try.() { File.read(d + '/a/f') }, 'ELOOP'
File.symlink 'f', d + '/c1'; (2..33).each { |i| File.symlink "c#{i - 1}", d + "/c#{i}" }
ok 'a chain of 32', try.() { File.read(d + '/c32') }, 'x'; ok 'a chain of 33', try.() { File.read(d + '/c33') }, 'ELOOP'
File.symlink '../in', d + '/in/up'
ok '32 with .. in them', try.() { File.read(d + '/in' + '/up' * 32 + '/f') }, 'y'; ok '33 with .. in them', try.() { File.read(d + '/in' + '/up' * 33 + '/f') }, 'ELOOP'
ok 'macOS\'s own links and these', try.() { File.read('/tmp/' + File.basename(d) + '/l' * 31 + '/f') }, 'x'
ok 'one more', try.() { File.read('/tmp/' + File.basename(d) + '/l' * 32 + '/f') }, 'ELOOP'
# a walk that goes into links ends
n = 0; todo = [d]; t = Time.now
while (p = todo.pop) && Time.now - t < 60
  (Dir.children(p) rescue next).each { |c| q = p + '/' + c; n += 1; todo << q if (File.stat(q).directory? rescue false) }
end
ok 'a walk into the links ends', todo.empty?, true; puts "     (#{n} entries, #{(Time.now - t).round(1)} s)"
%w[a b l in/up].each { |x| File.unlink "#{d}/#{x}" }; (1..33).each { |i| File.unlink d + "/c#{i}" }
File.unlink d + '/f', d + '/in/f'; Dir.rmdir d + '/in'; Dir.rmdir d; exit $bad

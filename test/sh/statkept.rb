# What stat remembers of a file must not outlive a change, made here or by another program:  /usr/bin/ruby statkept.rb
# (loader/bsd.c, kept_get: the mode and flags kept beside a file, and whether its first bytes make it a program)
f = "/private/tmp/statkept.#{$$}"; Dir.mkdir(f + '.d'); g = f + '.d/x'; $bad = 0
def ok(what, got, want) puts "#{got == want ? 'ok  ' : 'FAIL'} #{what}#{got == want ? '' : ": #{got.inspect}, not #{want.inspect}"}"; $bad += 1 if got != want end
m = lambda { |p| '%o' % (File.lstat(p).mode & 07777) }
l = lambda { `/bin/ls -l #{f}.d`.lines.last[0, 10] }              # another process, through getattrlistbulk or lstat
File.write(f, "hello\n"); ok 'a text', m[f], '644'; ok 'again', m[f], '644'
system('/bin/chmod', '600', f); ok 'chmod by another program', m[f], '600'
File.chmod(0751, f); ok 'chmod here', m[f], '751'; ok 'again', m[f], '751'
20.times { |i| w = %w[640 751 644 755][i % 4]; system('/bin/chmod', w, f); got = m[f]; ok "chmod #{w}, straight after", got, w if got != w || i == 19 }
200.times { |i| w = [0640, 0751][i % 2]; File.chmod(w, f); got = m[f]; ok "chmod #{i} here, straight after", got, '%o' % w if got != '%o' % w || i == 199 }
10.times do |i|
  last = [0640, 0751][i % 2]; asked = 0; seen = Hash.new(0)
  pid = fork { 151.times { |j| File.chmod((i + j).even? ? 0640 : 0751, f) }; exit! 0 }   # ends as it began: with last
  until Process.waitpid(pid, Process::WNOHANG); seen[m[f]] += 1; asked += 1; end
  got = [m[f], (sleep 0.01; m[f])]; want = ['%o' % last] * 2; odd = seen.keys - %w[640 751]
  ok "asked #{asked} times while another program changed it 151 times", [got, odd], [want, []] if [got, odd] != [want, []] || i == 9
end
system('/usr/bin/chflags', 'hidden', f); ok 'chflags by another program', `/usr/bin/stat -f %Xf #{f}`.strip, '8000'
system('/usr/bin/chflags', 'nohidden', f); ok 'and away', `/usr/bin/stat -f %Xf #{f}`.strip, '0'
File.write(g, "12345678\n"); ok 'plain contents', m[g], '644'; ok 'listed', l[], '-rw-r--r--'
sleep 0.05; system('/bin/sh', '-c', "printf '#!/bin/a\n' > #{g}"); ok 'a script of the same size', m[g], '755'; ok 'listed', l[], '-rwxr-xr-x'
sleep 0.05; File.write(g, "12345678\n"); ok 'plain contents again', m[g], '644'
File.rename(g, g + '2'); ok 'its old name', (m[g] rescue 'gone'), 'gone'; File.write(g, "#!/bin/sh\n"); ok 'another file at the old name', m[g], '755'
File.unlink(g); File.symlink('x2', g); ok 'a link: lstat', File.lstat(g).symlink?, true; ok 'a link: stat', File.stat(g).size, 9
File.open(g + '2') { |h| system('/bin/chmod', '600', g + '2'); ok 'an open file', '%o' % (h.stat.mode & 07777), '600' }
Dir.children(f + '.d').each { |n| File.unlink("#{f}.d/#{n}") }; Dir.rmdir(f + '.d'); File.unlink(f); exit $bad

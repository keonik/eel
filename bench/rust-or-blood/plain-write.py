import pathlib
import sys

source = pathlib.Path(sys.argv[1])
before = '    std.sys.Fs.write(path, owned) catch { e => fail failure("$path: ${io_text(e)}") }\n'
after = '''    try {
        let fd = std.sys.Fs.open(path, .Truncate)?
        try { std.sys.Fs.write_all(fd, owned)? } catch { e => {
            try { std.sys.Fs.close(move fd)? } catch { std.sys.IoError { .. } => {} }
            fail e
        } }
        std.sys.Fs.close(move fd)?
    } catch { e => fail failure("$path: ${io_text(e)}") }
'''
text = source.read_text()
assert text.count(before) == 1
source.write_text(text.replace(before, after))

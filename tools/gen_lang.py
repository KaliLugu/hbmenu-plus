import re, sys
src = open(sys.argv[1], encoding='utf-8').read()
hdr = open(sys.argv[2], encoding='utf-8').read()
ids = re.findall(r'^\s*(StrId_\w+)\s*(?:=\s*0)?,', hdr, re.M)
ids = [i for i in ids if i != 'StrId_Max']
LANG = {'JP':0,'EN':1,'FR':2,'DE':3,'IT':4,'ES':5,'ZH':6,'KO':7,'NL':8,'PT':9,'RU':10,'TW':11}
body = src[src.index('g_strings'):]
blocks = {}
for m in re.finditer(r'\[(StrId_\w+)\]\s*=\s*\{(.*?)\n\t\}', body, re.S):
    blocks[m.group(1)] = m.group(2)
def c_unescape(lit):
    out = bytearray(); i = 0
    b = lit.encode('utf-8')
    while i < len(b):
        c = b[i]
        if c == 0x5c:
            n = chr(b[i+1])
            if n == 'x':
                j = i+2; h = ''
                while j < len(b) and chr(b[j]) in '0123456789abcdefABCDEF': h += chr(b[j]); j += 1
                out.append(int(h,16) & 0xff); i = j; continue
            out += {'n':b'\n','t':b'\t','\\':b'\\','"':b'"',"'":b"'",'0':b'\0'}[n]; i += 2; continue
        out.append(c); i += 1
    return out.decode('utf-8')
def rust_lit(s):
    r = ''
    for ch in s:
        o = ord(ch)
        if ch == '\\': r += '\\\\'
        elif ch == '"': r += '\\"'
        elif ch == '\n': r += '\\n'
        elif ch == '\t': r += '\\t'
        elif o < 0x20 or 0xE000 <= o <= 0xF8FF: r += '\\u{%04X}' % o
        else: r += ch
    return '"' + r + '"'
lines = []
lines.append('// Généré depuis 3ds-hbmenu/source/language.c — ne pas éditer à la main.')
lines.append('// Régénérer : python3 tools/gen_lang.py <language.c> <language.h> > src/logic/lang_table.rs')
lines.append('')
lines.append('/// Identifiants des chaînes traduites (même ordre que `StrId` en C).')
lines.append('#[derive(Clone, Copy, Debug, PartialEq, Eq)]')
lines.append('#[repr(usize)]')
lines.append('pub enum StrId {')
for i in ids: lines.append('    %s,' % i[len('StrId_'):].replace('_',''))
lines.append('}')
lines.append('')
lines.append('pub const STR_COUNT: usize = %d;' % len(ids))
lines.append('')
lines.append('/// `STRINGS[id][langue]`, langues indexées comme `CFG_Language` (JP=0, EN=1…).')
lines.append('pub static STRINGS: [[Option<&str>; 16]; STR_COUNT] = [')
for i in ids:
    blk = blocks.get(i)
    if blk is None: sys.exit('missing ' + i)
    row = ['None']*16
    for m in re.finditer(r'STR_(\w\w)\(\s*((?:"(?:[^"\\]|\\.)*"\s*)+)\)', blk, re.S):
        lits = re.findall(r'"((?:[^"\\]|\\.)*)"', m.group(2))
        row[LANG[m.group(1)]] = 'Some(%s)' % rust_lit(''.join(c_unescape(l) for l in lits))
    lines.append('    // %s' % i)
    lines.append('    [')
    for r in row: lines.append('        %s,' % r)
    lines.append('    ],')
lines.append('];')
print('\n'.join(lines))

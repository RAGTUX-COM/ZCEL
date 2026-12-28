"""Makes crates/zcel_core/src/collation.txt of what text-order.ps1 found.

    python -X utf8 tools/oracle/windows/text-order.py <folder>/chars.tsv

The first line has the characters passed over at first, each further one a
letter or sign: its variants with a space between them, those Excel takes
for the same together. A capital goes by its small letter.
"""
import sys
import unicodedata as u

rows = [line.rstrip("\r\n").split("\t") for line in open(sys.argv[1], encoding="utf-8")]
gr, ign = [], []
# Letters that are two (JOINED in collation.rs).
EXP='ßẞæÆǽǼǣǢœŒþÞĳĲŉǆǅǄǉǈǇǌǋǊǳǲǱ'+''.join(map(chr,range(0xFB00,0xFB07)))
for r in rows:
    c=chr(int(float(r[0]))); e,eq,prim,lt,h,i,j=[x=='True' for x in r[1:]]
    if j or c in EXP: continue
    cat=u.category(c)
    if h and i and (cat[0]!='L' or cat=='Lm') and cat not in('Sc','So','Cf') and c not in '؝߽':
        if eq and ign: ign[-1].append(c)
        else: ign.append([c])
        continue
    if h and i and cat[0]=='L' and u.normalize('NFKD',c)[0].lower()!='b' and c not in 'ƀɃƁɓƂƃƄƅʙℬ': continue
    if prim and gr: (gr[-1][-1].append(c) if eq else gr[-1].append([c]))
    else: gr.append([[c]])
def esc(c): return c if c.isprintable() and not c.isspace() and not u.combining(c) and u.category(c)[0]!='M' and c!='\\' and u.bidirectional(c) not in('R','AL','AN','NSM') else f'\\{ord(c):04x}'
def fold(r):
    out=[]
    for c in r:
        l=c.lower()
        if len(l)==1 and l in r and l!=c: continue   # the capital goes by its small letter
        out.append(c)
    return out
# Excel's own places for a tab and the ends of lines, found with texts.
at = next(i for i, g in enumerate(gr) if g[0][0] == '\xa0') + 1
gr[at:at] = [[[c]] for c in '\t\n\x0b\x0c\r']
lines=[' '.join(''.join(map(esc,fold(r))) for r in ign)]+[' '.join(''.join(map(esc,fold(r))) for r in g) for g in gr]
open('crates/zcel_core/src/collation.txt','w',encoding='utf-8',newline='\n').write('\n'.join(lines)+'\n')

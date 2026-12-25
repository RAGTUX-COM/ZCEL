"""Gives embedded.xlsx three objects linked to Word documents that are not
there (two of them to one document) in place of its embedded one, and a cell
that reads another workbook: python add-linked-objects.py embedded.xlsx
linked.xlsx. make-linked-objects.ps1 has Excel save the result anew."""
import re, sys, zipfile
src,out=sys.argv[1:]
z=zipfile.ZipFile(src); P={i.filename:z.read(i) for i in z.infolist()}
P.pop('xl/embeddings/oleObject1.bin')
def ed(n,f): P[n]=f(P[n].decode('utf8')).encode('utf8')
R='http://schemas.openxmlformats.org/officeDocument/2006/relationships'
ed('[Content_Types].xml',lambda t:re.sub(r'<Override PartName="/xl/embeddings[^>]*>','',t).replace('</Types>',''.join(f'<Override PartName="/xl/externalLinks/externalLink{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/>' for i in (1,2,3))+'</Types>'))
ed('xl/workbook.xml',lambda t:t.replace('</sheets>','</sheets><externalReferences><externalReference r:id="rId11"/><externalReference r:id="rId12"/><externalReference r:id="rId13"/></externalReferences>'))
ed('xl/_rels/workbook.xml.rels',lambda t:t.replace('</Relationships>',''.join(f'<Relationship Id="rId1{i}" Type="{R}/externalLink" Target="externalLinks/externalLink{i}.xml"/>' for i in (1,2,3))+'</Relationships>'))
H='<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
def ole(prog,items): return H+f'<oleLink xmlns:r="{R}" r:id="rId1" progId="{prog}"><oleItems>'+''.join(f'<oleItem name="{i}" advise="1" preferPic="1"/>' for i in items)+'</oleItems></oleLink></externalLink>'
def rel(kind,t): return f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/{kind}" Target="{t}" TargetMode="External"/></Relationships>'
P['xl/externalLinks/externalLink1.xml']=ole('Word.Document.12',["'","!OLE_LINK1"]).encode()
P['xl/externalLinks/_rels/externalLink1.xml.rels']=rel('oleObject','file:///C:\\oracle\\letter.docx').encode()
P['xl/externalLinks/externalLink2.xml']=(H+f'<externalBook xmlns:r="{R}" r:id="rId1"><sheetNames><sheetName val="Sheet1"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="1"><cell r="A1"><v>7</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>').encode()
P['xl/externalLinks/_rels/externalLink2.xml.rels']=rel('externalLinkPath','file:///C:\\oracle\\other.xlsx').encode()
P['xl/externalLinks/externalLink3.xml']=ole('Word.Document.12',["'"]).encode()
P['xl/externalLinks/_rels/externalLink3.xml.rels']=rel('oleObject','file:///C:\\oracle\\memo.docx').encode()
OBJ=[(1025,"[1]!''''",3),(1026,"[1]!'!OLE_LINK1'",13),(1027,"[3]!''''",23)]
def sheet(t):
    i=t.index('<oleObject '); j=t.index('</oleObject>')+len('</oleObject>'); one=t[i:j]
    a=t.index('<mc:AlternateContent',t.index('<oleObjects>')); b=t.index('</oleObjects>'); block=t[a:b]
    outb=''
    for n,l,row in OBJ:
        x=re.sub(r'progId="Packager Shell Object" dvAspect="DVASPECT_ICON" shapeId="1025" r:id="rId4"',lambda m:f'progId="Word.Document.12" link="{l}" oleUpdate="OLEUPDATE_ONCALL" shapeId="{n}"',block)
        x=x.replace('<xdr:row>3<',f'<xdr:row>{row}<').replace('<xdr:row>5<',f'<xdr:row>{row+2}<')
        outb+=x
    t=t[:a]+outb+t[b:]
    return t.replace('</sheetData>','<row r="40"><c r="A40"><f>[2]Sheet1!A1</f><v>7</v></c></row></sheetData>')
ed('xl/worksheets/sheet1.xml',sheet)
ed('xl/worksheets/_rels/sheet1.xml.rels',lambda t:re.sub(r'<Relationship Id="rId4"[^>]*>','',t))
def draw(t):
    a=t.index('<mc:AlternateContent'); b=t.index('</xdr:wsDr>'); block=t[a:b]; o=''
    for k,(n,l,row) in enumerate(OBJ):
        x=block.replace('id="1025" name="Object 1"',f'id="{n}" name="Object {k+1}"').replace('_x0000_s1025',f'_x0000_s{n}').replace('17C26A81',f'17C26A8{k+1}').replace('<xdr:row>3<',f'<xdr:row>{row}<').replace('<xdr:row>5<',f'<xdr:row>{row+2}<'); o+=x
    return t[:a]+o+t[b:]
ed('xl/drawings/drawing1.xml',draw)
def vml(t):
    a=t.index('<v:shape '); b=t.rindex('</xml>'); block=t[a:b]; o=''
    for k,(n,l,row) in enumerate(OBJ):
        o+=block.replace('_x0000_s1025',f'_x0000_s{n}').replace('1, 20, 3, 3, 2, 1, 5, 32',f'1, 20, {row}, 3, 2, 1, {row+2}, 32').replace('z-index:1',f'z-index:{k+1}').replace('margin-top:45pt',f'margin-top:{row*15}pt')
    return t[:a]+o+t[b:]
ed('xl/drawings/vmlDrawing1.vml',vml)
with zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED) as o:
    for n,b in P.items(): o.writestr(n,b)

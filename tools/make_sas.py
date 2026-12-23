"""assets/sas.bin: the 64 emoji Matrix uses to check a device, in colour, 36x36 RGB565, from Noto Color Emoji.
Each: a 12-byte name, then the pixels; 0 is see-through. Edges are mixed with the card behind them.
usage: make_sas.py <matrix-sdk-crypto's helpers.rs> <NotoColorEmoji.ttf>"""
import re,struct,sys
from PIL import Image,ImageDraw,ImageFont
S=36; BACK=(0,9,0)
src=open(sys.argv[1]).read(); src=src[src.index("match index {"):]
em=re.findall(r'symbol: "([^"]+)", description: "([^"]+)"',src)[:64]
f=ImageFont.truetype(sys.argv[2],109); out=b''
for s,n in em:
    im=Image.new('RGBA',(160,160),(0,0,0,0)); ImageDraw.Draw(im).text((10,10),s[0],font=f,embedded_color=True)
    im=im.crop(im.getbbox()); k=max(im.size); q=Image.new('RGBA',(k,k),(0,0,0,0)); q.paste(im,((k-im.width)//2,(k-im.height)//2))
    q=q.convert('RGBa').resize((S,S),Image.LANCZOS).convert('RGBA'); assert len(n)<=12
    out+=n.encode().ljust(12,b'\0')
    for y in range(S):
        for x in range(S):
            r,g,b,a=q.getpixel((x,y)); r,g,b=(int((c*a+d*(255-a))/255+.5) for c,d in zip((r,g,b),BACK))
            v=(r>>3)<<11|(g>>2)<<5|b>>3; out+=struct.pack('<H',0 if a<24 else max(v,1))
assert len(em)==64; open('assets/sas.bin','wb').write(out); print(len(em),len(out))

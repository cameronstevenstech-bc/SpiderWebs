#!/usr/bin/env python3
"""Draws the SpiderWebs logo set in the csTechnologies family style.

The tile is the csTechnologies "Ready Prompt" (> _ above the Three Sisters) with a web in place of "cs".
The orange centre is a site's home page, with its other pages linked around it.

    python3 brand/make.py FONT_DIR     (needs fonttools; FONT_DIR holds SpaceGrotesk-Bold.ttf and -Regular.ttf)
"""
import math, os, sys

# The Three Sisters from Fernie, exactly as in the csTechnologies logo.
PEAK="M -2.0 198.0 L 0.7 196.1 L 3.4 193.7 L 6.1 192.0 L 8.7 189.4 L 11.4 186.8 L 14.1 185.0 L 16.8 182.3 L 19.5 180.2 L 22.2 178.8 L 24.8 178.2 L 27.5 176.9 L 30.2 176.3 L 32.9 175.0 L 35.6 173.5 L 38.3 171.9 L 40.9 170.6 L 43.6 168.2 L 46.3 166.4 L 49.0 165.6 L 51.7 160.2 L 54.4 158.8 L 57.0 156.4 L 59.7 155.0 L 62.4 153.9 L 65.1 151.5 L 67.8 149.8 L 70.5 148.7 L 73.1 147.4 L 75.8 144.1 L 78.5 143.3 L 81.2 140.8 L 83.9 140.0 L 86.6 140.2 L 89.2 144.8 L 91.9 150.8 L 94.6 152.8 L 97.3 156.8 L 100.0 161.3 L 102.7 161.8 L 105.3 169.0 L 108.0 172.1 L 110.7 172.5 L 113.4 170.9 L 116.1 167.3 L 118.8 160.1 L 121.4 158.4 L 124.1 156.9 L 126.8 155.5 L 129.5 155.0 L 132.2 154.3 L 134.9 154.0 L 137.5 152.4 L 140.2 152.1 L 142.9 152.3 L 145.6 152.8 L 148.3 153.0 L 151.0 153.4 L 153.6 153.4 L 156.3 154.4 L 159.0 157.3 L 161.7 163.2 L 164.4 163.6 L 167.1 160.6 L 169.7 159.2 L 172.4 158.4 L 175.1 158.2 L 177.8 158.2 L 180.5 158.2 L 183.2 158.5 L 185.8 159.3 L 188.5 159.8 L 191.2 160.6 L 193.9 161.1 L 196.6 161.1 L 199.3 158.3 L 201.9 156.2 L 204.6 155.2 L 207.3 153.9 L 210.0 151.5 L 210 210 L -2 210 Z"
RIDGE="M -2.0 198.0 L 0.7 196.1 L 3.4 193.7 L 6.1 192.0 L 8.7 189.4 L 11.4 186.8 L 14.1 185.0 L 16.8 182.3 L 19.5 180.2 L 22.2 178.8 L 24.8 178.2 L 27.5 176.9 L 30.2 176.3 L 32.9 175.0 L 35.6 173.5 L 38.3 171.9 L 40.9 170.6 L 43.6 168.2 L 46.3 166.4 L 49.0 165.6 L 51.7 160.2 L 54.4 158.8 L 57.0 156.4 L 59.7 155.0 L 62.4 153.9 L 65.1 151.5 L 67.8 149.8 L 70.5 148.7 L 73.1 147.4 L 75.8 144.1 L 78.5 143.3 L 81.2 140.8 L 83.9 140.0 L 86.6 140.2 L 89.2 144.8 L 91.9 150.8 L 94.6 152.8 L 97.3 156.8 L 100.0 161.3 L 102.7 161.8 L 105.3 169.0 L 108.0 172.1 L 110.7 172.5 L 113.4 170.9 L 116.1 167.3 L 118.8 160.1 L 121.4 158.4 L 124.1 156.9 L 126.8 155.5 L 129.5 155.0 L 132.2 154.3 L 134.9 154.0 L 137.5 152.4 L 140.2 152.1 L 142.9 152.3 L 145.6 152.8 L 148.3 153.0 L 151.0 153.4 L 153.6 153.4 L 156.3 154.4 L 159.0 157.3 L 161.7 163.2 L 164.4 163.6 L 167.1 160.6 L 169.7 159.2 L 172.4 158.4 L 175.1 158.2 L 177.8 158.2 L 180.5 158.2 L 183.2 158.5 L 185.8 159.3 L 188.5 159.8 L 191.2 160.6 L 193.9 161.1 L 196.6 161.1 L 199.3 158.3 L 201.9 156.2 L 204.6 155.2 L 207.3 153.9 L 210.0 151.5"

def web(cx,cy,R,n,rings,rot,sag,sw,col,node=None,nodes=()):
    a=[math.radians(rot+360*i/n) for i in range(n)]
    pt=lambda r,t:(cx+r*math.cos(t),cy+r*math.sin(t))
    d=''
    for t in a:
        x,y=pt(R,t); d+=f'M{cx:.1f} {cy:.1f}L{x:.1f} {y:.1f}'
    for r in rings:
        for i,t in enumerate(a):
            u=a[(i+1)%n]; x1,y1=pt(R*r,t); x2,y2=pt(R*r,u); m=t+math.pi/n; qx,qy=pt(R*r*sag,m)
            d+=(f'M{x1:.1f} {y1:.1f}' if i==0 else '')+f'Q{qx:.1f} {qy:.1f} {x2:.1f} {y2:.1f}'
    s=f'<path d="{d}" fill="none" stroke="{col}" stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round"/>'
    if node: s+=f'<circle cx="{cx}" cy="{cy}" r="{node[0]}" fill="{node[1]}"/>'
    for (i,r,rad,c) in nodes:
        x,y=pt(R*r,a[i]); s+=f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{rad}" fill="{c}"/>'
    return s
W='#F5F6F4'
def tile(glyph,dark=False,cur=(164,101),pr=True):
    ink='#1C3444' if dark else '#12232E'; o='#F08A3C' if dark else '#E07A2E'
    p=f'<path d="M33 55L55 79L33 103" fill="none" stroke="{o}" stroke-width="12" stroke-linecap="round" stroke-linejoin="round"/>' if pr else ''
    return f'<rect x="3" y="3" width="214" height="214" rx="47" fill="{ink}"/><clipPath id="a"><rect x="6" y="6" width="208" height="208" rx="44"/></clipPath><g clip-path="url(#a)"><g transform="translate(6 6)"><path d="{PEAK}" fill="#2A4D5E"/><path d="{RIDGE}" fill="none" stroke="#B9D3DC" stroke-width="2.5" stroke-linejoin="round" stroke-linecap="round"/></g></g><rect x="3" y="3" width="214" height="214" rx="47" fill="none" stroke="{o}" stroke-width="6"/>{p}{glyph(o)}<rect x="{cur[0]}" y="{cur[1]}" width="28" height="9" rx="2" fill="{o}"/>'
def big(o): return web(110,79,42,6,(.52,.95),-90,.72,5,W,(8.5,o))
def small():
    """For 48 pixels and under, where the prompt and mountains would be a smudge."""
    return f'<rect width="32" height="32" rx="8" fill="#12232E"/>'+web(16,16,12.2,6,(.55,1),-90,.72,1.9,W,(3.3,'#E07A2E'))

def text(font,s,x,y,size,fill,spacing=0):
    """Text as outlines, so the logo needs no font installed."""
    from fontTools.ttLib import TTFont
    from fontTools.pens.svgPathPen import SVGPathPen
    from fontTools.pens.transformPen import TransformPen
    f=TTFont(font); g=f.getGlyphSet(); c=f.getBestCmap(); k=size/f["head"].unitsPerEm; p=SVGPathPen(g,lambda v:f"{v:.1f}".rstrip("0").rstrip("."))
    for ch in s:
        n=c[ord(ch)]; g[n].draw(TransformPen(p,(k,0,0,-k,x,y))); x+=g[n].width*k+spacing
    return f'<path fill="{fill}" d="{p.getCommands()}"/>',x

def lockup(fonts,dark):
    ink,dim=("#F5F6F4","#AEBBC3") if dark else ("#12232E","#4A5A64")
    B,R=os.path.join(fonts,"SpaceGrotesk-Bold.ttf"),os.path.join(fonts,"SpaceGrotesk-Regular.ttf")
    a,x=text(B,"Spider",262,128,112,ink,-3); b,end=text(R,"Webs",x,128,112,ink,-3)
    c,x=text(R,"by ",266,184,34,dim,.4); d,x=text(B,"cs",x,184,34,dim,.4); e,_=text(R,"Technologies",x,184,34,dim,.4)
    w=round(end+10)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 220" role="img" aria-label="SpiderWebs by csTechnologies"><title>SpiderWebs by csTechnologies</title>{tile(big,dark)}{a}{b}{c}{d}{e}</svg>\n'

if __name__=="__main__":
    here=os.path.dirname(os.path.abspath(__file__))
    def save(name,s): open(os.path.join(here,name),"w").write(s)
    svg=lambda body,n:f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {n} {n}" role="img" aria-label="SpiderWebs"><title>SpiderWebs</title>{body}</svg>\n'
    save("icon.svg",svg(tile(big),220)); save("favicon.svg",svg(small(),32))
    if len(sys.argv)>1:
        save("logo.svg",lockup(sys.argv[1],False)); save("logo-dark.svg",lockup(sys.argv[1],True))

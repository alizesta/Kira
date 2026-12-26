import re, subprocess, pathlib, colorsys, math

def files(*specs):
    return subprocess.check_output(['git','ls-files','-z',*specs]).decode().split('\0')[:-1]

# ---------- names ----------
NAME = re.compile(r'(?<![A-Za-z0-9_\-./\\])(Kira|KIRA(?= EYE| ·| <Icon)|(?<=</span> )KIRA)(?![A-Za-z0-9_]|[-./\\:][A-Za-z0-9_])')
def rename(text):
    text = text.replace('کیرای', 'ای\u200cوانِ').replace('کیرات', 'ای\u200cوانت').replace('کیرا', 'ای\u200cوان')
    return NAME.sub(lambda m: 'AONE' if m.group(1) == 'KIRA' else 'AOne', text)

# Recognition lists keep the old word and also learn the new one.
def alias(path, old, new, count=1):
    p = pathlib.Path(path); t = p.read_text(encoding='utf-8')
    assert old in t, (path, old)
    p.write_text(t.replace(old, new, count), encoding='utf-8')

LISTS = ['rust/kira_chat/src/fastpath.rs','rust/kira_chat/src/route.rs',
         'rust/kira_host/src/chat_tools/diagnostics.rs','rust/kira_host/src/self_inspection.rs']
V = '"ای\\u{200c}وان", "ای وان"'
alias(LISTS[0], '"please", "kira", "hey kira", ', '"please", "kira", "hey kira", "aone", "hey aone", ' + V + ', ')
alias(LISTS[1], '"سلام کیرا", ', '"سلام کیرا", "سلام ای\\u{200c}وان", "سلام ای وان", ')
alias(LISTS[2], '"کیرا", "خود", ', '"کیرا", ' + V + ', "خود", ')
alias(LISTS[2], '"کیرا", "خودت", ', '"کیرا", ' + V + ', "ای\\u{200c}وانِ", "ای\\u{200c}وانت", "خودت", ')
alias(LISTS[2], '"kira", "your", "self", ', '"kira", "aone", "your", "self", ')
alias(LISTS[2], '"kira", "kira\'s", ', '"kira", "kira\'s", "aone", "aone\'s", ')
alias(LISTS[3], '["kira", ', '["kira", "aone", ' + V + ', ')
alias('rust/kira_voice_text/src/normalize.rs', '("kira","کیرا"),', '("kira","کیرا"),("aone","ای\\u{200c}وان"),')

KEEP = set(LISTS) | {'rust/kira_voice_text/src/normalize.rs','rust/kira_voice_runtime/src/piper_host.rs','rust/emotional_engine/src/identity.rs'}
targets = files('ui/src','ui/packages','ui/test','ui/index.html','ui/catalogue',
                'ui/src-tauri/src','ui/src-tauri/capabilities','ui/src-tauri/tauri.conf.json','ui/src-tauri/Cargo.toml',
                'rust') 
for f in targets:
    if f in KEEP or f.startswith('rust/docs') or f.endswith('.md'): continue
    if not f.endswith(('.rs','.js','.jsx','.ts','.tsx','.json','.html','.css','.toml')): continue
    if 'settings_schema_v' in f and not f.endswith('v17.json'): continue
    p = pathlib.Path(f); t = p.read_text(encoding='utf-8')
    protected = 'local.join("Kira")'
    n = rename(t.replace(protected, '\0D\0')).replace('\0D\0', protected)
    if n != t: p.write_text(n, encoding='utf-8')
alias('ui/src/components/KiraMark.jsx', '>K</span>', '>A</span>')

# ---------- white and gold theme ----------
GOLD_H = 43/360
def recolor(r,g,b,a,prop):
    h,l,s = colorsys.rgb_to_hls(r/255,g/255,b/255)
    chroma = (max(r,g,b)-min(r,g,b))/255
    shadow = 'shadow' in prop
    text = prop in ('color','stroke','fill','caret-color','-webkit-text-fill-color')
    if shadow and l < .12:                      # drop shadows stay dark, but soft
        return (90,70,20,a*.4)
    hue = h*360
    if chroma > .12 and not (185 <= hue <= 345):  # red, amber, green keep their meaning
        if text and l > .5: l = .34
        elif l < .22: l = 1-l
        nr,ng,nb = colorsys.hls_to_rgb(h,l,s)
    elif chroma > .22 and l > .22:              # violet/blue accent -> gold
        L = .27 if text else .46
        nr,ng,nb = colorsys.hls_to_rgb(GOLD_H, L, .72)
    else:                                       # neutrals and tinted surfaces flip to ivory/ink
        nl = 1-l
        if l < .3:  nl = 1-l*.45                # dark surfaces -> ivory
        if l > .6:  nl = .13 + (1-l)*.9         # light text -> ink
        sat = .45 if nl > .85 else .25
        nr,ng,nb = colorsys.hls_to_rgb(GOLD_H, min(nl,.995), sat)
    return (round(nr*255),round(ng*255),round(nb*255),a)

def fmt(c):
    r,g,b,a = c
    if a >= 1: return '#%02x%02x%02x'%(r,g,b)
    return 'rgba(%d,%d,%d,%s)'%(r,g,b,('%.2f'%a).lstrip('0') or '0')

def num(v, scale):
    return float(v[:-1])/100*scale if v.endswith('%') else float(v)

HEX = r'#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b'
RGB = r'rgba?\(\s*[0-9.%]+[\s,]+[0-9.%]+[\s,]+[0-9.%]+(?:\s*[,/]\s*[0-9.%]+)?\s*\)'
OKL = r'oklch\(\s*[0-9.%]+\s+[0-9.]+\s+[0-9.]+(?:\s*/\s*[0-9.%]+)?\s*\)'
COLOR = re.compile('|'.join((HEX,RGB,OKL)) + r'|(?<![-\w.#])(?:white|black)(?![-\w(])')

def parse(s):
    if s == 'white': return (255,255,255,1)
    if s == 'black': return (0,0,0,1)
    if s[0] == '#':
        h = s[1:]
        if len(h) < 6: h = ''.join(c*2 for c in h)
        return tuple(int(h[i:i+2],16) for i in (0,2,4)) + (int(h[6:8],16)/255 if len(h)==8 else 1,)
    v = [x for x in re.split(r'[\s,/]+', s[s.index('(')+1:-1].strip()) if x]
    a = num(v[3],1) if len(v) > 3 else 1
    if s.startswith('rgb'): return (num(v[0],255),num(v[1],255),num(v[2],255),a)
    L,C,H = num(v[0],1), float(v[1]), math.radians(float(v[2]))
    A,B = C*math.cos(H), C*math.sin(H)
    l = (L+.3963377774*A+.2158037573*B)**3
    m = (L-.1055613458*A-.0638541728*B)**3
    q = (L-.0894841775*A-1.2914855480*B)**3
    lin = (4.0767416621*l-3.3077115913*m+.2309699292*q,
           -1.2684380046*l+2.6097574011*m-.3413193965*q,
           -.0041960863*l-.7034186147*m+1.7076147010*q)
    def gam(x):
        x = min(max(x,0),1)
        return 255*(12.92*x if x <= .0031308 else 1.055*x**(1/2.4)-.055)
    return (gam(lin[0]),gam(lin[1]),gam(lin[2]),a)

DECL = re.compile(r'(?<![\w-])(--[\w-]+|[a-z-]+)(\s*:\s*)([^;{}]+)(?=[;}])')
def theme_decl(m):
    prop, sep, value = m.group(1), m.group(2), m.group(3)
    if prop.startswith('--'):
        if 'shadow' in prop or 'glow' in prop: prop2 = 'box-shadow'
        elif re.search(r'text|ink|muted|-fg', prop): prop2 = 'color'
        else: prop2 = 'background'
    else: prop2 = prop
    if not COLOR.search(value) or 'url(' in value: return m.group(0)
    if prop2.startswith(('mask','-webkit-mask')): return m.group(0)
    return prop + sep + COLOR.sub(lambda c: fmt(recolor(*parse(c.group(0)), prop2)), value)

css = [f for f in files('ui/src','ui/packages') if f.endswith('.css')]
for f in css:
    p = pathlib.Path(f); t = p.read_text(encoding='utf-8')
    n = DECL.sub(theme_decl, t).replace('color-scheme: dark','color-scheme: light').replace('color-scheme:dark','color-scheme:light')
    if n != t: p.write_text(n, encoding='utf-8')

# Canonical tokens are chosen by hand.
TOKENS = {
 'canvas':'#fbf8f0','surface':'rgba(255,255,255,.82)','surface-raised':'rgba(255,253,247,.94)','surface-opaque':'#fffdf7',
 'text':'#2a2418','text-muted':'#6e6450','border':'rgba(150,115,25,.24)',
 'success':'#1f7a46','warning':'#8a5a00','danger':'#b3261e',
 'accent':'#a67c12','accent-strong':'#8a6508','accent-soft':'#7a5a10','secondary':'#b8912f','glow':'rgba(201,162,39,.30)'}
p = pathlib.Path('ui/packages/tokens/src/tokens.css'); t = p.read_text(encoding='utf-8')
for k,v in TOKENS.items():
    t, n = re.subn(r'(\n  --kira-%s: )[^;]+;'%k, lambda m: m.group(1)+v+';', t, count=1); assert n == 1, k
kira = '[data-kira-character="kira"] { ' + ' '.join('--kira-%s: %s;'%(k,TOKENS[k]) for k in ('accent','accent-strong','accent-soft','secondary','glow')) + ' }'
t, n = re.subn(r'\[data-kira-character="kira"\] \{[^}]*\}', kira, t, count=1); assert n == 1
p.write_text(t, encoding='utf-8')

# Readability fixes on top of the automatic recolour (last stylesheet wins).
q = pathlib.Path('ui/src/neon-lilac.css')
q.write_text(q.read_text(encoding='utf-8') + """
/* White and gold: ink on gold buttons, deep gold for brand and icons. */
:root:not([data-kira-contrast="high"]) .kira-app :is(.nav.kira-side>button.selected,.kira-glass-button--accent,.kira-glass-tabs button[aria-selected="true"],.kira-glass-segmented button[aria-pressed="true"],.kira-send-button:not(.is-stop)),
:root:not([data-kira-contrast="high"]) .kira-app :is(.nav.kira-side>button.selected,.kira-glass-button--accent) *{color:#1f1803 !important;text-shadow:none !important}
:root:not([data-kira-contrast="high"]) .kira-app .nav.kira-side>button.selected{background:#d4af37 !important;border-color:#b8912f !important}
:root:not([data-kira-contrast="high"]) .kira-app .kira-side-brand strong,
:root:not([data-kira-contrast="high"]) .kira-app .kira-side-brand strong *,
:root:not([data-kira-contrast="high"]) .kira-app .nav.kira-side>button:not(.selected) .kira-icon{color:#8a6508 !important;text-shadow:none !important;filter:none !important}
""", encoding='utf-8')

# Gold icon: keep the drawing, turn its hues to gold.
try:
    from PIL import Image
except ImportError:
    subprocess.run(['pip','install','--quiet','--break-system-packages','pillow'],check=True); from PIL import Image
def gold(img):
    img = img.convert('RGBA'); px = img.load()
    for y in range(img.height):
        for x in range(img.width):
            r,g,b,a = px[x,y]
            h,l,sat = colorsys.rgb_to_hls(r/255,g/255,b/255)
            if a and (max(r,g,b)-min(r,g,b)) > 25 and 170 <= h*360 <= 350:
                nr,ng,nb = colorsys.hls_to_rgb(GOLD_H,l,min(sat,.75))
                px[x,y] = (round(nr*255),round(ng*255),round(nb*255),a)
    return img
png = gold(Image.open('assets/kira_icon.png')); png.save('assets/kira_icon.png')
png.save('assets/kira_icon.ico', sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])

a = pathlib.Path('ui/public/avatars/kira.jpg')
gold(Image.open(a)).convert('RGB').save(a, quality=92)
t = pathlib.Path('PROJECT_TRACKER.md'); s = t.read_text(encoding='utf-8')
s = s.replace('«Avan / آوان»', '«AOne / ای\u200cوان» (نام‌های تجاری: A1 و Avan)')
t.write_text(s, encoding='utf-8')

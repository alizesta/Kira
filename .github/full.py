import re, subprocess, pathlib, os, sys
# Names that existing installs, data, keys or user configuration depend on stay as they are.
KEEP = ['kira_memory','kira_mcp.json','kira_brain_state','kira.emotion.json','kira.emotion.sqlite','kira-secret-backup','kira-pa-v','kira-qwen',
        'KIRA_GOOGLE_','KIRA_DATA_DIR','KIRA_MCP_','KIRA_UPDATE_SHUTDOWN','ProjectKira','Project KIRA','Kira Attachments',
        "join(\"Kira\")",'/Kira/','alizesta/Kira','Kira.git','com.kira','com/kira','/Local/Kira','Roaming/Kira','E:/KiraData',
        "LOCALAPPDATA 'Kira'","APPDATA 'Kira'",'D:\\a\\Kira']
RULES = [(r'@kira/', '@aone/'), (r'@kira\\/', r'@aone\\/'), (r'\bkira/ui_bridge', 'aone/ui_bridge'),
         (r'KIRA_', 'AONE_'), (r'(?<=_)KIRA(?![A-Za-z])', 'AONE'), (r'\bKIRA\b(?![ /\\])', 'AONE'),
         (r'kira(?=[_-])', 'aone'), (r'(?<=_)kira(?![a-z])', 'aone'), (r'(?<![A-Za-z])kira(?=[A-Z])', 'aone'),
         (r'\bkira(?=\.(?:console|crash|diagnostics|provider|runtime|startup|telemetry|windows|vision)\b)', 'aone'), (r'Kira', 'AOne')]
RULES = [(re.compile(a), b) for a, b in RULES]
KEEPRE = re.compile('|'.join(map(re.escape, KEEP)))
def conv(s):
    held = []
    def hold(m):
        held.append(m.group(0)); return '\x01%d\x01' % (len(held)-1)
    s = KEEPRE.sub(hold, s)
    for r, b in RULES: s = r.sub(b, s)
    return re.sub('\x01(\\d+)\x01', lambda m: held[int(m.group(1))], s)

SKIP = ('.github/', 'android/', 'docs/', 'ui/public/', 'PROJECT_TRACKER.md', 'Bugsbunny.md')
files = subprocess.check_output(['git','ls-files','-z']).decode().split('\0')[:-1]
files = [f for f in files if not f.startswith(SKIP)]
for f in files:
    p = pathlib.Path(f)
    if p.is_symlink(): continue
    raw = p.read_bytes()
    if b'\0' in raw: continue
    try: t = raw.decode('utf-8')
    except UnicodeDecodeError: continue
    n = conv(t)
    if n != t: p.write_bytes(n.encode('utf-8'))

def newpath(f):
    parts = f.split('/')
    return '/'.join('aone' if x == 'kira' else re.sub(r'KIRA', 'AONE', re.sub('Kira', 'AOne', re.sub('kira', 'aone', x))) for x in parts)
for f in files:
    n = newpath(f)
    if n != f and not any(k in f for k in ('kira_mcp','kira_memory')):
        os.makedirs(os.path.dirname(n) or '.', exist_ok=True)
        subprocess.run(['git','mv','-f',f,n], check=True)
# Lockfiles list local crates in name order, so let cargo rewrite them.
for m in ['rust/Cargo.toml','ui/src-tauri/Cargo.toml']:
    subprocess.run(['cargo','metadata','--format-version','1','--manifest-path',m], check=True, stdout=subprocess.DEVNULL)

# The new name must also be recognised where the user types it.
p = pathlib.Path('rust/aone_chat/src/route.rs'); t = p.read_text(encoding='utf-8')
assert '"how are you", ' in t
p.write_text(t.replace('"how are you", ', '"how are you", "aone", "hello aone", "hi aone", ', 1), encoding='utf-8')

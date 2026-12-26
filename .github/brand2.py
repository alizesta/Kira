import re, pathlib
NAME = re.compile(r'(?<![A-Za-z0-9_\-./\\])Kira(?![A-Za-z0-9_]|[-./\\:][A-Za-z0-9_])')
KEEP = ('Kira Attachments', "'Kira')", 'Join-Path')
for f in ['build_kira.bat','install.bat','rollback.bat','start_kira.bat','start_kira.vbs','update_kira.bat',
          'scripts/request-kira-shutdown.ps1','scripts/migrate-legacy-keys.ps1','scripts/reset-routes-once.ps1',
          'ui-spike/Measure-WindowsHost.ps1','LICENSE','README.md']:
    p = pathlib.Path(f)
    lines = p.read_bytes().decode('utf-8').split('\n')
    p.write_bytes('\n'.join(l if any(k in l for k in KEEP) else NAME.sub('AOne', l) for l in lines).encode('utf-8'))
q = pathlib.Path('ui/src/neon-lilac.css')
q.write_text(q.read_text(encoding='utf-8') + """
/* Deeper gold for headings and notices so they stay readable on ivory. */
:root:not([data-kira-contrast="high"]) .kira-app :is(.kira-settings,.kira-help) :is(h2,h3,h4,p[role="status"]){color:#6e5206}
""", encoding='utf-8')

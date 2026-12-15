import sys
p = 'PROJECT_TRACKER.md'
s = open(p, encoding='utf-8').read()
start = s.index('**Executed on Linux:** `-p kira-app` 292 pass')
end = s.index('**Remaining:** typed Host command facade', start)
new = ('**Executed on Linux at 08b3427 (after the adapters moved):** `-p kira-app` 292 pass; `-p kira-host` lib 103, '
       '`--test settings` 6, `bootstrap` 19, `hostd` 1, `device` 15, `chat` 13 pass. Not executed: Windows, the full workspace '
       '(`ort-sys` needs a network download) and `app_domain_parity` at this tip. ')
open(p, 'w', encoding='utf-8', newline='\n').write(s[:start] + new + s[end:])
print('fixed')

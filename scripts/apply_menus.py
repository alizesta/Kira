from pathlib import Path
def edit(p, a, b):
    p = Path(p); s = p.read_text(encoding="utf-8")
    assert s.count(a) == 1, (p, a[:60])
    p.write_text(s.replace(a, b), encoding="utf-8", newline="\n")
T = "ui/packages/settings/src/KeysPanel.tsx"; C = "ui/packages/settings/src/keys.css"
edit(T, '  pencil: "M17 3a2.8 2.8 0 0 1 4 4L7.5 20.5 2 22l1.5-5.5Z"\n',
'''  pencil: "M17 3a2.8 2.8 0 0 1 4 4L7.5 20.5 2 22l1.5-5.5Z",
  key: "m21 2-9.6 9.6M15.5 7.5l3 3L22 7l-3-3M7.5 14a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9Z",
  flask: "M10 2v7.5a2 2 0 0 1-.2.9L4.7 20.5a1 1 0 0 0 .9 1.5h12.8a1 1 0 0 0 .9-1.5L14.2 10.4a2 2 0 0 1-.2-.9V2M8.5 2h7M7 16h10",
  sparkles: "M9.9 15.5A2 2 0 0 0 8.5 14.1l-6.1-1.6a.5.5 0 0 1 0-1l6.1-1.6A2 2 0 0 0 9.9 8.5l1.6-6.1a.5.5 0 0 1 1 0l1.6 6.1a2 2 0 0 0 1.4 1.4l6.1 1.6a.5.5 0 0 1 0 1l-6.1 1.6a2 2 0 0 0-1.4 1.4l-1.6 6.1a.5.5 0 0 1-1 0Z",
  external: "M15 3h6v6M10 14 21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6",
  layers: "m12 2 10 5-10 5L2 7l10-5ZM2 17l10 5 10-5M2 12l10 5 10-5",
  copy: "M9 9h11a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H10a1 1 0 0 1-1-1V9ZM5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1",
  link: "M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7",
  filter: "M3 6h18M7 12h10M10 18h4",
  refresh: "M3 12a9 9 0 0 1 9-9 9.8 9.8 0 0 1 6.7 2.7L21 8M21 3v5h-5M21 12a9 9 0 0 1-9 9 9.8 9.8 0 0 1-6.7-2.7L3 16M8 16H3v5",
  trash: "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"
''')
edit(T, '  const [adding, setAdding] = useState(false);\n', '  const [adding, setAdding] = useState(false);\n  const [menu, setMenu] = useState(false);\n')
edit(T, '  const toggle = async (key: string) => {', '''  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(false);
    const esc = (event: KeyboardEvent) => { if (event.key === "Escape") close(); };
    window.addEventListener("click", close);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("click", close); window.removeEventListener("keydown", esc); };
  }, [menu]);

  const toggle = async (key: string) => {''')
edit(T, 'expanded: boolean, onExpand: () => void, onMore: () => void) =>',
        'expanded: boolean, onExpand: () => void, onMore: (event: ReactMouseEvent) => void, menuNode?: ReactNode) =>')
edit(T, 'type ChangeEvent, type ReactNode }', 'type ChangeEvent, type MouseEvent as ReactMouseEvent, type ReactNode }')
edit(T, '''      <button type="button" className="kk-icon" aria-label={`${name} options`} onClick={onMore}><Icon name="more" /></button>''',
'''      <span className="kk-menu-wrap">
        <button type="button" className="kk-icon" aria-label={`${name} options`} aria-haspopup="menu"
          onClick={event => { event.stopPropagation(); onMore(event); }}><Icon name="more" /></button>
        {menuNode}
      </span>''')
edit(T, '''            <span className={`kk-state is-${tone}`}>{summary}</span>, open, () => setOpen(v => !v), replace)}''',
'''            <span className={`kk-state is-${tone}`}>{summary}</span>, open, () => setOpen(v => !v), () => setMenu(v => !v),
            menu && <div className="kk-menu" role="menu" onClick={event => event.stopPropagation()}>
              <button type="button" role="menuitem" onClick={() => { setMenu(false); replace(); }}>
                Add another API key<Icon name="key" size={14} /></button>
              <button type="button" role="menuitem" onClick={() => { setMenu(false); void test(); }}>
                Test models<Icon name="flask" size={14} /></button>
              <button type="button" role="menuitem" aria-disabled="true" title="Not available yet">
                Add Custom Model<Icon name="sparkles" size={14} /></button>
              <a role="menuitem" href="https://aistudio.google.com/app/apikey" target="_blank" rel="noopener noreferrer"
                onClick={() => setMenu(false)}>Get API key<Icon name="external" size={14} /></a>
              <button type="button" role="menuitem" aria-disabled="true" title="Not available yet">Route via proxy</button>
            </div>)}''')
edit(T, '''              <code>{hasKey ? "••••••••" : "no key"}</code>
              <span className="kk-muted">Google / Gemini</span>
              <span className="kk-muted">{issue ? "invalid" : paused ? "paused" : healthy ? "healthy" : ""}</span>
              <span className="kk-time">{check?.time}</span>
              <button type="button" className="kk-icon kk-hover" aria-label="Replace key" onClick={replace}>
                <Icon name="pencil" size={12} />
              </button>''',
'''              <code>{hasKey ? "••••••••" : "no key"}</code>
              <button type="button" className="kk-edit" onClick={replace}>Edit key</button>
              {paused ? <span className="kk-pill is-paused">Paused by free limits</span>
                : <span className="kk-muted">{issue ? "invalid" : healthy ? "healthy" : ""}</span>}
              <span className="kk-time">{check?.time}</span>
              <div className="kk-tools">
                <button type="button" aria-label="Edit key" onClick={replace}><Icon name="pencil" size={12} /></button>
                {(["layers", "copy", "link", "filter"] as const).map(name =>
                  <button type="button" key={name} aria-disabled="true" title="Not available yet" aria-label={name}>
                    <Icon name={name} size={12} /></button>)}
                <button type="button" data-tip="Check now" aria-label="Check now" disabled={busy} onClick={() => void test()}>
                  <Icon name="refresh" size={12} /></button>
                <button type="button" aria-disabled="true" title="Not available yet" aria-label="Delete"><Icon name="trash" size={12} /></button>
              </div>''')
edit(C, '.kk-card { border: 1px solid var(--kk-line); border-radius: 1rem; background: var(--kk-card); margin-top: -1rem; overflow: hidden; }',
        '.kk-card { border: 1px solid var(--kk-line); border-radius: 1rem; background: var(--kk-card); margin-top: -1rem; }')
edit(C, '.kk-time { margin-left: auto; margin-right: 8rem; font-size: 11px; color: var(--kk-muted); }\n.kkeys .kk-hover { opacity: 0; position: absolute; right: 0; }\n.kk-key { position: relative; }\n.kkeys .kk-key .kk-hover { right: 1rem; }\n.kk-key:hover .kk-hover, .kk-hover:focus-visible { opacity: 1; }\n',
'''.kk-time { margin-left: auto; font-size: 11px; color: var(--kk-muted); }
.kkeys .kk-edit { font-size: .75rem; color: var(--kk-muted); }
.kkeys .kk-edit:hover { color: var(--kk-fg); text-decoration: underline; text-underline-offset: 2px; }
.kk-pill { display: inline-flex; align-items: center; padding: .125rem .5rem; border-radius: 1rem; font-size: 11px; font-weight: 500; }
.kk-pill.is-paused { background: oklch(0.83 0.19 84 / 15%); color: oklch(0.88 0.16 92); }
.kk-tools { display: flex; align-items: center; gap: .125rem; opacity: 0; transition: opacity .15s; }
.kk-key:hover .kk-tools, .kk-tools:focus-within { opacity: 1; }
.kkeys .kk-tools button { position: relative; display: grid; place-items: center; width: 1.5rem; height: 1.5rem; border-radius: .375rem; color: var(--kk-muted); }
.kkeys .kk-tools button:hover { background: oklch(0.22 0 0); color: var(--kk-fg); }
.kkeys .kk-tools button[aria-disabled="true"] { opacity: .45; }
.kkeys [data-tip]:hover::after { content: attr(data-tip); position: absolute; z-index: 5; bottom: calc(100% + 8px); right: 0; padding: .375rem .75rem; border-radius: .5rem; background: oklch(0.96 0 0); color: oklch(0.18 0 0); font-size: .875rem; white-space: nowrap; }
.kk-menu-wrap { position: relative; }
.kk-menu { position: absolute; z-index: 20; top: calc(100% + 4px); right: 0; width: 13rem; padding: .25rem; border: 1px solid var(--kk-line); border-radius: .75rem; background: var(--kk-card); box-shadow: 0 8px 24px oklch(0 0 0 / 40%); }
.kkeys .kk-menu button, .kkeys .kk-menu a { display: flex; align-items: center; justify-content: space-between; gap: .5rem; width: 100%; padding: .375rem .5rem; border-radius: .5rem; font-size: .875rem; color: var(--kk-fg); text-decoration: none; text-align: left; }
.kkeys .kk-menu button:hover, .kkeys .kk-menu a:hover { background: oklch(0.24 0 0); }
.kkeys .kk-menu [aria-disabled="true"] { opacity: .5; cursor: default; }
''')
p = Path("PROJECT_TRACKER.md"); lines = p.read_text(encoding="utf-8").split("\n")
i = next(n for n, l in enumerate(lines) if "**OPT-068 " in l)
lines[i] += (" Claude 3, 2026-12-18: added the provider options menu and the key-row action toolbar from the owner's screenshots. "
             "Working: Add another API key (replaces the single Google key), Test models and Check now (connection test), Edit key, Get API key. "
             "Shown but disabled until Kira supports them: Add Custom Model, Route via proxy, key models, copy, link, filter, delete.")
p.write_text("\n".join(lines), encoding="utf-8", newline="\n")

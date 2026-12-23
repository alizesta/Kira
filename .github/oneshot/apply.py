def sub(p, old, new, n=1):
    s = open(p, encoding="utf-8").read()
    assert s.count(old) == n, (p, old, s.count(old))
    open(p, "w", encoding="utf-8").write(s.replace(old, new))

C = "ui/src/chat/ChatWorkspace.jsx"
sub(C, '  const isBusy = busy || activityActive;\n', '''  const isBusy = busy || activityActive;
  // Messages typed while a reply is still running; sent one by one afterwards.
  const [queue, setQueue] = useState([]);
  const cancelWantedRef = useRef(false);
  const lastSentRef = useRef("");
''')
s = open(C, encoding="utf-8").read()
a = s.index('  const submit = async event => {'); b = s.index('  const refreshLive = useCallback', a)
f = s[a:b]
def inner(old, new, n=1):
    global f
    assert f.count(old) == n, ("submit", old, f.count(old))
    f = f.replace(old, new)
inner('''  const submit = async event => {
    event?.preventDefault?.();
    const messageText = draft.trim();
    if ((!messageText && attachments.length === 0) || isBusy || attachmentBusy || !activeCharacterRef.current || !activeSessionRef.current) return;
''', '''  const submit = async (event, queuedText) => {
    event?.preventDefault?.();
    const fromQueue = typeof queuedText === "string";
    const messageText = (fromQueue ? queuedText : draft).trim();
    const files = fromQueue ? [] : attachments;
    if ((!messageText && files.length === 0) || !activeCharacterRef.current || !activeSessionRef.current) return;
    if (isBusy) {
      if (!messageText || files.length || messageText.startsWith("/")) {
        setStatusMessage(fa ? "هنگام پاسخ فقط پیام متنی در صف می‌رود." : "Only plain text can be queued while a reply is running.");
        return;
      }
      setQueue(current => [...current, {
        id: nextLocalId("queued"), text: messageText,
        characterId: activeCharacterRef.current, conversationId: activeConversationRef.current
      }]);
      setDraft("");
      return;
    }
    if (attachmentBusy) return;
    cancelWantedRef.current = false;
    lastSentRef.current = messageText;
''')
inner('      if (attachments.length) {\n        setError(', '      if (files.length) {\n        setError(')
inner('replacementTurnId = pendingEditTurn\n', 'replacementTurnId = !fromQueue && pendingEditTurn\n')
inner('const submittedAttachments = attachments.map(', 'const submittedAttachments = files.map(')
inner('attachmentCount: attachments.length, attachments: attachments.map(', 'attachmentCount: files.length, attachments: files.map(')
inner('      setDraft("");\n      streamGenerationRef.current += 1;', '      if (!fromQueue) setDraft("");\n      streamGenerationRef.current += 1;')
inner('      setAttachments([]);\n      setPendingEditTurn(null);\n', '      if (!fromQueue) {\n        setAttachments([]);\n        setPendingEditTurn(null);\n      }\n')
inner('      setDraft(messageText);\n', '      setDraft(current => current || messageText);\n')
open(C, "w", encoding="utf-8").write(s[:a] + f + s[b:])

sub(C, '''      const id = activeRequestId || requestIdRef.current;
      if (!id) return;
      await call("chat.cancel_request"''', '''      const id = activeRequestId || requestIdRef.current;
      if (!id) {
        // Still thinking: the request id is not known yet, so cancel as soon as it arrives.
        cancelWantedRef.current = true;
        setStatusMessage(fa ? "در حال توقف..." : "Stopping...");
        return;
      }
      if (!queue.length) setDraft(current => current || lastSentRef.current);
      await call("chat.cancel_request"''')
sub(C, '  const selectedConversation = id =>', '''  const submitRef = useRef(submit);
  submitRef.current = submit;
  const cancelRef = useRef(cancel);
  cancelRef.current = cancel;
  useEffect(() => {
    if (!activeRequestId || !cancelWantedRef.current) return;
    cancelWantedRef.current = false;
    void cancelRef.current();
  }, [activeRequestId]);
  useEffect(() => {
    if (isBusy || loading) return;
    const next = queue.find(item => item.conversationId === activeConversationRef.current
      && item.characterId === activeCharacterRef.current);
    if (!next) return;
    setQueue(current => current.filter(item => item.id !== next.id));
    void submitRef.current(null, next.text);
  }, [isBusy, loading, queue, activeConversationId]);

  const selectedConversation = id =>''')
sub(C, '        if (stream.request_id && requestIdRef.current && stream.request_id !== requestIdRef.current) return;\n', '''        if (stream.request_id && requestIdRef.current && stream.request_id !== requestIdRef.current) return;
        if (stream.request_id && !requestIdRef.current && !stream.done) {
          requestIdRef.current = stream.request_id;
          setActiveRequestId(stream.request_id);
        }
''')
sub(C, '          <form className="kira-composer" onSubmit={submit}\n', '''          {queue.some(item => item.conversationId === activeConversationId) && <div className="kira-queue" aria-label={fa ? "صف پیام" : "Message queue"}>
            {queue.filter(item => item.conversationId === activeConversationId).map((item, index) => <div className="kira-queue__item" key={item.id}>
              <b>{index + 1}</b><span dir="auto">{item.text}</span>
              <button type="button" title={fa ? "حذف از صف" : "Remove from queue"} aria-label={fa ? "حذف از صف" : "Remove from queue"}
                onClick={() => setQueue(current => current.filter(row => row.id !== item.id))}>×</button>
            </div>)}
          </div>}
          <form className="kira-composer" onSubmit={submit}
''')
sub(C, 'value={draft} rows={1} disabled={!bridgeReady || loading || isBusy}', 'value={draft} rows={1} disabled={!bridgeReady || loading}')
sub(C, '''            {isBusy ? <button className="kira-send-button is-stop" type="button" onClick={cancel} title={text.stop} aria-label={text.stop}><Icon name="stop" /></button> :
              <button className="kira-send-button" type="submit" disabled={(!draft.trim() && attachments.length === 0) || !bridgeReady || loading || busy || attachmentBusy} title={text.send} aria-label={text.send}><Icon name="send" /></button>}
''', '''            {isBusy && <button className="kira-send-button is-stop" type="button" onClick={cancel} title={text.stop} aria-label={text.stop}><Icon name="stop" /></button>}
            {(!isBusy || draft.trim()) && <button className="kira-send-button" type="submit" disabled={(!draft.trim() && attachments.length === 0) || !bridgeReady || loading || attachmentBusy} title={text.send} aria-label={text.send}><Icon name="send" /></button>}
''')
open("ui/src/chat.css", "a", encoding="utf-8").write('''
/* Queued messages waiting for the running reply to finish. */
.kira-queue { display: flex; flex-direction: column; gap: 6px; max-height: 132px; overflow-y: auto; margin: 0 8px 8px; }
.kira-queue__item { display: flex; align-items: center; gap: 10px; padding: 6px 12px; border-radius: 12px; border: 1px dashed rgba(160, 130, 255, .45); background: rgba(120, 90, 220, .14); }
.kira-queue__item b { opacity: .6; font-size: .8rem; }
.kira-queue__item span { flex: 1; min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.kira-queue__item button { border: 0; background: transparent; color: inherit; cursor: pointer; font-size: 1.1rem; }
''')

# Settings tab for the keyboard shortcuts added earlier.
sub('ui/src/pages/SettingsPage.jsx', '"skills", "voice", "help"]', '"skills", "voice", "shortcuts", "help"]')
P = "ui/packages/settings/src/index.tsx"
sub(P, '  { id: "help", en: "Help / About"', '  { id: "shortcuts" as SettingGroup, en: "Shortcuts", fa: "کلیدهای میانبر" },\n  { id: "help", en: "Help / About"')
sub(P, '    {group === "help" ? <>', '    {(group as string) === "shortcuts" ? <GlassPanel className="kira-settings__panel">\n      <h2>{fa ? "کلیدهای میانبر" : "Keyboard shortcuts"}</h2>\n      <ShortcutsPanel fa={fa} />\n    </GlassPanel> : group === "help" ? <>')
sub(P, '\nexport type SettingGroup', '\nimport { ShortcutsPanel } from "./ShortcutsPanel";\nexport type SettingGroup')

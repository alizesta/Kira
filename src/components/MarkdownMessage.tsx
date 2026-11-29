import { useState } from "react";
import { Check, Copy } from "lucide-react";

function isRtlText(text: string): boolean {
  const persianChars = (text.match(/[\u0600-\u06FF]/g) || []).length;
  const latinChars = (text.match(/[A-Za-z]/g) || []).length;
  return persianChars > latinChars * 0.4;
}

function renderInline(text: string): React.ReactNode[] {
  const tokens = text.split(/(`[^`]+`|\*\*[^*]+\*\*|\*[^*]+\*|https?:\/\/[^\s)]+)/g);
  return tokens.map((part, idx) => {
    if (part.startsWith("`") && part.endsWith("`") && part.length > 2) {
      return (
        <code
          key={idx}
          dir="ltr"
          className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-[0.86em] text-[#A6F7FF]"
        >
          {part.slice(1, -1)}
        </code>
      );
    }
    if (part.startsWith("**") && part.endsWith("**") && part.length > 4) {
      return (
        <strong key={idx} className="font-semibold text-white">
          {part.slice(2, -2)}
        </strong>
      );
    }
    if (part.startsWith("*") && part.endsWith("*") && part.length > 2) {
      return (
        <em key={idx} className="italic text-[#D9D0FF]">
          {part.slice(1, -1)}
        </em>
      );
    }
    if (/^https?:\/\//.test(part)) {
      return (
        <a
          key={idx}
          href={part}
          target="_blank"
          rel="noreferrer"
          className="underline decoration-dotted underline-offset-2 text-[#58D9FF] hover:text-white"
        >
          {part}
        </a>
      );
    }
    return <span key={idx}>{part}</span>;
  });
}

function CodeBlock({ lang, code }: { lang: string; code: string }) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    navigator.clipboard.writeText(code);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };
  return (
    <div dir="ltr" className="my-2.5 overflow-hidden rounded-xl border border-white/15 bg-[#090718]/90">
      <div className="flex items-center justify-between border-b border-white/10 bg-white/5 px-3 py-1.5 text-xs text-[#B9A3F5]">
        <span className="font-mono">{lang || "code"}</span>
        <button
          type="button"
          onClick={copy}
          className="flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] hover:bg-white/10 hover:text-white transition"
        >
          {copied ? <Check className="h-3 w-3 text-[#35D07F]" /> : <Copy className="h-3 w-3" />}
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <pre className="overflow-x-auto p-3 text-xs leading-relaxed text-[#EAF2FF] font-mono">
        <code>{code}</code>
      </pre>
    </div>
  );
}

export function MarkdownMessage({ content }: { content: string }) {
  const segments: Array<{ kind: "text" | "code"; lang?: string; body: string }> = [];
  const codeRx = /```([a-zA-Z0-9_+-]*)\n([\s\S]*?)```/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;

  while ((match = codeRx.exec(content)) !== null) {
    if (match.index > lastIndex) {
      segments.push({ kind: "text", body: content.slice(lastIndex, match.index) });
    }
    segments.push({ kind: "code", lang: match[1], body: match[2].replace(/\n$/, "") });
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < content.length) {
    segments.push({ kind: "text", body: content.slice(lastIndex) });
  }

  return (
    <div className="space-y-1.5 text-[13.5px] leading-relaxed break-words">
      {segments.map((seg, i) => {
        if (seg.kind === "code") {
          return <CodeBlock key={i} lang={seg.lang || ""} code={seg.body} />;
        }
        const paragraphs = seg.body.split(/\n{2,}/);
        return paragraphs.map((p, j) => {
          const trimmed = p.trim();
          if (!trimmed) return null;
          const rtl = isRtlText(trimmed);
          const lines = trimmed.split("\n");
          return (
            <div key={`${i}-${j}`} dir={rtl ? "rtl" : "ltr"} className={rtl ? "text-right" : "text-left"}>
              {lines.map((line, k) => {
                const bullet = /^\s*[-*•]\s+(.*)$/.exec(line);
                if (bullet) {
                  return (
                    <div key={k} className="flex gap-2 ps-1">
                      <span className="opacity-70">•</span>
                      <span>{renderInline(bullet[1])}</span>
                    </div>
                  );
                }
                return (
                  <p key={k} className={k > 0 ? "mt-1" : ""}>
                    {renderInline(line)}
                  </p>
                );
              })}
            </div>
          );
        });
      })}
    </div>
  );
}

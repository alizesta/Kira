import { useState } from "react";
import { Plus, Trash2, X } from "lucide-react";
import type { CharacterProfile, MemoryItem, UiLang } from "../types/kira.ts";

interface Props {
  open: boolean;
  onClose: () => void;
  character: CharacterProfile;
  memories: MemoryItem[];
  onAdd: (item: Omit<MemoryItem, "id" | "createdAt">) => void;
  onDelete: (id: string) => void;
  lang: UiLang;
}

export function MemoriesModal({ open, onClose, character, memories, onAdd, onDelete, lang }: Props) {
  const [content, setContent] = useState("");
  const [sourceQuote, setSourceQuote] = useState("");
  const [category, setCategory] = useState<MemoryItem["category"]>("fact");
  const fa = lang === "fa";

  if (!open) return null;

  const charMemories = memories.filter((m) => m.characterId === character.id);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!content.trim()) return;
    onAdd({
      characterId: character.id,
      content: content.trim(),
      sourceQuote: sourceQuote.trim(),
      category,
    });
    setContent("");
    setSourceQuote("");
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
      <div
        className="flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border bg-[#0F0C22]/95 shadow-2xl"
        style={{ borderColor: `${character.theme.main}66` }}
      >
        <div className="flex items-center justify-between border-b border-white/10 px-5 py-4">
          <div>
            <h2 className="text-base font-bold text-white">
              {fa ? `خاطرات و حقایق ${character.name_fa}` : `${character.name}'s Evidence Memory`}
            </h2>
            <p className="text-xs text-[#A9B4D2]">
              {fa
                ? "نکات و علایقی که این شخصیت به خاطر می‌سپارد (جدا برای هر شخصیت)."
                : "Facts, preferences, and shared moments recalled in context (isolated per character)."}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-[#A9B4D2] hover:bg-white/10 hover:text-white"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="border-b border-white/10 bg-white/[0.02] p-4 space-y-2.5">
          <div className="flex flex-wrap gap-2">
            <select
              value={category}
              onChange={(e) => setCategory(e.target.value as MemoryItem["category"])}
              className="rounded-lg border border-white/20 bg-[#150F2E] px-2.5 py-2 text-xs text-white outline-none"
            >
              <option value="fact">{fa ? "حقیقت" : "Fact"}</option>
              <option value="preference">{fa ? "سلیقه" : "Preference"}</option>
              <option value="moment">{fa ? "خاطره" : "Shared Moment"}</option>
            </select>
            <input
              type="text"
              value={content}
              onChange={(e) => setContent(e.target.value)}
              placeholder={fa ? "مثلاً: کاربر چای سبز با لیمو دوست دارد..." : "e.g., User prefers dark roast coffee and TypeScript..."}
              className="flex-1 min-w-[200px] rounded-lg border border-white/20 bg-white/5 px-3 py-2 text-xs text-white placeholder:text-white/40 outline-none focus:border-[#35D9F2]"
            />
            <button
              type="submit"
              className="flex items-center gap-1 rounded-lg px-3.5 py-2 text-xs font-semibold text-white transition hover:brightness-110"
              style={{ background: character.theme.main }}
            >
              <Plus className="h-3.5 w-3.5" />
              {fa ? "افزودن" : "Add"}
            </button>
          </div>
          <input
            type="text"
            value={sourceQuote}
            onChange={(e) => setSourceQuote(e.target.value)}
            placeholder={fa ? "نقل‌قول منبع (اختیاری)..." : "Optional source quote..."}
            className="w-full rounded-lg border border-white/15 bg-white/5 px-3 py-1.5 text-[11px] text-[#D8D0ED] placeholder:text-white/30 outline-none"
          />
        </form>

        <div className="flex-1 overflow-y-auto p-4 space-y-2.5">
          {charMemories.length === 0 ? (
            <div className="py-10 text-center text-xs text-[#A9B4D2]">
              {fa ? "هنوز خاطره‌ای ثبت نشده است." : "No saved memories for this character yet."}
            </div>
          ) : (
            charMemories.map((mem) => (
              <div
                key={mem.id}
                className="flex items-start justify-between gap-3 rounded-xl border border-white/10 bg-white/[0.04] p-3"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span
                      className="rounded px-1.5 py-0.5 text-[10px] font-bold uppercase"
                      style={{ background: `${character.theme.main}33`, color: character.theme.name }}
                    >
                      {mem.category}
                    </span>
                    <span className="text-[11px] text-[#8E9BC4]">
                      {new Date(mem.createdAt).toLocaleDateString()}
                    </span>
                  </div>
                  <p className="mt-1 text-xs text-white">{mem.content}</p>
                  {mem.sourceQuote && (
                    <p className="mt-1 text-[11px] italic text-[#A9B4D2]">“{mem.sourceQuote}”</p>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => onDelete(mem.id)}
                  className="rounded-lg p-1.5 text-[#A9B4D2] hover:bg-rose-500/20 hover:text-rose-300"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}

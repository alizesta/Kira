import { Fragment } from "react";
import { SHORTCUTS } from "./shortcuts.js";
import "./shortcuts.css";

const SECTIONS = [
  { id: "nav", icon: "🧭", fa: "جابه‌جایی", en: "Navigation" },
  { id: "chat", icon: "💬", fa: "گفت‌وگو", en: "Chat" },
  { id: "fixed", icon: "⌨️", fa: "عمومی", en: "General" }
] as const;

export function ShortcutsPanel({ fa }: { fa: boolean }) {
  return <div className="kira-shortcuts">
    {SECTIONS.map(section => <section className="kira-shortcuts__card" key={section.id}>
      <h3><span aria-hidden="true">{section.icon}</span>{fa ? section.fa : section.en}</h3>
      <ul>
        {SHORTCUTS.filter(item => item.group === section.id).map(item => <li key={item.id}>
          <span>{fa ? item.fa : item.en}</span>
          <span className="kira-shortcuts__keys" dir="ltr">
            {item.keys.map((key, index) => <Fragment key={key}>{index > 0 && <i>+</i>}<kbd>{key}</kbd></Fragment>)}
          </span>
        </li>)}
      </ul>
    </section>)}
  </div>;
}

import React, { useCallback, useEffect, useState } from "react";
import { call } from "../bridge/call.js";
import { Icon } from "../components/Icon.jsx";
import { GlassButton, GlassField } from "@kira/glass";
import "./projects.css";

export default function ProjectsPage({ lang }) {
  const fa = lang === "fa";
  const [projects, setProjects] = useState([]);
  const [selectedId, setSelectedId] = useState(null);
  const [path, setPath] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [pickingFolder, setPickingFolder] = useState(false);
  const [error, setError] = useState("");

  const apply = useCallback(state => {
    setProjects(Array.isArray(state?.projects) ? state.projects : []);
    setSelectedId(state?.selected_id ?? null);
  }, []);

  const refresh = useCallback(async () => {
    try { apply(await call("project.list", {}, "kira")); setError(""); }
    catch (e) { setError(e.message); }
  }, [apply]);

  useEffect(() => { void refresh(); }, [refresh]);

  const run = async action => {
    setBusy(true);
    try { await action(); setError(""); await refresh(); }
    catch (e) { setError(e.message); }
    finally { setBusy(false); }
  };

  const chooseFolder = async () => {
    if (busy || pickingFolder) return;
    setPickingFolder(true);
    setError("");
    try {
      const choose = window.kiraShell?.chooseDirectory;
      if (typeof choose !== "function") throw new Error(fa ? "انتخاب‌گر پوشه در میزبان دسکتاپ در دسترس نیست." : "The native folder picker is unavailable.");
      const folder = await choose();
      if (typeof folder === "string" && folder.trim()) setPath(folder);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setPickingFolder(false);
    }
  };

  const add = event => {
    event.preventDefault();
    const folder = path.trim();
    if (!folder) return;
    void run(async () => {
      await call("project.add", name.trim() ? { path: folder, name: name.trim() } : { path: folder }, "kira");
      setPath(""); setName("");
    });
  };

  return <section className="kira-page kira-projects-page" dir={fa ? "rtl" : "ltr"}>
    <header className="kira-projects-header">
      <div>
        <h1><Icon name="projects" /> {fa ? "پروژه‌ها" : "Projects"}</h1>
        <p>{fa ? "پوشه‌هایی که کیرا اجازه دارد در آن‌ها کد بنویسد" : "Folders Kira is allowed to work in with Kode"}</p>
      </div>
      <span>{projects.length} {fa ? "پروژه" : "projects"}</span>
    </header>
    <form className="kira-projects-add" onSubmit={add}>
      <GlassField
        aria-label={fa ? "مسیر پوشه" : "Folder path"}
        value={path}
        disabled={busy || pickingFolder}
        dir="ltr"
        onChange={event => setPath(event.target.value)}
        placeholder={fa ? "مسیر پوشه، مثلاً C:\\Projects\\app" : "Folder path, e.g. C:\\Projects\\app"}
      />
      <GlassButton type="button" disabled={busy || pickingFolder} onClick={() => void chooseFolder()}>
        {fa ? "انتخاب پوشه" : "Browse folder"}
      </GlassButton>
      <GlassField aria-label={fa ? "نام (اختیاری)" : "Name (optional)"} value={name} disabled={busy || pickingFolder} maxLength={80}
        onChange={event => setName(event.target.value)} placeholder={fa ? "نام (اختیاری)" : "Name (optional)"} />
      <GlassButton tone="accent" type="submit" disabled={busy || pickingFolder || !path.trim()}><Icon name="plus" size={16} /> {fa ? "افزودن" : "Add"}</GlassButton>
    </form>
    {error && <p className="kira-projects-error" role="alert">{error}</p>}
    {projects.length === 0 ? <p className="kira-projects-empty">{fa ? "هنوز پروژه‌ای ثبت نشده است." : "No projects yet."}</p> :
      <ul className="kira-projects-list">
        {projects.map(project => <li key={project.id} data-selected={project.id === selectedId} data-missing={!project.exists}>
          <div>
            <strong>{project.name}</strong>
            <small dir="ltr">{project.path}</small>
            {!project.exists && <em>{fa ? "پوشه پیدا نشد" : "Folder not found"}</em>}
          </div>
          <div className="kira-projects-actions">
            <GlassButton type="button" tone={project.id === selectedId ? "accent" : undefined} disabled={busy || !project.exists || project.id === selectedId}
              onClick={() => void run(() => call("project.select", { project_id: project.id }, "kira"))}>
              {project.id === selectedId ? (fa ? "انتخاب‌شده" : "Selected") : (fa ? "انتخاب" : "Select")}
            </GlassButton>
            <GlassButton type="button" disabled={busy} aria-label={(fa ? "حذف " : "Remove ") + project.name}
              onClick={() => void run(() => call("project.remove", { project_id: project.id }, "kira"))}><Icon name="close" size={16} /></GlassButton>
          </div>
        </li>)}
      </ul>}
  </section>;
}

import { useMemo, useState } from "react";
import { Captions, Command, Film, MapPin, Search, TextSearch, X } from "lucide-react";
import { editorActions, executeEditorAction, locateTimelineItem, searchProject, type ProjectSearchResult } from "../lib/actions";
import type { OpenFrameProject } from "../types/project";

interface Props {
  project: OpenFrameProject;
  selectedItemIds: string[];
  playheadUs: number;
  onProject: (project: OpenFrameProject) => void;
  onSelectItem: (itemId: string) => void;
  onSeek: (timeUs: number) => void;
  onPanel: (panel: string) => void;
  onStatus: (message: string) => void;
  onClose: () => void;
}

export function CommandPalette({ project, selectedItemIds, playheadUs, onProject, onSelectItem, onSeek, onPanel, onStatus, onClose }: Props) {
  const [query, setQuery] = useState("");
  const needle = query.trim().toLocaleLowerCase();
  const actions = useMemo(() => editorActions.filter((action) => !needle || (action.title + " " + action.group + " " + action.keywords.join(" ")).toLocaleLowerCase().includes(needle)), [needle]);
  const results = useMemo(() => searchProject(project, query), [project, query]);

  function run(actionId: string) {
    try {
      const result = executeEditorAction({ id: actionId }, { project, selectedItemIds, playheadUs });
      if (result.project) onProject(result.project);
      if (result.selectedItemIds?.[0]) onSelectItem(result.selectedItemIds[0]);
      if (result.panel) onPanel(result.panel);
      onStatus(result.message); onClose();
    } catch (error) { onStatus(error instanceof Error ? error.message : String(error)); }
  }
  function openResult(result: ProjectSearchResult) {
    const item = locateTimelineItem(project, result.itemId);
    if (item) { onSelectItem(item.id); onSeek(result.kind === "transcript" ? item.startUs : result.timeUs ?? item.startUs); }
    else if (result.timeUs !== undefined) onSeek(result.timeUs);
    onStatus("Opened " + result.kind + ": " + result.title); onClose();
  }
  return <div className="command-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}><section className="command-palette" role="dialog" aria-label="OpenFrame command palette">
    <header><Search size={16} /><input autoFocus placeholder="Run an action or search this project…" value={query} onChange={(event) => setQuery(event.target.value)} onKeyDown={(event) => { if (event.key === "Escape") onClose(); if (event.key === "Enter" && actions[0]) run(actions[0].id); }} /><kbd>Ctrl K</kbd><button onClick={onClose}><X size={14} /></button></header>
    <div className="command-results">
      {!!actions.length && <div className="command-group"><strong>Actions</strong>{actions.map((action) => <button key={action.id} onClick={() => run(action.id)}><Command size={14} /><span><b>{action.title}</b><small>{action.group}</small></span>{action.shortcut && <kbd>{action.shortcut}</kbd>}</button>)}</div>}
      {!!results.length && <div className="command-group"><strong>Project search</strong>{results.map((result) => <button key={result.id} onClick={() => openResult(result)}>{result.kind === "asset" || result.kind === "clip" ? <Film size={14} /> : result.kind === "marker" ? <MapPin size={14} /> : result.kind === "caption" ? <Captions size={14} /> : <TextSearch size={14} />}<span><b>{result.title}</b><small>{result.detail}</small></span></button>)}</div>}
      {!actions.length && !results.length && <div className="command-empty"><Search size={22} /><strong>No matching action or local project content</strong></div>}
    </div>
  </section></div>;
}
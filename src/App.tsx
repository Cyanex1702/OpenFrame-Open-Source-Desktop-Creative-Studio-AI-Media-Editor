import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { DesignWorkspace } from "./components/DesignWorkspace";
import { Editor } from "./components/Editor";
import { Home } from "./components/Home";
import { useEffect, useRef, useState } from "react";
import { autosaveProject, getPluginStatus, saveProject } from "./lib/native";
import { restorePluginTheme, setPluginSnapshot } from "./lib/plugins";
import { useEditor } from "./store/editor-store";
import { TaskCenter } from "./components/TaskCenter";

export default function App() {
  const { present, open, dirty } = useEditor();
  const [autosaveError, setAutosaveError] = useState("");
  const [leaving, setLeaving] = useState<"home" | "close">();
  const [busy, setBusy] = useState(false);
  const [scale, setScale] = useState(() => localStorage.getItem("openframe.ui-scale") ?? "100");
  const [font, setFont] = useState(() => localStorage.getItem("openframe.ui-font") ?? "default");
  const pendingAutosave = useRef<Promise<void>>(Promise.resolve());
  const leaveDialog = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    document.documentElement.style.setProperty("--ui-scale", String(Number(scale) / 100));
    document.documentElement.dataset.uiFont = font;
    localStorage.setItem("openframe.ui-scale", scale);
    localStorage.setItem("openframe.ui-font", font);
  }, [scale, font]);
  useEffect(() => {
    void getPluginStatus().then((status) => { setPluginSnapshot(status); restorePluginTheme(status); });
  }, []);
  useEffect(() => {
    if (!present || !dirty || leaving) return;
    const timer = window.setTimeout(() => {
      pendingAutosave.current = pendingAutosave.current.then(() => autosaveProject(present)).then(
        () => setAutosaveError(""),
        (error: unknown) => setAutosaveError(String(error)),
      );
    }, 1500);
    return () => window.clearTimeout(timer);
  }, [present, dirty, leaving]);
  useEffect(() => {
    if (!present || !dirty) return;
    if (isTauri()) {
      let disposed = false;
      const subscription = getCurrentWindow().onCloseRequested((event) => {
        if (disposed) return;
        event.preventDefault();
        setLeaving("close");
      });
      return () => {
        disposed = true;
        void subscription.then((unlisten) => unlisten()).catch(console.error);
      };
    }
    const beforeUnload = (event: BeforeUnloadEvent) => {
      void autosaveProject(present).catch(console.error);
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", beforeUnload);
    return () => window.removeEventListener("beforeunload", beforeUnload);
  }, [present, dirty]);
  useEffect(() => {
    if (leaving && !leaveDialog.current?.open) leaveDialog.current?.showModal();
  }, [leaving]);

  async function finishLeave(save: boolean) {
    if (!present || !leaving || busy) return;
    setBusy(true);
    try {
      await pendingAutosave.current;
      if (save) {
        if (!await saveProject(present)) return;
      } else {
        await autosaveProject(present);
      }
      if (leaving === "close") await getCurrentWindow().destroy();
      else open(null);
      setAutosaveError("");
      setLeaving(undefined);
    } catch (error) {
      setAutosaveError(String(error));
    } finally {
      setBusy(false);
    }
  }
  const goHome = () => {
    if (dirty) setLeaving("home");
    else open(null);
  };
  const content = !present
    ? <Home onOpen={open} />
    : present.workspace === "design"
      ? <DesignWorkspace onHome={goHome} />
      : <Editor onHome={goHome} />;
  return <>
    {content}
    <TaskCenter />
    <details className="display-settings">
      <summary>Display options</summary>
      <label>UI scale <select value={scale} onChange={(event) => setScale(event.target.value)}>
        <option value="100">100%</option><option value="125">125%</option><option value="150">150%</option>
      </select></label>
      <label>Interface font <select value={font} onChange={(event) => setFont(event.target.value)}>
        <option value="default">System default</option><option value="atkinson">Atkinson Hyperlegible (if installed)</option>
      </select></label>
    </details>
    {autosaveError && <div className="autosave-alert" role="alert">Autosave failed: {autosaveError}</div>}
    {leaving && <dialog ref={leaveDialog} className="leave-dialog" aria-labelledby="leave-title" onCancel={(event) => {
      event.preventDefault();
      if (!busy) setLeaving(undefined);
    }}>
      <h2 id="leave-title">Save changes?</h2>
      <p>Save the project now, or keep a recovery draft to reopen later.</p>
      {autosaveError && <p role="alert">Save failed: {autosaveError}</p>}
      <div className="leave-actions">
        <button className="button ghost" disabled={busy} onClick={() => setLeaving(undefined)}>Cancel</button>
        <button className="button ghost" disabled={busy} onClick={() => void finishLeave(false)}>Keep recovery draft</button>
        <button className="button primary" disabled={busy} onClick={() => void finishLeave(true)}>Save</button>
      </div>
    </dialog>}
  </>;
}

import { useEffect, useState, useSyncExternalStore } from "react";
import { CheckCircle2, CircleX, LoaderCircle, ListTodo, RotateCcw, Trash2, X } from "lucide-react";
import { backgroundJobsSnapshot, cancelBackgroundJob, clearFinishedBackgroundJobs, retryBackgroundJob, runBackgroundTask, subscribeBackgroundJobs } from "../lib/jobs";
import { clearAnalysisCache, getAnalysisCacheStatus, type AnalysisCacheStatus } from "../lib/native";

export function TaskCenter() {
  const jobs = useSyncExternalStore(subscribeBackgroundJobs, backgroundJobsSnapshot);
  const [open, setOpen] = useState(false);
  const [cache, setCache] = useState<AnalysisCacheStatus>();
  useEffect(() => { if (open) void getAnalysisCacheStatus().then(setCache).catch(() => undefined); }, [open, jobs]);
  const active = jobs.filter((job) => job.state === "queued" || job.state === "running");
  return <>
    <button className={active.length ? "task-center-trigger busy" : "task-center-trigger"} onClick={() => setOpen((value) => !value)} aria-label="Background tasks" title="Background tasks">
      {active.length ? <LoaderCircle className="spin" size={17} /> : <ListTodo size={17} />}<span>{active.length || jobs.length}</span>
    </button>
    {open && <aside className="task-center" aria-label="Background task center">
      <header><div><strong>Background tasks</strong><small>Analysis, proxies, transcription, exports, and models keep the editor responsive.</small></div><button onClick={() => setOpen(false)} aria-label="Close tasks"><X size={15} /></button></header>
      <div className="task-list">{jobs.length ? jobs.map((job) => <article key={job.id} className={"task-row " + job.state}>
        <span className="task-state">{job.state === "completed" ? <CheckCircle2 size={15} /> : job.state === "failed" ? <CircleX size={15} /> : job.state === "cancelled" ? <X size={15} /> : <LoaderCircle className={job.state === "running" ? "spin" : ""} size={15} />}</span>
        <div><strong>{job.label}</strong><small>{job.error ?? job.detail ?? job.state}</small>{job.progress !== undefined && <progress max="1" value={job.progress} />}</div>
        {(job.state === "queued" || job.state === "running") && <button onClick={() => cancelBackgroundJob(job.id)}>Cancel</button>}
        {(job.state === "failed" || job.state === "cancelled") && job.canRetry && <button onClick={() => retryBackgroundJob(job.id)}><RotateCcw size={12} /> Retry</button>}
      </article>) : <div className="task-empty"><CheckCircle2 size={22} /><strong>No background work</strong><small>Completed and failed jobs will appear here.</small></div>}</div>
      <footer><span>{cache ? cache.entries + " cached analyses · " + formatBytes(cache.sizeBytes) : "Analysis cache"}</span><button onClick={() => void runBackgroundTask({ kind: "analysis", label: "Clear analysis cache", run: async () => clearAnalysisCache() }).then(setCache)}><Trash2 size={12} /> Clear cache</button>{!!jobs.some((job) => !["queued", "running"].includes(job.state)) && <button onClick={clearFinishedBackgroundJobs}>Clear finished</button>}</footer>
    </aside>}
  </>;
}
function formatBytes(value: number) { if (value < 1024) return value + " B"; if (value < 1024 * 1024) return (value / 1024).toFixed(1) + " KB"; return (value / 1024 / 1024).toFixed(1) + " MB"; }

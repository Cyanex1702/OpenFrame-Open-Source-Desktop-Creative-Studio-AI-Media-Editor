export type BackgroundJobKind = "analysis" | "proxy" | "transcription" | "export" | "model" | "media";
export type BackgroundJobState = "queued" | "running" | "completed" | "failed" | "cancelled";

export interface BackgroundJob {
  id: string;
  kind: BackgroundJobKind;
  label: string;
  detail?: string;
  progress?: number;
  state: BackgroundJobState;
  createdAt: number;
  startedAt?: number;
  finishedAt?: number;
  error?: string;
  canRetry: boolean;
  dedupeKey?: string;
}

export interface BackgroundTaskContext {
  id: string;
  signal: AbortSignal;
  report: (progress?: number, detail?: string) => void;
}

export interface BackgroundTask<T> {
  kind: BackgroundJobKind;
  label: string;
  detail?: string;
  dedupeKey?: string;
  run: (context: BackgroundTaskContext) => Promise<T>;
}

type StoredTask = BackgroundTask<unknown>;
const listeners = new Set<() => void>();
const controllers = new Map<string, AbortController>();
const runners = new Map<string, StoredTask>();
const promises = new Map<string, Promise<unknown>>();
let jobs: BackgroundJob[] = [];
let activeTasks = 0;
const waiting: Array<() => void> = [];

async function acquireSlot() {
  if (activeTasks < 2) { activeTasks++; return; }
  await new Promise<void>((resolve) => waiting.push(resolve));
}

function releaseSlot() {
  const next = waiting.shift();
  if (next) next();
  else activeTasks--;
}

function emit() { for (const listener of listeners) listener(); }
function update(id: string, patch: Partial<BackgroundJob>) {
  jobs = jobs.map((job) => job.id === id ? { ...job, ...patch } : job);
  emit();
}
function errorMessage(error: unknown) { return error instanceof Error ? error.message : String(error); }

export function subscribeBackgroundJobs(listener: () => void) { listeners.add(listener); return () => listeners.delete(listener); }
export function backgroundJobsSnapshot() { return jobs; }

export function runBackgroundTask<T>(task: BackgroundTask<T>): Promise<T> {
  const duplicate = task.dedupeKey && jobs.find((job) => job.dedupeKey === task.dedupeKey && (job.state === "queued" || job.state === "running"));
  if (duplicate) return promises.get(duplicate.id) as Promise<T>;

  const id = crypto.randomUUID();
  const controller = new AbortController();
  const job: BackgroundJob = {
    id, kind: task.kind, label: task.label, detail: task.detail, state: "queued",
    createdAt: Date.now(), canRetry: true, dedupeKey: task.dedupeKey,
  };
  jobs = [job, ...jobs].slice(0, 100);
  controllers.set(id, controller);
  runners.set(id, task as StoredTask);
  emit();

  const promise = Promise.resolve().then(async () => {
    await acquireSlot();
    try {
      controller.signal.throwIfAborted();
      update(id, { state: "running", startedAt: Date.now() });
      const value = await task.run({
        id,
        signal: controller.signal,
        report: (progress, detail) => update(id, {
          progress: progress === undefined ? undefined : Math.max(0, Math.min(1, progress)),
          detail,
        }),
      });
      if (controller.signal.aborted) throw new DOMException("Task cancelled", "AbortError");
      update(id, { state: "completed", progress: 1, finishedAt: Date.now(), detail: "Complete" });
      return value;
    } catch (error) {
      const cancelled = controller.signal.aborted || (error instanceof DOMException && error.name === "AbortError");
      update(id, { state: cancelled ? "cancelled" : "failed", finishedAt: Date.now(), error: cancelled ? undefined : errorMessage(error), detail: cancelled ? "Cancelled" : undefined });
      throw error;
    } finally {
      releaseSlot();
      controllers.delete(id);
      promises.delete(id);
    }
  });
  promises.set(id, promise);
  return promise;
}

export function cancelBackgroundJob(id: string) { controllers.get(id)?.abort(); }
export function retryBackgroundJob(id: string) {
  const task = runners.get(id);
  if (!task) return;
  jobs = jobs.filter((job) => job.id !== id);
  runners.delete(id);
  emit();
  void runBackgroundTask(task).catch(() => undefined);
}
export function clearFinishedBackgroundJobs() {
  const active = new Set(jobs.filter((job) => job.state === "queued" || job.state === "running").map((job) => job.id));
  jobs = jobs.filter((job) => active.has(job.id));
  for (const id of runners.keys()) if (!active.has(id)) runners.delete(id);
  emit();
}
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalPosition } from "@tauri-apps/api/window";
import { t, type Lang } from "./i18n";

// Standalone progress window for instant right-click actions
// (Compress to ZIP here / Extract Here). The main BoltArc window
// never appears for these; this window only shows when a job takes
// longer than ~800 ms. Fast jobs stay toast-only. Slow jobs end in a
// Done state here (auto-close countdown + Keep open), never stuck.

interface Progress {
  bytes_done: number;
  bytes_total: number;
  current_file: string;
  files_done: number;
  files_total: number;
  speed_bps: number;
  eta_secs: number | null;
  paused: boolean;
  elapsed_secs: number;
}

interface InstantState {
  phase: "running" | "done" | "error" | "password" | "collision";
  title: string;
  detail: string;
  output_path: string;
  final_bytes: number;
  ratio_percent: number | null;
  elapsed_ms: number;
  queued: number;
}

const isTauri = "__TAURI_INTERNALS__" in window;
const params = new URLSearchParams(window.location.search);
const mock = params.get("mock"); // running|paused|done|error — screenshots

function human(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u++;
  }
  return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[u]}`;
}

function sizePair(done: number, total: number): string {
  const a = human(done);
  const b = human(total);
  const [av, au] = a.split(" ");
  const [bv, bu] = b.split(" ");
  return au === bu ? `${av} / ${bv} ${bu}` : `${a} / ${b}`;
}

function clock(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  const m = Math.floor(s / 60);
  const h = Math.floor(m / 60);
  if (h > 0) return `${h}:${String(m % 60).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
  return `${m}:${String(s % 60).padStart(2, "0")}`;
}

function pref(key: string, fallback: string): string {
  const q = params.get(key);
  if (q) return q;
  try {
    return window.localStorage.getItem(`boltarc-${key}`) || fallback;
  } catch {
    return fallback;
  }
}

const MOCK_PROGRESS: Progress = {
  bytes_done: 1.05 * 1024 ** 3,
  bytes_total: 4.9 * 1024 ** 3,
  current_file: "Win10_2004_EnglishInternational_x64_2.iso",
  files_done: 0,
  files_total: 1,
  speed_bps: 78.9 * 1024 ** 2,
  eta_secs: 51,
  paused: false,
  elapsed_secs: 14,
};

function mockState(): InstantState {
  const base: InstantState = {
    phase: "running",
    title: "Win10_2004_EnglishInternational_x64_2.zip",
    detail: "",
    output_path: "D:\\Downloads\\Win10_2004_EnglishInternational_x64_2.zip",
    final_bytes: 0,
    ratio_percent: null,
    elapsed_ms: 0,
    queued: 0,
  };
  if (mock === "done")
    return {
      ...base,
      phase: "done",
      detail: "⚡ Win10_2004_EnglishInternational_x64_2.zip created (4.8 GB)",
      final_bytes: 4.8 * 1024 ** 3,
      ratio_percent: 97.9,
      elapsed_ms: 64000,
    };
  if (mock === "error")
    return {
      ...base,
      phase: "error",
      detail: "Not enough disk space to finish. Free some space and try again.",
    };
  return base;
}

export default function ProgressApp() {
  const [state, setState] = useState<InstantState | null>(mock ? mockState() : null);
  const [progress, setProgress] = useState<Progress | null>(
    mock ? { ...MOCK_PROGRESS, paused: mock === "paused", speed_bps: mock === "paused" ? 0 : MOCK_PROGRESS.speed_bps, eta_secs: mock === "paused" ? null : 51 } : null
  );
  const [password, setPassword] = useState("");
  const [confirmCancel, setConfirmCancel] = useState(false);
  const [keepOpen, setKeepOpen] = useState(false);
  const [countdown, setCountdown] = useState(6);
  const [tick, setTick] = useState(0);
  const progressAt = useRef(Date.now());
  const lang = pref("lang", "en") as Lang;
  const tr = (key: Parameters<typeof t>[1], vars?: Record<string, string | number>) =>
    t(lang, key, vars);

  useEffect(() => {
    document.documentElement.dataset.theme = pref("theme", "light");
    if (mock || !isTauri) return;
    // Restore remembered position; save on move.
    try {
      const saved = window.localStorage.getItem("boltarc-progress-pos");
      if (saved) {
        const { x, y } = JSON.parse(saved) as { x: number; y: number };
        void getCurrentWindow().setPosition(new LogicalPosition(x, y));
      }
    } catch { /* ignore */ }
    const unlistenMove = getCurrentWindow().onMoved(({ payload }) => {
      try {
        window.localStorage.setItem(
          "boltarc-progress-pos",
          JSON.stringify({ x: payload.x, y: payload.y })
        );
      } catch { /* ignore */ }
    });
    invoke<InstantState | null>("instant_state")
      .then((s) => s && setState(s))
      .catch(() => {});
    const unlistenState = listen<InstantState>("boltarc://instant", (e) => {
      setState(e.payload);
      if (e.payload.phase === "running") {
        setConfirmCancel(false);
        setKeepOpen(false);
        setCountdown(6);
      }
    });
    const unlistenProgress = listen<Progress>("boltarc://progress", (e) => {
      progressAt.current = Date.now();
      setProgress(e.payload);
    });
    return () => {
      void unlistenMove.then((f) => f());
      void unlistenState.then((f) => f());
      void unlistenProgress.then((f) => f());
    };
  }, []);

  // 1s ticker for elapsed interpolation + done countdown.
  useEffect(() => {
    const id = window.setInterval(() => setTick((n) => n + 1), 500);
    return () => window.clearInterval(id);
  }, []);
  void tick;

  const phase = state?.phase ?? "running";
  const paused = !!progress?.paused;
  const pct =
    progress && progress.bytes_total > 0
      ? Math.min(100, (progress.bytes_done / progress.bytes_total) * 100)
      : 0;
  const finishing = phase === "running" && pct >= 100 && !paused;
  const elapsed = progress
    ? progress.elapsed_secs +
      (paused || phase !== "running" ? 0 : (Date.now() - progressAt.current) / 1000)
    : 0;

  // Done auto-close countdown (Keep open stops it; backend also has
  // a 30 s failsafe so the window can never hang).
  useEffect(() => {
    if (phase !== "done" || keepOpen || mock) return;
    if (countdown <= 0) {
      void invoke("instant_close").catch(() => {});
      return;
    }
    const id = window.setTimeout(() => setCountdown((n) => n - 1), 1000);
    return () => window.clearTimeout(id);
  }, [phase, keepOpen, countdown]);

  const reply = (kind: string, value: string) =>
    void invoke("instant_reply", { kind, value }).catch(() => {});
  const close = () => void invoke("instant_close").catch(() => {});
  const minimize = () => {
    if (isTauri) void getCurrentWindow().minimize().catch(() => {});
  };
  const togglePause = () =>
    void invoke("set_paused", { paused: !paused }).catch(() => {});
  const bigJob = (progress?.bytes_total ?? 0) > 50 * 1024 * 1024;
  const requestCancel = () => {
    if (bigJob && !confirmCancel) setConfirmCancel(true);
    else void invoke("cancel_current").catch(() => {});
  };
  // Drag the frameless window from any non-interactive area.
  const startDrag = (e: React.MouseEvent) => {
    if (!isTauri || e.button !== 0) return;
    const el = e.target as HTMLElement;
    if (el.closest("button, input, a, .no-drag")) return;
    void getCurrentWindow().startDragging().catch(() => {});
  };

  const statusLabel =
    phase === "done"
      ? tr("doneTitle")
      : phase === "error"
        ? tr("instantError")
        : phase === "password"
          ? tr("instantPasswordTitle")
          : phase === "collision"
            ? tr("instantCollisionTitle")
            : paused
              ? tr("paused")
              : finishing
                ? tr("finishing")
                : tr("working");

  return (
    <div className="pw" onMouseDown={startDrag}>
      <header className="pw-head" data-tauri-drag-region>
        <span className="pw-logo" aria-hidden>⚡</span>
        <div className="pw-head-text" data-tauri-drag-region>
          <span className="pw-brand" data-tauri-drag-region>BoltArc</span>
          <span className="pw-title" title={state?.title} data-tauri-drag-region>
            {state?.title || "BoltArc"}
          </span>
        </div>
        <span className={`pw-pill ${phase} ${paused ? "paused" : ""}`}>{statusLabel}</span>
        <div className="pw-win-controls no-drag">
          <button aria-label={tr("minimize")} title={tr("minimize")} onClick={minimize}>–</button>
          <button
            aria-label={tr("close")}
            title={tr("close")}
            className="pw-close"
            onClick={() => (phase === "running" ? requestCancel() : close())}
          >
            ✕
          </button>
        </div>
      </header>

      {phase === "password" ? (
        <div className="pw-body">
          <p className="pw-prompt">
            {state?.title}
            {state?.detail === "wrong" && (
              <span className="pw-wrong"> — {tr("passwordWrong")}</span>
            )}
          </p>
          <input
            type="password"
            autoFocus
            className="pw-input no-drag"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && password) {
                reply("password", password);
                setPassword("");
              }
              if (e.key === "Escape") close();
            }}
          />
          <div className="pw-actions">
            <button className="btn btn-outline small" onClick={close}>{tr("cancel")}</button>
            <button
              className="btn btn-amber small"
              disabled={!password}
              onClick={() => {
                reply("password", password);
                setPassword("");
              }}
            >
              {tr("unlock")}
            </button>
          </div>
        </div>
      ) : phase === "collision" ? (
        <div className="pw-body">
          <p className="pw-prompt">{tr("instantCollisionBody", { path: state?.detail ?? "" })}</p>
          <div className="pw-actions">
            <button className="btn btn-outline small" onClick={close}>{tr("cancel")}</button>
            <button className="btn btn-outline small" onClick={() => reply("collision", "skip")}>
              {tr("skipExisting")}
            </button>
            <button className="btn btn-amber small" onClick={() => reply("collision", "replace")}>
              {tr("replace")}
            </button>
          </div>
        </div>
      ) : phase === "error" ? (
        <div className="pw-body pw-center">
          <span className="pw-state-icon error" aria-hidden>!</span>
          <p className="pw-error">{state?.detail}</p>
          <div className="pw-actions">
            <button className="btn btn-outline small" onClick={close}>{tr("close")}</button>
            <button
              className="btn btn-amber small"
              onClick={() => void invoke("instant_retry").catch(() => {})}
            >
              {tr("retry")}
            </button>
          </div>
        </div>
      ) : phase === "done" ? (
        <div className="pw-body pw-center">
          <span className="pw-state-icon done" aria-hidden>✓</span>
          <div className="pw-done-title">{state?.title}</div>
          <div className="pw-done-meta mono">
            {state ? human(state.final_bytes) : ""}
            {state?.ratio_percent != null &&
              ` · ${tr("savedPct", { pct: Math.max(0, 100 - state.ratio_percent).toFixed(1) })}`}
            {state ? ` · ${tr("tookSecs", { n: Math.max(1, Math.round(state.elapsed_ms / 1000)) })}` : ""}
          </div>
          {state?.output_path && (
            <div className="pw-output" title={state.output_path}>{state.output_path}</div>
          )}
          <div className="pw-actions">
            {!keepOpen && !mock && (
              <span className="pw-countdown">{tr("autoCloseIn", { n: countdown })}</span>
            )}
            {!keepOpen && (
              <button className="btn btn-outline small" onClick={() => setKeepOpen(true)}>
                {tr("keepOpen")}
              </button>
            )}
            {state?.output_path && (
              <button
                className="btn btn-outline small"
                onClick={() =>
                  void invoke("open_folder", { path: state.output_path }).catch(() => {})
                }
              >
                {tr("openFolder")}
              </button>
            )}
            <button className="btn btn-amber small" onClick={close}>{tr("close")}</button>
          </div>
        </div>
      ) : (
        <div className="pw-body">
          <div className="pw-hero">
            <span className="pw-pct mono">{pct.toFixed(pct >= 99.95 ? 0 : 1)}%</span>
            <div className="pw-hero-meta">
              <span className="pw-file" title={progress?.current_file}>
                {progress?.current_file || tr("instantWorking")}
              </span>
              {state?.output_path && (
                <span className="pw-output" title={state.output_path}>{state.output_path}</span>
              )}
              {(state?.queued ?? 0) > 0 && (
                <span className="pw-queued">{tr("queuedJobs", { n: state?.queued ?? 0 })}</span>
              )}
            </div>
          </div>
          <div className="pw-track" role="progressbar" aria-valuenow={Math.round(pct)}>
            <div
              className={`pw-bar ${paused ? "paused" : "running"}`}
              style={{ width: `${Math.max(pct, 2)}%` }}
            />
          </div>
          <div className="pw-stats">
            <div>
              <label>{tr("size")}</label>
              <strong className="mono">
                {progress ? sizePair(progress.bytes_done, progress.bytes_total) : "—"}
              </strong>
            </div>
            <div>
              <label>{tr("speed")}</label>
              <strong className="mono">
                {paused ? "0 B/s" : progress ? `${human(progress.speed_bps)}/s` : "—"}
              </strong>
            </div>
            <div>
              <label>{tr("elapsed")}</label>
              <strong className="mono">{clock(elapsed)}</strong>
            </div>
            <div>
              <label>{tr("eta")}</label>
              <strong className="mono">
                {paused
                  ? "—"
                  : progress?.eta_secs != null
                    ? `~${clock(progress.eta_secs)}`
                    : finishing
                      ? tr("finishing")
                      : "—"}
              </strong>
            </div>
          </div>
          {confirmCancel ? (
            <div className="pw-confirm">
              <div>
                <strong>{tr("cancelConfirmTitle")}</strong>
                <span>{tr("cancelConfirmBody")}</span>
              </div>
              <div className="pw-actions">
                <button className="btn btn-outline small" onClick={() => setConfirmCancel(false)}>
                  {tr("keepWorking")}
                </button>
                <button
                  className="btn btn-danger small"
                  onClick={() => void invoke("cancel_current").catch(() => {})}
                >
                  {tr("cancelJob")}
                </button>
              </div>
            </div>
          ) : (
            <div className="pw-actions">
              <button className="btn btn-outline small pw-cancel" onClick={requestCancel}>
                {tr("cancel")}
              </button>
              <button className="btn btn-amber small pw-pause" onClick={togglePause}>
                {paused ? `▶ ${tr("resume")}` : `❚❚ ${tr("pause")}`}
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

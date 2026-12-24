import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { t, type Lang } from "./i18n";

// Small standalone progress window for instant right-click actions
// (Compress to ZIP here / Extract Here). The main BoltArc window
// never appears for these; this window only shows when a job takes
// longer than ~800 ms, and closes itself on success (toast instead).

interface Progress {
  bytes_done: number;
  bytes_total: number;
  current_file: string;
  files_done: number;
  files_total: number;
  speed_bps: number;
  eta_secs: number | null;
}

interface InstantState {
  phase: "running" | "error" | "password" | "collision";
  title: string;
  detail: string;
}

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

function pref(key: string, fallback: string): string {
  try {
    return window.localStorage.getItem(`boltarc-${key}`) || fallback;
  } catch {
    return fallback;
  }
}

export default function ProgressApp() {
  const [state, setState] = useState<InstantState | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [password, setPassword] = useState("");
  const lang = pref("lang", "en") as Lang;
  const tr = (key: Parameters<typeof t>[1], vars?: Record<string, string | number>) =>
    t(lang, key, vars);

  useEffect(() => {
    document.documentElement.dataset.theme = pref("theme", "light");
    invoke<InstantState | null>("instant_state")
      .then((s) => s && setState(s))
      .catch(() => {});
    const unlistenState = listen<InstantState>("boltarc://instant", (e) =>
      setState(e.payload)
    );
    const unlistenProgress = listen<Progress>("boltarc://progress", (e) =>
      setProgress(e.payload)
    );
    return () => {
      void unlistenState.then((f) => f());
      void unlistenProgress.then((f) => f());
    };
  }, []);

  const pct =
    progress && progress.bytes_total > 0
      ? Math.min(100, (progress.bytes_done / progress.bytes_total) * 100)
      : 0;
  const isError = state?.phase === "error";
  const isPassword = state?.phase === "password";
  const isCollision = state?.phase === "collision";
  const reply = (kind: string, value: string) =>
    void invoke("instant_reply", { kind, value });

  return (
    <div className="progress-window">
      <div className="progress-window-head" data-tauri-drag-region>
        <span className="progress-window-logo">⚡</span>
        <span className="progress-window-title">
          {isError
            ? tr("instantError")
            : isPassword
              ? tr("instantPasswordTitle")
              : isCollision
                ? tr("instantCollisionTitle")
                : state?.title || "BoltArc"}
        </span>
        {!isError && !isPassword && !isCollision && (
          <span className="progress-window-pct mono">{pct.toFixed(0)}%</span>
        )}
      </div>

      {isPassword ? (
        <>
          <p className="progress-window-prompt">
            {state.title}
            {state.detail === "wrong" && (
              <span className="progress-window-wrong"> — {tr("passwordWrong")}</span>
            )}
          </p>
          <input
            type="password"
            autoFocus
            className="progress-window-input"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && password) {
                reply("password", password);
                setPassword("");
              }
              if (e.key === "Escape") void invoke("instant_close");
            }}
          />
          <div className="progress-window-actions">
            <button
              className="btn btn-outline small"
              onClick={() => void invoke("instant_close")}
            >
              {tr("cancel")}
            </button>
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
        </>
      ) : isCollision ? (
        <>
          <p className="progress-window-prompt">
            {tr("instantCollisionBody", { path: state.detail })}
          </p>
          <div className="progress-window-actions">
            <button
              className="btn btn-outline small"
              onClick={() => void invoke("instant_close")}
            >
              {tr("cancel")}
            </button>
            <button
              className="btn btn-outline small"
              onClick={() => reply("collision", "skip")}
            >
              {tr("skipExisting")}
            </button>
            <button
              className="btn btn-amber small"
              onClick={() => reply("collision", "replace")}
            >
              {tr("replace")}
            </button>
          </div>
        </>
      ) : isError ? (
        <>
          <p className="progress-window-error">{state.detail}</p>
          <div className="progress-window-actions">
            <button
              className="btn btn-amber small"
              onClick={() => void invoke("instant_close")}
            >
              {tr("close")}
            </button>
          </div>
        </>
      ) : (
        <>
          <div className="progress-track">
            <div
              className="progress-bar"
              style={{ width: `${Math.max(pct, 3)}%` }}
            />
          </div>
          <div className="progress-window-meta">
            <span className="progress-window-file">
              {progress?.current_file || tr("instantWorking")}
            </span>
            {progress && progress.bytes_total > 0 && (
              <span className="mono">
                {human(progress.bytes_done)} / {human(progress.bytes_total)} ·{" "}
                {human(progress.speed_bps)}/s
                {progress.eta_secs != null &&
                  ` · ~${Math.ceil(progress.eta_secs)}s ${tr("left")}`}
              </span>
            )}
          </div>
          <div className="progress-window-actions">
            <button
              className="btn btn-outline small"
              onClick={() => void invoke("cancel_current")}
            >
              {tr("cancel")}
            </button>
          </div>
        </>
      )}
    </div>
  );
}

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";

const isTauri = "__TAURI_INTERNALS__" in window;
const VERSION = "0.1.1";

type View = "compress" | "extract" | "browse" | "history" | "about";
type Format = "zip" | "tar.zst" | "tar.gz";
type Level = "fast" | "balanced" | "max";

interface PathInfo {
  path: string;
  name: string;
  is_dir: boolean;
  size: number;
  size_label: string;
}
interface Progress {
  bytes_done: number;
  bytes_total: number;
  current_file: string;
  files_done: number;
  files_total: number;
  speed_bps: number;
  eta_secs: number | null;
}
interface OpReport {
  output_path: string;
  files: number;
  bytes_in: number;
  bytes_out: number;
  elapsed_ms: number;
  ratio_percent: number | null;
  skipped_links: number;
  warnings: string[];
}
interface ArchiveEntry {
  name: string;
  size: number;
  compressed_size: number | null;
  is_dir: boolean;
}
interface ArchiveInfo {
  path: string;
  format: string;
  entries: ArchiveEntry[];
  total_size: number;
  archive_size: number;
  ratio_percent: number | null;
  warnings: string[];
}
interface TestReport {
  ok: boolean;
  entries: number;
  bytes_checked: number;
  error: string | null;
}
interface LaunchIntent {
  action: "compress" | "extract" | "browse";
  paths: string[];
}
interface ContextMenuStatus {
  supported: boolean;
  enabled: boolean;
}
interface HistoryEntry {
  kind: string;
  title: string;
  detail: string;
  path: string;
  timestamp_ms: number;
}

function human(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u++;
  }
  return u === 0 ? `${bytes} B` : `${v.toFixed(1)} ${units[u]}`;
}
function baseName(p: string): string {
  return p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? p;
}
function parentDir(p: string): string {
  const clean = p.replace(/[\\/]+$/, "");
  const idx = Math.max(clean.lastIndexOf("/"), clean.lastIndexOf("\\"));
  return idx > 0 ? clean.slice(0, idx) : clean;
}

const Icon = ({ d, size = 18 }: { d: string; size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
    strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    <path d={d} />
  </svg>
);
const ICONS = {
  compress: "M21 8v13H3V8M1 3h22v5H1zM10 12h4",
  extract: "M21 8v13H3V8M1 3h22v5H1zM12 11v6M9 14.5 12 17l3-2.5",
  browse: "M4 4h16v16H4zM4 9h16M9 9v11",
  history: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 7v5l3 3",
  about: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 16v-5M12 8h.01",
  file: "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6",
  folder: "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z",
  shield: "M12 22s8-3.6 8-10V5l-8-3-8 3v7c0 6.4 8 10 8 10zM9 11.5l2 2 4-4",
  check: "M20 6 9 17l-5-5",
  x: "M18 6 6 18M6 6l12 12",
  search: "M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM21 21l-4.3-4.3",
};

function LogoMark({ size = 30 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 1024 1024" aria-hidden>
      <rect x="24" y="24" width="976" height="976" rx="210" fill="#1c1917" />
      <rect x="212" y="300" width="600" height="500" rx="36" fill="none" stroke="#f7f3ec" strokeWidth="44" />
      <line x1="212" y1="428" x2="812" y2="428" stroke="#f7f3ec" strokeWidth="36" />
      <rect x="402" y="340" width="220" height="46" rx="23" fill="#f7f3ec" />
      <polygon points="582,465 407,650 504,650 442,780 622,585 520,585" fill="#f59e0b" />
    </svg>
  );
}

export default function App() {
  const [view, setView] = useState<View>("compress");
  const [toast, setToast] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [dragging, setDragging] = useState(false);

  // Compress state
  const [items, setItems] = useState<PathInfo[]>([]);
  const [format, setFormat] = useState<Format>("tar.zst");
  const [level, setLevel] = useState<Level>("balanced");
  const [outputPath, setOutputPath] = useState("");
  const [overwrite, setOverwrite] = useState(false);
  const [compressResult, setCompressResult] = useState<OpReport | null>(null);
  const [sha, setSha] = useState<string | null>(null);

  // Archive (extract/browse) state
  const [archivePath, setArchivePath] = useState("");
  const [archiveInfo, setArchiveInfo] = useState<ArchiveInfo | null>(null);
  const [destDir, setDestDir] = useState("");
  const [extractOverwrite, setExtractOverwrite] = useState(false);
  const [extractResult, setExtractResult] = useState<OpReport | null>(null);
  const [testResult, setTestResult] = useState<TestReport | null>(null);
  const [archiveSha, setArchiveSha] = useState<string | null>(null);
  const [filter, setFilter] = useState("");

  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [ctxMenu, setCtxMenu] = useState<ContextMenuStatus | null>(null);
  const toastTimer = useRef<number | undefined>(undefined);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 5200);
  }, []);

  const desktopOnly = useCallback(() => {
    showToast("This action runs in the BoltArc desktop app — download it free from GitHub (engsiam/boltarc).");
  }, [showToast]);

  useEffect(() => {
    if (!isTauri) return;
    const unlisten = listen<Progress>("boltarc://progress", (e) => setProgress(e.payload));
    invoke<HistoryEntry[]>("get_history").then(setHistory).catch(() => {});
    const drop = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "over") setDragging(true);
      else if (e.payload.type === "leave") setDragging(false);
      else if (e.payload.type === "drop") {
        setDragging(false);
        void handleDropped(e.payload.paths);
      }
    });
    return () => {
      void unlisten.then((f) => f());
      void drop.then((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const record = useCallback(async (kind: string, title: string, detail: string, path: string) => {
    if (!isTauri) return;
    try {
      const entries = await invoke<HistoryEntry[]>("record_history", {
        entry: { kind, title, detail, path, timestamp_ms: Date.now() },
      });
      setHistory(entries);
    } catch {
      /* history is best-effort */
    }
  }, []);

  const addPaths = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return;
      const infos = await invoke<PathInfo[]>("path_info", { paths });
      setItems((prev) => {
        const known = new Set(prev.map((i) => i.path));
        return [...prev, ...infos.filter((i) => !known.has(i.path))];
      });
      setCompressResult(null);
      setSha(null);
      if (!outputPath && paths[0]) {
        const first = paths[0];
        const stem = baseName(first).replace(/\.[^.]+$/, "") || "archive";
        setOutputPath(`${parentDir(first)}/${stem}`);
      }
    },
    [outputPath]
  );

  const loadArchive = useCallback(
    async (path: string) => {
      setArchivePath(path);
      setTestResult(null);
      setArchiveSha(null);
      setExtractResult(null);
      if (!destDir) setDestDir(parentDir(path));
      try {
        const info = await invoke<ArchiveInfo>("list_archive", { path });
        setArchiveInfo(info);
      } catch (e) {
        setArchiveInfo(null);
        showToast(`Could not open archive: ${String(e)}`);
      }
    },
    [destDir, showToast]
  );

  const handleDropped = useCallback(
    async (paths: string[]) => {
      const archive = paths.find((p) => /\.(zip|tar\.zst|tar\.gz|tgz|tzst|tar)$/i.test(p));
      if (archive && paths.length === 1 && view !== "compress") {
        await loadArchive(archive);
      } else {
        setView("compress");
        await addPaths(paths);
      }
    },
    [addPaths, loadArchive, view]
  );

  // Opened from Explorer right-click / a bare path? Apply that intent once.
  useEffect(() => {
    if (!isTauri) return;
    invoke<ContextMenuStatus>("context_menu_status").then(setCtxMenu).catch(() => {});
    invoke<LaunchIntent | null>("take_initial_intent")
      .then(async (intent) => {
        if (!intent || !intent.paths.length) return;
        if (intent.action === "compress") {
          setView("compress");
          await addPaths(intent.paths);
        } else {
          setView(intent.action === "browse" ? "browse" : "extract");
          await loadArchive(intent.paths[0]);
        }
      })
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function toggleContextMenu() {
    if (!isTauri || !ctxMenu) return;
    try {
      const next = await invoke<ContextMenuStatus>("set_context_menu", {
        enabled: !ctxMenu.enabled,
      });
      setCtxMenu(next);
      showToast(
        next.enabled
          ? "Explorer right-click menu added — right-click any file or folder."
          : "Explorer right-click menu removed."
      );
    } catch (e) {
      showToast(`Could not update the right-click menu: ${String(e)}`);
    }
  }

  async function pickFiles() {
    if (!isTauri) return desktopOnly();
    const picked = await openDialog({ multiple: true, title: "Add files to archive" });
    if (picked) await addPaths(Array.isArray(picked) ? picked : [picked]);
  }
  async function pickFolder() {
    if (!isTauri) return desktopOnly();
    const picked = await openDialog({ directory: true, title: "Add a folder to archive" });
    if (picked) await addPaths([picked as string]);
  }
  async function pickArchive() {
    if (!isTauri) return desktopOnly();
    const picked = await openDialog({
      multiple: false,
      title: "Open an archive",
      filters: [{ name: "Archives", extensions: ["zip", "tar", "gz", "zst", "tgz", "tzst"] }],
    });
    if (picked) await loadArchive(picked as string);
  }
  async function pickDest() {
    if (!isTauri) return desktopOnly();
    const picked = await openDialog({ directory: true, title: "Extract to folder" });
    if (picked) setDestDir(picked as string);
  }
  async function pickOutput() {
    if (!isTauri) return desktopOnly();
    const picked = await saveDialog({
      title: "Save archive as",
      defaultPath: outputPath ? `${outputPath}.${format}` : `archive.${format}`,
    });
    if (picked) setOutputPath(picked.replace(new RegExp(`\\.${format.replace(".", "\\.")}$`, "i"), ""));
  }

  const totalInput = useMemo(() => items.reduce((s, i) => s + i.size, 0), [items]);
  const finalOutput = outputPath ? `${outputPath}.${format}` : "";

  async function doCompress() {
    if (!isTauri) return desktopOnly();
    if (!items.length || !finalOutput) return;
    setBusy(true);
    setProgress(null);
    setCompressResult(null);
    setSha(null);
    try {
      const report = await invoke<OpReport>("compress_files", {
        inputs: items.map((i) => i.path),
        output: finalOutput,
        format,
        level,
        overwrite,
      });
      setCompressResult(report);
      await record(
        "compress",
        baseName(report.output_path),
        `${report.files} files · ${human(report.bytes_in)} → ${human(report.bytes_out)} · ${(report.elapsed_ms / 1000).toFixed(2)}s`,
        report.output_path
      );
    } catch (e) {
      showToast(String(e));
    } finally {
      setBusy(false);
      setProgress(null);
    }
  }

  async function doExtract() {
    if (!isTauri) return desktopOnly();
    if (!archivePath || !destDir) return;
    setBusy(true);
    setProgress(null);
    setExtractResult(null);
    try {
      const report = await invoke<OpReport>("extract_archive", {
        archive: archivePath,
        dest: destDir,
        overwrite: extractOverwrite,
      });
      setExtractResult(report);
      await record(
        "extract",
        baseName(archivePath),
        `${report.files} files · ${human(report.bytes_out)} extracted`,
        report.output_path
      );
    } catch (e) {
      showToast(String(e));
    } finally {
      setBusy(false);
      setProgress(null);
    }
  }

  async function doTest() {
    if (!isTauri) return desktopOnly();
    if (!archivePath) return;
    setBusy(true);
    try {
      const report = await invoke<TestReport>("test_archive", { path: archivePath });
      setTestResult(report);
      await record(
        "test",
        baseName(archivePath),
        report.ok ? `Integrity OK · ${report.entries} files verified` : `CORRUPT · ${report.error ?? ""}`,
        archivePath
      );
    } catch (e) {
      showToast(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function doSha(path: string, setter: (s: string) => void) {
    if (!isTauri) return desktopOnly();
    try {
      setter(await invoke<string>("sha256_archive", { path }));
    } catch (e) {
      showToast(String(e));
    }
  }

  async function openFolder(path: string) {
    if (!isTauri) return desktopOnly();
    try {
      await invoke("open_folder", { path });
    } catch (e) {
      showToast(String(e));
    }
  }
  async function openUrl(url: string) {
    if (!isTauri) {
      window.open(url, "_blank");
      return;
    }
    try {
      await invoke("open_url", { url });
    } catch (e) {
      showToast(String(e));
    }
  }
  async function cancel() {
    if (isTauri) await invoke("cancel_current").catch(() => {});
  }

  const pct =
    progress && progress.bytes_total > 0
      ? Math.min(100, (progress.bytes_done / progress.bytes_total) * 100)
      : 0;

  const nav: { id: View; label: string; icon: string }[] = [
    { id: "compress", label: "Compress", icon: ICONS.compress },
    { id: "extract", label: "Extract", icon: ICONS.extract },
    { id: "browse", label: "Browse", icon: ICONS.browse },
    { id: "history", label: "History", icon: ICONS.history },
    { id: "about", label: "About", icon: ICONS.about },
  ];

  const filteredEntries = useMemo(() => {
    if (!archiveInfo) return [];
    const q = filter.trim().toLowerCase();
    return q
      ? archiveInfo.entries.filter((e) => e.name.toLowerCase().includes(q))
      : archiveInfo.entries;
  }, [archiveInfo, filter]);

  return (
    <div className="app">
      <header className="titlebar" data-tauri-drag-region>
        <div className="titlebar-left" data-tauri-drag-region>
          <LogoMark size={26} />
          <span className="wordmark">BoltArc</span>
          <span className="version-chip">v{VERSION}</span>
          <span className="titlebar-tag">fast · free · open source</span>
        </div>
        <div className="window-controls">
          <button aria-label="Minimize" onClick={() => isTauri && getCurrentWindow().minimize()}>–</button>
          <button aria-label="Maximize" onClick={() => isTauri && getCurrentWindow().toggleMaximize()}>□</button>
          <button aria-label="Close" className="close" onClick={() => isTauri && getCurrentWindow().close()}>✕</button>
        </div>
      </header>

      <div className="shell">
        <nav className="rail">
          <div className="rail-section">ARCHIVE</div>
          {nav.slice(0, 3).map((n) => (
            <button key={n.id} className={`rail-item ${view === n.id ? "active" : ""}`} onClick={() => setView(n.id)}>
              <Icon d={n.icon} /> {n.label}
            </button>
          ))}
          <div className="rail-section">LIBRARY</div>
          {nav.slice(3).map((n) => (
            <button key={n.id} className={`rail-item ${view === n.id ? "active" : ""}`} onClick={() => setView(n.id)}>
              <Icon d={n.icon} /> {n.label}
              {n.id === "history" && history.length > 0 && <span className="rail-count">{history.length}</span>}
            </button>
          ))}
          <div className="rail-foot">
            <div className="rail-shield"><Icon d={ICONS.shield} size={16} /> Zip-slip &amp; zip-bomb guarded</div>
            <p>By Md. Shohrab Hossain<br />INFINISOFT TECHNOLOGY</p>
          </div>
        </nav>

        <main className="main">
          {view === "compress" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">COMPRESS</div>
                  <h1>Pack files at full speed.</h1>
                  <p className="sub">Multithreaded zstd, smart store-for-media ZIP, no ads, no nagware — ever.</p>
                </div>
                {items.length > 0 && (
                  <div className="head-stat">
                    <strong>{items.length}</strong> item{items.length === 1 ? "" : "s"} · <strong>{human(totalInput)}</strong>
                  </div>
                )}
              </div>

              <div className="compress-grid">
                <div className="col-main">
                  <div className={`dropzone ${dragging ? "dragging" : ""}`}>
                    <LogoMark size={44} />
                    <p className="drop-title">Drop files or folders here</p>
                    <p className="drop-sub">Bengali &amp; Unicode names, hidden files and nested folders all supported.</p>
                    <div className="drop-actions">
                      <button className="btn btn-dark" onClick={pickFiles}><Icon d={ICONS.file} size={16} /> Add files</button>
                      <button className="btn btn-outline" onClick={pickFolder}><Icon d={ICONS.folder} size={16} /> Add folder</button>
                    </div>
                  </div>

                  {items.length === 0 && (
                    <div className="feature-strip">
                      <div className="card feature-card">
                        <strong>Multithreaded zstd</strong>
                        <span>TAR.ZST uses every CPU core — the flagship fast format.</span>
                      </div>
                      <div className="card feature-card">
                        <strong>Safe by default</strong>
                        <span>Zip-slip, archive symlinks and zip bombs are refused before writing.</span>
                      </div>
                      <div className="card feature-card">
                        <strong>CLI included</strong>
                        <span className="mono">boltarc compress · extract · bench</span>
                      </div>
                    </div>
                  )}

                  {items.length > 0 && (
                    <div className="card list-card">
                      {items.map((item) => (
                        <div className="file-row" key={item.path}>
                          <span className="file-icon"><Icon d={item.is_dir ? ICONS.folder : ICONS.file} size={17} /></span>
                          <span className="file-meta">
                            <span className="file-name">{item.name}</span>
                            <span className="file-path">{item.path}</span>
                          </span>
                          <span className="file-size">{item.size_label}</span>
                          <button className="icon-btn" aria-label={`Remove ${item.name}`}
                            onClick={() => setItems(items.filter((i) => i.path !== item.path))}>
                            <Icon d={ICONS.x} size={15} />
                          </button>
                        </div>
                      ))}
                      <div className="list-foot">
                        <span>{items.length} item{items.length === 1 ? "" : "s"}</span>
                        <span className="mono">{human(totalInput)} total</span>
                        <button className="link-btn" onClick={() => setItems([])}>Clear all</button>
                      </div>
                    </div>
                  )}

                  {busy && progress && (
                    <div className="card progress-card">
                      <div className="progress-top">
                        <span className="mono">{pct.toFixed(1)}%</span>
                        <span className="progress-file">{progress.current_file}</span>
                        <button className="link-btn danger" onClick={cancel}>Cancel</button>
                      </div>
                      <div className="progress-track"><div className="progress-bar" style={{ width: `${pct}%` }} /></div>
                      <div className="progress-meta mono">
                        {human(progress.bytes_done)} / {human(progress.bytes_total)} · {human(progress.speed_bps)}/s
                        {progress.eta_secs != null && ` · ~${Math.ceil(progress.eta_secs)}s left`}
                        {` · file ${progress.files_done}/${progress.files_total}`}
                      </div>
                    </div>
                  )}

                  {compressResult && (
                    <div className="card result-card">
                      <div className="result-head"><span className="result-check"><Icon d={ICONS.check} size={16} /></span>
                        <strong>{baseName(compressResult.output_path)}</strong>
                        <span className="mono muted">{(compressResult.elapsed_ms / 1000).toFixed(2)}s</span>
                      </div>
                      <div className="result-stats">
                        <div><label>Original</label><strong>{human(compressResult.bytes_in)}</strong></div>
                        <div><label>Archive</label><strong>{human(compressResult.bytes_out)}</strong></div>
                        <div><label>Saved</label><strong>{compressResult.ratio_percent != null ? `${(100 - compressResult.ratio_percent).toFixed(1)}%` : "—"}</strong></div>
                        <div><label>Files</label><strong>{compressResult.files}</strong></div>
                      </div>
                      {sha && <div className="sha mono">SHA-256&nbsp; {sha}</div>}
                      <div className="result-actions">
                        <button className="btn btn-dark small" onClick={() => openFolder(compressResult.output_path)}>Open folder</button>
                        {!sha && <button className="btn btn-outline small" onClick={() => doSha(compressResult.output_path, setSha)}>SHA-256 checksum</button>}
                      </div>
                    </div>
                  )}
                </div>

                <aside className="card options-card">
                  <div className="options-label">FORMAT</div>
                  {([
                    ["tar.zst", "TAR.ZST", "Fastest. Multithreaded zstd — best speed and size.", "RECOMMENDED"],
                    ["zip", "ZIP", "Universal. Photos & video stored instantly, text deflated.", ""],
                    ["tar.gz", "TAR.GZ", "Classic gzip for maximum compatibility.", ""],
                  ] as [Format, string, string, string][]).map(([f, label, desc, badge]) => (
                    <button key={f} className={`format-option ${format === f ? "selected" : ""}`} onClick={() => setFormat(f)}>
                      <span className="format-top"><strong>{label}</strong>{badge && <span className="badge">{badge}</span>}</span>
                      <span className="format-desc">{desc}</span>
                    </button>
                  ))}

                  <div className="options-label">LEVEL</div>
                  <div className="segmented">
                    {(["fast", "balanced", "max"] as Level[]).map((l) => (
                      <button key={l} className={level === l ? "active" : ""} onClick={() => setLevel(l)}>
                        {l === "fast" ? "Fast" : l === "balanced" ? "Balanced" : "Max"}
                      </button>
                    ))}
                  </div>

                  <div className="options-label">SAVE AS</div>
                  <div className="output-row">
                    <input value={outputPath} placeholder="Save location…"
                      onChange={(e) => setOutputPath(e.target.value)} />
                    <span className="output-ext mono">.{format}</span>
                    <button className="btn btn-outline small" onClick={pickOutput}>Browse</button>
                  </div>
                  <label className="check-row">
                    <input type="checkbox" checked={overwrite} onChange={(e) => setOverwrite(e.target.checked)} />
                    Replace existing archive
                  </label>

                  <button className="btn btn-amber big" disabled={busy || !items.length || !outputPath} onClick={doCompress}>
                    {busy ? "Compressing…" : `Compress${items.length ? ` ${items.length} item${items.length === 1 ? "" : "s"}` : ""}`}
                  </button>
                  <p className="options-note">Already-compressed media (JPG, MP4…) is stored, not re-deflated — that is where the speed comes from.</p>
                </aside>
              </div>
            </section>
          )}

          {view === "extract" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">EXTRACT</div>
                  <h1>Unpack safely.</h1>
                  <p className="sub">Every path is validated before a single byte is written. Traversal entries and archive symlinks are refused.</p>
                </div>
              </div>
              <div className={`dropzone slim ${dragging ? "dragging" : ""}`}>
                <p className="drop-title">{archivePath ? baseName(archivePath) : "Drop an archive here"}</p>
                <p className="drop-sub">{archivePath || "ZIP · TAR · TAR.GZ · TAR.ZST"}</p>
                <div className="drop-actions">
                  <button className="btn btn-dark" onClick={pickArchive}>Open archive…</button>
                  {archiveInfo && <button className="btn btn-outline" onClick={() => setView("browse")}>Browse contents</button>}
                </div>
              </div>
              {archiveInfo && (
                <div className="card info-strip">
                  <span><strong>{archiveInfo.entries.filter((e) => !e.is_dir).length}</strong> files</span>
                  <span><strong>{human(archiveInfo.total_size)}</strong> uncompressed</span>
                  <span><strong>{human(archiveInfo.archive_size)}</strong> archive</span>
                  <span className="badge outline">{String(archiveInfo.format).toUpperCase()}</span>
                  {archiveInfo.warnings.map((w) => <span key={w} className="warning">⚠ {w}</span>)}
                </div>
              )}
              <div className="card form-card">
                <div className="options-label">EXTRACT TO</div>
                <div className="output-row">
                  <input value={destDir} placeholder="Destination folder…" onChange={(e) => setDestDir(e.target.value)} />
                  <button className="btn btn-outline small" onClick={pickDest}>Browse</button>
                </div>
                <label className="check-row">
                  <input type="checkbox" checked={extractOverwrite} onChange={(e) => setExtractOverwrite(e.target.checked)} />
                  Overwrite existing files
                </label>
                {busy && progress && (
                  <>
                    <div className="progress-track"><div className="progress-bar" style={{ width: `${pct}%` }} /></div>
                    <div className="progress-meta mono">{pct.toFixed(1)}% · {human(progress.speed_bps)}/s · {progress.current_file}</div>
                  </>
                )}
                <div className="form-actions">
                  <button className="btn btn-amber" disabled={busy || !archivePath || !destDir} onClick={doExtract}>
                    {busy ? "Extracting…" : "Extract"}
                  </button>
                  {busy && <button className="btn btn-outline" onClick={cancel}>Cancel</button>}
                </div>
                {extractResult && (
                  <div className="result-inline">
                    <span className="result-check"><Icon d={ICONS.check} size={15} /></span>
                    {extractResult.files} files · {human(extractResult.bytes_out)} · {(extractResult.elapsed_ms / 1000).toFixed(2)}s
                    {extractResult.skipped_links > 0 && ` · ${extractResult.skipped_links} link entries skipped`}
                    <button className="link-btn" onClick={() => openFolder(extractResult.output_path)}>Open folder</button>
                  </div>
                )}
              </div>
            </section>
          )}

          {view === "browse" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">BROWSE</div>
                  <h1>Look inside, extract nothing.</h1>
                  <p className="sub">Inspect contents, verify integrity and checksum any archive.</p>
                </div>
                <button className="btn btn-dark" onClick={pickArchive}>Open archive…</button>
              </div>
              {!archiveInfo && (
                <div className="dropzone slim">
                  <LogoMark size={40} />
                  <p className="drop-title">No archive open</p>
                  <p className="drop-sub">Drop a ZIP, TAR, TAR.GZ or TAR.ZST file anywhere in this window.</p>
                </div>
              )}
              {archiveInfo && (
                <>
                  <div className="card info-strip">
                    <strong>{baseName(archiveInfo.path)}</strong>
                    <span>{archiveInfo.entries.length} entries</span>
                    <span>{human(archiveInfo.total_size)} → {human(archiveInfo.archive_size)}</span>
                    {archiveInfo.ratio_percent != null && <span>{archiveInfo.ratio_percent.toFixed(1)}% of original</span>}
                    {archiveInfo.warnings.map((w) => <span key={w} className="warning">⚠ {w}</span>)}
                  </div>
                  <div className="browse-tools">
                    <label className="search-box">
                      <Icon d={ICONS.search} size={15} />
                      <input placeholder="Filter files…" value={filter} onChange={(e) => setFilter(e.target.value)} />
                    </label>
                    <button className="btn btn-outline small" disabled={busy} onClick={doTest}>
                      <Icon d={ICONS.shield} size={15} /> Test integrity
                    </button>
                    <button className="btn btn-outline small" onClick={() => doSha(archivePath, setArchiveSha)}>SHA-256</button>
                    <button className="btn btn-amber small" onClick={() => setView("extract")}>Extract…</button>
                  </div>
                  {testResult && (
                    <div className={`test-banner ${testResult.ok ? "ok" : "bad"}`}>
                      {testResult.ok
                        ? `✓ Integrity OK — ${testResult.entries} files, ${human(testResult.bytes_checked)} verified`
                        : `✗ Corrupt archive — ${testResult.error ?? "verification failed"}`}
                    </div>
                  )}
                  {archiveSha && <div className="sha mono card">SHA-256&nbsp; {archiveSha}</div>}
                  <div className="card table-card">
                    <table>
                      <thead><tr><th>Name</th><th className="num">Size</th><th className="num">Packed</th><th className="num">Ratio</th></tr></thead>
                      <tbody>
                        {filteredEntries.slice(0, 500).map((e, i) => (
                          <tr key={`${e.name}-${i}`} className={e.is_dir ? "dir-row" : ""}>
                            <td className="entry-name">{e.is_dir ? "▸ " : ""}{e.name}</td>
                            <td className="num mono">{e.is_dir ? "—" : human(e.size)}</td>
                            <td className="num mono">{e.compressed_size != null ? human(e.compressed_size) : "—"}</td>
                            <td className="num mono">
                              {e.compressed_size != null && e.size > 0
                                ? `${((e.compressed_size / e.size) * 100).toFixed(0)}%`
                                : "—"}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                    {filteredEntries.length > 500 && (
                      <div className="list-foot">Showing first 500 of {filteredEntries.length} entries — filter to narrow down.</div>
                    )}
                    {filteredEntries.length === 0 && <div className="list-foot">No entries match “{filter}”.</div>}
                  </div>
                </>
              )}
            </section>
          )}

          {view === "history" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">HISTORY</div>
                  <h1>Recent work.</h1>
                  <p className="sub">Stored only on this PC. Nothing leaves your machine.</p>
                </div>
                {history.length > 0 && (
                  <button className="btn btn-outline small" onClick={async () => {
                    if (isTauri) await invoke("clear_history").catch(() => {});
                    setHistory([]);
                  }}>Clear history</button>
                )}
              </div>
              {history.length === 0 ? (
                <div className="dropzone slim">
                  <p className="drop-title">Nothing here yet</p>
                  <p className="drop-sub">Compress or extract something and it will show up here.</p>
                  <div className="drop-actions">
                    <button className="btn btn-dark" onClick={() => setView("compress")}>Compress files</button>
                  </div>
                </div>
              ) : (
                <div className="card list-card">
                  {history.map((h, i) => (
                    <div className="file-row" key={`${h.timestamp_ms}-${i}`}>
                      <span className={`history-kind ${h.kind}`}>{h.kind}</span>
                      <span className="file-meta">
                        <span className="file-name">{h.title}</span>
                        <span className="file-path">{h.detail}</span>
                      </span>
                      <span className="file-size">{new Date(h.timestamp_ms).toLocaleString()}</span>
                      <button className="link-btn" onClick={() => openFolder(h.path)}>Open</button>
                    </div>
                  ))}
                </div>
              )}
            </section>
          )}

          {view === "about" && (
            <section className="about">
              <LogoMark size={72} />
              <h1>BoltArc</h1>
              <p className="about-tag">A fast, free, open-source archive manager for Windows.</p>
              <p className="about-body">
                BoltArc packs and unpacks ZIP, TAR.ZST, TAR.GZ and TAR archives with a Rust core:
                multithreaded zstd, smart store-for-media ZIP, zip-slip and zip-bomb protection,
                integrity testing and SHA-256 checksums — plus a companion CLI for scripts.
                No ads. No nagware. No “please buy” popups. MIT licensed, forever free.
              </p>
              <div className="about-grid">
                <div className="card about-card"><label>VERSION</label><strong>{VERSION}</strong></div>
                <div className="card about-card"><label>LICENSE</label><strong>MIT — free &amp; open source</strong></div>
                <div className="card about-card"><label>BUILT WITH</label><strong>Rust · Tauri · React</strong></div>
                <div className="card about-card"><label>CLI INCLUDED</label><strong className="mono">boltarc compress / extract / bench</strong></div>
              </div>
              <div className="card credit-card">
                <label>WINDOWS EXPLORER</label>
                <strong className="credit-name">Right-click menu</strong>
                <span>
                  “⚡ Compress with BoltArc” on files &amp; folders, “⚡ Extract with
                  BoltArc” on archives. Per-user, no admin needed. On Windows 11 it
                  lives under “Show more options”.
                </span>
                <div className="credit-links">
                  <button
                    className="btn btn-dark"
                    disabled={!isTauri || !ctxMenu?.supported}
                    onClick={toggleContextMenu}
                  >
                    {ctxMenu?.enabled
                      ? "Remove Explorer right-click menu"
                      : "Add Explorer right-click menu"}
                  </button>
                </div>
                {ctxMenu && (
                  <p className="copyright">
                    {ctxMenu.supported
                      ? ctxMenu.enabled
                        ? "Status: added ✓"
                        : "Status: not added yet"
                      : "Available in the Windows app"}
                  </p>
                )}
              </div>
              <div className="card credit-card">
                <label>CREATED BY</label>
                <strong className="credit-name">Md. Shohrab Hossain</strong>
                <span>INFINISOFT TECHNOLOGY</span>
                <div className="credit-links">
                  <button className="link-btn" onClick={() => openUrl("https://infinisoftech.com")}>infinisoftech.com</button>
                  <button className="link-btn" onClick={() => openUrl("https://github.com/engsiam/boltarc")}>github.com/engsiam/boltarc</button>
                  <button className="link-btn" onClick={() => openUrl("https://github.com/engsiam")}>github.com/engsiam</button>
                </div>
                <p className="copyright">© 2026 Md. Shohrab Hossain / INFINISOFT TECHNOLOGY</p>
              </div>
            </section>
          )}
        </main>
      </div>

      <footer className="statusbar">
        <span className={`status-dot ${busy ? "busy" : ""}`} />
        <span>{busy ? "Working…" : "Ready"}</span>
        {progress && busy && (
          <span className="mono">{human(progress.speed_bps)}/s · {pct.toFixed(0)}%</span>
        )}
        <span className="status-right mono">
          {archiveInfo
            ? `${baseName(archiveInfo.path)} · ${human(archiveInfo.archive_size)}`
            : items.length
              ? `${items.length} items · ${human(totalInput)}`
              : "ZIP · TAR.ZST · TAR.GZ"}
        </span>
      </footer>

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}

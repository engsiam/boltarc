import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { startDrag } from "@crabnebula/tauri-plugin-drag";
import { t, type Lang, type StringKey } from "./i18n";

const isTauri = "__TAURI_INTERNALS__" in window;
const VERSION = "0.5.1";

type View = "compress" | "extract" | "browse" | "search" | "history" | "about";
type Format = "zip" | "tar.zst" | "tar.gz";
type Level = "fast" | "balanced" | "max";
type Theme = "light" | "dark";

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
  encrypted?: boolean;
}
interface TestReport {
  ok: boolean;
  entries: number;
  bytes_checked: number;
  error: string | null;
}
interface LaunchIntent {
  action:
    | "compress"
    | "compress-zip-here"
    | "compress-zst-here"
    | "extract"
    | "browse"
    | "extract-here"
    | "extract-to-folder";
  paths: string[];
}
interface ContextMenuStatus {
  supported: boolean;
  enabled: boolean;
}
interface Win11MenuStatus {
  supported: boolean;
  win11_enabled: boolean;
  payload_present: boolean;
  classic_menu: boolean;
}
interface HistoryEntry {
  kind: string;
  title: string;
  detail: string;
  path: string;
  timestamp_ms: number;
}
interface EntryPreview {
  base64: string;
  truncated: boolean;
}
interface SearchHit {
  archive: string;
  entry: string;
  size: number;
}
interface SearchResult {
  hits: SearchHit[];
  archives_indexed: number;
  entries_indexed: number;
  skipped: number;
}
interface SelectionAnalysis {
  total_bytes: number;
  media_bytes: number;
  file_count: number;
  duplicate_files: number;
  duplicate_bytes: number;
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
function archiveStem(p: string): string {
  return baseName(p).replace(/\.(tar\.zst|tar\.gz|tgz|tzst|zip|tar|7z|rar)$/i, "");
}
function extOf(name: string): string {
  const m = name.toLowerCase().match(/\.([a-z0-9]+)$/);
  return m ? m[1] : "";
}
const IMAGE_EXTS = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico", "avif"];
const TEXT_EXTS = [
  "txt", "md", "json", "js", "ts", "tsx", "jsx", "rs", "py", "html", "css",
  "xml", "yml", "yaml", "toml", "ini", "cfg", "log", "csv", "sh", "bat",
  "c", "cpp", "h", "java", "go", "php", "rb", "sql", "env", "gitignore",
];
function previewKind(name: string): "image" | "text" | "pdf" | null {
  const e = extOf(name);
  if (IMAGE_EXTS.includes(e)) return "image";
  if (TEXT_EXTS.includes(e)) return "text";
  if (e === "pdf") return "pdf";
  return null;
}
function mimeOf(name: string): string {
  const e = extOf(name);
  if (e === "svg") return "image/svg+xml";
  if (e === "jpg") return "image/jpeg";
  if (e === "pdf") return "application/pdf";
  return `image/${e}`;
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
  search: "M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM21 21l-4.3-4.3",
  history: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 7v5l3 3",
  about: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 16v-5M12 8h.01",
  file: "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6",
  folder: "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z",
  shield: "M12 22s8-3.6 8-10V5l-8-3-8 3v7c0 6.4 8 10 8 10zM9 11.5l2 2 4-4",
  check: "M20 6 9 17l-5-5",
  x: "M18 6 6 18M6 6l12 12",
  sun: "M12 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10zM12 1v2M12 21v2M4.2 4.2l1.4 1.4M18.4 18.4l1.4 1.4M1 12h2M21 12h2M4.2 19.8l1.4-1.4M18.4 5.6l1.4-1.4",
  moon: "M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z",
  up: "M12 19V5M5 12l7-7 7 7",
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

function storedPref<T extends string>(key: string, fallback: T): T {
  try {
    const q = new URLSearchParams(window.location.search).get(key);
    if (q) return q as T;
    return (window.localStorage.getItem(`boltarc-${key}`) as T) || fallback;
  } catch {
    return fallback;
  }
}

export default function App() {
  const [view, setView] = useState<View>("compress");
  const [toast, setToast] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [dragging, setDragging] = useState(false);
  const [theme, setTheme] = useState<Theme>(() => storedPref("theme", "light"));
  const [lang, setLang] = useState<Lang>(() => storedPref("lang", "en"));
  const tr = useCallback(
    (key: StringKey, vars?: Record<string, string | number>) => t(lang, key, vars),
    [lang]
  );

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem("boltarc-theme", theme);
    } catch { /* ignore */ }
  }, [theme]);
  useEffect(() => {
    try {
      window.localStorage.setItem("boltarc-lang", lang);
    } catch { /* ignore */ }
  }, [lang]);

  // Compress state
  const [items, setItems] = useState<PathInfo[]>([]);
  const [format, setFormat] = useState<Format>("tar.zst");
  const [level, setLevel] = useState<Level>("balanced");
  const [outputPath, setOutputPath] = useState("");
  const [overwrite, setOverwrite] = useState(false);
  const [password, setPassword] = useState("");
  const [splitMb, setSplitMb] = useState(0);
  const [analysis, setAnalysis] = useState<SelectionAnalysis | null>(null);
  const [compressResult, setCompressResult] = useState<OpReport | null>(null);
  const [sha, setSha] = useState<string | null>(null);

  // Archive (extract/browse) state
  const [archivePath, setArchivePath] = useState("");
  const [archiveInfo, setArchiveInfo] = useState<ArchiveInfo | null>(null);
  const [archivePassword, setArchivePassword] = useState("");
  const [passwordAsk, setPasswordAsk] = useState<null | { retry: (pw: string) => void }>(null);
  const [destDir, setDestDir] = useState("");
  const [extractOverwrite, setExtractOverwrite] = useState(false);
  const [extractResult, setExtractResult] = useState<OpReport | null>(null);
  const [testResult, setTestResult] = useState<TestReport | null>(null);
  const [archiveSha, setArchiveSha] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [browseDir, setBrowseDir] = useState("");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [previewEntry, setPreviewEntry] = useState<ArchiveEntry | null>(null);
  const [preview, setPreview] = useState<EntryPreview | null>(null);
  const [entrySha, setEntrySha] = useState<string | null>(null);

  // Search state
  const [searchFolder, setSearchFolder] = useState("");
  const [searchQuery, setSearchQuery] = useState("");
  const [searchResult, setSearchResult] = useState<SearchResult | null>(null);
  const [searching, setSearching] = useState(false);

  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [ctxMenu, setCtxMenu] = useState<ContextMenuStatus | null>(null);
  const [win11Menu, setWin11Menu] = useState<Win11MenuStatus | null>(null);
  const [win11Busy, setWin11Busy] = useState(false);
  const [win11Error, setWin11Error] = useState<string | null>(null);
  // One-click instant compress overlay (progress -> done/error card).
  const [quickJob, setQuickJob] = useState<null | {
    format: string;
    report: OpReport | null;
    error: string | null;
  }>(null);
  const toastTimer = useRef<number | undefined>(undefined);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 5600);
  }, []);

  const desktopOnly = useCallback(() => {
    showToast(tr("desktopOnly"));
  }, [showToast, tr]);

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

  // Smart hint + duplicate analysis whenever the selection changes.
  useEffect(() => {
    if (!isTauri || !items.length) {
      setAnalysis(null);
      return;
    }
    const timer = window.setTimeout(() => {
      invoke<SelectionAnalysis>("analyze_selection_cmd", {
        paths: items.map((i) => i.path),
      })
        .then(setAnalysis)
        .catch(() => setAnalysis(null));
    }, 350);
    return () => window.clearTimeout(timer);
  }, [items]);

  const loadArchive = useCallback(
    async (path: string, pw?: string): Promise<boolean> => {
      setArchivePath(path);
      setTestResult(null);
      setArchiveSha(null);
      setExtractResult(null);
      setBrowseDir("");
      setSelected(new Set());
      setPreviewEntry(null);
      setPreview(null);
      setEntrySha(null);
      setDestDir((prev) => prev || parentDir(path));
      try {
        const info = await invoke<ArchiveInfo>("list_archive", {
          path,
          password: pw ?? (archivePassword || null),
        });
        setArchiveInfo(info);
        if (pw !== undefined) setArchivePassword(pw);
        return true;
      } catch (e) {
        setArchiveInfo(null);
        const msg = String(e);
        if (/password/i.test(msg)) {
          setPasswordAsk({
            retry: (entered) => {
              void loadArchive(path, entered).then((ok) => {
                if (!ok) showToast(tr("passwordWrong"));
              });
            },
          });
        } else {
          showToast(tr("couldNotOpen", { err: msg }));
        }
        return false;
      }
    },
    [archivePassword, showToast, tr]
  );

  const handleDropped = useCallback(
    async (paths: string[]) => {
      const archive = paths.find((p) =>
        /\.(zip|tar\.zst|tar\.gz|tgz|tzst|tar|7z|rar)$/i.test(p)
      );
      if (archive && paths.length === 1 && view !== "compress") {
        await loadArchive(archive);
      } else {
        setView("compress");
        await addPaths(paths);
      }
    },
    [addPaths, loadArchive, view]
  );

  const runQuickExtract = useCallback(
    async (archive: string, toFolder: boolean) => {
      const parent = parentDir(archive);
      const dest = toFolder ? `${parent}/${archiveStem(archive)}` : parent;
      setView("extract");
      setArchivePath(archive);
      setDestDir(dest);
      void loadArchive(archive);
      setBusy(true);
      setProgress(null);
      try {
        const report = await invoke<OpReport>("extract_archive", {
          archive,
          dest,
          overwrite: false,
          password: archivePassword || null,
        });
        setExtractResult(report);
        showToast(
          tr("extractedToast", { n: report.files, dest: report.output_path })
        );
        await record(
          "extract",
          baseName(archive),
          `${report.files} files · ${human(report.bytes_out)} extracted`,
          report.output_path
        );
      } catch (e) {
        const msg = String(e);
        if (/password/i.test(msg)) {
          setPasswordAsk({
            retry: (entered) => {
              setArchivePassword(entered);
              void runQuickExtract(archive, toFolder);
            },
          });
        } else {
          showToast(msg);
        }
      } finally {
        setBusy(false);
        setProgress(null);
      }
    },
    [archivePassword, loadArchive, record, showToast, tr]
  );

  const runQuickCompress = useCallback(
    async (paths: string[], format: "zip" | "tar.zst") => {
      setQuickJob({ format: format === "zip" ? "ZIP" : "TAR.ZST", report: null, error: null });
      setBusy(true);
      setProgress(null);
      try {
        const report = await invoke<OpReport>("compress_here", {
          inputs: paths,
          format,
        });
        setQuickJob({ format: format === "zip" ? "ZIP" : "TAR.ZST", report, error: null });
        showToast(
          tr("quickDone", { name: baseName(report.output_path), size: human(report.bytes_out) })
        );
        await record(
          "compress",
          baseName(report.output_path),
          `${report.files} files · ${human(report.bytes_in)} → ${human(report.bytes_out)}`,
          report.output_path
        );
      } catch (e) {
        setQuickJob({
          format: format === "zip" ? "ZIP" : "TAR.ZST",
          report: null,
          error: String(e),
        });
      } finally {
        setBusy(false);
        setProgress(null);
      }
    },
    [record, showToast, tr]
  );

  // Apply a launch intent: initial launch, or forwarded by a later
  // instance (single-instance aggregation of Explorer multi-select).
  const applyIntent = useCallback(
    async (intent: LaunchIntent | null) => {
      if (!intent || !intent.paths.length) return;
      if (intent.action === "compress-zip-here") {
        await runQuickCompress(intent.paths, "zip");
      } else if (intent.action === "compress-zst-here") {
        await runQuickCompress(intent.paths, "tar.zst");
      } else if (intent.action === "compress") {
        setView("compress");
        await addPaths(intent.paths);
      } else if (intent.action === "extract-here") {
        for (const path of intent.paths) await runQuickExtract(path, false);
      } else if (intent.action === "extract-to-folder") {
        for (const path of intent.paths) await runQuickExtract(path, true);
      } else {
        setView(intent.action === "browse" ? "browse" : "extract");
        await loadArchive(intent.paths[0]);
      }
    },
    [addPaths, loadArchive, runQuickCompress, runQuickExtract]
  );

  useEffect(() => {
    if (!isTauri) return;
    invoke<ContextMenuStatus>("context_menu_status").then(setCtxMenu).catch(() => {});
    invoke<Win11MenuStatus>("win11_menu_status").then(setWin11Menu).catch(() => {});
    invoke<LaunchIntent | null>("take_initial_intent")
      .then((intent) => applyIntent(intent))
      .catch(() => {});
    const unlisten = listen<LaunchIntent>("boltarc://intent", (e) => {
      void applyIntent(e.payload);
    });
    return () => {
      void unlisten.then((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function toggleContextMenu() {
    if (!isTauri || !ctxMenu) return;
    try {
      const next = await invoke<ContextMenuStatus>("set_context_menu", {
        enabled: !ctxMenu.enabled,
      });
      setCtxMenu(next);
      showToast(next.enabled ? tr("menuAddedToast") : tr("menuRemovedToast"));
    } catch (e) {
      showToast(tr("menuError", { err: String(e) }));
    }
  }

  async function toggleWin11Menu() {
    if (!isTauri || !win11Menu || win11Busy) return;
    setWin11Busy(true);
    setWin11Error(null);
    try {
      const next = await invoke<Win11MenuStatus>("set_win11_menu", {
        enabled: !win11Menu.win11_enabled,
      });
      setWin11Menu(next);
      showToast(next.win11_enabled ? tr("win11MenuToastOn") : tr("win11MenuToastOff"));
    } catch (e) {
      setWin11Error(String(e));
    } finally {
      setWin11Busy(false);
    }
  }

  async function toggleClassicMenu() {
    if (!isTauri || !win11Menu || win11Busy) return;
    setWin11Busy(true);
    setWin11Error(null);
    try {
      const next = await invoke<Win11MenuStatus>("set_classic_menu", {
        enabled: !win11Menu.classic_menu,
      });
      setWin11Menu(next);
    } catch (e) {
      setWin11Error(String(e));
    } finally {
      setWin11Busy(false);
    }
  }

  async function pickFiles() {
    if (!isTauri) return desktopOnly();
    const picked = await openDialog({ multiple: true, title: tr("addFiles") });
    if (picked) await addPaths(Array.isArray(picked) ? picked : [picked]);
  }
  async function pickFolder() {
    if (!isTauri) return desktopOnly();
    const picked = await openDialog({ directory: true, title: tr("addFolder") });
    if (picked) await addPaths([picked as string]);
  }
  async function pickArchive() {
    if (!isTauri) return desktopOnly();
    const picked = await openDialog({
      multiple: false,
      title: tr("openArchive"),
      filters: [
        {
          name: "Archives",
          extensions: ["zip", "tar", "gz", "zst", "tgz", "tzst", "7z", "rar", "001"],
        },
      ],
    });
    if (picked) await loadArchive(picked as string);
  }
  async function pickDest() {
    if (!isTauri) return desktopOnly();
    const picked = await openDialog({ directory: true, title: tr("extractTo") });
    if (picked) setDestDir(picked as string);
  }
  async function pickOutput() {
    if (!isTauri) return desktopOnly();
    const picked = await saveDialog({
      title: tr("saveAs"),
      defaultPath: outputPath ? `${outputPath}.${format}` : `archive.${format}`,
    });
    if (picked)
      setOutputPath(
        picked.replace(new RegExp(`\\.${format.replace(".", "\\.")}$`, "i"), "")
      );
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
        password: format === "zip" && password ? password : null,
        splitMb: splitMb > 0 ? splitMb : null,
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
        password: archivePassword || null,
      });
      setExtractResult(report);
      await record(
        "extract",
        baseName(archivePath),
        `${report.files} files · ${human(report.bytes_out)} extracted`,
        report.output_path
      );
    } catch (e) {
      const msg = String(e);
      if (/password/i.test(msg)) {
        setPasswordAsk({
          retry: (entered) => {
            setArchivePassword(entered);
            void doExtract();
          },
        });
      } else {
        showToast(msg);
      }
    } finally {
      setBusy(false);
      setProgress(null);
    }
  }

  async function doExtractSelected() {
    if (!isTauri) return desktopOnly();
    if (!archivePath || !selected.size) return;
    const dest = destDir || parentDir(archivePath);
    setBusy(true);
    setProgress(null);
    try {
      const report = await invoke<OpReport>("extract_selected", {
        archive: archivePath,
        dest,
        entries: [...selected],
        overwrite: extractOverwrite,
        password: archivePassword || null,
      });
      showToast(tr("extractedToast", { n: report.files, dest: report.output_path }));
      await record(
        "extract",
        baseName(archivePath),
        `${report.files} selected files · ${human(report.bytes_out)}`,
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
      const report = await invoke<TestReport>("test_archive", {
        path: archivePath,
        password: archivePassword || null,
      });
      setTestResult(report);
      await record(
        "test",
        baseName(archivePath),
        report.ok
          ? `Integrity OK · ${report.entries} files verified`
          : `CORRUPT · ${report.error ?? ""}`,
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

  async function openPreview(entry: ArchiveEntry) {
    setPreviewEntry(entry);
    setPreview(null);
    setEntrySha(null);
    if (!isTauri || entry.is_dir || !previewKind(entry.name)) return;
    const kind = previewKind(entry.name);
    const cap = kind === "text" ? 512 * 1024 : 24 * 1024 * 1024;
    try {
      const data = await invoke<EntryPreview>("preview_entry", {
        archive: archivePath,
        entry: entry.name,
        maxBytes: cap,
        password: archivePassword || null,
      });
      setPreview(data);
    } catch (e) {
      showToast(String(e));
    }
  }

  async function dragOut(entry: ArchiveEntry) {
    if (!isTauri || entry.is_dir) return;
    try {
      const path = await invoke<string>("prepare_entry_file", {
        archive: archivePath,
        entry: entry.name,
        password: archivePassword || null,
      });
      await startDrag({ item: [path], icon: path });
    } catch (e) {
      showToast(String(e));
    }
  }

  async function runSearch(folder: string, query: string) {
    if (!isTauri) return desktopOnly();
    setSearching(true);
    try {
      const result = await invoke<SearchResult>("search_archives_cmd", {
        folder,
        query,
      });
      setSearchResult(result);
    } catch (e) {
      showToast(String(e));
    } finally {
      setSearching(false);
    }
  }

  const pct =
    progress && progress.bytes_total > 0
      ? Math.min(100, (progress.bytes_done / progress.bytes_total) * 100)
      : 0;

  const nav: { id: View; label: string; icon: string }[] = [
    { id: "compress", label: tr("compress"), icon: ICONS.compress },
    { id: "extract", label: tr("extract"), icon: ICONS.extract },
    { id: "browse", label: tr("browse"), icon: ICONS.browse },
    { id: "search", label: tr("search"), icon: ICONS.search },
    { id: "history", label: tr("history"), icon: ICONS.history },
    { id: "about", label: tr("about"), icon: ICONS.about },
  ];

  // Folder-like browse: derive immediate children of browseDir.
  const browseRows = useMemo(() => {
    if (!archiveInfo) return [];
    const q = filter.trim().toLowerCase();
    if (q) {
      return archiveInfo.entries
        .filter((e) => e.name.toLowerCase().includes(q))
        .map((e) => ({ entry: e, display: e.name, folder: null as string | null }));
    }
    const prefix = browseDir ? `${browseDir}/` : "";
    const folders = new Map<string, { size: number; count: number }>();
    const rows: { entry: ArchiveEntry; display: string; folder: string | null }[] = [];
    for (const e of archiveInfo.entries) {
      const name = e.name.replace(/\/$/, "");
      if (prefix && !name.startsWith(prefix)) continue;
      const rest = name.slice(prefix.length);
      if (!rest) continue;
      const slash = rest.indexOf("/");
      if (slash >= 0) {
        const folder = rest.slice(0, slash);
        const agg = folders.get(folder) ?? { size: 0, count: 0 };
        if (!e.is_dir) {
          agg.size += e.size;
          agg.count += 1;
        }
        folders.set(folder, agg);
      } else if (!e.is_dir) {
        rows.push({ entry: e, display: rest, folder: null });
      } else if (!folders.has(rest)) {
        folders.set(rest, { size: 0, count: 0 });
      }
    }
    const folderRows = [...folders.entries()]
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([folder, agg]) => ({
        entry: {
          name: prefix + folder,
          size: agg.size,
          compressed_size: null,
          is_dir: true,
        } as ArchiveEntry,
        display: folder,
        folder: prefix + folder,
      }));
    rows.sort((a, b) => a.display.localeCompare(b.display));
    return [...folderRows, ...rows];
  }, [archiveInfo, browseDir, filter]);

  const crumbs = browseDir ? browseDir.split("/") : [];
  const mediaPct =
    analysis && analysis.total_bytes > 0
      ? Math.round((analysis.media_bytes / analysis.total_bytes) * 100)
      : 0;

  return (
    <div className="app">
      <header className="titlebar" data-tauri-drag-region>
        <div className="titlebar-left" data-tauri-drag-region>
          <LogoMark size={26} />
          <span className="wordmark">BoltArc</span>
          <span className="version-chip">v{VERSION}</span>
          <span className="titlebar-tag">{tr("tagline")}</span>
        </div>
        <div className="window-controls">
          <button
            className="title-toggle"
            aria-label={tr("language")}
            onClick={() => setLang(lang === "en" ? "bn" : "en")}
          >
            {lang === "en" ? "বাংলা" : "EN"}
          </button>
          <button
            aria-label={tr("theme")}
            onClick={() => setTheme(theme === "light" ? "dark" : "light")}
          >
            <Icon d={theme === "light" ? ICONS.moon : ICONS.sun} size={16} />
          </button>
          <button aria-label="Minimize" onClick={() => isTauri && getCurrentWindow().minimize()}>–</button>
          <button aria-label="Maximize" onClick={() => isTauri && getCurrentWindow().toggleMaximize()}>□</button>
          <button aria-label="Close" className="close" onClick={() => isTauri && getCurrentWindow().close()}>✕</button>
        </div>
      </header>

      <div className="shell">
        <nav className="rail">
          <div className="rail-section">{tr("navArchive")}</div>
          {nav.slice(0, 4).map((n) => (
            <button key={n.id} className={`rail-item ${view === n.id ? "active" : ""}`} onClick={() => setView(n.id)}>
              <Icon d={n.icon} /> {n.label}
            </button>
          ))}
          <div className="rail-section">{tr("navLibrary")}</div>
          {nav.slice(4).map((n) => (
            <button key={n.id} className={`rail-item ${view === n.id ? "active" : ""}`} onClick={() => setView(n.id)}>
              <Icon d={n.icon} /> {n.label}
              {n.id === "history" && history.length > 0 && <span className="rail-count">{history.length}</span>}
            </button>
          ))}
          <div className="rail-foot">
            <div className="rail-shield"><Icon d={ICONS.shield} size={16} /> {tr("guarded")}</div>
            <p>{tr("byLine")}<br />INFINISOFT TECHNOLOGY</p>
          </div>
        </nav>

        <main className="main">
          {view === "compress" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">{tr("compress").toUpperCase()}</div>
                  <h1>{tr("compressTitle")}</h1>
                  <p className="sub">{tr("compressSub")}</p>
                </div>
                {items.length > 0 && (
                  <div className="head-stat">
                    <strong>{items.length}</strong> {tr("items", { n: "" }).replace(" item(s)", "")} · <strong>{human(totalInput)}</strong>
                  </div>
                )}
              </div>

              <div className="compress-grid">
                <div className="col-main">
                  <div className={`dropzone ${dragging ? "dragging" : ""}`}>
                    <LogoMark size={44} />
                    <p className="drop-title">{tr("dropHere")}</p>
                    <p className="drop-sub">{tr("dropSub")}</p>
                    <div className="drop-actions">
                      <button className="btn btn-dark" onClick={pickFiles}><Icon d={ICONS.file} size={16} /> {tr("addFiles")}</button>
                      <button className="btn btn-outline" onClick={pickFolder}><Icon d={ICONS.folder} size={16} /> {tr("addFolder")}</button>
                    </div>
                  </div>

                  {items.length === 0 && (
                    <div className="feature-strip">
                      <div className="card feature-card">
                        <strong>{tr("featZstd")}</strong>
                        <span>{tr("featZstdSub")}</span>
                      </div>
                      <div className="card feature-card">
                        <strong>{tr("featSafe")}</strong>
                        <span>{tr("featSafeSub")}</span>
                      </div>
                      <div className="card feature-card">
                        <strong>{tr("featCli")}</strong>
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
                        <span>{tr("items", { n: items.length })}</span>
                        <span className="mono">{human(totalInput)} {tr("total")}</span>
                        <button className="link-btn" onClick={() => setItems([])}>{tr("clearAll")}</button>
                      </div>
                    </div>
                  )}

                  {analysis && mediaPct >= 70 && items.length > 0 && (
                    <div className="card hint-card">
                      <div>
                        <strong>💡 {tr("smartHintTitle")}</strong>
                        <span>{tr("smartHintBody", { pct: mediaPct })}</span>
                      </div>
                      <button
                        className="btn btn-dark small"
                        onClick={() => {
                          setFormat("zip");
                          setLevel("fast");
                        }}
                      >
                        {tr("applyFast")}
                      </button>
                    </div>
                  )}
                  {analysis && analysis.duplicate_files > 0 && items.length > 0 && (
                    <div className="card hint-card">
                      <div>
                        <strong>⚠ {tr("duplicatesTitle")}</strong>
                        <span>
                          {tr("duplicatesBody", {
                            n: analysis.duplicate_files,
                            size: human(analysis.duplicate_bytes),
                          })}
                        </span>
                      </div>
                    </div>
                  )}

                  {busy && progress && (
                    <div className="card progress-card">
                      <div className="progress-top">
                        <span className="mono">{pct.toFixed(1)}%</span>
                        <span className="progress-file">{progress.current_file}</span>
                        <button className="link-btn danger" onClick={cancel}>{tr("cancel")}</button>
                      </div>
                      <div className="progress-track"><div className="progress-bar" style={{ width: `${pct}%` }} /></div>
                      <div className="progress-meta mono">
                        {human(progress.bytes_done)} / {human(progress.bytes_total)} · {human(progress.speed_bps)}/s
                        {progress.eta_secs != null && ` · ~${Math.ceil(progress.eta_secs)}s ${tr("left")}`}
                        {` · ${tr("fileOf", { a: progress.files_done, b: progress.files_total })}`}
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
                        <div><label>{tr("original")}</label><strong>{human(compressResult.bytes_in)}</strong></div>
                        <div><label>{tr("archive")}</label><strong>{human(compressResult.bytes_out)}</strong></div>
                        <div><label>{tr("saved")}</label><strong>{compressResult.ratio_percent != null ? `${(100 - compressResult.ratio_percent).toFixed(1)}%` : "—"}</strong></div>
                        <div><label>{tr("files")}</label><strong>{compressResult.files}</strong></div>
                      </div>
                      {sha && <div className="sha mono">SHA-256&nbsp; {sha}</div>}
                      <div className="result-actions">
                        <button className="btn btn-dark small" onClick={() => openFolder(compressResult.output_path)}>{tr("openFolder")}</button>
                        {!sha && <button className="btn btn-outline small" onClick={() => doSha(compressResult.output_path, setSha)}>{tr("shaChecksum")}</button>}
                      </div>
                    </div>
                  )}
                </div>

                <aside className="card options-card">
                  <div className="options-label">{tr("format")}</div>
                  {([
                    ["tar.zst", "TAR.ZST", tr("fmtZstDesc"), tr("recommended")],
                    ["zip", "ZIP", tr("fmtZipDesc"), ""],
                    ["tar.gz", "TAR.GZ", tr("fmtGzDesc"), ""],
                  ] as [Format, string, string, string][]).map(([f, label, desc, badge]) => (
                    <button key={f} className={`format-option ${format === f ? "selected" : ""}`} onClick={() => setFormat(f)}>
                      <span className="format-top"><strong>{label}</strong>{badge && <span className="badge">{badge}</span>}</span>
                      <span className="format-desc">{desc}</span>
                    </button>
                  ))}

                  <div className="options-label">{tr("level")}</div>
                  <div className="segmented">
                    {(["fast", "balanced", "max"] as Level[]).map((l) => (
                      <button key={l} className={level === l ? "active" : ""} onClick={() => setLevel(l)}>
                        {tr(l)}
                      </button>
                    ))}
                  </div>

                  <div className="options-label">{tr("saveAs")}</div>
                  <div className="output-row">
                    <input value={outputPath} placeholder={tr("saveLocation")}
                      onChange={(e) => setOutputPath(e.target.value)} />
                    <span className="output-ext mono">.{format}</span>
                    <button className="btn btn-outline small" onClick={pickOutput}>{tr("browseBtn")}</button>
                  </div>
                  <label className="check-row">
                    <input type="checkbox" checked={overwrite} onChange={(e) => setOverwrite(e.target.checked)} />
                    {tr("replaceExisting")}
                  </label>

                  {format === "zip" && (
                    <>
                      <div className="options-label">{tr("password")}</div>
                      <div className="output-row">
                        <input
                          type="password"
                          value={password}
                          placeholder={tr("passwordOptional")}
                          onChange={(e) => setPassword(e.target.value)}
                        />
                      </div>
                    </>
                  )}
                  <div className="options-label">{tr("split")}</div>
                  <div className="segmented">
                    {[0, 10, 100, 700].map((mb) => (
                      <button
                        key={mb}
                        className={splitMb === mb ? "active" : ""}
                        onClick={() => setSplitMb(mb)}
                      >
                        {mb === 0 ? tr("splitNone") : `${mb} MB`}
                      </button>
                    ))}
                  </div>
                  <div className="output-row" style={{ marginTop: 8 }}>
                    <input
                      type="number"
                      min={0}
                      placeholder={tr("splitCustom")}
                      value={splitMb > 0 && ![10, 100, 700].includes(splitMb) ? splitMb : ""}
                      onChange={(e) => setSplitMb(Math.max(0, Number(e.target.value) || 0))}
                    />
                    <span className="output-ext mono">MB</span>
                  </div>

                  <button className="btn btn-amber big" disabled={busy || !items.length || !outputPath} onClick={doCompress}>
                    {busy ? tr("compressing") : items.length ? tr("compressN", { n: items.length }) : tr("compressBtn")}
                  </button>
                  <p className="options-note">{tr("mediaNote")}</p>
                </aside>
              </div>
            </section>
          )}

          {view === "extract" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">{tr("extract").toUpperCase()}</div>
                  <h1>{tr("extractTitle")}</h1>
                  <p className="sub">{tr("extractSub")}</p>
                </div>
              </div>
              <div className={`dropzone slim ${dragging ? "dragging" : ""}`}>
                <p className="drop-title">{archivePath ? baseName(archivePath) : tr("dropArchive")}</p>
                <p className="drop-sub">{archivePath || "ZIP · TAR · TAR.GZ · TAR.ZST · 7Z · RAR"}</p>
                <div className="drop-actions">
                  <button className="btn btn-dark" onClick={pickArchive}>{tr("openArchive")}</button>
                  {archiveInfo && <button className="btn btn-outline" onClick={() => setView("browse")}>{tr("browseContents")}</button>}
                </div>
              </div>
              {archiveInfo && (
                <div className="card info-strip">
                  <span><strong>{archiveInfo.entries.filter((e) => !e.is_dir).length}</strong> {tr("filesCount")}</span>
                  <span><strong>{human(archiveInfo.total_size)}</strong> {tr("uncompressed")}</span>
                  <span><strong>{human(archiveInfo.archive_size)}</strong> {tr("archive").toLowerCase()}</span>
                  <span className="badge outline">{String(archiveInfo.format).toUpperCase()}</span>
                  {archiveInfo.warnings.map((w) => <span key={w} className="warning">⚠ {w}</span>)}
                </div>
              )}
              <div className="card form-card">
                <div className="options-label">{tr("extractTo")}</div>
                <div className="output-row">
                  <input value={destDir} placeholder={tr("destFolder")} onChange={(e) => setDestDir(e.target.value)} />
                  <button className="btn btn-outline small" onClick={pickDest}>{tr("browseBtn")}</button>
                </div>
                <label className="check-row">
                  <input type="checkbox" checked={extractOverwrite} onChange={(e) => setExtractOverwrite(e.target.checked)} />
                  {tr("overwriteFiles")}
                </label>
                {busy && progress && (
                  <>
                    <div className="progress-track"><div className="progress-bar" style={{ width: `${pct}%` }} /></div>
                    <div className="progress-meta mono">{pct.toFixed(1)}% · {human(progress.speed_bps)}/s · {progress.current_file}</div>
                  </>
                )}
                <div className="form-actions">
                  <button className="btn btn-amber" disabled={busy || !archivePath || !destDir} onClick={doExtract}>
                    {busy ? tr("extracting") : tr("extract")}
                  </button>
                  {busy && <button className="btn btn-outline" onClick={cancel}>{tr("cancel")}</button>}
                </div>
                {extractResult && (
                  <div className="result-inline">
                    <span className="result-check"><Icon d={ICONS.check} size={15} /></span>
                    {extractResult.files} {tr("filesCount")} · {human(extractResult.bytes_out)} · {(extractResult.elapsed_ms / 1000).toFixed(2)}s
                    {extractResult.skipped_links > 0 && ` · ${extractResult.skipped_links} ${tr("linksSkipped")}`}
                    <button className="link-btn" onClick={() => openFolder(extractResult.output_path)}>{tr("openFolder")}</button>
                  </div>
                )}
              </div>
            </section>
          )}

          {view === "browse" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">{tr("browse").toUpperCase()}</div>
                  <h1>{tr("browseTitle")}</h1>
                  <p className="sub">{tr("browseSub")}</p>
                </div>
                <button className="btn btn-dark" onClick={pickArchive}>{tr("openArchive")}</button>
              </div>
              {!archiveInfo && (
                <div className="dropzone slim">
                  <LogoMark size={40} />
                  <p className="drop-title">{tr("noArchive")}</p>
                  <p className="drop-sub">{tr("noArchiveSub")}</p>
                </div>
              )}
              {archiveInfo && (
                <>
                  <div className="card info-strip">
                    <strong>{baseName(archiveInfo.path)}</strong>
                    <span>{archiveInfo.entries.length} {tr("entries")}</span>
                    <span>{human(archiveInfo.total_size)} → {human(archiveInfo.archive_size)}</span>
                    {archiveInfo.ratio_percent != null && <span>{archiveInfo.ratio_percent.toFixed(1)}% {tr("ofOriginal")}</span>}
                    <span className="badge outline">{String(archiveInfo.format).toUpperCase()}</span>
                    {archiveInfo.warnings.map((w) => <span key={w} className="warning">⚠ {w}</span>)}
                  </div>
                  <div className="browse-tools">
                    <label className="search-box">
                      <Icon d={ICONS.search} size={15} />
                      <input placeholder={tr("filterFiles")} value={filter} onChange={(e) => setFilter(e.target.value)} />
                    </label>
                    <button className="btn btn-outline small" disabled={busy} onClick={doTest}>
                      <Icon d={ICONS.shield} size={15} /> {tr("testIntegrity")}
                    </button>
                    <button className="btn btn-outline small" onClick={() => doSha(archivePath, setArchiveSha)}>SHA-256</button>
                    <button className="btn btn-amber small" onClick={() => setView("extract")}>{tr("extractDots")}</button>
                  </div>
                  {testResult && (
                    <div className={`test-banner ${testResult.ok ? "ok" : "bad"}`}>
                      {testResult.ok
                        ? tr("integrityOk", { n: testResult.entries, size: human(testResult.bytes_checked) })
                        : tr("corrupt", { err: testResult.error ?? "" })}
                    </div>
                  )}
                  {archiveSha && <div className="sha mono card">SHA-256&nbsp; {archiveSha}</div>}

                  <div className="browse-layout">
                    <div className="card table-card">
                      <div className="crumb-bar">
                        <button
                          className="icon-btn"
                          aria-label={tr("up")}
                          disabled={!browseDir}
                          onClick={() => setBrowseDir(crumbs.slice(0, -1).join("/"))}
                        >
                          <Icon d={ICONS.up} size={15} />
                        </button>
                        <button className="crumb" onClick={() => setBrowseDir("")}>
                          {baseName(archiveInfo.path)}
                        </button>
                        {crumbs.map((c, i) => (
                          <span key={i} className="crumb-wrap">
                            <span className="crumb-sep">/</span>
                            <button
                              className="crumb"
                              onClick={() => setBrowseDir(crumbs.slice(0, i + 1).join("/"))}
                            >
                              {c}
                            </button>
                          </span>
                        ))}
                        <span className="crumb-hint">{tr("dragHint")}</span>
                      </div>
                      <table>
                        <thead>
                          <tr>
                            <th className="check-col">
                              <input
                                type="checkbox"
                                aria-label={tr("selectAll")}
                                checked={
                                  browseRows.length > 0 &&
                                  browseRows.every((r) => selected.has(r.entry.name))
                                }
                                onChange={(e) => {
                                  const next = new Set(selected);
                                  for (const r of browseRows) {
                                    if (e.target.checked) next.add(r.entry.name);
                                    else next.delete(r.entry.name);
                                  }
                                  setSelected(next);
                                }}
                              />
                            </th>
                            <th>{tr("name")}</th>
                            <th className="num">{tr("size")}</th>
                            <th className="num">{tr("packed")}</th>
                            <th className="num">{tr("ratio")}</th>
                          </tr>
                        </thead>
                        <tbody>
                          {browseRows.slice(0, 500).map((row) => {
                            const e = row.entry;
                            return (
                              <tr
                                key={e.name}
                                className={`${e.is_dir ? "dir-row" : ""} ${previewEntry?.name === e.name ? "selected-row" : ""}`}
                                draggable={!e.is_dir}
                                onDragStart={(ev) => {
                                  ev.preventDefault();
                                  void dragOut(e);
                                }}
                                onClick={() => {
                                  if (row.folder) setBrowseDir(row.folder);
                                  else void openPreview(e);
                                }}
                              >
                                <td className="check-col" onClick={(ev) => ev.stopPropagation()}>
                                  <input
                                    type="checkbox"
                                    checked={selected.has(e.name)}
                                    onChange={(ev) => {
                                      const next = new Set(selected);
                                      if (ev.target.checked) next.add(e.name);
                                      else next.delete(e.name);
                                      setSelected(next);
                                    }}
                                  />
                                </td>
                                <td className="entry-name">
                                  <span className="entry-icon">
                                    <Icon d={e.is_dir ? ICONS.folder : ICONS.file} size={15} />
                                  </span>
                                  {row.display}
                                  {e.is_dir ? "/" : ""}
                                </td>
                                <td className="num mono">{human(e.size)}</td>
                                <td className="num mono">
                                  {e.compressed_size != null ? human(e.compressed_size) : "—"}
                                </td>
                                <td className="num mono">
                                  {e.compressed_size != null && e.size > 0
                                    ? `${((e.compressed_size / e.size) * 100).toFixed(0)}%`
                                    : "—"}
                                </td>
                              </tr>
                            );
                          })}
                        </tbody>
                      </table>
                      {browseRows.length > 500 && (
                        <div className="list-foot">
                          {tr("showingFirst", { n: browseRows.length })}
                        </div>
                      )}
                      {browseRows.length === 0 && (
                        <div className="list-foot">{tr("noMatch", { q: filter })}</div>
                      )}
                      {selected.size > 0 && (
                        <div className="list-foot">
                          <button
                            className="btn btn-amber small"
                            disabled={busy}
                            onClick={doExtractSelected}
                          >
                            {tr("extractSelected", { n: selected.size })}
                          </button>
                          <button className="link-btn" onClick={() => setSelected(new Set())}>
                            {tr("clearAll")}
                          </button>
                        </div>
                      )}
                    </div>

                    {previewEntry && (
                      <aside className="card preview-card">
                        <div className="preview-head">
                          <strong>{baseName(previewEntry.name)}</strong>
                          <button
                            className="icon-btn"
                            aria-label={tr("cancel")}
                            onClick={() => {
                              setPreviewEntry(null);
                              setPreview(null);
                            }}
                          >
                            <Icon d={ICONS.x} size={15} />
                          </button>
                        </div>
                        <div className="preview-meta mono">
                          {human(previewEntry.size)}
                          {previewEntry.compressed_size != null &&
                            ` · ${human(previewEntry.compressed_size)} ${tr("packed").toLowerCase()}`}
                        </div>
                        {previewKind(previewEntry.name) === "image" && preview && (
                          <img
                            className="preview-img"
                            alt={baseName(previewEntry.name)}
                            src={`data:${mimeOf(previewEntry.name)};base64,${preview.base64}`}
                          />
                        )}
                        {previewKind(previewEntry.name) === "pdf" && preview && (
                          <iframe
                            className="preview-pdf"
                            title={baseName(previewEntry.name)}
                            src={`data:application/pdf;base64,${preview.base64}`}
                          />
                        )}
                        {previewKind(previewEntry.name) === "text" && preview && (
                          <pre className="preview-text">
                            {new TextDecoder().decode(
                              Uint8Array.from(atob(preview.base64), (c) => c.charCodeAt(0))
                            )}
                          </pre>
                        )}
                        {!previewKind(previewEntry.name) && (
                          <p className="preview-none">{tr("noPreview")}</p>
                        )}
                        {preview?.truncated && (
                          <p className="preview-none">{tr("previewTruncated")}</p>
                        )}
                        {entrySha && <div className="sha mono">SHA-256&nbsp; {entrySha}</div>}
                        <div className="result-actions">
                          <button
                            className="btn btn-dark small"
                            onClick={async () => {
                              setSelected(new Set([previewEntry.name]));
                            }}
                          >
                            {tr("extractThis")}
                          </button>
                          {!entrySha && (
                            <button
                              className="btn btn-outline small"
                              onClick={async () => {
                                if (!isTauri) return desktopOnly();
                                try {
                                  setEntrySha(
                                    await invoke<string>("entry_sha256", {
                                      archive: archivePath,
                                      entry: previewEntry.name,
                                      password: archivePassword || null,
                                    })
                                  );
                                } catch (e) {
                                  showToast(String(e));
                                }
                              }}
                            >
                              SHA-256
                            </button>
                          )}
                        </div>
                      </aside>
                    )}
                  </div>
                </>
              )}
            </section>
          )}

          {view === "search" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">{tr("search").toUpperCase()}</div>
                  <h1>{tr("searchTitle")}</h1>
                  <p className="sub">{tr("searchSub")}</p>
                </div>
                <button
                  className="btn btn-dark"
                  onClick={async () => {
                    if (!isTauri) return desktopOnly();
                    const picked = await openDialog({ directory: true, title: tr("pickFolder") });
                    if (picked) {
                      setSearchFolder(picked as string);
                      void runSearch(picked as string, searchQuery);
                    }
                  }}
                >
                  {tr("pickFolder")}
                </button>
              </div>
              <div className="browse-tools">
                <label className="search-box">
                  <Icon d={ICONS.search} size={15} />
                  <input
                    placeholder={tr("searchPlaceholder")}
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && searchFolder)
                        void runSearch(searchFolder, searchQuery);
                    }}
                  />
                </label>
                <button
                  className="btn btn-amber"
                  disabled={!searchFolder || searching}
                  onClick={() => runSearch(searchFolder, searchQuery)}
                >
                  {searching ? tr("searching") : tr("search")}
                </button>
              </div>
              {searchFolder && <p className="sub" style={{ marginBottom: 14 }}>{searchFolder}</p>}
              {searchResult && (
                <>
                  <div className="card info-strip">
                    <span>
                      {tr("searchStats", {
                        archives: searchResult.archives_indexed,
                        entries: searchResult.entries_indexed,
                        skipped: searchResult.skipped,
                      })}
                    </span>
                    <span><strong>{searchResult.hits.length}</strong> {tr("entries")}</span>
                  </div>
                  {searchResult.hits.length === 0 ? (
                    <div className="dropzone slim">
                      <p className="drop-title">{tr("noResults")}</p>
                    </div>
                  ) : (
                    <div className="card table-card">
                      <table>
                        <thead>
                          <tr><th>{tr("name")}</th><th>{tr("archive")}</th><th className="num">{tr("size")}</th></tr>
                        </thead>
                        <tbody>
                          {searchResult.hits.map((hit, i) => (
                            <tr
                              key={`${hit.archive}-${hit.entry}-${i}`}
                              onClick={async () => {
                                setView("browse");
                                await loadArchive(hit.archive);
                              }}
                            >
                              <td className="entry-name">{hit.entry}</td>
                              <td className="search-hit-archive">{baseName(hit.archive)}</td>
                              <td className="num mono">{human(hit.size)}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  )}
                </>
              )}
            </section>
          )}

          {view === "history" && (
            <section>
              <div className="page-head">
                <div>
                  <div className="eyebrow">{tr("history").toUpperCase()}</div>
                  <h1>{tr("historyTitle")}</h1>
                  <p className="sub">{tr("historySub")}</p>
                </div>
                {history.length > 0 && (
                  <button className="btn btn-outline small" onClick={async () => {
                    if (isTauri) await invoke("clear_history").catch(() => {});
                    setHistory([]);
                  }}>{tr("clearHistory")}</button>
                )}
              </div>
              {history.length === 0 ? (
                <div className="dropzone slim">
                  <p className="drop-title">{tr("nothingYet")}</p>
                  <p className="drop-sub">{tr("nothingSub")}</p>
                  <div className="drop-actions">
                    <button className="btn btn-dark" onClick={() => setView("compress")}>{tr("compressBtn")}</button>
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
                      <button className="link-btn" onClick={() => openFolder(h.path)}>{tr("open")}</button>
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
              <p className="about-tag">{tr("aboutTag")}</p>
              <p className="about-body">{tr("aboutBody")}</p>
              <div className="about-grid">
                <div className="card about-card"><label>{tr("version")}</label><strong>{VERSION}</strong></div>
                <div className="card about-card"><label>{tr("license")}</label><strong>{tr("licenseVal")}</strong></div>
                <div className="card about-card"><label>{tr("builtWith")}</label><strong>Rust · Tauri · React</strong></div>
                <div className="card about-card"><label>{tr("cliIncluded")}</label><strong className="mono">boltarc compress / extract / bench</strong></div>
              </div>
              <div className="card credit-card">
                <label>{tr("appearance")}</label>
                <strong className="credit-name">{tr("theme")} · {tr("language")}</strong>
                <div className="credit-links">
                  <div className="segmented">
                    <button className={theme === "light" ? "active" : ""} onClick={() => setTheme("light")}>{tr("light")}</button>
                    <button className={theme === "dark" ? "active" : ""} onClick={() => setTheme("dark")}>{tr("dark")}</button>
                  </div>
                  <div className="segmented">
                    <button className={lang === "en" ? "active" : ""} onClick={() => setLang("en")}>English</button>
                    <button className={lang === "bn" ? "active" : ""} onClick={() => setLang("bn")}>বাংলা</button>
                  </div>
                </div>
              </div>
              <div className="card credit-card">
                <label>{tr("explorer")}</label>
                <strong className="credit-name">{tr("rightClickMenu")}</strong>
                <span>{tr("rightClickDesc")}</span>
                <div className="credit-links">
                  <button
                    className="btn btn-dark"
                    disabled={!isTauri || !ctxMenu?.supported}
                    onClick={toggleContextMenu}
                  >
                    {ctxMenu?.enabled ? tr("removeMenu") : tr("addMenu")}
                  </button>
                </div>
                {ctxMenu && (
                  <p className="copyright">
                    {ctxMenu.supported
                      ? ctxMenu.enabled
                        ? tr("menuAdded")
                        : tr("menuNotAdded")
                      : tr("menuWindowsOnly")}
                  </p>
                )}
              </div>
              <div className="card credit-card">
                <label>{tr("explorer")}</label>
                <strong className="credit-name">{tr("win11Menu")}</strong>
                <span>{tr("win11MenuDesc")}</span>
                <div className="credit-links">
                  <button
                    className="btn btn-dark"
                    disabled={!isTauri || !win11Menu?.supported || win11Busy}
                    onClick={toggleWin11Menu}
                  >
                    {win11Busy
                      ? tr("win11Working")
                      : win11Menu?.win11_enabled
                        ? tr("disableWin11Menu")
                        : tr("enableWin11Menu")}
                  </button>
                </div>
                {win11Menu && (
                  <p className="copyright">
                    {!win11Menu.supported
                      ? tr("menuWindowsOnly")
                      : win11Menu.win11_enabled
                        ? tr("win11MenuOn")
                        : win11Menu.payload_present
                          ? tr("win11MenuOff")
                          : tr("win11MenuMissing")}
                  </p>
                )}
                {win11Error && (
                  <p className="copyright" style={{ whiteSpace: "pre-wrap" }}>{win11Error}</p>
                )}
                <strong className="credit-name">{tr("classicMenu")}</strong>
                <span>{tr("classicMenuDesc")}</span>
                <div className="credit-links">
                  <button
                    className="btn"
                    disabled={!isTauri || !win11Menu?.supported || win11Busy}
                    onClick={toggleClassicMenu}
                  >
                    {win11Menu?.classic_menu ? tr("classicMenuOffBtn") : tr("classicMenuOnBtn")}
                  </button>
                </div>
                {win11Menu?.supported && (
                  <p className="copyright">
                    {win11Menu.classic_menu ? tr("classicMenuOn") : tr("classicMenuOff")}
                  </p>
                )}
              </div>
              <div className="card credit-card">
                <label>{tr("createdBy")}</label>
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
        <span>{busy ? tr("working") : tr("ready")}</span>
        {progress && busy && (
          <span className="mono">{human(progress.speed_bps)}/s · {pct.toFixed(0)}%</span>
        )}
        <span className="status-right mono">
          {archiveInfo
            ? `${baseName(archiveInfo.path)} · ${human(archiveInfo.archive_size)}`
            : items.length
              ? `${items.length} · ${human(totalInput)}`
              : "ZIP · TAR.ZST · TAR.GZ · 7Z · RAR"}
        </span>
      </footer>

      {passwordAsk && (
        <PasswordModal
          label={tr("passwordPrompt")}
          unlockLabel={tr("unlock")}
          cancelLabel={tr("cancel")}
          onCancel={() => setPasswordAsk(null)}
          onSubmit={(pw) => {
            const ask = passwordAsk;
            setPasswordAsk(null);
            ask.retry(pw);
          }}
        />
      )}
      {quickJob && (
        <div className="modal-backdrop">
          <div className="card modal quick-card" role="status">
            <div className="quick-title">
              {quickJob.report
                ? tr("quickDone", {
                    name: baseName(quickJob.report.output_path),
                    size: human(quickJob.report.bytes_out),
                  })
                : quickJob.error
                  ? tr("quickFailed", { err: quickJob.error })
                  : tr("quickCompressing", { format: quickJob.format })}
            </div>
            {!quickJob.report && !quickJob.error && (
              <>
                <div className="progress-track">
                  <div
                    className="progress-bar"
                    style={{
                      width: `${
                        progress && progress.bytes_total > 0
                          ? Math.min(100, (progress.bytes_done / progress.bytes_total) * 100)
                          : 8
                      }%`,
                    }}
                  />
                </div>
                {progress?.current_file && (
                  <div className="progress-meta">{progress.current_file}</div>
                )}
              </>
            )}
            <div className="quick-actions">
              {quickJob.report && (
                <button
                  className="btn btn-amber"
                  onClick={() => void invoke("open_folder", { path: quickJob.report!.output_path })}
                >
                  {tr("openFolder")}
                </button>
              )}
              {!quickJob.report && !quickJob.error ? (
                <button className="btn btn-outline" onClick={() => void invoke("cancel_current")}>
                  {tr("cancel")}
                </button>
              ) : (
                <button className="btn btn-outline" onClick={() => setQuickJob(null)}>
                  {tr("close")}
                </button>
              )}
            </div>
          </div>
        </div>
      )}
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}

function PasswordModal(props: {
  label: string;
  unlockLabel: string;
  cancelLabel: string;
  onCancel: () => void;
  onSubmit: (pw: string) => void;
}) {
  const [pw, setPw] = useState("");
  return (
    <div className="modal-backdrop" onClick={props.onCancel}>
      <div className="card modal" onClick={(e) => e.stopPropagation()}>
        <p className="modal-title">🔒 {props.label}</p>
        <input
          type="password"
          autoFocus
          value={pw}
          onChange={(e) => setPw(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && pw) props.onSubmit(pw);
            if (e.key === "Escape") props.onCancel();
          }}
        />
        <div className="form-actions">
          <button className="btn btn-amber" disabled={!pw} onClick={() => props.onSubmit(pw)}>
            {props.unlockLabel}
          </button>
          <button className="btn btn-outline" onClick={props.onCancel}>
            {props.cancelLabel}
          </button>
        </div>
      </div>
    </div>
  );
}

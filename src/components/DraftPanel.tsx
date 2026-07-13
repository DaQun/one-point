import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { invoke } from "@tauri-apps/api/core";

export interface DraftPanelProps {
  onBack: () => void;
}

function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

export function DraftPanel({ onBack }: DraftPanelProps) {
  const [cells, setCells] = useState<string[]>([""]);
  const [results, setResults] = useState<(string | null)[]>([null]);
  const [loading, setLoading] = useState(true);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [focusIndex, setFocusIndex] = useState(0);
  const cellsRef = useRef(cells);
  const resultsRef = useRef(results);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const evalTimers = useRef<Map<number, ReturnType<typeof setTimeout>>>(new Map());
  /** Bumped on structural cell changes so in-flight evals are ignored. */
  const evalGen = useRef(0);
  /** Only force caret-to-end after Enter creates a new cell. */
  const placeCaretAtEndRef = useRef(false);
  const textareaRefs = useRef<Map<number, HTMLTextAreaElement>>(new Map());

  cellsRef.current = cells;
  resultsRef.current = results;

  const persist = useCallback(async (next: string[]) => {
    try {
      await invoke("save_draft", { cells: next });
      setError(null);
    } catch (e) {
      setError(errMsg(e));
    }
  }, []);

  const scheduleSave = useCallback(
    (next: string[]) => {
      if (saveTimer.current) clearTimeout(saveTimer.current);
      saveTimer.current = setTimeout(() => {
        saveTimer.current = null;
        void persist(next);
      }, 250);
    },
    [persist],
  );

  const cancelAllEvals = useCallback(() => {
    evalTimers.current.forEach((t) => clearTimeout(t));
    evalTimers.current.clear();
    evalGen.current += 1;
  }, []);

  const scheduleEval = useCallback((index: number, text: string) => {
    const existing = evalTimers.current.get(index);
    if (existing) clearTimeout(existing);
    const genAtSchedule = evalGen.current;
    const t = setTimeout(() => {
      evalTimers.current.delete(index);
      void (async () => {
        try {
          const r = await invoke<string | null>("eval_simple_expr", { input: text });
          if (genAtSchedule !== evalGen.current) return;
          setResults((prev) => {
            const copy = [...prev];
            while (copy.length <= index) copy.push(null);
            copy[index] = r;
            resultsRef.current = copy;
            return copy;
          });
        } catch {
          if (genAtSchedule !== evalGen.current) return;
          setResults((prev) => {
            const copy = [...prev];
            while (copy.length <= index) copy.push(null);
            copy[index] = null;
            resultsRef.current = copy;
            return copy;
          });
        }
      })();
    }, 80);
    evalTimers.current.set(index, t);
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const data = await invoke<{ cells: string[] }>("get_draft");
        if (cancelled) return;
        const list =
          Array.isArray(data?.cells) && data.cells.length > 0 ? data.cells : [""];
        setCells(list);
        cellsRef.current = list;
        setResults(list.map(() => null));
        list.forEach((text, i) => scheduleEval(i, text));
        setError(null);
      } catch (e) {
        if (!cancelled) setError(errMsg(e));
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [scheduleEval]);

  // Flush pending save and cancel evals on unmount (latest cellsRef).
  useEffect(() => {
    return () => {
      if (saveTimer.current) {
        clearTimeout(saveTimer.current);
        saveTimer.current = null;
      }
      evalTimers.current.forEach((t) => clearTimeout(t));
      evalTimers.current.clear();
      void invoke("save_draft", { cells: cellsRef.current }).catch(() => {
        /* unmount: ignore */
      });
    };
  }, []);

  useEffect(() => {
    const el = textareaRefs.current.get(focusIndex);
    if (!el) return;
    el.focus();
    if (placeCaretAtEndRef.current) {
      placeCaretAtEndRef.current = false;
      const len = el.value.length;
      el.setSelectionRange(len, len);
    }
  }, [focusIndex, cells.length]);

  const updateCell = useCallback(
    (index: number, value: string) => {
      setCells((prev) => {
        const next = [...prev];
        next[index] = value;
        cellsRef.current = next;
        scheduleSave(next);
        return next;
      });
      scheduleEval(index, value);
    },
    [scheduleSave, scheduleEval],
  );

  const onEnterCopyAndNew = useCallback(
    async (index: number) => {
      const text = cellsRef.current[index] ?? "";

      // Flush pending debounce for this cell: sync eval before copy.
      const pending = evalTimers.current.get(index);
      if (pending) {
        clearTimeout(pending);
        evalTimers.current.delete(index);
      }

      let result: string | null = null;
      try {
        result = await invoke<string | null>("eval_simple_expr", { input: text });
        setResults((prev) => {
          const copy = [...prev];
          while (copy.length <= index) copy.push(null);
          copy[index] = result;
          resultsRef.current = copy;
          return copy;
        });
      } catch {
        result = resultsRef.current[index] ?? null;
      }

      const toCopy = result ?? text;
      try {
        if (toCopy.length > 0) {
          await invoke("copy_draft_text", { text: toCopy });
          setStatus(result != null ? `已复制结果：${result}` : "已复制当前格");
        } else {
          setStatus("空格，未复制");
        }
        setError(null);
      } catch (e) {
        setError(errMsg(e));
      }

      // Structural insert: drop all pending/in-flight evals (indices shift).
      cancelAllEvals();

      setCells((prev) => {
        const next = [...prev];
        next.splice(index + 1, 0, "");
        cellsRef.current = next;
        scheduleSave(next);
        return next;
      });
      setResults((prev) => {
        const next = [...prev];
        next.splice(index + 1, 0, null);
        resultsRef.current = next;
        return next;
      });
      placeCaretAtEndRef.current = true;
      setFocusIndex(index + 1);
    },
    [scheduleSave, cancelAllEvals],
  );

  const onKeyDown = useCallback(
    (index: number, e: ReactKeyboardEvent<HTMLTextAreaElement>) => {
      if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
        e.preventDefault();
        void onEnterCopyAndNew(index);
      }
      // Shift+Enter: default newline in textarea
    },
    [onEnterCopyAndNew],
  );

  const removeCell = useCallback(
    (index: number) => {
      // Structural remove: drop all pending/in-flight evals (indices shift).
      cancelAllEvals();
      setCells((prev) => {
        if (prev.length <= 1) {
          const next = [""];
          cellsRef.current = next;
          scheduleSave(next);
          return next;
        }
        const next = prev.filter((_, i) => i !== index);
        cellsRef.current = next;
        scheduleSave(next);
        return next;
      });
      setResults((prev) => {
        if (prev.length <= 1) {
          const next = [null];
          resultsRef.current = next;
          return next;
        }
        const next = prev.filter((_, i) => i !== index);
        resultsRef.current = next;
        return next;
      });
      setFocusIndex((fi) => Math.max(0, Math.min(fi, Math.max(0, cellsRef.current.length - 1))));
    },
    [scheduleSave, cancelAllEvals],
  );

  return (
    <section className="draft-panel">
      <header className="draft-panel__header">
        <h2>草稿</h2>
        <button type="button" className="settings-back" onClick={onBack}>
          返回
        </button>
      </header>

      <p className="draft-panel__hint">
        Enter 复制（有算式则复制结果）并新建格；Shift+Enter 换行
      </p>

      {error ? (
        <p className="draft-status draft-status--error" role="alert">
          {error}
        </p>
      ) : null}
      {status ? (
        <p className="draft-status">
          {status}
          <button type="button" className="linkish" onClick={() => setStatus(null)}>
            关闭
          </button>
        </p>
      ) : null}

      {loading ? (
        <p className="draft-empty">加载中…</p>
      ) : (
        <ul className="draft-list">
          {cells.map((text, index) => (
            <li key={index} className="draft-cell">
              <div className="draft-cell__row">
                <span className="draft-cell__index" aria-hidden>
                  {index + 1}
                </span>
                <textarea
                  className="draft-cell__input"
                  rows={Math.min(6, Math.max(2, text.split("\n").length))}
                  value={text}
                  placeholder="输入文本或算式…"
                  aria-label={`草稿第 ${index + 1} 格`}
                  ref={(el) => {
                    if (el) textareaRefs.current.set(index, el);
                    else textareaRefs.current.delete(index);
                  }}
                  onChange={(e) => updateCell(index, e.target.value)}
                  onKeyDown={(e) => onKeyDown(index, e)}
                  onFocus={() => setFocusIndex(index)}
                />
                <button
                  type="button"
                  className="draft-cell__remove"
                  title="删除此格"
                  aria-label={`删除第 ${index + 1} 格`}
                  onClick={() => removeCell(index)}
                >
                  ×
                </button>
              </div>
              {results[index] != null ? (
                <div className="draft-cell__result" title="算式结果（Enter 时复制此值）">
                  = {results[index]}
                </div>
              ) : null}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

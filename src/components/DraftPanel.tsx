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
        void persist(next);
      }, 250);
    },
    [persist],
  );

  const scheduleEval = useCallback((index: number, text: string) => {
    const existing = evalTimers.current.get(index);
    if (existing) clearTimeout(existing);
    const t = setTimeout(() => {
      void (async () => {
        try {
          const r = await invoke<string | null>("eval_simple_expr", { input: text });
          setResults((prev) => {
            const copy = [...prev];
            while (copy.length <= index) copy.push(null);
            copy[index] = r;
            resultsRef.current = copy;
            return copy;
          });
        } catch {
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
      if (saveTimer.current) clearTimeout(saveTimer.current);
      evalTimers.current.forEach((t) => clearTimeout(t));
    };
  }, [scheduleEval]);

  useEffect(() => {
    const el = textareaRefs.current.get(focusIndex);
    if (el) {
      el.focus();
      // Place caret at end after Enter-created cell.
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
      const result = resultsRef.current[index];
      const toCopy = result ?? text;
      try {
        if (toCopy.length > 0) {
          await invoke("copy_draft_text", { text: toCopy });
          setStatus(result ? `已复制结果：${result}` : "已复制当前格");
        } else {
          setStatus("空格，未复制");
        }
        setError(null);
      } catch (e) {
        setError(errMsg(e));
      }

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
      setFocusIndex(index + 1);
    },
    [scheduleSave],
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
    [scheduleSave],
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
              {results[index] ? (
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

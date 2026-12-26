// Botão "Testar conexão" com resultado inline. Falha de conexão chega como 200 `{ ok: false }`;
// erros HTTP (permissão, validação) são mostrados como falha com a mensagem da API.
import { useEffect, useRef, useState } from "react";
import type { ConnectionTestResult } from "../api/types";
import { useT } from "../i18n";
import { fmtDuration } from "../lib/format";

type State = { kind: "idle" } | { kind: "running" } | { kind: "done"; result: ConnectionTestResult };

export function ConnectionTest({
  run,
  label,
  className = "btn-link",
  disabled,
  resetKey,
}: {
  run: () => Promise<ConnectionTestResult>;
  label?: string;
  className?: string;
  disabled?: boolean;
  /** Quando muda (ex.: fonte associada trocada), o resultado anterior é descartado. */
  resetKey?: unknown;
}) {
  const t = useT();
  const [state, setState] = useState<State>({ kind: "idle" });
  const seq = useRef(0);

  useEffect(() => {
    seq.current++;
    setState({ kind: "idle" });
  }, [resetKey]);

  async function test() {
    const my = ++seq.current;
    setState({ kind: "running" });
    let result: ConnectionTestResult;
    try {
      result = await run();
    } catch (e) {
      result = { ok: false, elapsed_ms: 0, message: e instanceof Error ? e.message : String(e) };
    }
    if (my === seq.current) setState({ kind: "done", result });
  }

  return (
    <span className="conn-test">
      <button type="button" className={className} onClick={test} disabled={disabled || state.kind === "running"}>
        {state.kind === "running" ? t("conn.testing") : (label ?? t("conn.test"))}
      </button>
      {state.kind === "done" && (
        <span
          className={`conn-result ${state.result.ok ? "ok" : "fail"}`}
          role="status"
          title={state.result.message}
        >
          {state.result.ok ? "✓ " : "✗ "}
          {state.result.ok ? t("conn.ok", { time: fmtDuration(state.result.elapsed_ms) }) : state.result.message}
        </span>
      )}
    </span>
  );
}

import type { ReactNode } from "react";
import { PartsBar, type Part } from "../../shared/components/PartsBar";
import { useEscape } from "../../shared/escape";
import { compact, number } from "../../shared/format";
import { useHeat } from "../../shared/heat";
import { Icon } from "../../shared/icons";
import type { SeriesTone } from "../../shared/types";

export function Panel({ title, hint, close, children, actions }: {
  title: string;
  hint?: string;
  close: () => void;
  children: ReactNode;
  actions?: ReactNode;
}) {
  useEscape(true, close);
  return (
    <aside aria-label={title}>
      <div className="head">
        <span className="title">{title}</span>
        <span className="hint cut">{hint}</span>
        <button className="close" title="Close  Esc" aria-label="Close" onClick={close}>
          <Icon name="xmark" size={12} />
        </button>
      </div>
      <div className="hairline" />
      <div className="body digits">{children}</div>
      {actions && (
        <>
          <div className="hairline" />
          <div className="actions">{actions}</div>
        </>
      )}
    </aside>
  );
}

export function Section({ title, note, children }: { title: string; note?: string; children: ReactNode }) {
  return (
    <section>
      <div className="line">
        <b className="heading">{title}</b>
        <span className="note cut">{note}</span>
      </div>
      {children}
    </section>
  );
}

export type Fact = [name: string, value: string, help: string];

export function Facts({ facts }: { facts: Fact[] }) {
  return (
    <div className="facts">
      {facts.map(([name, value, help]) => (
        <div key={name} title={help}>
          <span className="secondary">{name}</span>
          <b>{value}</b>
        </div>
      ))}
    </div>
  );
}

export function Parts({ parts }: { parts: (Part & { amount: string })[] }) {
  return (
    <>
      <PartsBar parts={parts} />
      <div className="parts-key">
        {parts.map(({ name, amount, color, title }) => (
          <span key={name} className="line" title={title}>
            <i style={{ background: color }} />
            <span className="secondary">{name}</span>
            <span className="end">{amount}</span>
          </span>
        ))}
      </div>
    </>
  );
}

export function TokenMakeup({ reads, writes, fresh, output, tone, missing = "" }: {
  reads: number | null;
  writes: number | null;
  fresh: number | null;
  output: number | null;
  tone: SeriesTone;
  /** Why a value is not there. */
  missing?: string;
}) {
  const heat = useHeat();
  const part = (name: string, value: number | null, shade: number) => ({
    name,
    value: value ?? 0,
    amount: compact(value, 4),
    color: heat(tone, shade),
    title: value == null ? missing : number(value) + " tokens",
  });
  return (
    <Parts
      parts={[
        part("Cache reads", reads, 4),
        part("Cache writes", writes, 2),
        part("New input", fresh, 5),
        part("Output", output, 6),
      ]}
    />
  );
}

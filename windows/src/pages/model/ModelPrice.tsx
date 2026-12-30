import { useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { dollars, number, shortDay } from "../../shared/format";
import { COST_NOTE } from "../../shared/models";
import { usePopup } from "../../shared/popup";
import { useApp } from "../../shared/state";
import type { ModelUsage, TokenRates } from "../../shared/types";

const text = (rate: number) => String(Number(rate.toPrecision(6)));

export function ModelPrice({ model }: { model: ModelUsage }) {
  const { name, ownPrice, listPrice, stats } = model;
  const { computers } = useApp();
  // One computer needs no name.
  const source = computers.length > 1 && ownPrice?.origin && ownPrice.asOf != null
    ? `Set on ${ownPrice.origin.name}, ${shortDay(new Date(ownPrice.asOf))}` : "Custom price";
  const { open, setOpen, root } = usePopup(name);
  const summary = (source: string, { input, output }: TokenRates) =>
    `${source}  $${text(input)} in · $${text(output)} out per 1M`;
  return (
    <div className="price" ref={root}>
      <span className="secondary cut" title={COST_NOTE}>
        {ownPrice
          ? summary(source, ownPrice.standard)
          : listPrice
            ? summary("List price", listPrice.standard)
            : // Dated, prefixed and tiered IDs use the price of the model that they name.
              stats.estimate
              ? "Priced as the model it names"
              : "No list price found"}
      </span>
      {/* Responses without a model ID can come from different models, so they share no price. */}
      {name && (
        <button className="command" aria-expanded={open} onClick={() => setOpen(!open)}>
          {ownPrice ? "Edit price" : "Set price"}
        </button>
      )}
      {open && <PriceEditor model={model} below={root.current!} close={() => setOpen(false)} />}
    </div>
  );
}

const FIELDS = [
  ["input", "Input", "Required"],
  ["output", "Output", "Required"],
  ["read", "Cache reads", "Same as input"],
  ["write", "Cache writes", "Same as input"],
] as const;
type Draft = Record<(typeof FIELDS)[number][0], string>;

/** Zero is a valid price, for example for a model that runs on this PC. */
export function ratesOf(draft: Draft): TokenRates | null {
  const amount = (value: string, blank: number | null = null) => {
    const digits = value.trim();
    if (!digits) return blank;
    const rate = /^\$?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(digits) ? Number(digits.replace("$", "")) : NaN;
    return rate <= 1e6 ? rate : null;
  };
  // A blank cache price bills those tokens as regular input, as the form says.
  const [input, output] = [amount(draft.input), amount(draft.output)];
  const [read, write] = [amount(draft.read, input), amount(draft.write, input)];
  return input == null || output == null || read == null || write == null ? null : { input, output, read, write };
}

function PriceEditor({ model, below, close }: { model: ModelUsage; below: HTMLElement; close: () => void }) {
  const { setModelPrice } = useApp();
  const { name, ownPrice, listPrice } = model;
  const known = (ownPrice ?? listPrice)?.standard;
  const [draft, setDraft] = useState<Draft>({
    input: known ? text(known.input) : "",
    output: known ? text(known.output) : "",
    read: known?.read == null ? "" : text(known.read),
    write: known?.write == null ? "" : text(known.write),
  });
  const form = useRef<HTMLFormElement>(null);
  // The panel scrolls and would cut the form, so it has a place of its own in the window.
  const [top, setTop] = useState(0);
  useLayoutEffect(() => {
    setTop(Math.min(below.getBoundingClientRect().bottom + 6, window.innerHeight - form.current!.offsetHeight - 10));
    form.current!.querySelector("input")!.focus();
  }, [below]);
  const rates = ratesOf(draft);
  const save = (next: TokenRates | null) => {
    close();
    void setModelPrice(name, next);
  };
  const hour = listPrice?.standard.write1h;
  return (
    <form
      className="price-editor glass-panel"
      ref={form}
      style={{ top }}
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        if (rates) save(rates);
      }}
    >
      <div>
        <b className="heading">USD per 1M tokens</b>
        <span className="secondary cut" title={name}>{name}</span>
      </div>
      <div className="fields">
        {FIELDS.map(([key, label, blank]) => (
          <label key={key}>
            {label}
            <input
              className="digits"
              value={draft[key]}
              placeholder={blank}
              onChange={({ target: { value } }) => setDraft((last) => ({ ...last, [key]: value }))}
            />
          </label>
        ))}
      </div>
      <span className="secondary">
        Applies to every response logged as this ID, past and future. A blank cache price uses the input price.
        {hour != null &&
          ` Custom rates cover all cache writes. The list price is ${dollars(hour)} for those that last an hour.`}
        {listPrice?.above != null &&
          ` Custom rates apply at any prompt size. The list price changes above ${number(listPrice.above)} tokens.`}
      </span>
      <div className="line">
        {ownPrice && (
          <button type="button" className="command" onClick={() => save(null)}>
            {listPrice ? "Use list price" : "Remove price"}
          </button>
        )}
        <button type="button" className="command end" onClick={close}>Cancel</button>
        <button
          className="command"
          disabled={!rates}
          title={rates ? "Save this price" : "Enter input and output prices from 0 to 1,000,000"}
        >
          Save
        </button>
      </div>
    </form>
  );
}

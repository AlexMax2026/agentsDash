import { createContext, useContext } from "react";
import { useFitting } from "../../shared/size";
import { ANSWER, EDIT, RUN, WAITS, type TrackKey } from "./words";

export const Lights = createContext<(key: TrackKey | null) => void>(() => {});

export function useLights(key: TrackKey) {
  const light = useContext(Lights);
  return { onMouseEnter: () => light(key), onMouseLeave: () => light(null) };
}

export function TrackSwatch({ mark }: { mark: TrackKey | number }) {
  const wait = typeof mark === "number";
  const key = wait ? WAITS[mark].key : mark;
  return (
    <svg className="track-swatch" width={key === "prompt" ? 7 : key === "failed" ? 2.5 : 11} height={13} aria-hidden="true">
      {key === "you" ? (
        <path d="M0 5.7h11v1.6h-11zM.2 6.5a2.8 2.8 0 1 1 5.6 0a2.8 2.8 0 1 1-5.6 0z" fill="var(--aqua)" />
      ) : key === "prompt" ? (
        <path d="M0 4h7L3.5 8.5z" fill="var(--primary-ink)" />
      ) : key === "failed" ? (
        <path d="M0 3.5h2.5v6h-2.5z" fill="var(--danger)" />
      ) : (
        <>
          <path d="M0 6h11v1h-11z" fill="var(--mark)" />
          {mark === ANSWER ? (
            <path d="M.5 .5h10v5h-10z" fill="none" stroke="var(--think)" />
          ) : (
            <path d={`M0 ${key === "run" ? 7 : 0}h11v6h-11z`} fill={`var(--${key})`} />
          )}
        </>
      )}
    </svg>
  );
}

function Key({ mark, name, note }: { mark: TrackKey; name: string; note: string }) {
  return (
    <span className={`label key-${mark}`} title={note} {...useLights(mark)}>
      <TrackSwatch mark={mark} />
      {name}
    </span>
  );
}

export function TrackLegend({ multiple }: { multiple: boolean }) {
  const [row, format] = useFitting<HTMLDivElement>(2, "legend");
  const waitKey = (wait: number) => {
    const { key, note, title } = WAITS[wait];
    const name = format ? title : ["Think", "Write", "Edit", "Run"][wait];
    return <Key key={key} mark={key} name={name} note={note} />;
  };
  return (
    <div className={format === 2 ? "track-legend" : "track-legend compact"} ref={row}>
      {format === 2 && <b>Server</b>}
      {[0, 1, EDIT].map(waitKey)}
      {format === 2 && <b>{multiple ? "Your computers" : "Local"}</b>}
      {waitKey(RUN)}
      <Key mark="prompt" name="Prompt" note="Prompt timestamp" />
      <Key mark="failed" name="Failed" note="A call returned an error." />
    </div>
  );
}

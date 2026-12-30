export function Placeholder({ day = false }: { day?: boolean }) {
  return (
    <div className="placeholder" aria-hidden="true">
      <div className={day ? "metrics day" : "metrics"}>
        {Array.from({ length: day ? 4 : 5 }, (_, i) => (
          <span key={i}>
            <i style={{ width: 86, height: 12 }} />
            <i style={{ width: 120, height: 24 }} />
          </span>
        ))}
      </div>
      <div className="hairline" />
      <div className="lines" style={{ height: day ? 312 : 294 }}>
        {Array.from({ length: 7 }, (_, i) => <i key={i} />)}
      </div>
      <div className="hairline" />
    </div>
  );
}

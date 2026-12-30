import { useLayoutEffect, useRef, useState, type RefObject } from "react";

export function useSize<E extends HTMLElement>(): [RefObject<E | null>, { width: number; height: number }] {
  const ref = useRef<E>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const element = ref.current!;
    const measure = () => {
      const { clientWidth: width, clientHeight: height } = element;
      setSize((last) => (last.width === width && last.height === height ? last : { width, height }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, size];
}

let family = "";
export function textWidth(text: string, size: number, weight = 400): number {
  family ||= getComputedStyle(document.body).fontFamily;
  const ruler = (canvas ??= document.createElement("canvas")).getContext("2d")!;
  ruler.font = `${weight} ${size}px ${family}`;
  return ruler.measureText(text).width;
}
let canvas: HTMLCanvasElement | undefined;

/**
 * How many of `most` items fit side by side. The ref goes on the row, which fills the free space and hides
 * what is too wide. `names` tells one set of items from another.
 */
export function useFitting<E extends HTMLElement>(most: number, names: string): [RefObject<E | null>, number] {
  const [ref, { width }] = useSize<E>();
  const key = `${width} ${names}`;
  const [found, setFound] = useState({ key, count: most });
  const count = found.key === key ? found.count : most;
  // One item gives way after the other, before anything is painted.
  useLayoutEffect(() => {
    const { scrollWidth, clientWidth } = ref.current!;
    if (count > 0 && scrollWidth > clientWidth) setFound({ key, count: count - 1 });
  });
  return [ref, count];
}

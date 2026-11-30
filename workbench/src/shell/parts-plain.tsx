import { useRef, useState } from 'react';

/** Copies a text. While it says that it did, it is as wide as it was. */
export function Copy({ text, label, done, className = 'copy' }: { text: string | (() => string); label: string; done: string; className?: string }) {
  const [copied, setCopied] = useState(false);
  const ref = useRef<HTMLButtonElement>(null);
  const width = useRef<number>(undefined);
  return <button ref={ref} type="button" className={className} style={{ minWidth: width.current }} onClick={async () => {
    width.current = ref.current?.offsetWidth;
    await navigator.clipboard.writeText(typeof text === 'function' ? text() : text);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1400);
  }}><span aria-live="polite">{copied ? done : label}</span></button>;
}

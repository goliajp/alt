import type { Text } from '../i18n';

/** How a command ended, in words, from what the service writes of it; what is no such thing is told as written. */
export function outcomeText(outcome: string, t: Text): string {
  let told: unknown;
  try { told = JSON.parse(outcome); } catch { return outcome; }
  if (typeof told !== 'object' || told === null || !('kind' in told)) return outcome;
  const { kind, code, number } = told as { kind: unknown; code?: unknown; number?: unknown };
  if (kind === 'exit' && typeof code === 'number') return t.outcomeExit.replace('{code}', String(code));
  if (kind === 'signal' && typeof number === 'number') return t.outcomeSignal.replace('{number}', String(number));
  if (kind === 'timeout') return t.outcomeTimeout;
  if (kind === 'unknown') return t.outcomeUnknown;
  return outcome;
}

/** Why evidence does not count, each reason in words; a reason this does not know is told by its code. */
export function reasonTexts(reason: string, t: Text): string[] {
  return reason.split(',').map(code => code.trim()).filter(Boolean).map(code => {
    const [word, ...name] = code.split(':');
    const text = (t as Record<string, string>)[`why_${word}`];
    return text ? text.replace('{name}', name.join(':')) : code;
  });
}

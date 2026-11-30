import { Fragment, useMemo } from 'react';
import { shown } from '../invisible';
import { languageFor } from './languages';
import { highlightLimit, lex } from './lex';
import type { Token } from './lex';

export { highlightLimit };

export function Tokens({ tokens }: { tokens: Token[] }) {
  return <>{tokens.map((token, index) => token.kind ? <span key={index} className={`tok-${token.kind}`}>{shown(token.text)}</span> : <Fragment key={index}>{shown(token.text)}</Fragment>)}</>;
}
/** `text` with the colours of the language `language` names, or as it is where the language is not known. */
export function Highlighted({ language, text }: { language: string; text: string }) {
  const tokens = useMemo(() => {
    const known = text.length <= highlightLimit ? languageFor(language) : undefined;
    return known ? lex(text, known) : undefined;
  }, [language, text]);
  return tokens ? <Tokens tokens={tokens}/> : <>{shown(text)}</>;
}

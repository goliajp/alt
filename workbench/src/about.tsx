import type { Text } from './i18n';
import { Copy } from './shell/parts-plain';

/** What a visitor who is not signed in is told of the instance, beside the form. */
export function About({ t }: { t: Text }) {
  const address = `${location.origin}/git/`;
  const login = `alt auth login ${location.origin}`;
  return <aside className="about" aria-labelledby="about-title">
    <h2 id="about-title">{t.aboutWhatTitle}</h2>
    <p>{t.aboutWhat.replace('{host}', location.host)}</p>
    <h2>{t.aboutCloneTitle}</h2>
    {['alt', 'git'].map(tool => <div className="cmd" key={tool}><span>{tool} clone {address}<span className="slot">&lt;{t.aboutRepositoryName}&gt;</span></span></div>)}
    <h2>{t.aboutNoAccountTitle}</h2>
    <p>{t.aboutNoAccount}</p>
    <div className="cmd"><span>{login}</span><Copy text={login} label={t.copy} done={t.copied}/></div>
  </aside>;
}

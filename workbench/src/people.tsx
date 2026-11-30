import { useState } from 'react';
import { NativeSelect } from '@golia/ui/controls';
import type { Page, Profile, Repository, Signer } from './api';
import * as browse from './data/browse';
import { subjectOf } from './format';
import { displayed, shown } from './invisible';
import type { Text } from './i18n';
import { Link } from './router/nav';
import { href } from './router/routes';
import { Empty, Shown, useLoad, useResource } from './resource';
import { useApp } from './shell/context';
import { Panel, Time, Work } from './shell/parts';

/**
 * Who signed a commit, as the service says it: every place that shows an author
 * or a committer shows it with this. `brief` is the name alone, for a column.
 */
export function Signed({ signer, t, detail, brief }: { signer: Signer; t: Text; detail?: boolean; brief?: boolean }) {
  const account = signer.account;
  // an account that goes by no name any more is asked for and shown by its id
  const named = account && (account.login_name ?? account.id);
  const name = account ? <Link href={`/people/${encodeURIComponent(named!)}`}>{displayed(signer.name || named!)}</Link> : <span>{displayed(signer.name)}</span>;
  if (brief) return <span className="signed" data-account={named}>{name}</span>;
  return <span className="signed" data-account={named}>
    {name}
    {account?.login_name && <span className="signed-login">@{account.login_name}</span>}
    {signer.email && <span className="signed-email">{displayed(signer.email)}</span>}
    {signer.email_withheld && <span className="signed-withheld" data-withheld>{t.emailWithheld}</span>}
    {account?.disabled && <span className="signed-disabled">{t.stateDisabled}</span>}
    {detail && signer.written && <span className="signed-written" title={t.writtenNote}>{t.writtenAs}: {displayed(signer.written.name)} &lt;{displayed(signer.written.email)}&gt;</span>}
  </span>;
}

/** The commits of one repository that a page shows as this account's. */
function PersonCommits({ name }: { name: string }) {
  const { t } = useApp();
  const repositories = useResource<Page<Repository>>('/web/repositories');
  const names = (repositories.value?.items ?? []).map(item => item.scope.repository_instance_id);
  const [chosen, choose] = useState('');
  const repository = chosen || names[0] || '';
  const [revision, refresh] = useState(0);
  const commits = useLoad(`person-commits:${repository}:${name}`, async signal => repository ? browse.history(repository, undefined, { author: name }, signal) : null, revision);
  if (repositories.value && names.length === 0) return null;
  return <>
    <div className="toolbar"><h2 className="section-title">{t.recentCommits}</h2><span className="grow"/>
      {names.length > 1 && <NativeSelect aria-label={t.repository} value={repository} onChange={event => choose(event.target.value)}>{names.map(item => <option key={item}>{item}</option>)}</NativeSelect>}</div>
    <Panel><Shown state={commits} t={t} retry={() => refresh(value => value + 1)} costly>{page => !page || page.items.length === 0 ? <Empty title={t.personNoCommitsTitle.replace('{repository}', repository)}>{t.personNoCommitsBody}</Empty> : <table className="grid">
      <thead><tr><th>{t.message}</th><th className="fit hide-sm">{t.repository}</th><th className="fit">{t.time}</th><th className="fit">{t.commitId}</th></tr></thead>
      <tbody>{page.items.map(commit => <tr key={commit.oid} data-row>
        <td className="clip subject"><Link href={href({ page: 'commit', repository, oid: commit.oid })}>{shown(subjectOf(commit.message).subject)}</Link></td>
        <td className="fit hide-sm"><Link className="mono" href={href({ page: 'repo', repository })}>{repository}</Link></td>
        <td className="fit"><Time ms={Number(commit.timestamp) * 1000}/></td>
        <td className="fit"><Link className="mono" href={href({ page: 'commit', repository, oid: commit.oid })}>{commit.oid.slice(0, 8)}</Link></td>
      </tr>)}</tbody>
    </table>}</Shown></Panel>
  </>;
}

/** What an account shows of itself to everyone who is signed in. */
export function PersonPage({ name }: { name: string }) {
  const { t, session } = useApp();
  const [revision, refresh] = useState(0);
  const resource = useResource<{ account: Profile | null }>(`/web/accounts/${encodeURIComponent(name)}`, revision);
  const kinds = { human: t.kindHuman, agent: t.kindAgent, service: t.kindService, managed: t.kindManaged } as Record<string, string>;
  const account = resource.value?.account;
  const own = account && account.id === session.user.id;
  return <Work right={account ? <>
    <section><h3>{t.profile}</h3><dl className="kv" data-person={account.login_name ?? account.id}>
      <div className="kv-row"><dt>{t.loginName}</dt><dd data-field="login-name">{account.login_name ?? t.noLoginName}</dd></div>
      <div className="kv-row"><dt>{t.displayName}</dt><dd data-field="display-name">{account.display_name}</dd></div>
      <div className="kv-row"><dt>{t.accountKind}</dt><dd>{kinds[account.kind] ?? account.kind}</dd></div>
      <div className="kv-row"><dt>{t.publicEmail}</dt><dd data-field="public-email">{account.public_email ?? t.noPublicEmail}</dd></div>
    </dl></section>
    {own && <section><h3>{t.thisIsYou}</h3><p className="small"><Link href="/settings/account">{t.editNames}</Link></p><p className="small"><Link href="/settings/emails">{t.manageEmails}</Link></p></section>}
  </> : undefined}>
    <Shown state={resource} t={t} retry={() => refresh(value => value + 1)}>{value => !value.account ? <div data-person="unknown"><Empty title={t.personUnknown} actions={<Link className="button button-secondary button-small" href="/repos">{t.backToRepos}</Link>}>{t.personUnknownBody.replace('{name}', name)}</Empty></div> : <>
      <h1 className="page-title">{value.account.display_name}{value.account.login_name && <span className="muted mono handle">@{value.account.login_name}</span>}</h1>
      {value.account.disabled && <p className="notice" data-person="disabled">{t.personDisabled}</p>}
      <PersonCommits name={value.account.login_name ?? value.account.id}/>
    </>}</Shown>
  </Work>;
}

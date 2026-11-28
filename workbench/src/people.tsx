import { useState } from 'react';
import { repoPath, type CommitDetail, type Profile, type Signer } from './api';
import { documentHash } from './documents';
import type { Text } from './i18n';
import { Failure, Loading, useResource } from './resource';
import { Heading } from './views';

/** Who signed a commit, as the service says it: every place that shows an author or a committer shows it with this. */
export function Signed({ signer, t, detail }: { signer: Signer; t: Text; detail?: boolean }) {
  const account = signer.account;
  // an account that goes by no name any more is asked for and shown by its id
  const named = account && (account.login_name ?? account.id);
  return <span className="signed" data-account={named}>
    {account ? <a href={documentHash({ kind: 'account', name: named! })} onClick={event => event.stopPropagation()}>{signer.name || named}</a> : <span>{signer.name}</span>}
    {account?.login_name && <span className="signed-login">@{account.login_name}</span>}
    {signer.email && <span className="signed-email">{signer.email}</span>}
    {signer.email_withheld && <span className="signed-withheld" data-withheld>{t.emailWithheld}</span>}
    {account?.disabled && <span className="signed-disabled">{t.stateDisabled}</span>}
    {detail && signer.written && <span className="signed-written" title={t.writtenNote}>{t.writtenAs}: {signer.written.name} &lt;{signer.written.email}&gt;</span>}
  </span>;
}
const when = (signer: Signer) => signer.at === null ? '' : new Date(Number(signer.at) * 1000).toLocaleString();
/** The commit a directory is shown under: what it says, and who it is by. */
export function CommitHeader({ repository, commit, t }: { repository: string; commit: string; t: Text }) {
  const [revision, refresh] = useState(0);
  const resource = useResource<CommitDetail>(repoPath(repository, `/commits/${commit}`), revision);
  if (resource.error) return <Failure error={resource.error} t={t} retry={() => refresh(value => value + 1)}/>;
  if (!resource.value) return <Loading t={t}/>;
  return <section className="commit-header" data-commit={resource.value.oid}>
    <p className="commit-message">{resource.value.message.split('\n')[0]}</p>
    <dl className="record-fields">
      <div data-signed="author"><dt>{t.author}</dt><dd><Signed signer={resource.value.author} t={t} detail/> <time>{when(resource.value.author)}</time></dd></div>
      <div data-signed="committer"><dt>{t.committer}</dt><dd><Signed signer={resource.value.committer} t={t} detail/> <time>{when(resource.value.committer)}</time></dd></div>
    </dl>
  </section>;
}
/** What an account shows of itself to everyone who is signed in. */
export function PersonView({ name, t }: { name: string; t: Text }) {
  const [revision, refresh] = useState(0);
  const resource = useResource<{ account: Profile | null }>(`/web/accounts/${encodeURIComponent(name)}`, revision);
  const kinds = { human: t.kindHuman, agent: t.kindAgent, service: t.kindService, managed: t.kindManaged } as Record<string, string>;
  const account = resource.value?.account;
  return <><Heading title={account?.display_name || name} t={t} refresh={() => refresh(value => value + 1)}/>
    {resource.error ? <Failure error={resource.error} t={t} retry={() => refresh(value => value + 1)}/> : !resource.value ? <Loading t={t}/> : !account ? <p className="message" data-person="unknown">{t.personUnknown}</p> : <>
      {account.disabled && <p className="message attention" data-person="disabled">{t.personDisabled}</p>}
      <dl className="record-fields" data-person={account.login_name ?? account.id}>
        <div><dt>{t.loginName}</dt><dd data-field="login-name">{account.login_name ?? t.noLoginName}</dd></div>
        <div><dt>{t.displayName}</dt><dd data-field="display-name">{account.display_name}</dd></div>
        <div><dt>{t.accountKind}</dt><dd>{kinds[account.kind] ?? account.kind}</dd></div>
        <div><dt>{t.publicEmail}</dt><dd data-field="public-email">{account.public_email ?? t.noPublicEmail}</dd></div>
      </dl>
    </>}
  </>;
}

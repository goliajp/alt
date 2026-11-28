import { useState, type ReactNode } from 'react';
import { Button, Field, Input } from '@golia/ui/controls';
import { Dialog } from '@golia/ui/Dialog';
import { api, ApiError } from './api';
import type { Text } from './i18n';
import { errorText } from './resource';

const refusals: Record<string, keyof Text> = {
  'login name is taken': 'refusedNameTaken',
  'login name is reserved': 'refusedNameReserved',
  'login name: 1 to 39 lower-case letters, digits and hyphens, no hyphen at either end': 'refusedNameForm',
  "login name is what another actor goes by: its tokens and grants are not this account's": 'refusedNameActor',
  'display name': 'refusedDisplayName',
  'password: 12 characters at least, and 1024 bytes at most': 'refusedPassword',
  'password policy': 'refusedPassword',
  'this account does not sign in with a password': 'refusedNoPassword',
  'address is already on this account': 'refusedEmailThere',
  'the primary address stays: make another address the primary one first': 'refusedEmailPrimary',
  'no such address of this account': 'refusedEmailUnknown',
  'no verified address of this account': 'refusedEmailUnverified',
  'no unverified address of this account': 'refusedEmailUnknown',
  'address is verified by another account': 'refusedEmailElsewhere',
  'address is held by the account it was removed from': 'refusedEmailHeld',
  'this account only reads: it changes nothing of itself': 'refusedReadOnly',
  'the last active administrator account stays one': 'refusedLastAdministrator',
  'cannot disable the active administrator': 'refusedOwnState',
  'five addresses of this account wait to be verified: no more is added until one is verified or removed': 'refusedEmailWaiting',
  'account is merged or closed': 'refusedClosed',
  'unknown account': 'refusedUnknownAccount',
};
const generic = 'The request precondition is not satisfied; inspect its current state';
/** After how long a request may be made again, in the largest unit that says it. */
export function retryIn(seconds: number, t: Text) {
  const [text, count] = seconds < 3600 ? [t.tryAgainMinutes, Math.max(1, Math.ceil(seconds / 60))] : seconds < 172800 ? [t.tryAgainHours, Math.ceil(seconds / 3600)] : [t.tryAgainDays, Math.ceil(seconds / 86400)];
  return text.replace('{n}', String(count));
}
/**
 * What a refused change of an account says, in the language of the page. One
 * that was refused for how often it was made says so only where the server
 * said when it may be made again; `often` is what to say of it where the
 * change is not an attempt at a password.
 */
export function settingsError(error: unknown, t: Text, often?: string) {
  if (error instanceof ApiError && !error.uncertain && error.status === 409) {
    if (error.retryAfter !== null) return `${often ?? t.tooManyAttempts} ${retryIn(error.retryAfter, t)}`;
    if (error.detail.startsWith('email address:')) return t.emailRule;
    if (error.detail.startsWith('this instance has no email key') || error.detail.startsWith('the email key file')) return t.refusedNoKey;
    const known = refusals[error.detail];
    if (known) return t[known];
    // a reason this page has no words for is said as the server said it
    if (error.detail && error.detail !== generic) return error.detail;
  }
  return errorText(error, t);
}
/**
 * Runs a change that the server may ask a fresh proof of identity for. Asked,
 * it shows the dialog, and runs the change once more after the proof. The proof
 * is a password now; `methods` is what the server offers, the first one first.
 */
export function useGuard(t: Text, loginName: string) {
  const [asked, setAsked] = useState<{ done: (proved: boolean) => void } | null>(null);
  const [busy, setBusy] = useState(false), [failure, setFailure] = useState('');
  async function run<T>(change: () => Promise<T>): Promise<T> {
    try { return await change(); }
    catch (error) {
      if (!(error instanceof ApiError) || error.status !== 428) throw error;
      const proved = await new Promise<boolean>(done => setAsked({ done }));
      if (!proved) throw error;
      return await change();
    }
  }
  const close = (proved: boolean) => { asked?.done(proved); setAsked(null); setFailure(''); };
  const dialog: ReactNode = <Dialog open={asked !== null} onClose={() => close(false)} title={t.confirmTitle} closeLabel={t.close}>
    <form className="settings-form" data-form="confirm" onSubmit={async event => {
      event.preventDefault();
      const form = event.currentTarget, password = new FormData(form).get('password');
      setBusy(true); setFailure('');
      try { await api.request('/web/account/confirm', { method: 'password', password }); form.reset(); close(true); }
      catch (error) { setFailure(error instanceof ApiError && error.status === 403 ? t.wrongPassword : settingsError(error, t)); }
      finally { setBusy(false); }
    }}>
      <p>{t.confirmHint}</p>
      <input type="text" name="username" autoComplete="username" value={loginName} readOnly hidden/>
      <Field label={t.password}><Input name="password" type="password" autoComplete="current-password" required maxLength={1024} autoFocus/></Field>
      {failure && <p role="alert" className="failure">{failure}</p>}
      <Button type="submit" variant="primary" busy={busy}>{t.confirmAction}</Button>
    </form>
  </Dialog>;
  return { run, dialog };
}
export type Guard = ReturnType<typeof useGuard>;

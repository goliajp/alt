export const peopleEn = {
  committer: 'Committer', publicEmail: 'Public email', noPublicEmail: 'No public email',
  personDisabled: 'This account is disabled.', personUnknown: 'There is no account by this name.',
  writtenAs: 'In the commit object', writtenNote: 'Shown only to this account and to super administrators.',
  emailWithheld: 'Email not public', noLoginName: 'No login name',
} as const;
type Copy = { [K in keyof typeof peopleEn]: string };
export const peopleZh: Copy = {
  committer: '提交者', publicEmail: '公开邮箱', noPublicEmail: '没有公开邮箱',
  personDisabled: '这个账户已停用', personUnknown: '没有这个名字的账户',
  writtenAs: '提交对象里写的是', writtenNote: '只对这个账户本人和超级管理员显示',
  emailWithheld: '邮箱未公开', noLoginName: '没有登录名',
};
export const peopleJa: Copy = {
  committer: 'コミッター', publicEmail: '公開メールアドレス', noPublicEmail: '公開メールアドレスなし',
  personDisabled: 'このアカウントは無効です', personUnknown: 'この名前のアカウントはありません',
  writtenAs: 'コミットオブジェクトの記載', writtenNote: 'このアカウント本人とスーパー管理者にのみ表示されます',
  emailWithheld: 'メールアドレス非公開', noLoginName: 'ログイン名なし',
};

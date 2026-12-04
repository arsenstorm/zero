// The account's mail: plain text, no tracking, one link at most. Sent with Cloudflare Email Service's binding (EMAIL),
// or, where MAIL = "record" on a localhost origin (the tests and account.sh), kept in this isolate for /api/test/mail.

export type Mail = { to: string; subject: string; text: string };

export type MailEnv = {
  EMAIL?: SendEmail;
  /** The sender: an address on a domain onboarded to Email Sending. */
  MAIL_FROM?: string;
  /** "record" keeps mail here instead of sending it; read only on a localhost origin. */
  MAIL?: string;
  ORIGIN: string;
};

const outbox: Mail[] = [];

export const recording = (env: MailEnv) =>
  env.MAIL === "record" && new URL(env.ORIGIN).hostname === "localhost";

export const recorded = () => outbox;

/** Never throws: a mail that can't go is logged, so its route answers the same either way. */
export async function send(env: MailEnv, mail: Mail) {
  if (recording(env)) {
    outbox.push(mail);
    return;
  }
  if (!(env.EMAIL && env.MAIL_FROM)) {
    console.error(
      "mail: no EMAIL binding or MAIL_FROM; not sent:",
      mail.subject
    );
    return;
  }
  try {
    await env.EMAIL.send({
      from: { email: env.MAIL_FROM, name: "Zero" },
      subject: mail.subject,
      text: mail.text,
      to: mail.to,
    });
  } catch (error) {
    console.error(
      "mail: not sent:",
      mail.subject,
      (error as { code?: string }).code ?? error
    );
  }
}

const IGNORE = "If you didn't ask for this, you can ignore this e-mail.";
const NOT_YOU =
  "If this wasn't you, sign in and change your password, or use your passkey or backup code, now.";

export const words = {
  already: (origin: string) => ({
    subject: "You already have a Zero account",
    text: `Someone tried to sign up for Zero with this e-mail, and you already have an account.\n\nSign in at ${origin}. If you forgot your password, select "Forgot password" there.\n\n${IGNORE}`,
  }),
  backupNew: () => ({
    subject: "A new Zero backup code was made",
    text: `A new backup code was made for your Zero account. The one before it no longer works.\n\n${NOT_YOU}`,
  }),
  backupUsed: () => ({
    subject: "Your Zero backup code was used",
    text: `Your backup code was used to sign in to your Zero account. It no longer works: a new one was shown then.\n\n${NOT_YOU}`,
  }),
  changeEmail: (url: string, next: string) => ({
    subject: "Confirm the change of your Zero e-mail",
    text: `To change your Zero account's e-mail to ${next}, open this link:\n\n${url}\n\nThen confirm the new address from the mail sent to it.\n\n${IGNORE} If you didn't ask, someone may be signed in to your account: sign in and change your password.`,
  }),
  deleted: () => ({
    subject: "Your Zero account was deleted",
    text: "Your Zero account was deleted. Your machines keep their data and their Secret Key.",
  }),
  machine: () => ({
    subject: "A machine was added to your Zero account",
    text: `A machine was added to your Zero account. It is listed only: it reaches none of your machines without your Secret Key or your approval.\n\n${NOT_YOU}`,
  }),
  passkeyAdded: () => ({
    subject: "A passkey was added to your Zero account",
    text: `A passkey was added to your Zero account.\n\n${NOT_YOU}`,
  }),
  passkeyRemoved: () => ({
    subject: "A passkey was removed from your Zero account",
    text: `A passkey was removed from your Zero account.\n\n${NOT_YOU}`,
  }),
  passwordChanged: () => ({
    subject: "Your Zero password was changed",
    text: `The password of your Zero account was changed.\n\n${NOT_YOU}`,
  }),
  passwordReset: () => ({
    subject: "Your Zero password was reset",
    text: `The password of your Zero account was reset by e-mail, and every session was signed out.\n\n${NOT_YOU}`,
  }),
  reset: (url: string) => ({
    subject: "Reset your Zero password",
    text: `To set a new password for your Zero account, open this link within 30 minutes:\n\n${url}\n\nThe link works once.\n\n${IGNORE}`,
  }),
  resetOff: (origin: string) => ({
    subject: "Reset your Zero password",
    text: `Someone asked to reset your Zero password. Reset by e-mail is off for your account, because it has a passkey.\n\nSign in at ${origin} with your passkey, or with your e-mail and your backup code. Then you can set a new password.\n\n${IGNORE}`,
  }),
  newEmail: (url: string) => ({
    subject: "Confirm your new e-mail for Zero",
    text: `To make this your Zero account's e-mail, open this link within an hour:\n\n${url}\n\n${IGNORE}`,
  }),
  verify: (url: string) => ({
    subject: "Confirm your e-mail for Zero",
    text: `To confirm this e-mail for your Zero account, open this link within an hour. The page asks for the password you signed up with.\n\n${url}\n\nIf you didn't sign up, ignore this e-mail: without that password, the link confirms nothing.`,
  }),
};

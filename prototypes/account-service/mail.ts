import nodemailer from 'nodemailer'
import type SMTPTransport from 'nodemailer/lib/smtp-transport/index.js'

export type MailKind = 'verify' | 'reset'

export interface MailOptions {
  smtp: SMTPTransport.Options
  from: string
}

interface MailRecipient {
  token: string
  user: { email: string }
}

// Never pass mail, recipients, SMTP errors or config to a logger.
export function createMail(origin: string, { smtp, from }: MailOptions) {
  const transport = nodemailer.createTransport({
    ...smtp,
    disableFileAccess: true,
    disableUrlAccess: true,
    connectionTimeout: 5000,
    greetingTimeout: 5000,
    socketTimeout: 10000,
  })
  const pending = new Set<Promise<unknown>>()
  let unavailableUntil = 0

  // Keep the response independent of SMTP latency and recipient existence.
  // A delivery failure closes *all* mail-producing routes briefly.
  function mail(kind: MailKind) {
    return async ({ token, user }: MailRecipient) => {
      const verify = kind === 'verify'
      const action = verify ? 'Verify your email' : 'Reset your password'
      const link = `${origin}/#${kind}=${encodeURIComponent(token)}`
      const job = transport.sendMail({
        from,
        to: user.email,
        subject: `Stream I/O · ${action}`,
        text: [
          `${action} for your Stream I/O account within ${verify ? 'one hour' : '15 minutes'}.`,
          link,
          'Only continue if you requested this. Otherwise, ignore this message. Do not share the link.',
        ].join('\n\n'),
        textEncoding: 'base64',
      }).catch(() => {
        unavailableUntil = Date.now() + 30000
        console.warn('Account email delivery failed. Check SMTP configuration and availability.')
      }).finally(() => pending.delete(job))
      pending.add(job)
    }
  }

  return {
    mail,
    ready: () => pending.size < 8 && Date.now() >= unavailableUntil,
    async close() {
      await Promise.all(pending)
      transport.close()
    },
  }
}

import { randomBytes } from 'node:crypto'
import { setTimeout as delay } from 'node:timers/promises'
import { base32 } from '@better-auth/utils/base32'
import { createOTP } from '@better-auth/utils/otp'
import { SMTPServer } from 'smtp-server'
import { startService } from '../server.js'

// Read the same base32 key a player would import. Offset 1 allows a second
// fresh TOTP immediately after enrollment within the accepted clock drift.
export async function currentCode(totpURI, offset = 0) {
  const url = new URL(totpURI)
  const key = base32.decode(url.searchParams.get('secret'))
  return createOTP(key).hotp(Math.floor(Date.now() / 30000) + offset)
}

function messageLink(message) {
  const [headers, ...parts] = message.split('\r\n\r\n')
  let text = parts.join('\r\n\r\n')
  if (/content-transfer-encoding: base64/i.test(headers)) text = Buffer.from(text, 'base64').toString()
  return text.match(/^http:\/\/127\.0\.0\.1:\d+\/#(?:verify|reset)=\S+/m)?.[0]
}

// No external delivery, filesystem mailbox, console output or public inbox
// route. A test reads the received link directly from this process.
export async function startFixture({ assets, rejectMail = false, databasePath = ':memory:', secret = randomBytes(48).toString('base64') } = {}) {
  const links = []
  const smtp = new SMTPServer({
    disabledCommands: ['AUTH', 'STARTTLS'],
    disableReverseLookup: true,
    size: 8192,
    onData(stream, session, done) {
      let message = ''
      stream.on('data', chunk => { if (!stream.sizeExceeded) message += chunk })
      stream.once('end', () => {
        if (rejectMail || stream.sizeExceeded) return done(new Error('Delivery refused'))
        const link = messageLink(message)
        if (!link || links.length >= 16) return done(new Error('Invalid test mail'))
        links.push(link)
        done()
      })
    },
  })
  await new Promise((resolve, reject) => {
    smtp.once('error', reject)
    smtp.listen(0, '127.0.0.1', resolve)
  })
  const closeMail = () => new Promise(resolve => smtp.close(resolve))
  try {
    const { origin, close } = await startService({
      assets, databasePath, secret, port: 0,
      from: 'sender@example.invalid',
      smtp: { host: '127.0.0.1', port: smtp.server.address().port, ignoreTLS: true },
    })
    let closing
    return {
      origin,
      async nextMail(kind) {
        for (let i = 0; i < 200; i++) {
          const index = links.findIndex(link => link.startsWith(`${origin}/#${kind}=`))
          if (index >= 0) return links.splice(index, 1)[0]
          await delay(25)
        }
        throw new Error('Timed out waiting for synthetic account email')
      },
      close: () => closing ??= close().finally(closeMail),
    }
  } catch (error) {
    await closeMail()
    throw error
  }
}

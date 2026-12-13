import { randomBytes } from 'node:crypto'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'
import type { MailKind } from '../mail.ts'
import { currentCode, startFixture } from './fixture.ts'

type Request =
  | { operation: 'start' | 'stop' }
  | { operation: 'mail', kind: MailKind }
  | { operation: 'totp', uri: string, offset: number }

// Control the disposable fixture over private stdio. The Rust client makes
// every account HTTP request itself. No mailbox or authenticator HTTP routes.
const input = createInterface({ input: process.stdin, crlfDelay: Infinity })
const options = {
  assets: fileURLToPath(new URL('./assets/', import.meta.url)),
  databasePath: process.env.STREAM_IO_TEST_ACCOUNT_DATABASE,
  secret: randomBytes(48).toString('base64'),
}
let service: Awaited<ReturnType<typeof startFixture>> | undefined
try {
  for await (const line of input) {
    const request = JSON.parse(line) as Request
    let response: unknown
    switch (request.operation) {
      case 'start':
        if (service) throw new Error('Already running')
        service = await startFixture(options)
        response = { origin: service.origin, smtpPort: service.smtpPort }
        break
      case 'stop':
        await service?.close()
        await service?.close()
        service = undefined
        response = null
        break
      case 'mail':
        if (!service) throw new Error('Fixture is stopped')
        response = await service.nextMail(request.kind)
        break
      case 'totp':
        response = await currentCode(request.uri, request.offset)
        break
    }
    process.stdout.write(JSON.stringify(response) + '\n')
  }
} catch {
  process.exitCode = 1
} finally {
  input.close()
  await service?.close()
}

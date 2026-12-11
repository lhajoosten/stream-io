import { readFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { isAbsolute, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { fileURLToPath } from 'node:url'
import { z } from 'zod'
import { createAccounts, failure, mailActions } from './accounts.js'
import { createMail } from './mail.js'

const ui = fileURLToPath(new URL('../laptop-client-ui/dist-accounts/', import.meta.url))
const security = {
  'Content-Security-Policy': [
    "default-src 'none'", "script-src 'self'", "style-src 'self'", "connect-src 'self'",
    "img-src 'self' data:", "base-uri 'none'", "form-action 'none'", "frame-ancestors 'none'",
  ].join('; '),
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'no-referrer',
  'Cache-Control': 'no-store',
  'Cross-Origin-Resource-Policy': 'same-origin',
}

export function configuration(env) {
  const domain = z.hostname().refine(host => host.includes('.'))
  const schema = z.object({
    ACCOUNT_ORIGIN: z.url({ protocol: /^https$/ }).refine(url => url === new URL(url).origin),
    ACCOUNT_DATABASE: z.string().refine(isAbsolute),
    ACCOUNT_SECRET: z.base64().refine(value => Buffer.byteLength(value, 'base64') >= 32),
    ACCOUNT_PORT: z.coerce.number().int().min(1).max(65535).default(8787),
    SMTP_HOST: domain,
    SMTP_FROM: z.email(),
    SMTP_USER: z.string().min(1),
    SMTP_PASSWORD: z.string().min(1),
  })
  const config = schema.safeParse(env)
  if (!config.success) throw new Error('Invalid account service configuration')
  const c = config.data
  return {
    origin: c.ACCOUNT_ORIGIN, databasePath: c.ACCOUNT_DATABASE, secret: c.ACCOUNT_SECRET,
    port: c.ACCOUNT_PORT, from: c.SMTP_FROM,
    smtp: {
      host: c.SMTP_HOST, port: 465, secure: true,
      auth: { user: c.SMTP_USER, pass: c.SMTP_PASSWORD },
      tls: { minVersion: 'TLSv1.2', rejectUnauthorized: true },
    },
  }
}

function send(res, { status, data, cookies }) {
  if (cookies?.length) res.setHeader('Set-Cookie', cookies)
  res.writeHead(status, { ...security, 'Content-Type': 'application/json' })
  res.end(JSON.stringify(data))
}

async function serveUI({ method, url }, res, assets) {
  const entry = url === '/' || url === '/index.html'
  if (method !== 'GET' || (!entry && !/^\/assets\/[\w.-]+\.(js|css)$/.test(url))) {
    return send(res, failure(404, 'NOT_FOUND'))
  }
  const type = entry ? 'text/html' : url.endsWith('.js') ? 'text/javascript' : 'text/css'
  const content = await readFile(join(assets, entry ? 'index.html' : url))
  res.writeHead(200, { ...security, 'Content-Type': `${type}; charset=utf-8` })
  res.end(content)
}

async function readBody(req) {
  const chunks = []
  let length = 0
  for await (const chunk of req) {
    length += chunk.length
    if (length > 8192) return null
    chunks.push(chunk)
  }
  try {
    return JSON.parse(Buffer.concat(chunks).toString())
  } catch {
    return null
  }
}

// Single-owner service. Do not trust client-supplied forwarding headers as a
// rate-limit identity. Also limit access at the owner's HTTPS reverse proxy.
function limit(max) {
  let reset = 0
  let count = 0
  return () => {
    if (Date.now() >= reset) {
      count = 0
      reset = Date.now() + 60000
    }
    return ++count <= max
  }
}

export async function startService({ origin, databasePath, secret, port, smtp, from, assets = ui }) {
  await readFile(join(assets, 'index.html'))
  const database = new DatabaseSync(databasePath)
  const allow = limit(90)
  const allowMail = limit(12)
  const allowLogin = limit(20)
  let accounts
  let delivery
  let queue = Promise.resolve()
  let queued = 0

  async function serve(req, res) {
    if (!accounts) return send(res, failure(503, 'SERVICE_UNAVAILABLE'))
    const { headers, url, method } = req
    if (headers.host !== new URL(origin).host ||
        (headers.origin && headers.origin !== origin)) return send(res, failure(403, 'FORBIDDEN'))
    if (!url.startsWith('/api/auth/')) return serveUI(req, res, assets)
    const path = url.slice('/api/auth'.length)
    const session = path === '/get-session'
    if (method !== (session ? 'GET' : 'POST')) return send(res, failure(405, 'METHOD_NOT_ALLOWED'))
    if ((headers['sec-fetch-site'] && headers['sec-fetch-site'] !== 'same-origin') ||
        (!session && (headers.origin !== origin || headers['content-type']?.split(';')[0] !== 'application/json'))) {
      return send(res, failure(403, 'FORBIDDEN'))
    }
    if (!allow() || (mailActions.has(path) && !allowMail()) || (path === '/sign-in/email' && !allowLogin())) {
      return send(res, failure(429, 'TOO_MANY_REQUESTS'))
    }
    const input = session ? {} : await readBody(req)
    if (!input) return send(res, failure(400, 'INVALID_INPUT'))

    // Serialize account operations on this single SQLite connection. Keep a
    // bounded queue so multiple requests cannot interleave session transitions.
    if (queued >= 8) return send(res, failure(503, 'SERVICE_UNAVAILABLE'))
    queued++
    const result = queue.then(() => {
      if (res.destroyed || (mailActions.has(path) && !delivery.ready())) return failure(503, 'SERVICE_UNAVAILABLE')
      return accounts(path, input, headers.cookie)
    })
    queue = result.catch(() => {}).finally(() => { queued-- })
    send(res, await result)
  }

  const server = createServer({ headersTimeout: 10000, requestTimeout: 15000 }, (req, res) => {
    serve(req, res).catch(() => send(res, failure(503, 'SERVICE_UNAVAILABLE')))
  })
  server.maxConnections = 64
  let closing
  function close() {
    return closing ??= (async () => {
      if (server.listening) await new Promise(resolve => server.close(resolve))
      await queue
      await delivery?.close()
      database.close()
    })()
  }
  try {
    await new Promise((resolve, reject) => {
      server.once('error', reject)
      server.listen(port, '127.0.0.1', resolve)
    })
    origin ??= `http://127.0.0.1:${server.address().port}`
    delivery = createMail(origin, { smtp, from })
    accounts = await createAccounts({ database, origin, secret, mail: delivery.mail })
    return { origin, close }
  } catch (error) {
    await close()
    throw error
  }
}

if (import.meta.main) {
  process.umask(0o077)
  try {
    const { close } = await startService(configuration(process.env))
    process.once('SIGINT', close)
    process.once('SIGTERM', close)
    console.log('Stream I/O account service listening on loopback.')
  } catch {
    console.error('Unable to start. Check the accounts build, configuration, database and port.')
    process.exitCode = 1
  }
}

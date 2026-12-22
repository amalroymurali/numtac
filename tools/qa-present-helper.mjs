// Shared CDP helpers for the Present QA scripts (dev tooling only).

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

export function cdpBase(port = process.env.QA_PORT ?? '9222') {
  return `http://127.0.0.1:${port}`
}

export async function listPages(cdp) {
  const pages = await (await fetch(`${cdp}/json`)).json()
  return pages.filter((candidate) => candidate.type === 'page')
}

export async function closeTarget(cdp, id) {
  try {
    await fetch(`${cdp}/json/close/${id}`)
  } catch {
    // Already gone.
  }
}

export async function cleanupPopupTargets(cdp) {
  for (const page of await listPages(cdp)) {
    if (page.url.includes('present-preview=1')) await closeTarget(cdp, page.id)
  }
  const started = Date.now()
  while (Date.now() - started < 3000) {
    if (!(await listPages(cdp)).some((page) => page.url.includes('present-preview=1'))) return
    await sleep(100)
  }
}

export async function waitForPopupGone(cdp, timeout = 8000) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    if (!(await listPages(cdp)).some((page) => page.url.includes('present-preview=1'))) return true
    await sleep(100)
  }
  return false
}

export class Cdp {
  constructor(socket) {
    this.socket = socket
    this.nextId = 1
    this.pending = new Map()
    this.closed = false
    socket.addEventListener('message', (event) => {
      const message = JSON.parse(event.data)
      if (message.id && this.pending.has(message.id)) {
        const { resolve, reject } = this.pending.get(message.id)
        this.pending.delete(message.id)
        if (message.error) reject(new Error(JSON.stringify(message.error)))
        else resolve(message.result)
      }
    })
    socket.addEventListener('close', () => {
      this.closed = true
      for (const { reject } of this.pending.values()) {
        reject(new Error('CDP target closed'))
      }
      this.pending.clear()
    })
  }

  send(method, params = {}) {
    const id = this.nextId++
    this.socket.send(JSON.stringify({ id, method, params }))
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }))
  }

  async evaluate(expression, userGesture = false) {
    const result = await this.send('Runtime.evaluate', {
      expression,
      returnByValue: true,
      awaitPromise: true,
      userGesture,
    })
    if (result.exceptionDetails) {
      throw new Error(
        result.exceptionDetails.exception?.description ??
          result.exceptionDetails.text ??
          'evaluation failed',
      )
    }
    return result.result?.value
  }

  async waitFor(expression, timeout = 12_000, label = expression) {
    const started = Date.now()
    while (Date.now() - started < timeout) {
      try {
        if (await this.evaluate(expression)) return
      } catch {
        // Target may be mid-navigation; retry until the timeout.
      }
      await sleep(120)
    }
    throw new Error(`timed out waiting for ${label}`)
  }

  clickButton(label) {
    return this.evaluate(`(() => {
      const button = [...document.querySelectorAll('button')]
        .find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)})
      if (!button) throw new Error('button not found: ' + ${JSON.stringify(label)})
      button.click()
    })()`)
  }

  async clickButtonTrusted(label) {
    const point = await this.evaluate(`(() => {
      const button = [...document.querySelectorAll('button')]
        .find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)})
      if (!button) throw new Error('button not found: ' + ${JSON.stringify(label)})
      button.scrollIntoView({ block: 'center', inline: 'center' })
      const rect = button.getBoundingClientRect()
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
    })()`)
    await this.send('Input.dispatchMouseEvent', {
      type: 'mousePressed',
      x: point.x,
      y: point.y,
      button: 'left',
      clickCount: 1,
    })
    await this.send('Input.dispatchMouseEvent', {
      type: 'mouseReleased',
      x: point.x,
      y: point.y,
      button: 'left',
      clickCount: 1,
    })
  }

  async screenshot(path) {
    const { writeFileSync } = await import('node:fs')
    const shot = await this.send('Page.captureScreenshot', { format: 'png' })
    writeFileSync(path, Buffer.from(shot.data, 'base64'))
  }

  close() {
    try {
      this.socket.close()
    } catch {
      // Ignore.
    }
  }
}

export async function connectPage(page) {
  const socket = new WebSocket(page.webSocketDebuggerUrl)
  await new Promise((resolve, reject) => {
    socket.addEventListener('open', resolve, { once: true })
    socket.addEventListener('error', reject, { once: true })
  })
  const client = new Cdp(socket)
  await client.send('Page.enable')
  await client.send('Runtime.enable')
  return client
}

export async function connectMain(cdp, base) {
  const mainPage = (await listPages(cdp)).find(
    (candidate) => !candidate.url.includes('present-preview=1'),
  )
  if (!mainPage) throw new Error('no page target; is Chrome running with --remote-debugging-port?')
  const main = await connectPage(mainPage)
  await main.send('Page.navigate', {
    url: `${base}/demo.html?chapter=chapter-01&stage=present`,
  })
  await sleep(2500)
  return main
}

export async function waitForPopupTarget(cdp, timeout = 10_000) {
  const started = Date.now()
  while (Date.now() - started < timeout) {
    const page = (await listPages(cdp)).find((candidate) =>
      candidate.url.includes('present-preview=1'),
    )
    if (page) {
      const client = await connectPage(page)
      await client.waitFor(
        `document.querySelector('.detached-workspace') ? true : false`,
        10_000,
        'the preview window to mount',
      )
      return { page, client }
    }
    await sleep(120)
  }
  throw new Error('the preview window did not open')
}

/** Opens the preview window from the main Preview button (trusted click). */
export async function openPreviewFromMain(cdp, main) {
  await main.clickButtonTrusted('Preview')
  return waitForPopupTarget(cdp)
}

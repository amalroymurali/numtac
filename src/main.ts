import { mount } from 'svelte'
import 'katex/dist/katex.min.css'
import './app.css'
import App from './App.svelte'

const target = document.getElementById('app')
if (!target) throw new Error('#app mount point is missing from index.html')

const app = mount(App, { target })

const SPLASH_MIN_MS = 3000
const SPLASH_FADE_MS = 450

function dismissStartupSplash(): void {
  const splash = document.getElementById('startup-splash')
  if (!splash) return
  if (document.documentElement.classList.contains('splash-skip')) {
    splash.remove()
    return
  }
  const startedAt = performance.now()
  const scheduleDismiss = () => {
    const remaining = Math.max(0, SPLASH_MIN_MS - (performance.now() - startedAt))
    window.setTimeout(() => {
      if (!splash.isConnected) return
      splash.classList.add('is-leaving')
      window.setTimeout(() => splash.remove(), SPLASH_FADE_MS)
    }, remaining)
  }
  if (document.readyState === 'complete') scheduleDismiss()
  else window.addEventListener('load', scheduleDismiss, { once: true })
}

dismissStartupSplash()

export default app

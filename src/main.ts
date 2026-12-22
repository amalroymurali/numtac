import { mount } from 'svelte'
import 'katex/dist/katex.min.css'
import './app.css'
import App from './App.svelte'
import DetachedPresentPreview from './lib/components/DetachedPresentPreview.svelte'

const target = document.getElementById('app')
if (!target) throw new Error('#app mount point is missing from index.html')

const params = new URLSearchParams(window.location.search)
const detachedPreview = params.get('present-preview') === '1'

const app = detachedPreview
  ? mount(DetachedPresentPreview, { target })
  : mount(App, { target })

export default app
